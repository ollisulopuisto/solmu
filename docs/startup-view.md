# Startup view

When Solmu starts it shows the last thing you were looking at straight away,
before the connection to Beeper is up. This page says what is kept for that,
where, and when it goes away.

## What you see

For the first moments after launch the chat list and your recent chats come
from a saved copy. A line at the top says so: "Saved view from 08:12.
Updating…". It turns into "Offline. Showing the saved view from 08:12." if the
connection does not come up. When the live chat list arrives the line goes and
the live data replaces the saved copy. A chat you open gets its newest
messages from the live connection as well; messages deleted since are not kept
around.

While the saved view is on screen:

- Your own messages show no delivery or read state, because a saved copy
  cannot know it.
- Opening a chat sends no read receipt and does not mark anything as read.
  That happens once live data has arrived.
- The message box works. Text you send is handed to Solmu's send queue, which
  delivers it when the connection is up.

## What is kept

- At most five chats: the one you had open first, then the most recently
  active ones that were loaded.
- At most the 60 newest messages of each, without picture thumbnails.
- Never locked chats, chats with disappearing messages, revoked messages, or
  view-once messages.
- Only the Beeper account that was showing.

It is stored in the encrypted `beeper-drafts/drafts.db` file next to your
drafts, the same file and keys, and nothing is sent anywhere. Solmu saves it
at most once a minute, and only when what it would hold has changed, and once
more when the window closes. If the window is closed in the last minute, the
latest messages may be missing.

## When it is removed

- It expires after seven days. An older copy is deleted, not shown.
- Unlinking an account, removing it, or starting over with a new archive
  removes it.
- It is never shown, and never saved, while the app lock is on. The saved view
  appears only after you unlock.
- A copy written by another version of Solmu that it cannot read is deleted.

Deleting `drafts.db` removes it too, together with your drafts.
