#!/usr/bin/env python3
"""Fails when a tracked Cargo.lock holds a crate with a known advisory.

Runs cargo-audit on every tracked Cargo.lock. An advisory that is accepted for
now is listed in .github/accepted-advisories.toml with a date and a reason; it
is printed and passes. A yanked crate is printed too, but is not an advisory.

With --base, only the advisories that the change since that commit brings in
fail. One published today is in the base as well, so it does not stop an
unrelated pull request; the daily run, which has no base, fails for it.

Exit status: 0 nothing to do, 1 advisories, 2 the check itself did not work.
"""

import argparse
import datetime
import json
import re
import subprocess
import sys
import tempfile
import tomllib
from pathlib import Path

ACCEPTED = ".github/accepted-advisories.toml"


def accepted_advisories(text):
    """The accepted ids and their reasons. An incomplete entry is an error."""
    data = tomllib.loads(text)
    if data.keys() - {"accepted"}:
        raise ValueError(f"{ACCEPTED}: only [[accepted]] entries are allowed")
    accepted = {}
    for entry in data.get("accepted", []):
        advisory, date, reason = (entry.get(key) for key in ("id", "date", "reason"))
        if not re.fullmatch(r"RUSTSEC-\d{4}-\d{4}", str(advisory)):
            raise ValueError(f"{ACCEPTED}: {advisory} is not an advisory id")
        if type(date) is not datetime.date or not str(reason or "").strip():
            raise ValueError(f"{ACCEPTED}: {advisory} needs a date and a reason")
        if advisory in accepted:
            raise ValueError(f"{ACCEPTED}: {advisory} is listed twice")
        accepted[advisory] = f"accepted {date}: {reason}"
    return accepted


class Scanner:
    def __init__(self):
        self.fetched = False

    def scan(self, lock):
        """The advisories and the yanked crates in one lock file."""
        # The database is fetched once, so every file is held to the same one.
        fetch = ["--no-fetch"] if self.fetched else []
        result = subprocess.run(
            ["cargo-audit", "audit", "--json", *fetch, "--file", str(lock)], capture_output=True, text=True
        )
        try:
            report = json.loads(result.stdout)
            if not report["database"]["advisory-count"]:
                raise ValueError("no advisories in the database")
            found = [*report["vulnerabilities"]["list"], *(i for w in report["warnings"].values() for i in w)]
        except (ValueError, KeyError, TypeError) as error:
            raise RuntimeError(f"cargo-audit did not check {lock}: {result.stderr.strip() or error}") from error
        self.fetched = True
        return [i for i in found if i["advisory"]], [i for i in found if not i["advisory"]]


def crate(item):
    return f"{item['package']['name']} {item['package']['version']}"


def key(lock, item):
    """What makes an advisory the same one before and after a change."""
    return lock, item["advisory"]["id"], item["package"]["name"]


def git(*args):
    result = subprocess.run(["git", *args], capture_output=True, text=True)
    if result.returncode:
        raise RuntimeError(f"git {args[0]} failed: {result.stderr.strip()}")
    return result.stdout


def open_at(base, scanner):
    """The advisories at a commit that its own list does not accept."""
    names = git("ls-tree", "-r", "-z", "--name-only", base).split("\0")
    accepted = accepted_advisories(git("show", f"{base}:{ACCEPTED}")) if ACCEPTED in names else {}
    known = set()
    with tempfile.TemporaryDirectory() as folder:
        copy = Path(folder, "Cargo.lock")
        for lock in (name for name in names if Path(name).name == "Cargo.lock"):
            copy.write_text(git("show", f"{base}:{lock}"))
            known |= {key(lock, i) for i in scanner.scan(copy)[0] if i["advisory"]["id"] not in accepted}
    return known


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--base", help="fail only for advisories that are new since this commit")
    base = parser.parse_args().base
    accepted = accepted_advisories(Path(ACCEPTED).read_text())
    scanner = Scanner()
    before = open_at(base, scanner) if base else set()
    failed, used = 0, set()
    for lock in (name for name in git("ls-files", "-z").split("\0") if Path(name).name == "Cargo.lock"):
        advisories, yanked = scanner.scan(lock)
        for item in advisories:
            advisory = item["advisory"]
            fix = " or ".join(item["versions"]["patched"]) or "none"
            line = f"{lock}: {crate(item)}: {advisory['id']} {advisory['title']} (fixed in: {fix})"
            if advisory["id"] in accepted:
                used.add(advisory["id"])
                print(f"{line} - {accepted[advisory['id']]}")
            elif key(lock, item) in before:
                print(f"::warning::{line} - not from this change")
            else:
                failed += 1
                print(f"::error::{line}")
        for item in yanked:
            print(f"{lock}: {crate(item)} is yanked")
    for advisory in accepted.keys() - used:
        print(f"{ACCEPTED}: no crate has {advisory} any more; its entry can go")
    if failed:
        print(f"{failed} open. Update the crate, or add the advisory to {ACCEPTED} with a date and a reason.")
    return 1 if failed else 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (OSError, RuntimeError, ValueError) as problem:
        print(f"::error::{problem}")
        sys.exit(2)
