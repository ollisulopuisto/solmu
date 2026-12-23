#!/bin/bash
# Runs the library tests where a time, a language or a slow machine has broken
# them before. Usage: odd-hours.sh <test program> <midnight|finnish|busy>
# Needs faketime for midnight and the fi_FI.UTF-8 locale for finnish.
set -euo pipefail

program=$(realpath "$1")
case_name=$2
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT

# Waits measure real time; only the date is made up.
export FAKETIME_DONT_FAKE_MONOTONIC=1 DONT_FAKE_MONOTONIC=1

report() {
    if grep -q 'panicked at' "$1"; then
        grep -A4 'panicked at' "$1" | cut -c1-600
    else
        tail -n 5 "$1"
    fi
}

case $case_name in
midnight)
    # Every test on its own, begun just before midnight on New Year's Eve, so
    # that the day, month and year change while it runs.
    "$program" --list | sed -n 's/: test$//p' >"$out/names"
    count=$(wc -l <"$out/names")
    [ "$count" -gt 1000 ] || { echo "Only $count tests found."; exit 1; }
    one() {
        log=$(mktemp -p "$OUT")
        if ! TZ=UTC faketime -f '@2026-12-31 23:59:59.80' \
            timeout 300 "$PROGRAM" --exact "$1" >"$log" 2>&1; then
            { echo "FAILED $1"; report "$log"; } >>"$OUT/failed"
        fi
        rm -f "$log"
    }
    export -f one report
    export OUT=$out PROGRAM=$program
    xargs -a "$out/names" -P 2 -I{} bash -c 'one "$1"' _ {}
    echo "$count tests run across midnight."
    if [ -s "$out/failed" ]; then
        cat "$out/failed"
        exit 1
    fi
    ;;
finnish)
    locale -a | grep -qi '^fi_FI\.utf' || { echo "No Finnish locale."; exit 1; }
    LANG=fi_FI.UTF-8 LC_ALL=fi_FI.UTF-8 "$program"
    ;;
busy)
    # Six spinning processes for every processor, at the tests' own priority.
    for _ in $(seq $(($(nproc) * 6))); do
        (while :; do :; done) &
    done
    status=0
    "$program" --test-threads=2 || status=$?
    # shellcheck disable=SC2046
    kill $(jobs -p) 2>/dev/null || true
    exit "$status"
    ;;
*)
    echo "Unknown case: $case_name"
    exit 2
    ;;
esac
