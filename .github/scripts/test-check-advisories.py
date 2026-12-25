"""Tests for the advisory check, with a made-up scanner and made-up crates."""

import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).with_name("check-advisories.py").resolve()

# Stands in for cargo-audit. A made-up lock file lists one finding per line:
# "<kind> <advisory or -> <crate> <version>".
SCANNER = """
import json, os, sys
if os.environ.get("SCANNER_FAILS"):
    sys.exit("could not fetch the advisory database")
report = {"database": {"advisory-count": 1}, "vulnerabilities": {"list": []}, "warnings": {}}
for line in open(sys.argv[sys.argv.index("--file") + 1]):
    kind, advisory, name, version = line.split()
    item = {
        "advisory": None if advisory == "-" else {"id": advisory, "title": "Made up"},
        "package": {"name": name, "version": version},
        "versions": {"patched": []},
    }
    if kind == "vulnerability":
        report["vulnerabilities"]["list"].append(item)
    else:
        report["warnings"].setdefault(kind, []).append(dict(item, kind=kind))
print(json.dumps(report))
sys.exit(1 if report["vulnerabilities"]["list"] else 0)
"""

ONE = "vulnerability RUSTSEC-2020-0001 alpha 1.0.0\n"
TWO = "vulnerability RUSTSEC-2020-0002 beta 2.0.0\n"


def accept(advisory="RUSTSEC-2020-0001", date="2020-01-02", reason="Only used while compiling."):
    return f'[[accepted]]\nid = "{advisory}"\ndate = {date}\nreason = "{reason}"\n'


class AdvisoryTests(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.root = Path(work.name, "repo")
        self.root.mkdir()
        scanner = Path(work.name, "bin", "cargo-audit")
        scanner.parent.mkdir()
        scanner.write_text(f"#!{sys.executable}\n{SCANNER}")
        scanner.chmod(0o755)
        self.path = f"{scanner.parent}{os.pathsep}{os.environ['PATH']}"
        self.git("init", "-q")

    def git(self, *args):
        identity = ["-c", "user.name=Test", "-c", "user.email=test@example.invalid"]
        subprocess.run(["git", *identity, *args], cwd=self.root, check=True, capture_output=True)

    def commit(self, **files):
        names = {"lock": "Cargo.lock", "nested": "tool/Cargo.lock", "accepted": ".github/accepted-advisories.toml"}
        for key, text in files.items():
            path = self.root / names[key]
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(text)
        self.git("add", ".")
        self.git("commit", "-q", "--allow-empty", "-m", "change")

    def check_advisories(self, *args, **env):
        result = subprocess.run(
            [sys.executable, str(SCRIPT), *args],
            cwd=self.root,
            env=dict(os.environ, PATH=self.path, **env),
            capture_output=True,
            text=True,
        )
        return result.returncode, result.stdout + result.stderr

    def test_an_advisory_fails_until_it_is_accepted(self):
        self.commit(lock=ONE, accepted="")
        code, output = self.check_advisories()
        self.assertEqual(code, 1, output)
        for detail in ("Cargo.lock", "RUSTSEC-2020-0001", "alpha 1.0.0"):
            self.assertIn(detail, output)
        self.commit(accepted=accept())
        code, output = self.check_advisories()
        self.assertEqual(code, 0, output)
        self.assertIn("RUSTSEC-2020-0001", output, "an accepted advisory is still shown")
        self.commit(lock=ONE + TWO)
        code, output = self.check_advisories()
        self.assertEqual(code, 1, output)

    def test_unsound_and_unmaintained_crates_fail_too(self):
        for kind in ("unsound", "unmaintained", "notice"):
            self.commit(lock=f"{kind} RUSTSEC-2020-0001 alpha 1.0.0\n", accepted="")
            self.assertEqual(self.check_advisories()[0], 1, kind)

    def test_a_yanked_crate_is_shown_and_passes(self):
        self.commit(lock="yanked - alpha 1.0.0\n", accepted="")
        code, output = self.check_advisories()
        self.assertEqual(code, 0, output)
        self.assertIn("alpha 1.0.0", output)

    def test_every_tracked_lock_file_is_checked(self):
        self.commit(lock="", nested=TWO, accepted="")
        code, output = self.check_advisories()
        self.assertEqual(code, 1, output)
        self.assertIn("tool/Cargo.lock", output)

    def test_a_change_fails_only_for_the_advisories_it_brings_in(self):
        self.commit(lock=ONE, accepted="")
        self.commit()
        code, output = self.check_advisories("--base", "HEAD^1")
        self.assertEqual(code, 0, output)
        self.assertIn("RUSTSEC-2020-0001", output, "an older advisory is still shown")
        # The same crate at another version still has the advisory it had.
        self.commit(lock=ONE.replace("1.0.0", "1.0.1"))
        self.assertEqual(self.check_advisories("--base", "HEAD^1")[0], 0)
        self.commit(lock=ONE + TWO)
        code, output = self.check_advisories("--base", "HEAD^1")
        self.assertEqual(code, 1, output)
        # Without a base, as in the daily run, everything counts.
        self.commit()
        self.assertEqual(self.check_advisories("--base", "HEAD^1")[0], 0)
        self.assertEqual(self.check_advisories()[0], 1)

    def test_a_new_lock_file_and_a_withdrawn_acceptance_fail_the_change(self):
        self.commit(lock="", accepted=accept())
        self.commit(nested=TWO)
        self.assertEqual(self.check_advisories("--base", "HEAD^1")[0], 1)
        self.commit(lock=ONE, nested="")
        self.assertEqual(self.check_advisories("--base", "HEAD^1")[0], 0)
        self.commit(accepted="")
        self.assertEqual(self.check_advisories("--base", "HEAD^1")[0], 1)

    def test_a_scan_that_did_not_run_is_not_a_pass(self):
        self.commit(lock="", accepted="")
        self.assertEqual(self.check_advisories()[0], 0)
        code, output = self.check_advisories(SCANNER_FAILS="1")
        self.assertEqual(code, 2, output)
        self.assertIn("could not fetch", output)
        self.assertEqual(self.check_advisories("--base", "no-such-commit")[0], 2)

    def test_an_acceptance_needs_a_date_and_a_reason(self):
        broken = {
            "no date": accept().replace("date = 2020-01-02\n", ""),
            "a date in words": accept(date='"soon"'),
            "no reason": accept(reason=""),
            "no such id": accept(advisory="alpha"),
            "twice": accept() + accept(),
            "a misspelt table": accept().replace("[[accepted]]", "[[acepted]]"),
        }
        for problem, text in broken.items():
            with self.subTest(problem):
                self.commit(lock=ONE, accepted=text)
                self.assertEqual(self.check_advisories()[0], 2)


if __name__ == "__main__":
    unittest.main()
