import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SOURCE = (ROOT / 'packaging/macos/BeeperLauncher.swift').read_text()


def at(source, needle):
    """Where `needle` is; a missing needle is a test failure, not an error."""
    index = source.find(needle)
    if index < 0:
        raise AssertionError('launcher source lacks: ' + needle)
    return index


def block(source, opening):
    """The text of the brace block that starts at `opening` (inclusive)."""
    start = at(source, opening)
    depth = 0
    for index in range(source.index('{', start), len(source)):
        if source[index] == '{':
            depth += 1
        elif source[index] == '}':
            depth -= 1
            if depth == 0:
                return source[start:index + 1]
    raise AssertionError('unbalanced block: ' + opening)


class TunnelLossTests(unittest.TestCase):
    """Issue #640: a lost SSH tunnel (sleep, Wi-Fi change) must not end Solmu."""

    def test_tunnel_death_does_not_stop_the_client_or_quit(self):
        # The old 0.25 s watchdog sent SIGTERM to the client and quit the
        # launcher as soon as ssh exited.
        self.assertFalse('if !tunnel.isRunning {' in SOURCE, 'the tunnel watchdog still quits Solmu')
        # The only remaining stop(client) is the launcher's own quit path,
        # and the only NSApp.terminate is the client's exit.
        on_quit = block(SOURCE, 'forwarder.onTerminate = {')
        self.assertEqual(SOURCE.count('stop(client)'), on_quit.count('stop(client)'))
        self.assertEqual(on_quit.count('stop(client)'), 1)
        exit_handler = block(SOURCE, 'client.terminationHandler = {')
        self.assertEqual(SOURCE.count('NSApp.terminate(nil)'), 1)
        self.assertIn('NSApp.terminate(nil)', exit_handler)

    def test_quitting_the_launcher_stops_the_tunnel_and_the_client(self):
        delegate = block(SOURCE, 'final class Forwarder')
        self.assertIn('func applicationWillTerminate(_ notification: Notification)', delegate)
        self.assertIn('onTerminate()', delegate)
        on_quit = block(SOURCE, 'forwarder.onTerminate = {')
        self.assertIn('keeper.stopAll()', on_quit)
        self.assertIn('stop(client)', on_quit)

    def test_tunnel_is_reopened_with_the_same_forwards_and_handshake(self):
        keeper = block(SOURCE, 'final class TunnelKeeper')
        self.assertIn('open()', keeper)
        # One function opens every tunnel: the READY handshake, the
        # 15 s timeout and ExitOnForwardFailure apply to reopens too.
        self.assertEqual(SOURCE.count('func openTunnel('), 1)
        self.assertEqual(SOURCE.count('printf READY; cat >/dev/null'), 1)
        opener = block(SOURCE, 'func openTunnel(')
        self.assertIn('marker == Data("READY".utf8)', opener)
        self.assertIn('ExitOnForwardFailure=yes', opener)
        self.assertIn('.now() + 15', opener)
        # A reopen keeps exactly the forwards the first tunnel had: never
        # the scheduler port when it was not ours at launch.
        server = block(SOURCE, 'final class Server {')
        self.assertIn('if let kept { return openTunnel(connection, kept) }', server)
        self.assertIn('kept = forwards', server)
        self.assertIn('kept = apiOnly', server)
        # The keeper starts once the client runs, whatever the Server says.
        self.assertLess(at(SOURCE, 'try client.run()'), at(SOURCE, 'keeper.start()'))

    def test_reopen_waits_with_increasing_backoff_forever(self):
        keeper = block(SOURCE, 'final class TunnelKeeper')
        self.assertIn('tunnelRetryDelay(after: failures)', keeper)
        delay = block(SOURCE, 'func tunnelRetryDelay(after failures: Int) -> Double')
        self.assertIn('30', delay)
        # No attempt limit: the loop ends only on success or quit.
        self.assertFalse('maxAttempts' in SOURCE, 'reopening has an attempt limit')
        self.assertIn('while true {', keeper)

    def test_a_stale_tunnel_is_ended_before_reopening(self):
        # A half-dead ssh still bound to 127.0.0.1:23374 would make the new
        # one fail on ExitOnForwardFailure; end it, escalating to SIGKILL.
        end = block(SOURCE, 'func end(_ tunnel: Tunnel)')
        self.assertIn('terminate()', end)
        self.assertIn('SIGKILL', end)
        keeper = block(SOURCE, 'final class TunnelKeeper')
        self.assertLess(at(keeper, 'end(current)'), at(keeper, 'open()'))
        opener = block(SOURCE, 'func openTunnel(')
        self.assertIn('end(opened)', opener)

    def test_wake_retries_without_waiting_out_the_backoff(self):
        at(SOURCE, 'NSWorkspace.didWakeNotification')
        at(SOURCE, 'keeper.nudge()')

    def test_loss_attempts_and_recovery_are_logged_without_private_data(self):
        lines = re.findall(r'diag\("(tunnel [^"]*)"\)', SOURCE)
        self.assertTrue(any(line.startswith('tunnel lost') for line in lines), lines)
        self.assertTrue(any(line.startswith('tunnel open attempt') for line in lines), lines)
        self.assertTrue(any(line.startswith('tunnel recovered') for line in lines), lines)
        for line in lines:
            for private in ['connection', 'host', 'user', 'token', 'forward']:
                self.assertNotIn(private, line)


class OpensWithoutServerTests(unittest.TestCase):
    """A computer that does not answer must not keep Solmu closed."""

    def test_the_client_starts_before_the_server_is_asked(self):
        start = block(SOURCE, 'func run(_ server: Server) throws {')
        self.assertIn('try client.run()', start)
        for asking in ['readToken(', 'openTunnel(', 'ssh(']:
            self.assertNotIn(asking, start)

    def test_the_token_follows_on_standard_input_after_the_tunnel(self):
        start = block(SOURCE, 'func run(_ server: Server) throws {')
        self.assertIn('client.standardInput = handOver', start)
        # Neither a new token nor one inherited from a replaced version.
        self.assertIn('env.removeValue(forKey: "BEEPER_ACCESS_TOKEN")', start)
        self.assertNotIn('env["BEEPER_ACCESS_TOKEN"] =', SOURCE)
        opened = block(SOURCE, 'func open() -> Tunnel?')
        self.assertLess(at(opened, 'openTunnel(connection, apiOnly)'), at(opened, 'deliver(token)'))


if __name__ == '__main__':
    unittest.main()
