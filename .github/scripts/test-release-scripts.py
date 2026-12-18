"""Regression tests for bump-version.py and release-notes.py, stdlib only."""
import datetime
import importlib.util
import io
from pathlib import Path
import contextlib
import shutil
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
SCRIPTS = ROOT / '.github' / 'scripts'


def load(name):
    spec = importlib.util.spec_from_file_location(name.replace('-', '_'), SCRIPTS / f'{name}.py')
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


bump = load('bump-version')
notes = load('release-notes')
scope = load('ci-scope')

CHANGELOG = '''# Changelog

Intro.

## Unreleased

- First note.
  continued line.

- Second note.

## 26.12.1

- Older note.

## 26.11.18

- Last month.
'''


def run(args, cwd):
    return subprocess.run(args, cwd=cwd, check=True, capture_output=True, text=True).stdout


class NextVersionTests(unittest.TestCase):
    december = datetime.date(2026, 12, 18)

    def test_first_build_of_a_month_is_one(self):
        self.assertEqual(bump.next_version(self.december, [], '26.11.18'), '26.12.1')

    def test_counts_past_this_months_tags_only(self):
        tags = ['v26.12.1', 'v26.12.3', 'v26.11.40', 'v26.1.9', 'macos-v26.12.9-manual.1', 'v26.12.2-rc.1']
        self.assertEqual(bump.next_version(self.december, tags, '26.12.3'), '26.12.4')
        self.assertEqual(bump.next_version(datetime.date(2027, 1, 2), tags, '26.12.3'), '27.1.1')

    def test_an_unbuilt_cargo_version_still_moves_forward(self):
        # A bump merged but never built: the next bump never reuses it.
        self.assertEqual(bump.next_version(self.december, ['v26.12.1'], '26.12.2'), '26.12.3')

    def test_a_cargo_version_from_the_future_is_refused(self):
        with self.assertRaises(bump.BumpError):
            bump.next_version(self.december, [], '27.1.1')


class BumpTests(unittest.TestCase):
    def tree(self, changelog=CHANGELOG, version='26.12.1'):
        directory = Path(tempfile.mkdtemp())
        self.addCleanup(shutil.rmtree, directory)
        (directory / 'Cargo.toml').write_text(
            f'[package]\nname = "solmu"\nversion = "{version}"\n\n[dependencies.x]\nversion = "1.0.0"\n')
        (directory / 'Cargo.lock').write_text(
            '[[package]]\nname = "x"\nversion = "1.0.0"\n\n'
            f'[[package]]\nname = "solmu"\nversion = "{version}"\ndependencies = [\n "x",\n]\n')
        (directory / 'CHANGELOG.md').write_text(changelog)
        return directory

    def test_moves_unreleased_notes_under_the_new_version(self):
        root = self.tree()
        self.assertEqual(bump.bump(root, '26.12.2'), '26.12.1')
        text = (root / 'CHANGELOG.md').read_text()
        self.assertIn('## Unreleased\n\n## 26.12.2\n\n- First note.\n  continued line.\n\n- Second note.\n\n## 26.12.1\n', text)
        toml = (root / 'Cargo.toml').read_text()
        self.assertIn('[package]\nname = "solmu"\nversion = "26.12.2"\n', toml)
        self.assertIn('[dependencies.x]\nversion = "1.0.0"', toml, 'only the package version moves')
        lock = (root / 'Cargo.lock').read_text()
        self.assertIn('name = "solmu"\nversion = "26.12.2"\n', lock)
        self.assertIn('name = "x"\nversion = "1.0.0"\n', lock)
        # The new section is what the notes script publishes for the build.
        self.assertEqual(notes.notes(text, '26.12.2'), '## 26.12.2\n\n- First note.\n  continued line.\n\n- Second note.\n')

    def test_refuses_an_empty_unreleased_and_changes_nothing(self):
        empty = CHANGELOG.split('## Unreleased')[0] + '## Unreleased\n\n## 26.12.1\n\n- Older note.\n'
        root = self.tree(changelog=empty)
        before = {name: (root / name).read_text() for name in ['Cargo.toml', 'Cargo.lock', 'CHANGELOG.md']}
        with self.assertRaisesRegex(bump.BumpError, 'empty'):
            bump.bump(root, '26.12.2')
        self.assertEqual(before, {name: (root / name).read_text() for name in before})

    def test_refuses_an_existing_section_or_an_older_version(self):
        with self.assertRaisesRegex(bump.BumpError, 'already has'):
            bump.bump(self.tree(version='26.11.18'), '26.12.1')
        with self.assertRaisesRegex(bump.BumpError, 'not newer'):
            bump.bump(self.tree(), '26.12.1')
        with self.assertRaisesRegex(bump.BumpError, 'YY.M.N'):
            bump.bump(self.tree(), '26.12')

    def test_the_real_tree_bumps_as_a_version_only_change(self):
        # The repository's own files: the Cargo diff must stay a bare version
        # rewrite, which ci-scope.py treats as release metadata.
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            for name in ['Cargo.toml', 'Cargo.lock', 'CHANGELOG.md']:
                shutil.copy(ROOT / name, root / name)
            # Right after a bump the real Unreleased is empty, which bump()
            # refuses; give it one note so this checks only the Cargo diff.
            changelog_path = root / 'CHANGELOG.md'
            text = changelog_path.read_text()
            self.assertIn('## Unreleased\n\n', text)
            changelog_path.write_text(text.replace('## Unreleased\n\n', '## Unreleased\n\n- A note.\n\n', 1))
            run(['git', 'init', '-q'], root)
            run(['git', '-c', 'user.name=t', '-c', 'user.email=t@t', 'add', '.'], root)
            run(['git', '-c', 'user.name=t', '-c', 'user.email=t@t', 'commit', '-qm', 'base'], root)
            old = bump.package_version((root / 'Cargo.toml').read_text())
            major, minor, patch = bump.parse(old)
            new = f'{major}.{minor}.{patch + 1}'
            bump.bump(root, new)
            diff = run(['git', 'diff', '--', 'Cargo.toml', 'Cargo.lock'], root)
            self.assertTrue(scope.version_only_change(['Cargo.toml', 'Cargo.lock', 'CHANGELOG.md'], diff), diff)
            self.assertEqual(diff.count(f'+version = "{new}"'), 2)
            changelog = (root / 'CHANGELOG.md').read_text()
            self.assertIn(f'## Unreleased\n\n## {new}\n\n- ', changelog)

    def test_command_line_reads_the_remote_tags(self):
        with tempfile.TemporaryDirectory() as directory:
            remote = Path(directory) / 'remote'
            remote.mkdir()
            run(['git', 'init', '-q'], remote)
            run(['git', '-c', 'user.name=t', '-c', 'user.email=t@t', 'commit', '-q', '--allow-empty', '-m', 'x'], remote)
            today = datetime.datetime.now(datetime.timezone.utc).date()
            month = f'{today.year % 100}.{today.month}'
            for tag in [f'v{month}.1', f'v{month}.2', 'v0.24.0']:
                run(['git', 'tag', tag], remote)
            root = self.tree(version='0.24.0')
            out = io.StringIO()
            with contextlib.redirect_stdout(out):
                self.assertEqual(bump.main(['--root', str(root), '--remote', str(remote), '--dry-run']), 0)
            self.assertEqual(out.getvalue().strip(), f'{month}.3')
            self.assertIn('version = "0.24.0"', (root / 'Cargo.toml').read_text(), 'dry run changes nothing')
            with contextlib.redirect_stdout(io.StringIO()):
                self.assertEqual(bump.main(['--root', str(root), '--remote', str(remote)]), 0)
            self.assertIn(f'version = "{month}.3"', (root / 'Cargo.toml').read_text())


class ReleaseNotesTests(unittest.TestCase):
    changelog = CHANGELOG.replace('## Unreleased', '## Unreleased\n\n## 26.12.2', 1)

    def test_a_build_gets_its_own_section(self):
        self.assertEqual(notes.notes(self.changelog, '26.12.1'), '## 26.12.1\n\n- Older note.\n')

    def test_a_promotion_gets_every_section_since_the_last_promoted_release(self):
        text = notes.notes(self.changelog, '26.12.2', after='26.11.18')
        self.assertTrue(text.startswith('## 26.12.2\n\n- First note.'), text)
        self.assertIn('## 26.12.1\n\n- Older note.', text)
        self.assertNotIn('Last month', text)
        self.assertNotIn('Unreleased', text)
        everything = notes.notes(self.changelog, '26.12.2', after='0.24.0')
        self.assertIn('Last month', everything)

    def test_a_version_without_notes_is_refused(self):
        for version, after in [('26.12.3', None), ('26.12.1', '26.12.1'), ('26.12.1', '26.12.2')]:
            with self.assertRaises(ValueError):
                notes.notes(self.changelog, version, after=after)

    def test_previous_promoted_release_ignores_other_tags(self):
        tags = ['macos-v26.11.18-manual.124', 'v0.24.0', 'v26.12.1', 'v26.12.4', 'whisper-helper-v1.9.5',
                '2026.11.4.3', 'v26.12.3-rc.1']
        self.assertEqual(notes.previous(tags, '26.12.4'), '26.12.1')
        self.assertEqual(notes.previous(tags, '26.12.5'), '26.12.4')
        self.assertEqual(notes.previous(['v26.12.1'], '26.12.1'), '')
        self.assertEqual(notes.newer(tags, '26.12.2'), '26.12.4')
        self.assertEqual(notes.newer(tags, '26.12.4'), '')

    def test_command_line_reads_tags_from_stdin(self):
        script = str(Path(notes.__file__))
        tags = 'v0.24.0\nv26.12.1\nmacos-v26.12.9-manual.1\n'
        for command, expected in [('previous', '26.12.1'), ('newer', '')]:
            out = subprocess.run(['python3', script, command, '26.12.2'], input=tags,
                                 capture_output=True, text=True, check=True).stdout
            self.assertEqual(out.strip(), expected)

    def test_real_changelog_sections_parse(self):
        text = (ROOT / 'CHANGELOG.md').read_text()
        self.assertIn('## 26.11.18', notes.notes(text, '26.11.18', after='26.11.17'))
        self.assertNotIn('## 26.11.17', notes.notes(text, '26.11.18', after='26.11.17'))


if __name__ == '__main__':
    unittest.main()
