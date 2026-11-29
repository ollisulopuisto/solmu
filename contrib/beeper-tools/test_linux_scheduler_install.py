"""Exercise the real Linux installer in a disposable fake HOME, no service writes."""
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]


class LinuxSchedulerInstallTests(unittest.TestCase):
    def test_prebuilt_install_enables_the_shipped_unit(self):
        with tempfile.TemporaryDirectory() as directory:
            home = Path(directory)
            tools = home / 'tools'
            tools.mkdir()
            binary = tools / 'scheduler-fixture'
            binary.write_text('#!/bin/sh\nexit 0\n')
            binary.chmod(0o755)
            systemctl = tools / 'systemctl'
            systemctl.write_text('#!/bin/sh\nprintf "%s\\n" "$*" >> "$HOME/systemctl-calls"\n')
            systemctl.chmod(0o755)
            config = home / '.config/zapfast'
            config.mkdir(parents=True)
            # Keep fixture credentials on disk, not in command arguments.
            (config / 'beeper-token').write_text('fixture-beeper-not-real')
            (config / 'scheduler-token').write_text('fixture-control-not-real')
            result = subprocess.run(['bash', str(ROOT / 'contrib/send-later/install_linux.sh')],
                                    env={**os.environ, 'HOME': str(home),
                                         'PATH': str(tools) + ':' + os.environ['PATH'],
                                         'SCHEDULER_BINARY': str(binary)},
                                    capture_output=True, text=True)
            self.assertEqual(result.returncode, 0, result.stderr)
            installed = home / '.config/systemd/user/solmu-scheduler.service'
            self.assertTrue(installed.is_file())
            self.assertIn('ExecStart=%h/.local/bin/solmu-scheduler', installed.read_text())
            self.assertTrue((home / '.local/bin/solmu-scheduler').is_file())
            self.assertEqual((config / 'scheduler-token').read_text(), 'fixture-control-not-real')
            self.assertEqual((config / 'scheduler-token').stat().st_mode & 0o777, 0o600)
            self.assertIn('--user daemon-reload', (home / 'systemctl-calls').read_text())
            self.assertIn('--user enable --now solmu-scheduler', (home / 'systemctl-calls').read_text())
            self.assertNotIn('fixture-control-not-real', result.stdout + result.stderr)


if __name__ == '__main__':
    unittest.main()
