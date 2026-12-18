#!/usr/bin/env python3
"""Release notes from CHANGELOG.md, for builds and promoted releases.

  release-notes.py notes VERSION [--after PREVIOUS]
      The `## <version>` sections with PREVIOUS < version <= VERSION, newest
      first, as Markdown. Without --after, only VERSION's own section.
      VERSION must have a section with notes.

  release-notes.py previous VERSION < tags
      Reads release tag names, one per line (the non-draft, non-prerelease
      releases), and prints the newest `vX.Y.Z` below VERSION, without the
      `v`, or nothing when there is none.

  release-notes.py newer VERSION < tags
      Like `previous`, but prints the newest `vX.Y.Z` above VERSION: a
      promotion refuses to replace a newer latest release with an older build.
"""
import argparse
from pathlib import Path
import re
import sys

ROOT = Path(__file__).resolve().parents[2]
VERSION = re.compile(r'v?(\d+)\.(\d+)\.(\d+)')


def parse(text):
    match = VERSION.fullmatch(text.strip())
    return tuple(int(part) for part in match.groups()) if match else None


def sections(changelog):
    """(version tuple, heading, body lines) for each `## X.Y.Z` section."""
    out = []
    current = None
    for line in changelog.split('\n'):
        if line.startswith('## '):
            version = parse(line[3:])
            current = (version, line[3:].strip(), []) if version else None
            if current:
                out.append(current)
        elif current:
            current[2].append(line)
    return out


def notes(changelog, version, after=None):
    target = parse(version)
    floor = parse(after) if after else target
    if target is None or (after and floor is None):
        raise ValueError(f'not a version: {after if target else version}')
    chosen = [s for s in sections(changelog)
              if s[0] <= target and (s[0] > floor or (not after and s[0] == target))]
    if not any(s[0] == target and any(l.startswith('- ') for l in s[2]) for s in chosen):
        raise ValueError(f'CHANGELOG.md has no notes under "## {version}"')
    chosen.sort(key=lambda s: s[0], reverse=True)
    blocks = []
    for _, heading, body in chosen:
        while body and not body[0].strip():
            body = body[1:]
        while body and not body[-1].strip():
            body = body[:-1]
        if body:
            blocks.append(f'## {heading}\n\n' + '\n'.join(body))
    return '\n\n'.join(blocks) + '\n'


def previous(tags, version):
    target = parse(version)
    older = [(parse(tag), tag) for tag in tags
             if tag.strip().startswith('v') and parse(tag) and parse(tag) < target]
    return '.'.join(map(str, max(older)[0])) if older else ''


def newer(tags, version):
    target = parse(version)
    above = [parse(tag) for tag in tags
             if tag.strip().startswith('v') and parse(tag) and parse(tag) > target]
    return '.'.join(map(str, max(above))) if above else ''


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.split('\n', 1)[0])
    commands = parser.add_subparsers(dest='command', required=True)
    note = commands.add_parser('notes')
    note.add_argument('version')
    note.add_argument('--after', default='')
    note.add_argument('--changelog', type=Path, default=ROOT / 'CHANGELOG.md')
    for name in ['previous', 'newer']:
        commands.add_parser(name).add_argument('version')
    args = parser.parse_args(argv)
    if parse(args.version) is None:
        print(f'release-notes: not a version: {args.version}', file=sys.stderr)
        return 1
    if args.command in ('previous', 'newer'):
        pick = previous if args.command == 'previous' else newer
        print(pick(sys.stdin.read().split(), args.version))
        return 0
    try:
        sys.stdout.write(notes(args.changelog.read_text(), args.version, args.after or None))
    except ValueError as error:
        print(f'release-notes: {error}', file=sys.stderr)
        return 1
    return 0


if __name__ == '__main__':
    sys.exit(main())
