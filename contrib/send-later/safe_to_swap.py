#!/usr/bin/env python3
"""Is it safe to swap the solmu-scheduler binary right now?

Read-only. Usage: safe_to_swap.py QUEUE.json [--within-minutes N]

Exit 0: no item is Sending and no Scheduled item is due within N minutes
(default 10) or overdue. Exit 1: not safe; one line names the reason and the
item id. Exit 2: the queue file is missing or cannot be read as a queue.
Fails closed: anything unexpected is never reported as safe. The message text
is never printed.
"""
import argparse
import json
import sys
import time

DEFAULT_WITHIN_MINUTES = 10
# States that cannot be in flight and are never sent on their own.
INERT = {"Sent", "Failed", "Missed", "Uncertain", "Cancelled"}


def safe_id(value):
    """An item id for one output line: printable, short, no line breaks."""
    text = "".join(ch if ch.isprintable() else "?" for ch in str(value))
    return text[:64]


def load_items(path):
    with open(path, "r", encoding="utf-8") as handle:
        data = json.load(handle)
    items = data.get("items") if isinstance(data, dict) else None
    if not isinstance(items, list):
        raise ValueError("no items list")
    for item in items:
        if not isinstance(item, dict) or "id" not in item or "state" not in item:
            raise ValueError("item without id or state")
    return items


def check(items, now, within_seconds):
    """-> None when safe, else a one-line reason (id only, never text)."""
    for item in items:
        state = item["state"]
        if state == "Sending":
            return f"send in flight: item {safe_id(item['id'])}"
    for item in items:
        state = item["state"]
        if state == "Scheduled":
            due = item.get("due_at")
            if isinstance(due, bool) or not isinstance(due, (int, float)):
                return f"unreadable due time: item {safe_id(item['id'])}"
            if due <= now + within_seconds:
                return f"due soon or overdue: item {safe_id(item['id'])}"
        elif state not in INERT:
            return f"unknown state: item {safe_id(item['id'])}"
    return None


def main(argv=None, now=None):
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("queue")
    parser.add_argument("--within-minutes", type=float, default=DEFAULT_WITHIN_MINUTES)
    args = parser.parse_args(argv)
    try:
        items = load_items(args.queue)
    except (OSError, ValueError):
        print("queue file missing or unreadable")
        return 2
    reason = check(
        items,
        time.time() if now is None else now,
        args.within_minutes * 60,
    )
    if reason:
        print(reason)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
