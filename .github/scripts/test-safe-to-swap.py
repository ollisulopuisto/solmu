#!/usr/bin/env python3
"""Tests for contrib/send-later/safe_to_swap.py. Run: python3 .github/scripts/test-safe-to-swap.py"""
import contextlib
import importlib.util
import io
import json
import os
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
SPEC = importlib.util.spec_from_file_location(
    "safe_to_swap", os.path.join(HERE, "..", "..", "contrib", "send-later", "safe_to_swap.py")
)
swap = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(swap)

NOW = 1_000_000
SECRET = "PRIVATE MESSAGE TEXT"


def item(item_id, state, due_in=10_000):
    return {
        "id": item_id,
        "account_id": "a",
        "chat_id": "c",
        "text": SECRET,
        "reply_to": None,
        "due_at": NOW + due_in,
        "created_at": NOW - 5,
        "state": state,
        "attempts": 0,
        "error": None,
        "sent_message_id": None,
    }


class SafeToSwap(unittest.TestCase):
    def run_queue(self, content, extra=()):
        with tempfile.TemporaryDirectory() as tmp:
            path = os.path.join(tmp, "queue.json")
            if content is not None:
                with open(path, "w", encoding="utf-8") as handle:
                    handle.write(content if isinstance(content, str) else json.dumps(content))
            out = io.StringIO()
            with contextlib.redirect_stdout(out):
                code = swap.main([path, *extra], now=NOW)
            return code, out.getvalue()

    def queue(self, *items):
        return {"schema": 1, "items": list(items)}

    def test_empty_queue_is_safe(self):
        self.assertEqual(self.run_queue(self.queue()), (0, ""))

    def test_cancelled_is_safe(self):
        # The scheduler keeps cancelled items for history; they never send.
        self.assertEqual(self.run_queue(self.queue(item("c-1", "Cancelled"))), (0, ""))

    def test_inert_states_are_safe(self):
        items = [item(s.lower(), s) for s in ("Sent", "Failed", "Missed", "Uncertain")]
        self.assertEqual(self.run_queue(self.queue(*items)), (0, ""))

    def test_far_future_scheduled_is_safe(self):
        self.assertEqual(self.run_queue(self.queue(item("later", "Scheduled", 3600)))[0], 0)

    def test_sending_is_not_safe_and_names_only_the_id(self):
        code, out = self.run_queue(self.queue(item("abc", "Sending")))
        self.assertEqual(code, 1)
        self.assertIn("abc", out)
        self.assertNotIn(SECRET, out)
        self.assertEqual(len(out.strip().splitlines()), 1)

    def test_due_within_window_is_not_safe(self):
        code, out = self.run_queue(self.queue(item("soon", "Scheduled", 5 * 60)))
        self.assertEqual(code, 1)
        self.assertIn("soon", out)
        self.assertNotIn(SECRET, out)

    def test_overdue_scheduled_is_not_safe(self):
        self.assertEqual(self.run_queue(self.queue(item("late", "Scheduled", -60)))[0], 1)

    def test_window_is_adjustable(self):
        queue = self.queue(item("t", "Scheduled", 5 * 60))
        self.assertEqual(self.run_queue(queue, ["--within-minutes", "1"])[0], 0)
        self.assertEqual(self.run_queue(queue, ["--within-minutes", "10"])[0], 1)

    def test_missing_file_exits_2(self):
        self.assertEqual(self.run_queue(None)[0], 2)

    def test_malformed_file_exits_2_and_prints_no_text(self):
        code, out = self.run_queue('{"items": [ {"text": "' + SECRET)
        self.assertEqual(code, 2)
        self.assertNotIn(SECRET, out)

    def test_wrong_shape_exits_2(self):
        self.assertEqual(self.run_queue([1, 2, 3])[0], 2)
        self.assertEqual(self.run_queue({"items": [{"text": SECRET}]})[0], 2)

    def test_unknown_state_is_not_safe(self):
        self.assertEqual(self.run_queue(self.queue(item("odd", "Weird")))[0], 1)

    def test_unreadable_due_time_is_not_safe(self):
        broken = item("nodue", "Scheduled")
        broken["due_at"] = "tomorrow"
        self.assertEqual(self.run_queue(self.queue(broken))[0], 1)


if __name__ == "__main__":
    unittest.main()
