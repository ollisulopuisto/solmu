---
title: Settings & Files
description: Settings, and where Solmu keeps its configuration, drafts, caches, and logs.
nav_order: 0
---

## File locations

The folders keep the name of the project Solmu builds on, so existing data is
found. Each profile has its own folder, `<id>` below.

| What | Where | Notes |
| --- | --- | --- |
| Settings | `<config>/settings.json` | JSON, safe to edit while Solmu is closed; the app lock password is kept only as a salted verifier |
| Profile list | `<config>/accounts.json` | The profiles here and the one showing |
| Themes | `<config>/themes/` | See [Making a theme]({{ '/themes/' | relative_url }}) |
| App lock | `<state>/app-lock` | A second copy of the password's verifier, used when the settings file cannot be read |
| Drafts and startup view | `<state>/accounts/<id>/beeper-drafts/drafts.db` | Encrypted; unsent drafts, favorites, and a short saved view of your last open chats ([Startup view](../startup-view.md)). Not a message archive |
| Per-profile settings | `<state>/accounts/<id>/settings.json` | Notifications, receipts, typing, automatic downloads, the last open chat, the chat-list tab, and the wallpaper |
| Favorite stickers | `<state>/accounts/<id>/stickers/` | Plain files |
| Media, avatars | `<cache>/accounts/<id>/` | Safe to delete; what Beeper still has downloads again |
| This run's log | `<state>/solmu.log` | |
| The run before's log | `<state>/solmu.previous.log` | Kept for one more start |
| Crash log | `<state>/panic.log` | This run's panics; the earlier one is `panic.previous.log` |

| System | `<config>` | `<state>` | `<cache>` |
| --- | --- | --- | --- |
| Mac app | `~/.zapfast-beeper-prototype/config` | `~/.zapfast-beeper-prototype/state` | `~/.zapfast-beeper-prototype/cache` |
| macOS, own build | `~/Library/Application Support/me.paolino.zapfast` | the same | `~/Library/Caches/me.paolino.zapfast` |
| Linux | `~/.config/zapfast` | `~/.local/state/zapfast` | `~/.cache/zapfast` |
| Windows | `%APPDATA%\paolino\zapfast\config` | `%LOCALAPPDATA%\paolino\zapfast\data` | `%LOCALAPPDATA%\paolino\zapfast\cache` |

`SOLMU_PROFILE_ROOT` puts all of them in one folder of your choice.

Messages are not archived on this computer: their history stays in Beeper.

**Settings > General > Storage used** shows how much space the media cache takes.
**Clear…** there deletes the cached files after asking. **Save as…** in a
message's menu keeps a file anywhere else.

On Linux and macOS only your user can read these folders, and Solmu stops at
startup if it cannot make sure of that. Windows uses the permissions of your
user profile.

## Encryption

The drafts database is encrypted with SQLCipher. Its key is a random 256-bit
secret in the system's credential store: Secret Service on Linux (GNOME Keyring,
or KeePassXC with Secret Service enabled), Keychain on macOS, or Windows
Credential Manager. Copying only the database to another computer is not enough.
Without the keyring, drafts are not kept over a restart, and Solmu says so; it
never saves them unencrypted.

Downloaded media, pictures, stickers and settings are ordinary files. Use
full-disk encryption for those. The keyring does not protect against software
that runs as you while you are logged in.

## Settings

Settings shows one pane at a time, chosen from the toolbar at its top. Ctrl+1 to
Ctrl+7 (Cmd on macOS) choose a pane by its place, and ← and → move along the
toolbar while it has focus. Changes are saved at once. The search field finds a
setting by its name or description, in the interface language or in English,
and ↓ and ↑ go to the next and the previous pane with a match.
Values from earlier versions that no longer exist are ignored, and dropped the
next time the settings are saved.

**General**

- **Start at login** and **Keep running when the window closes**: run in the tray
  without a window.
- **Allow App Nap** (macOS): saves battery, but messages can arrive late.
- **WhatsApp links** (macOS): which app opens them. See
  [WhatsApp links](../whatsapp-handoff.md).
- **Language**: the interface language, or the system's. Messages and names are
  never translated by it.
- **Check for updates** once a day, and **Download updates automatically**. Restarting stays
  your choice.
- **Get trial versions**: offers versions that are being tried before everyone
  gets them. Off by default. They are signed like every other update. When you
  turn it off, the version you have stays until a newer one is released.
- **Proxy**: for updates, GIF search and the speech model. It accepts `socks5h://host:port`, `socks5://host:port` and `http://host:port`, each
  with an optional `user:password@`; a bare `host:port` is an HTTP proxy. When it
  is empty, `ALL_PROXY` or `HTTPS_PROXY` from the environment is used, and
  `NO_PROXY` is honored. While the address cannot be read, those three wait
  instead of going without the proxy.
- **Downloads**, **App data** and **Storage used**: the folders and their size.

**Appearance**

- **Theme**: dark, light, the system's, Messages, or a JSON palette of your own.
  See [Making a theme]({{ '/themes/' | relative_url }}). **Messages** follows the
  look of Messages on the Mac. Its sidebar shows the desktop through the window
  where the system offers that, and is opaque elsewhere.
- **Font**, **Wallpaper** and **Zoom** (also `Ctrl+Plus`, `Ctrl+Minus` and
  `Ctrl+0`).
- **Reduce motion**: changes show at once, without movement. On the Mac, Reduce
  motion in System Settings does the same.
- **Compact chat list**, **Show message previews**, **Show unread counts** and
  **Show network and account labels**: what the chat list shows.
- **Custom title bar** (Linux and Windows, off by default): Solmu draws its own
  window buttons and edges. Some Intel graphics drivers draw such a window with a
  black band at the top.

**Chats**

- **Enter sends**: when off, Enter adds a line and `Ctrl+Enter` sends.
- **Proofreading**: off by default. Checks Finnish spelling and grammar in the
  message field with [Punakynä](https://github.com/ollisulopuisto/punakyna), if it
  is installed on this computer. Click an underlined word to see its note and
  replacements. The text changes only when you click one, and the draft is sent to
  nothing else. `PUNAKYNA_BIN` names another copy of the program.
- **Download files automatically**: files up to 64 MiB. Larger ones download when
  you click them.
- **Pause other media while recording or playing** (Linux and Windows).
- **Quick reactions**: the ones shown first when you react.

**Notifications**

- **Desktop notifications** for this profile. Muted and archived chats stay
  quiet.
- **Show message content**: when off, notifications say only "New message".
- **Message sound** and **Mention sound**: a built-in sound, the system sound,
  none, or an audio file.
- **Limit repeat notifications**: after one notification a chat stays quiet for 10
  minutes, or until you open it. Mentions and replies to you still notify.
- **Notify for group messages** and **Play sounds for group messages**: when off,
  only mentions and replies to you do.
- **Notify while the chat is open**.

**Privacy**

- **Send read receipts** and **Show when you are typing**: what others see.
- **Read without marking chats read**: Incognito. Mark as read still works.
- **Fetch link previews**: off by default. When on, Solmu fetches HTTPS links in
  the open chat from their websites, which then see your address and the link.
  When off, you can fetch one preview at a time. Private addresses are never
  fetched. The previews are kept until Solmu closes.
- **Remove tracking from links**: off by default. Removes known tracking
  parameters when you open, copy or preview a link. Messages stay as they are.
- **App lock**, **Lock after** and **Unlock with Touch ID**. See
  [App lock](#app-lock).

**Accounts** lists your connected accounts, with an inbox, notifications, a
theme and a background of their own, and your profiles in Solmu.

**Advanced**

- **Local AI translation**: a model on this computer, or at an address you give.
- **GIPHY key** for GIF search, unless the build includes one.
- **Voice notes**: turning voice messages into text. See
  [local Whisper](../local-whisper.md).
- **Media tools**: whether the programs for some videos and GIFs work, and which
  copy of ffmpeg to use.
- **Show action results above the chat list** and the **Log**.

## App lock

**Settings > Privacy > App lock** hides
Solmu behind a password of at least six characters. Solmu then starts
locked and locks again after 1 minute, 15 minutes (the default), or 1 hour
without input, a choice under **Lock after**; time hidden in the tray counts.
**Lock Solmu** in the tray menu and `Ctrl+Alt+Shift+L` lock it at once.

While locked, the window shows only the lock screen. Messages keep arriving
but stay unread, and notifications say only "New message", without the chat,
sender, text, or picture. Clicking one opens the message after you unlock.
Voice messages and videos stop, and a recording in progress is discarded.

Wrong passwords make the next try wait, up to half a minute. The lock screen
has no other way in for someone who forgot the password.

The app lock keeps people using this computer out of your chats; it encrypts
nothing, and someone who can edit your files can remove it
from `settings.json`, which keeps only a salted PBKDF2 verifier of the
password.

If `settings.json` is damaged, missing or cannot be read, Solmu starts with the
default settings but stays locked, and the same password unlocks it. A damaged
file is kept beside it as `settings-unreadable.json`. A file that cannot be
opened stays where it is, and Solmu saves no settings over it. When the
verifier itself is damaged and there is no second copy, no password works:
Solmu names the file and changes nothing until it is restored.

If only some values are not known, for example after you go back from a newer
version, those get their default value and the rest stays. The file as it was is
kept as `settings-unreadable.json` then too. When the settings of an account are
damaged, Solmu keeps the file in the same way and turns off read receipts and
typing for that account until you turn them on again.

## Updates

With **Check for updates** on, Solmu asks GitHub once a day for a newer release
of [Solmu](https://github.com/ollisulopuisto/solmu/releases). Pre-releases are
never offered. An update is checked against the release's checksums, whose list
must carry a valid signature of Solmu's release key; a missing or invalid one
stops the update. The Mac app updates itself on Apple silicon only.

## The log

Each run starts `solmu.log` afresh and records warnings and errors, never
message contents, phone numbers, or keys. Read it before you share it, and include the end of this file when
reporting an issue. **Settings > Advanced > Log > Open** shows it. The run before
is kept beside it as `solmu.previous.log`: if Solmu froze and you had to
restart it, that file holds what happened.

The first line of each log names the run: its start time and Solmu's
version. A normal exit ends the log with `exit: the event loop ended
normally`. The next start then writes one line, `previous run (started ...,
Solmu ...): ...`, saying whether that run ended cleanly, ended after an
error, panicked, or did not end cleanly and recorded no panic (it was killed
or crashed). An existing `panic.log` is likewise moved to
`panic.previous.log` at startup, so a panic is not lost when Solmu is opened
again.

Sleep and wake show here too: going to sleep, the session ending, waking up,
the window closing and the event loop's end each write a line, so a run that
vanished shows which of them it saw last. On a wake the chats and messages
refresh at once instead of on their usual timers, so the first seconds after
opening the lid make a few more requests than usual.
