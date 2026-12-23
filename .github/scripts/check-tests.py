#!/usr/bin/env python3
"""Fails when a Rust test can pass without checking anything.

Three patterns have hidden real gaps in this repository:

1. A test with no assertion, in itself or in the helpers of its own file.
   An `unwrap` alone does not count: it says that the setup worked.
2. A test that returns before its first assertion. It shows as passed where it
   checked nothing. Use `#[cfg_attr(..., ignore = "why")]`, which shows as
   ignored, or check what does hold there.
3. A list of problems that a second `let mut` of the same name replaces before
   anything has looked at the first.

This reads text, not Rust: it relies on rustfmt's layout. Ignored tests are
left out.
"""

import re
import subprocess
import sys
from pathlib import Path

FUNCTION = re.compile(r"^(\s*)(?:pub(?:\([^)]*\))? )?(?:const )?(?:async )?fn (\w+)")
ASSERTION = re.compile(r"\bassert\w*!|\bpanic!|\bunreachable!")
CALL = re.compile(r"\b(\w+)\s*(?:::<[^>]*>)?\(")
EARLY_RETURN = re.compile(r"\{\n\s*(?:e?println![^\n]*\n\s*)?return;\n")
LIST = re.compile(r"^(\s*)let mut (\w+)(?:: [^=]+)? = (?:Vec::new\(\)|vec!\[\]);", re.MULTILINE)


def functions(source):
    """Yields (line, name, attributes, body) for every function."""
    lines = [re.sub(r"//.*", "", line) for line in source.split("\n")]
    for start, line in enumerate(lines):
        match = FUNCTION.match(line)
        if not match:
            continue
        end = start
        if not line.rstrip().endswith("}"):
            while end < len(lines) - 1 and lines[end] != match[1] + "}":
                end += 1
        above = start - 1
        attributes = []
        while above >= 0 and (lines[above].strip().startswith("#[") or not lines[above].strip()):
            attributes.append(lines[above].strip())
            above -= 1
        yield start + 1, match[2], attributes, "\n".join(lines[start : end + 1])


def replaced_list(body):
    """The name of a list that is filled, then replaced before it is read."""
    seen = {}
    for match in LIST.finditer(body):
        key = (match[1], match[2])
        if key in seen:
            between = body[seen[key] : match.start()]
            name = re.escape(match[2])
            uses = len(re.findall(rf"\b{name}\b", between))
            writes = len(re.findall(rf"\b{name}\.(?:push|extend)\(", between))
            if writes and uses == writes:
                return match[2]
        seen[key] = match.end()
    return None


def problems(files):
    """Returns (path, message) for every such test in {path: source}."""
    found = []
    for path, source in sorted(files.items()):
        everything = list(functions(source))
        bodies = {}
        for _line, name, _attributes, body in everything:
            bodies.setdefault(name, []).append(body)

        def checks(body, seen):
            if ASSERTION.search(body):
                return True
            for name in CALL.findall(body):
                if name in bodies and name not in seen:
                    seen.add(name)
                    if any(checks(helper, seen) for helper in bodies[name]):
                        return True
            return False

        for line, name, attributes, body in everything:
            if "#[test]" not in attributes or any(a.startswith("#[ignore") for a in attributes):
                continue
            where = f"{path}:{line}"
            if not checks(body, {name}):
                found.append((where, f"{name} asserts nothing"))
            early = EARLY_RETURN.search(body)
            if early and not ASSERTION.search(body[: early.start()]):
                found.append((where, f"{name} can return before its first assertion"))
            lost = replaced_list(body)
            if lost:
                found.append((where, f"{name} replaces its list `{lost}` before reading it"))
    return found


def main():
    root = Path(__file__).resolve().parents[2]
    names = subprocess.run(
        ["git", "ls-files", "-z", "src/*.rs", "tests/*.rs"], cwd=root, check=True, capture_output=True, text=True
    ).stdout.split("\0")
    found = problems({name: (root / name).read_text(encoding="utf-8") for name in names if name})
    for where, message in found:
        print(f"{where}: {message}", file=sys.stderr)
    if found:
        print("A test must be able to fail. See CONTRIBUTING.md.", file=sys.stderr)
        return 1
    print("Every test checks something.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
