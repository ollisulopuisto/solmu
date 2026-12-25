# Reaction bar

One row on the message it belongs to: six quick reactions and the full picker.
Reply and Star are in the message's menu; Ctrl/Cmd+R replies to the outlined
message.

- The bar lies on the message's top edge, 6 pt over it, at the end facing the
  middle of the chat. Without room above it is on the bottom edge. It stays
  inside the transcript, so in a narrow view it can reach past its message, and
  its cells shrink from 44 pt down to 28 pt before it is left out.
- The message under the pointer has a thin grey outline at once. When the
  pointer has rested there for 300 ms the bar opens and the outline takes the
  accent colour. Movement of more than 3 pt starts the rest over.
- A press, a scroll or typing ends the rest, and only moving the pointer starts
  a new one. A message that slides under a still pointer is not pointed at.
- The open bar stays while the pointer is on the message, on the bar or within
  12 pt of it, and closes 250 ms after it has left. The space round the bar
  takes no clicks.
- Ctrl/Cmd+T opens the same bar at once, on the outlined message or else on the
  newest one from someone else, scrolling to it if needed. That bar does not
  depend on the pointer.
- Ctrl/Cmd+J puts a letter on each message in view, the newest first from the
  home row. The letter opens the bar on its message as Ctrl/Cmd+T would. Any
  other key, a press or a scroll takes the letters away, and typing goes on in
  the composer. There are no letters while a thread is open.
- Alt/Option+1 to 6 choose a reaction and Alt/Option+7 the picker whenever the
  bar is open, also while the composer has the focus. The digits show on the
  bar opened from the keyboard and while Alt/Option is held, under the pictures,
  which move up 4 pt to make room.
- Escape, a press elsewhere, a scroll, a choice or any other key closes the
  bar. The other key still does what it always does, so typing goes on in the
  composer.
- Choosing your current reaction removes it.
- The bar is `surface_active` at 60 % over the messages under it, which are
  blurred (`ui/glass.rs`). Where the window cannot blur it is 75 %.

Calls have no bar. Quick Replies (Ctrl/Cmd+Y) keep their dock above the
composer. The times and sizes are constants in `ui/hover_actions.rs`, not
settings. The demo page `hover-actions` shows an open bar.
