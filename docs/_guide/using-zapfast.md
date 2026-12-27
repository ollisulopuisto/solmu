---
title: Using Solmu
description: Read and write messages, find chats, and use attachments, voice messages, linked people and keyboard shortcuts.
redirect_from:
  - /using-fastsapp/
  - /using-solmu/
nav_order: 3
---

Solmu shows the chats of a Beeper account. What a chat can do depends on its
network and on what the Beeper endpoint supports: an action the network does not
offer is hidden, or refused with an explanation. Shortcuts are written with
Ctrl; use Command on macOS.

## Writing

Enter sends and Shift+Enter adds a line. Turn off **Enter sends** in
**Settings > Chats** to send with Ctrl+Enter instead. `*bold*`, `_italic_`,
`~strike~` and monospace between backticks format text. Up to three emoji alone
show without a bubble.

Undo and redo apply to the chat on screen. Switching chats clears the editor's
undo history; the draft stays with its chat. On macOS the field uses the
system's text replacements.

In a group, `@` suggests its members, and the one you pick is mentioned. A group where an unread message mentions
you, or everyone, shows **@** beside its unread count, and opening it shows the
oldest unread mention.

Right-click a message to reply, react, edit, forward, delete or copy it, mark
it **Needs me**, or see its details. The menu lists only what the chat supports.
Right-clicking a web link offers **Open link** and **Copy link** for that
destination. Double-click beside a message to reply to it; a double-click on
its text still selects the word.

`Ctrl+E`, or Arrow Up in an empty message field, edits your latest message.
Escape cancels. How long a message stays editable is the network's own rule: 15
minutes on WhatsApp, Facebook/Messenger, Instagram and Google Messages, 60
minutes on LinkedIn, 24 hours on Signal, 48 hours on Telegram, and 30 days on
Slack and Discord. iMessage messages cannot be edited here. If the network refuses an edit, the message keeps
its earlier text.

A failed send is shown and its text comes back. When Solmu cannot tell whether a
message went out, it says so and does not send it again on its own: look at the
chat's history before you retry.

### Replies and threads

A message with replies has a small chip that opens its thread in a panel over
the chat, and a hovered reply has one that jumps to the original. Ctrl-click a
reply to jump to its original, or a message with replies to step through them.
**Back to full chat**, Escape or a click outside closes the thread.

### Forwarding

`Ctrl+L` or **Forward** opens a recipient picker for up to five chats. With one
chat selected, **Forward** sends straight away. With several, **Review
recipients** lists them first. If a chat can no longer be written to, Solmu
returns to the selection instead of sending to some of them.

### Deleting

Deleting asks which copies to remove. **Delete for everyone** and **Delete for
me** are offered when the network supports them. To delete several messages,
select them and choose **Delete…**. See
[archive and deletion batches](../archive-delete-batches.md).

**Hide in Solmu** hides one message on this computer only. Its body becomes a
small row with **Unhide**. Nothing is deleted from the network, and previews,
search and quotes are unchanged. At most 4096 messages can be hidden.

### Saved drafts

`Ctrl+Shift+S` keeps the text of the message field as a draft. The Drafts icon
beside Send lists them; a click copies one into an empty message field. The
drafts are stored on this computer, encrypted, and are not synced.

### Send later

Scheduled messages need a separate daemon beside the Beeper endpoint. Downloading
Solmu does not install it. See
[its setup](https://github.com/ollisulopuisto/solmu/blob/main/contrib/send-later/README.md).

## Selecting and copying

Choose **Select** in a message's menu, or Ctrl-click a message. Every message
then gets a check box. Shift-click adds every message up to the one you click,
and a drag adds those it passes. The bar under the chat forwards or deletes the
selection, and `Ctrl+C` copies it in chat order. Escape ends it.

You can also select text and copy it. A selection across messages carries the
time, date and sender:

```
[18:21, 8/30/2026] Ada Lovelace: Hello from France!
[18:27, 8/30/2026] You: Sure, I will take a look
```

The line breaks that [balanced wrapping](../balanced-wrapping.md) adds on screen
never reach the clipboard.

## Attachments

Paste a picture or files, drop files on the window, or choose **Send files** in
the plus menu. They wait above the message field, and the typed text becomes the
caption. With several files, the caption and the reply belong to the first one.
**Send as document** keeps a picture's own file instead of sending it as a photo.

Click a waiting picture to look at it, crop it or turn it. The file you picked is
not changed. Waiting attachments stay with their chat while Solmu runs; text
drafts are kept over a restart.

Images up to 64 MiB download as they arrive, and other files up to that size
when they come into view. Turn this off with **Download files automatically**.
The picture on a link's card comes the same way, from Beeper; the website is
not contacted.
Larger files, up to 500 MiB, download when you click them if they fit in
**Cache limit** in Settings; otherwise Solmu names the limit. **Save as…** in the menu keeps a
copy where you choose. Pictures sent together show as a grid with **Download
all** and **Save all…**.

Solmu makes file names safe: characters a system refuses become `_`, and names
Windows reserves for devices become `attachment`.

View-once photos, locations and polls cannot be sent, because the Beeper API has
no way to send them.

## Photos and videos

Click a photo to open it in the viewer, with zoom and **Copy image**. The
chat's other photos and videos run along the bottom, and the Left and Right
arrow keys move between them. Escape closes the viewer.

Videos play in the chat after they have downloaded, with a seek bar, a mute
switch and a speed chip. Double-click one to play it in the viewer: Space plays
and pauses, the arrows jump five seconds, M mutes and S changes the speed. The
player supports H.264 video in MP4 files; other formats open in your system's
player.

## Stickers and GIFs

The smiley opens emoji, GIFs and stickers. **Favorites** holds the stickers you
kept: right-click a sticker to add it. They stay on this computer. **Recent**,
**Received** and the search field show only when there is something in them.
GIF search needs a GIPHY key (**Settings > Advanced**) unless the build has one.

## Voice messages

Voice messages play in the chat with a waveform you can seek in. The chip beside
it changes the speed between 1x, 1.5x and 2x; right-click the message for every
speed. **Voice message speed** in a chat's menu sets it for that chat. When one
ends, the unheard ones right after it play too.

With an empty message field the send button is a microphone. Once the light turns
red the recording has begun. Press Enter to send it, or Escape to discard it.

**Settings > Advanced > Voice notes** can turn voice messages into text on this
computer. See [local Whisper](../local-whisper.md).

## The chat list

The tabs above the list are:

- **Recent**: every chat, newest activity first.
- **Unread**: chats with something unread, muted ones included.
- **Needs me**: chats that are unread or that you marked, except muted ones.

`Ctrl+D` steps through them. **Needs me** in the menu of a chat marks its latest
message, and in the menu of a message marks that one. The mark stays until you
choose **Clear Needs me**, and it is kept on this computer. Marks from the
earlier Reply later and Read later lists are in this one list.

The list shows chats in sections of your own; `Ctrl+G` switches to one flat
list. See [sections](../flat-groups.md) and
[chat categories](../chat-categories.md).

Search (`Ctrl+Shift+F`) finds chats by name and messages through Beeper. It
fetches a page at a time; **Load more messages** gets the next one. `Ctrl+F`
searches the open chat, and its calendar narrows the search to one day.
`Ctrl+K` jumps between chats. See
[search and chat actions](../search-and-chat-actions.md).

Right-click a chat to mark it read or unread, add it to favorites, archive it or
mute it until 08:00 or for good. **Hide and mute indefinitely** does both at
once. A new message does not bring a muted, archived chat back. `Ctrl+Shift+E`
archives the open chat. The chat leaves the list at once and a notice offers
**Undo** for a few seconds. **Archived** in the rail lists the archived ones.

**Move to…** gives a one-to-one chat a category of your choice. **Info** opens
the info panel beside the chat, with its members, a name of your own for the
chat, and **Media, links and docs**.

### Linked people

You can link one person's chats on several networks. They are then one row, and
one conversation that shows which network each message came through. Muting and
archiving hold for all of them. See
[link suggestions](../link-suggestions.md).

### New chat

**New chat** (`Ctrl+N`) finds a person or a chat by name or number. Pick several
to send each of them the same message separately. Solmu cannot start a chat with
a new number or create a group on the network; do that in Beeper or on your
phone.

## The rail

The rail on the left has **Chats**, **Saved messages**, **Archived** while you
have archived chats, **Settings**, and your own picture, which is the account
switcher. `Ctrl+B` hides the chat list and shows the chats' avatars in the rail
instead.

With several profiles, `Ctrl+Alt+Right` and `Ctrl+Alt+Left` switch between
them. The bell beside a profile in the switcher silences its notifications.

## Saved messages

The messages you marked **Needs me** are also in one list: click **Saved
messages** in the rail or press `Ctrl+Shift+B`. `Ctrl+Alt+B` marks the message
whose menu is open, or clears its mark. The marks are kept on this computer only.

## Phone numbers and links

Click a phone number in a message to copy it, or to open the chat you have with
it.

Solmu can open `whatsapp:` links, `wa.me` links and plain numbers, from a
message or as an argument:

```sh
solmu 'https://wa.me/20123456789?text=Invoice%20%23123%20is%20attached'
solmu +20123456789
```

The link opens the WhatsApp chat you already have with that number. Its text
lands in the message field without being sent, and never replaces a draft. While
the app lock is up, links wait for the unlock. See
[WhatsApp links](../whatsapp-handoff.md).

## Notifications and the tray

Closing the window keeps Solmu running in the tray, if **Keep running when the
window closes** is on. On macOS, click the menu bar icon to open its menu; on
Linux and Windows, click the tray icon to bring the window back. `solmu quit` in
a terminal quits the running copy.

A click on a notification opens the chat at its message. Reading a chat removes
its notifications. Muted and archived chats stay quiet. Turn off **Show message
content** and notifications say only "New message". **Limit repeat
notifications** gives one notification for a chat, then none for 10 minutes or
until you read it; mentions and replies to you still notify.

The app icon shows the number of unread chats on systems that support it.

## Screen readers

Solmu announces confirmations, errors and connection changes without moving the
focus. Each message is one item with its sender, text, time and status. The
messages are one list and a single Tab stop: Up and Down move one item, Home and
End go to the ends, and PgUp and PgDn move a screen. While the app is locked,
only connection and history changes are announced.

Tab moves through the message field and its buttons, the search, the info panel,
the message list, the rail and the chat list. `Alt+Up` and `Alt+Down` switch
chats.

## Keyboard shortcuts

`Ctrl+/` lists every shortcut. Some of them:

| Shortcut | What it does |
| --- | --- |
| `Ctrl+P` | Command palette: filters and actions |
| `Ctrl+1` to `Ctrl+0` | Open a favorite by its place in the sidebar |
| `Alt+1` to `Alt+0` | Show one network, when no text field has the focus |
| `Ctrl+Alt+1`, `2` | All chats, unread chats |
| `Ctrl+Alt+5` to `8` | Favorites, private chats, groups, channels |
| `Ctrl+Alt+9` | Only chats you have not replied to |
| `Ctrl+R` | Reply to the latest message you received |
| `Ctrl+T` | React to the message you point at, or the latest one |
| `Ctrl+J` | Show a letter on each message, then type one to pick it |
| `Ctrl+Y` | Quick replies |
| `Ctrl+Alt+I` | Info panel |

A filter you choose this way is added to the tab you are on.
