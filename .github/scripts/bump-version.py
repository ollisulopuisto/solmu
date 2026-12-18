#!/usr/bin/env python3
"""Set the version of the next build: run it on a branch, open a pull request.

Every DMG build has its own CalVer version, `YY.M.N`: the UTC year and month,
and N counting the builds of that month from 1. This script picks the next N
from the `vYY.M.*` tags on origin (and the version already in Cargo.toml),
then rewrites, without touching the network for anything else:

- `version` in Cargo.toml's [package] table;
- the `solmu` entry of Cargo.lock (no `cargo` run, so nothing else moves);
- CHANGELOG.md: the `## Unreleased` notes move under `## <version>`, and an
  empty `## Unreleased` stays above it. A build with no notes is refused.

The Release workflow refuses to build a version whose tag already exists,
so the bump must merge to main before the build is dispatched.
"""
import argparse
import datetime
from pathlib import Path
import re
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[2]
PACKAGE = 'solmu'
VERSION = re.compile(r'(\d+)\.(\d+)\.(\d+)')


class BumpError(Exception):
    pass


def parse(text):
    match = VERSION.fullmatch(text.strip())
    return tuple(int(part) for part in match.groups()) if match else None


def remote_tags(prefix, remote='origin'):
    """Tag names on `remote` that start with `v<prefix>.`."""
    out = subprocess.run(['git', 'ls-remote', '--tags', '--refs', remote, f'refs/tags/v{prefix}.*'],
                         cwd=ROOT, check=True, capture_output=True, text=True).stdout
    return [line.split('refs/tags/', 1)[1] for line in out.splitlines() if 'refs/tags/' in line]


def next_version(today, tags, current):
    """The next `YY.M.N` for `today`: one above the highest N among this
    month's `v` tags and the current Cargo version."""
    year, month = today.year % 100, today.month
    highest = 0
    for tag in tags:
        version = parse(tag[1:]) if tag.startswith('v') else None
        if version and version[:2] == (year, month):
            highest = max(highest, version[2])
    current = parse(current or '')
    if current and current[:2] == (year, month):
        highest = max(highest, current[2])
    elif current and current[:2] > (year, month):
        raise BumpError(f'Cargo.toml has {".".join(map(str, current))}, newer than {year}.{month}')
    return f'{year}.{month}.{highest + 1}'


def package_version(cargo_toml):
    """The [package] version in Cargo.toml text."""
    table = re.search(r'^\[package\]\n(.*?)(?=^\[|\Z)', cargo_toml, re.M | re.S)
    match = table and re.search(r'^version = "([^"]+)"$', table.group(1), re.M)
    if not match:
        raise BumpError('Cargo.toml has no [package] version')
    return match.group(1)


def set_cargo_toml(text, version):
    table = re.search(r'^\[package\]\n(.*?)(?=^\[|\Z)', text, re.M | re.S)
    if not table:
        raise BumpError('Cargo.toml has no [package] table')
    body, count = re.subn(r'^version = "[^"]+"$', f'version = "{version}"', table.group(1), count=1, flags=re.M)
    if count != 1:
        raise BumpError('Cargo.toml has no [package] version')
    return text[:table.start(1)] + body + text[table.end(1):]


def set_cargo_lock(text, old, new):
    entry = f'[[package]]\nname = "{PACKAGE}"\nversion = "{old}"\n'
    if text.count(entry) != 1:
        raise BumpError(f'Cargo.lock has no single {PACKAGE} {old} entry')
    return text.replace(entry, f'[[package]]\nname = "{PACKAGE}"\nversion = "{new}"\n')


def move_unreleased(text, version):
    """Move the `## Unreleased` notes under a new `## <version>` heading."""
    lines = text.split('\n')
    try:
        start = lines.index('## Unreleased')
    except ValueError:
        raise BumpError('CHANGELOG.md has no "## Unreleased" heading') from None
    if any(line.strip() == f'## {version}' for line in lines):
        raise BumpError(f'CHANGELOG.md already has a "## {version}" section')
    end = next((i for i in range(start + 1, len(lines)) if lines[i].startswith('## ')), len(lines))
    notes = lines[start + 1:end]
    while notes and not notes[0].strip():
        notes.pop(0)
    while notes and not notes[-1].strip():
        notes.pop()
    if not any(line.startswith('- ') for line in notes):
        raise BumpError('CHANGELOG.md "## Unreleased" is empty: a build needs notes')
    tail = [''] if end < len(lines) else []
    out = lines[:start] + ['## Unreleased', '', f'## {version}', ''] + notes + tail + lines[end:]
    return '\n'.join(out)


def bump(root, version):
    cargo_toml = root / 'Cargo.toml'
    cargo_lock = root / 'Cargo.lock'
    changelog = root / 'CHANGELOG.md'
    toml_text = cargo_toml.read_text()
    old = package_version(toml_text)
    if parse(version) is None:
        raise BumpError(f'{version} is not YY.M.N')
    if parse(version) <= parse(old):
        raise BumpError(f'{version} is not newer than {old}')
    # Compute every file before writing any, so a refusal changes nothing.
    new_toml = set_cargo_toml(toml_text, version)
    new_lock = set_cargo_lock(cargo_lock.read_text(), old, version)
    new_changelog = move_unreleased(changelog.read_text(), version)
    cargo_toml.write_text(new_toml)
    cargo_lock.write_text(new_lock)
    changelog.write_text(new_changelog)
    return old


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.split('\n', 1)[0])
    parser.add_argument('--version', help='set this version instead of the next one from the tags')
    parser.add_argument('--root', type=Path, default=ROOT, help=argparse.SUPPRESS)
    parser.add_argument('--remote', default='origin', help='remote whose tags count (default origin)')
    parser.add_argument('--dry-run', action='store_true', help='print the next version and change nothing')
    args = parser.parse_args(argv)
    try:
        version = args.version
        if version is None:
            today = datetime.datetime.now(datetime.timezone.utc).date()
            current = package_version((args.root / 'Cargo.toml').read_text())
            tags = remote_tags(f'{today.year % 100}.{today.month}', args.remote)
            version = next_version(today, tags, current)
        if args.dry_run:
            print(version)
            return 0
        old = bump(args.root, version)
    except (BumpError, subprocess.CalledProcessError) as error:
        print(f'bump-version: {error}', file=sys.stderr)
        return 1
    print(f'{old} -> {version}')
    return 0


if __name__ == '__main__':
    sys.exit(main())
