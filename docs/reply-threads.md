# Thread marks and thread controls

Each message of a loaded thread, a reply or a message with replies, has one
chain icon: its thread mark. It sits beside the bubble on the side without the
tail, level with the first line. A picture in an album has its mark in the top
corner of its own tile. The mark can be hit from the bubble's edge 40 pt outwards
and over the height of a one-line bubble, more than what shows of it. Nothing is
kept free for it, and at rest nothing else is drawn in the conversation for
threads: no lines, stubs or reply badges.

- Pointing at a bubble does nothing to its thread.
- Resting the pointer on a mark (150 ms), or focusing it with the keyboard,
  keeps every loaded message of the thread bright and dims the others to 45 %.
  Leaving the mark brings them back.
- While a thread is lit, a line runs from each original's mark to its replies'
  marks (`src/ui/thread_lines.rs`). The lines are painted under every bubble.
  The thread's own bubbles hide them, and under a dimmed one they are blurred,
  so its text stays readable. When the two bubbles overlap sideways, as they do
  in a narrow window, the line turns just above the reply. A reply whose
  original is not laid out has no line; the tip below names the original.
- When a reply's original is out of view, a tip beside the mark shows the
  original's sender and first line.
- Click or Enter opens the thread containing the message. Cmd-click (Ctrl-click
  off macOS) or Cmd/Ctrl-Enter jumps to that exact original. On macOS Ctrl-click
  remains a secondary click. The mark's accessible name says both.
- When the original is not loaded, the click loads it; when it cannot be
  loaded, the tip says so.

The reaction bar of a message is on the bubble's top edge, away from the mark.
Pointing at the mark closes it. The thread view itself has no marks.

The demo pages `thread-marks` and `thread-marks-album` show both forms. The
refined-thread page opens the thread view, as does reply-thread;
chain-above-outgoing shows a focused mark. Only explicit --demo-page values
enable these fixtures. No real conversations are used.
