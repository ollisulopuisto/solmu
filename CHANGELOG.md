# Changelog


Newest first. One `## <version>` section per build, bullets under it; the
app shows the sections newer than the version the user last acknowledged,
and the latest sections when opened from Help. The `## Unreleased` section
collects notes for the next build and is never shown automatically. Before
each build, `python3 .github/scripts/bump-version.py` sets the next version
and moves the Unreleased bullets under it, in a pull request of its own.

Versions are CalVer, `YY.M.N`: the two-digit year, the month without a leading
zero, and N, which counts the builds made in that month, starting at 1
(`26.12.1`). Every build gets the next N. Only some builds are released to
installed apps; an app that updates skips the builds in between and shows
every section newer than its old version. Cargo, the Mac bundle and the
Windows installer need three numeric parts, so this is the whole scheme.
Older releases (`v0.24.21` and before) keep their numbers.

## Unreleased

- Jump to chat (Cmd/Ctrl+K) shows a linked person once, with all their networks. Each of their chats used to have its own row.

## 27.1.1

- Jump to latest goes to the newest message you have not hidden. The button no longer shows when only hidden messages are below.
- Home, Page Up and Page Down scroll a linked chat. They used to do nothing there.
- On a Mac, nothing lies under the window's close, minimise and zoom buttons any more: the Back arrow in Settings and in the wallpaper and info pages of a narrow window, the chat's picture beside the info panel, and the actions over a full-window picture.
- The icon rail and the chat list are one sidebar, in one colour from top to bottom. The edge between them used to run through the Mac window's close, minimise and zoom buttons. With the list hidden, the rail is wide enough to hold the three.
- At the start, Solmu says "Connecting" for the first ten seconds, and tries every second. It used to say that it was offline as soon as one try failed.

## 26.12.17

- A long GIF or animated sticker plays to its end. It used to start over after its first 150 pictures.
- A text that could not be sent comes back with its reply and its mentions.
- Solmu asks before it quits while files are still being sent.
- A file that was not sent says so in plain words. A forward no longer ends as unknown in networks that never report whether a message arrived.
- A voice message being recorded no longer goes to another chat you open meanwhile. It stops, and waits in the chat you recorded it in.
- Editing a message no longer loses the text you were writing: it returns when the edit ends. Files attached beside the edit are not sent with it.
- More than nine files can be sent at once. Files and forwards sent before Solmu has connected can be sent again, instead of waiting for good.
- When two voice messages fail, both can be sent again. A GIF's caption stays when the GIF cannot be sent with it.
- Send Later no longer sends a message twice when Beeper has a fault while sending it. Such a message is marked "unknown", and Retry looks for it in the chat first.
- Every scheduled message that failed or was missed can be cancelled, and a cancelled one leaves the list.
- A chat whose messages did not load says so and has a Retry button. It used to be an empty page.
- The list of scheduled messages says when it could not be loaded, and has a Retry button. Messages already known stay in sight.
- A picture that could not be opened or changed, and a connection that failed, are told of in plain words.
- When a chat or its older messages do not load, the notice says so in plain words. It used to show the server's answer.
- The warning at the top of a chat says whether new messages are still being loaded, could not be loaded, or no longer come because the chat is gone.
- Send Later says whether a message was refused, never reached it, or may already be scheduled. A scheduled message is confirmed with its time.
- A file that waits for other downloads says so.
- When audio does not play, a recording fails, or a picture, sticker, file or folder cannot be used, the notice says what failed without the system's own error text.
- The list of keyboard shortcuts says "New chat" for Ctrl+N, as the menu does.

## 26.12.16

- Settings: text fields and buttons all have the same height and shape. Theme and Themes are one row, and so are the media tools, which now say what they are for. Voice notes is a menu.
- In the settings search, ↓ and ↑ go to the next and the previous page with a match.
- The setting Show queue counts is gone. It no longer changed anything.

## 26.12.15

- The top of the chat list is calmer. Group by section, Show the open chat in the list and New section are in one … menu beside Search. While chats are selected, that line takes the place of Recent, Unread and Needs me, so the list does not move.
- The chat list no longer runs past its right edge when "Needs me" does not fit in its third of the row.
- When a message, file, sticker, GIF or recording is not sent, the notice says in plain words whether it was refused or may have gone out. It used to show the server's answer.
- A file that is too large to send says so, and how large it may be.
- Stickers you send are offered again under Recent.
- The fields and buttons for changing a contact's name are gone from the info panel. They saved nothing.
- A message you hide is no longer shown in the chat list or found through it. The chat shows the newest message you have not hidden.
- Posts of a channel whose sender has no name are listed without "Unknown:" before them.
- "Get trial versions" in Settings, General offers new versions before they are released to everyone. It is off until you turn it on.

## 26.12.14

- A busy group opens at the message that mentions you, also when it is further back than the newest messages. If you scroll first, you stay where you are.
- Pictures of people in a group appear as soon as they are known. They could stay as initials for a quarter of an hour, and in a large group until its info panel was opened.
- In a group of more than 20 people, everyone can be mentioned soon after the chat opens.
- Wrong app lock passwords count across a restart, so quitting Solmu does not give more tries without a wait.
- When a chat cannot be marked as read, or a favorite, a draft or a quick reply is not saved or sent, a notice says so in plain words. It used to show the server's answer.
- If your favorites cannot be read at start, Solmu says so. The list used to look empty.
- GIFs play smoothly and by themselves while they are in view. With Reduce motion on, they wait for the pointer.
- The bubble around a GIF or video fits the picture, and a short reply's bubble fits its words.
- The chat list says "GIF", "Video" or "Photo" for a message without words, not a file name.
- In a group, the message under "3 unread messages" or a pin notice shows who sent it, also when the message above is from the same person.
- An archived chat leaves the list at once. Its place says "Archived" for a moment, and a notice offers Undo.
- If a chat could not be archived, its row comes back and a notice says so.
- A chat that leaves the list because its Needs me or favorite mark was cleared says so in its place.
- A new Needs me or favorite mark in the chat list leaps up large and lands at its own size.
- "Reduce motion" covers the whole window: menus, switches, scrolling with the keys and the slide in a narrow window. It also follows Reduce motion in the Mac's System Settings.

## 26.12.13

- A card for a shared link shows the link's picture. It comes from Beeper, so the website is not contacted, and follows "Download files automatically".

## 26.12.12

- A person you pick after `@` is sent as a mention. Until now only the name went out, as text. Captions and Send Later do it too.
- `@` no longer offers "all" in a group. It notified nobody.
- A mentioned name is readable in your own bubble. It was green on green.

## 26.12.11

- A file that did not download says why in plain words: it is no longer
  available, the picture is too large to open, or this computer has no room.
- An edit that could not be saved says so, with your text. It used to show the
  server's answer.
- **Clear…** in Settings asks in your language, and says what goes and what stays.
- Every item of a chat's menu has an icon, and the texts line up.
- The archive no longer shows the **All** and **Unread** buttons. They did not
  change what it lists.
- A search in a linked person's chats shows its progress inside the pane.
- While you write a long message, the others keep seeing that you are typing. It used to be told once, when you began.
- Editing a message that mentions someone says that Solmu cannot do that. It used to blame the formatting. A mention you add while editing is not lost: the edit stays in the message field with the reason.
- **Archive selected…** archives all chats of a linked person, as the menu of one chat does.
- The Search button of a linked person's chat lights up while its search is open, and a second click closes the search.
- "Load more messages" in the chat list's search asks for a page once, however often you click.
- The sticker picker shows only the tabs that have stickers, and its search field only when a search can find something. With Beeper it used to open on an empty tab.
- Profile pictures that did not arrive are fetched later. In a long list, all but the first few could be missing until the next start.
- A failed reaction, and a search in a linked person's chats that stops early, say what happened in plain words.
- A video that did not download says why under the pointer, as a picture does.
- The chat menu is as wide as its widest item. "Hide and mute indefinitely" was cut short.
- The line that says that message search failed starts where the headings below it do.
- A proxy address that cannot be read stops updates, GIF search and the speech
  model, and **Settings > General** says so. They used to go without the proxy.
- GIF search uses the proxy from Settings.
- Send Later works beside a proxy set for the whole computer, and its messages
  no longer pass through it on their way to Beeper on the same computer.
- **Add account** is gone. Solmu shows every account you have in Beeper, and the
  button only opened the same ones a second time.
- A broken picture no longer closes Solmu in the picture viewer's strip, the
  picture editor, stickers or the chat background.
- A received file is played as a video only if it is one, and very tall videos
  take less memory.
- A deleted message leaves the open chat in time also when older messages were
  being loaded. It could take almost a minute.
- E-mail links pass on the recipients, the subject and the text, and nothing
  else.
- Attachments download side by side. A long video no longer holds up other
  pictures, profile pictures or **Clear…** in Settings, and a file that is
  already here opens without asking Beeper for it.
- A file that is too large to download says which limit it is over, your own
  **Cache limit** or Solmu's, and how large both are. On a picture the reason
  shows under the pointer.
- Long chats open, scroll and resize faster.
- **@** beside a group's unread count tells that an unread message mentions you
  or everyone. The chat opens at the first one.
- Messages that come while you read a chat are marked read, so its sender and
  your other devices know. It used to take leaving the window and coming back.
- With **Send read receipts** off, a chat you have read stays read in Solmu. Its
  unread count used to come back within seconds.
- **Mark as unread** keeps its dot until you read the chat, and chats marked on
  your other devices have it too.
- **Notify while the chat is open** works. The open chat never notified.
- With limited notifications, a chat notifies again after you have read it on
  another device.
- With **Show unread counts** off, the narrow column of avatars shows a dot
  without the number.
- Solmu no longer looks for a deleted message again each time a new one comes.
- You are "You" in groups and in replies on every network, and the list of people to mention no longer offers you. It used to work on your first account only.
- A chat you cannot write in says just that. It used to claim that you had left the group, or that only admins can write.
- A group with more than 20 members shows its real size, and everyone is in its member list and in "Message info". It used to stop at 20.
- A chat that Beeper did not know for a moment, for example while it was starting, gets its new messages again. It used to stay without them until Solmu was restarted.
- A voice note that does not fit among the files being sent says so, not that the connection is lost.
- A chat with linked people shows the notice about a lost connection on macOS too.
- A message that somebody deletes leaves the open chat within half a minute at the latest.
- An open chat says when its network is not connected, and so does the account list in Settings.
- A chat set to **No sound** stays silent while Solmu is locked and when notifications hide the message.
- While the chat list is filtered, a row above it names the filters and has a **Show all chats** button. Before, chats were just missing.
- Muting or archiving a linked person holds for all their chats. It used to
  reach only one of them, and messages from the other network still made a sound.
- Chats shown while Solmu is starting or offline have the same menu as always.
  It used to offer "Lock chat" there, and the lock was forgotten once the chats
  had loaded.
- A chat's info panel lists new pictures, voice messages, documents and links
  while it is open, and drops deleted ones.
- An attachment whose file is gone from this computer offers its download again.
- Search in a chat says "No messages found" only when the whole chat was searched. Until then it offers "Load more messages", and "Retry loading messages" after a failure.
- When a search in the chat list fails, it no longer lists what the search before it found.
- With more than one reaction of yours on a message, as Slack and Discord allow, a click takes back the one you click. It used to take back the first.
- A reaction that is a picture of the network's own, as on Slack and Discord, shows by its name, such as `:party_parrot:`. It used to be left out.
- Screen readers hear a new message in the open chat.
- With Incognito on in Settings, the open chat's header says "Incognito". A click on it turns it off.
- Settings say it when another setting holds one back: automatic update downloads without "Check for updates", for example.
- "Chat theme" and "Background" of one account in Settings change the look of its chats. They used to do nothing.
- A group invite link that starts Solmu opens on WhatsApp Web, as it does when Solmu is already running.
- "Add to favorites" refuses a moving GIF or PNG sticker and says why. It used to keep a still picture of it.
- "Reply later" and "Read later" are one list, **Needs me**. Your marks move to it, and Ctrl+Alt+3 and Ctrl+Alt+4 no longer pick the old lists.
- **Help** and the link to the theme guide open Solmu's own pages. They used to open those of the project Solmu builds on.
- The old "Locked chats" code is gone from Settings. No Beeper chat could be locked with it, and no chat is hidden by it. The app lock stays.
- "New contact", contact cards and "Reply privately" are gone. They never worked with Beeper.

## 26.12.10

- A WhatsApp group invite link opens in the browser. It used to open a window that never finished loading.
- "Message info" on a group message shows who has read it and who has received it, where the network tells. It used to stay at "Loading…".
- "Add to favorites" on a sticker keeps it for the sticker picker. It used to say so and keep nothing.
- A search says "No results" only when the whole search is done. Until then it shows that it is searching, and no longer lists messages found with the words you typed before.
- Search finds messages in chats you have marked as Low Priority. It used to say there were none.
- Trying a scheduled message again first looks for it in a Low Priority chat too, so it is not sent twice. This needs the updated Send Later service.
- A chat you open again after many new messages shows all of them. The ones between the old messages and the newest page could be missing without any sign of it.
- "Choose a file…" for a notification sound and "Choose image…" for the wallpaper work again. A wallpaper image you remove no longer comes back at the next start.
- A new message notifies in every chat. Only the chat that was open used to notify, and not for the first message after you had read it.
- Someone who mentions you or replies to you in a group notifies you on every network, also when group messages are off. It used to work on your first account only, and not for replies.
- A notification sound or voice message speed chosen for one chat stays chosen. It used to go back to Default within seconds.
- "Open" beside the log in Settings, Advanced opens the log again. If that fails, Solmu says so.
- Every chat's right-click menu has **Notification sound** and **Voice message speed** again, for that chat only. The choice stays, and for a linked person it holds in all their chats.
- A setting that Solmu does not know, for example after going back from a newer
  version, no longer resets all the others. If the settings of an account are
  damaged, read receipts and typing stay off until you turn them on.
- Scrolling a chat takes less work, and so does a still window, above all with
  many chats.
- Other users of the same computer can no longer read pictures and voice
  messages waiting to be sent.
- Solmu stays locked if its settings file is damaged or missing, and the same
  password opens it. A damaged file is kept instead of replaced.
- Files you save or open from a chat are now marked as coming from the
  internet on macOS and Windows, so the system can warn about them. File names
  show their real ending, and a saved file is never hidden.
- Solmu can no longer ask for the camera on a Mac. It never used it: the
  permission was left over from video calls.
- Ctrl+J (Cmd+J on macOS) shows a letter on each message in view. Type the letter to pick the message: the reaction bar opens on it, and Ctrl+R (Cmd+R) replies to it. The idea is from beepertui.
- "Remind me" in a chat's menu can wait for a reply: "If no reply in 24 hours" or "in 3 days". The reminder goes away if someone writes first. The idea is from ChatLoom.
- When a voice message is deleted, its transcript on this computer is deleted too. Transcripts of messages deleted earlier go when you open their chat.
- A GIF or sticker you pick now waits in the message field, where you can add text, and goes out when you press Send. Before, that worked only in chats linked to a person; elsewhere a picked GIF disappeared.
- Buttons and menu items that did nothing are gone: leaving a group, clearing a chat, starring a message, reloading earlier messages, sending a location, starting a group, adding a contact, importing stickers, editing your profile and account privacy, choosing another download folder, and two history settings. "Reload earlier messages" also stopped older messages from loading in that chat until Solmu was restarted.
- **Message** for someone in a group, or for a phone number in a message, opens the chat you have with them and is not shown when there is none. It used to open an empty chat that could not send anything.

## 26.12.9

- On a Mac, Solmu opens even when the computer that runs Beeper does not answer. It shows your saved chats and connects by itself when that computer answers.
- "Remove this account" in Settings, Accounts now removes the account from this computer. Your chats stay in Beeper.
- "Unlink this computer" and "Forgot password?" on the lock screen are gone. Neither did anything, and Solmu cannot recover a forgotten app lock password.
- Retry works for a scheduled message whose sending was interrupted. Solmu checks the chat first and does not send the message again if it is already there. This needs the Send Later service from this version or newer; with an older one nothing is sent, and Solmu asks you to check the chat.

## 26.12.8

- A broken or oversized picture, animation, video or voice message no longer closes Solmu. It shows a still picture, or cannot be opened, and the rest keeps working.
- With a thread open, Cmd+R answers the thread's latest message, not a newer one elsewhere in the chat.

## 26.12.7

- On a Mac, an update is no longer undone when the Server does not answer right after it. Solmu tries again for about half a minute before it says that it could not connect.
- Option+7 opens the emoji picker from the reaction row on keyboards where it types a symbol, such as `|` on a Finnish Mac. Option+7 to 9 for networks and Command+Option+7 to 9 for filters work there too.
- In a group, a person's name now has the same colour every time they write, the colour of their picture when they have no photo. The coloured lines under the bubbles are gone, and pale names are easier to read in light themes.
- Needs me is in a chat's menu too: it marks the chat's latest message.

## 26.12.6

- The time beside a reaction is below the bubble again, not on its edge.
- A message's outline and the reaction bar no longer show on top of an open dialog.
- On a Mac, updating from within Solmu works: the new version is no longer undone after a minute.
- If an update is undone, the restored Solmu connects again by itself.
- On a Mac, scheduling a message no longer fails now and then for no reason.
- With Reduce transparency on in macOS's Accessibility settings, Solmu's window, headers and reaction row are solid.

## 26.12.5

- In a linked chat, the line that says some messages could not be loaded fits the window. A long one no longer pushes your own messages out of view.
- Voice recordings sent as m4a files from Android phones play and can be transcribed. Many of them failed with "The format of the data has not been recognized."
- Quick reactions are in one row on the message they belong to, instead of the grid beside it. Point at a message to outline it, and rest there for a moment to open the row. Cmd/Ctrl+T opens the same row at once, on the message you point at or else the latest incoming one, and Alt+1 to 6 choose the reaction either way. Reply and Star are in the message's menu.
- Messages that belong to a thread have one small chain icon beside them. Point at the icon to see the thread: its messages stay bright, the others dim, and lines show which message each reply answers. Click it to open the thread. The lines shown at rest and the empty space above replies are gone.
- On a Mac, Settings, General shows which app opens WhatsApp links. You can move them to Solmu and back.
- Messages you send go out at once, even while Solmu is still loading chats or older messages.
- Solmu keeps responding while a long history or many chats arrive at once.
- When a chat shows many photos, the ones on screen appear first and the window keeps responding while the others load.

## 26.12.4

- Check for updates whenever you like: Check Now in Settings > General, Check for Updates in the Solmu menu on macOS, or Check for updates in the command palette. Solmu says when it is up to date or could not check.

## 26.12.3

- In Settings, text fields show their value in the middle of the field. Accounts lists your accounts, and the account you pick shows its own choices beside the list, so nothing is cut off at the edge.

## 26.12.2

- Settings shows one pane at a time, chosen from a toolbar: General, Appearance, Chats, Notifications, Privacy, Accounts and Advanced. Settings reopens on the last pane, and Ctrl+1 to Ctrl+7 (Cmd on macOS) choose one. Yes-or-no settings are checkboxes with their help under them. The search opens the first pane with a match and marks the row. The former Beeper view settings sit with their topic (Incognito under Privacy, the chat list choices under Appearance, the group and open-chat notifications under Notifications, action results under Advanced > Troubleshooting); translation set-up and the account's privacy menus open from their rows. About Solmu moved out of Settings to the command palette (and the app menu on macOS).

## 26.12.1

- After an update with nothing new in its notes, What's New stays closed instead of showing older notes.
- Check for updates works again and looks at Solmu's own releases on GitHub.
- Save a voice message, audio file or video straight from its player: a download button next to the controls asks where to put the file, no right-click needed. A downloaded video that has not played yet has the button in the corner of its picture, and a narrow (upright) video keeps a seek bar: its time shows only the time played and, at normal speed, the speed chip steps back.
- A picture or file waiting to send shows the names its caption mentions, not phone numbers.
- When your account sends neither read receipts nor typing, an "Incognito" chip follows the status ("online", "last seen …") in the open chat's header; its tooltip says what that means, and clicking it (or Tab to it and Enter) turns both back on.
- Contact info on one grid with far less text: a pencil badge on the picture replaces the Customize avatar button; the local name is edited in place (the Display name field is gone, the tooltip says it changes nothing for other people); Message, Mute, Favorite and Archive are four equal tiles; Section is a labelled row; Linked chats show network icons (the default for new messages ringed) with an N chats expander for the chats, the default picker, Add chats and Unlink, and an info icon carries the explanations.
- Sidebar groupings are called "sections" everywhere: Assign section, New section, Delete section, Collapse all sections, and the shortcuts, so the menu matches the "Section: Work" control and the "Group by section" switch. "Group" now means only a WhatsApp group chat.
- Message action grid: holding Ctrl or Cmd no longer closes it, so the Ctrl+Cmd+digit shortcuts work.
- Drafts icon: when the only draft is the autosaved last one, draw no count (the icon stays).

## 26.11.18

- Attach given reactions to the bubble's lower-right edge as quiet same-tone chips ringed with the chat background; your own reaction keeps a tinted chip, and long rows wrap without covering the next message.

## 26.11.17

- Keep reply-chain bubbles on the same left edge, with one attached chain-tail per reply.
- Open the reaction grid beside its highlighted target near the pointer, without a reserved gutter.
- Delete a resumed shelf draft only after its text send is confirmed.
- Keep earlier album files in the media cache during small downloads.
- Download incoming images automatically before they enter view.
- Draft recovery threshold is a Chats setting, 30 characters by default.
- Save document downloads with safe filename extensions instead of `.bin`.
- Open two-stage keyboard menus for reactions and Quick Replies on the latest incoming message, from the message menu or Cmd/Ctrl-Y; Quick Replies insert text for review without sending.
- Send Later: composer clock expands into four upward presets (8am nearest, parsed message time, custom calendar, recurring); Cmd/Ctrl+Shift+Enter opens it, arrows and 1–4 choose, Esc returns to the draft.

## 26.11.16

- Declare Swift for Darwin Nix launcher typechecks instead of depending on host Xcode discovery.

## 26.11.14

- On Mac, Shift-Command-2 focuses the message list instead of Control-2, leaving Spaces shortcuts to macOS. Shifted digit layouts use the physical 2 key.

## 26.11.12

- Action results no longer appear above the chat list by default. The new Debug mode preference shows them, including failures; every failure is written to the log either way.

## 26.11.11

- Keep confirmed local draft rows beside Send, with numbered recall and cleared-text recovery.

## 26.11.9

- Place each reply chain above its separate tail and match connector lines to the bubble border.

- WhatsApp links accept Finnish domestic numbers beginning with0, and short bare numbers default to+358. Explicit international formats and existing international link targets stay unchanged.

- Show a passive plus to the right of two overlapping service badges when a linked person has more networks.
- Group message hover actions into a cross-under reaction bar with flush right joins, Reply and Star.
- Show a Draft label with a one-line preview of the unsent text above the composer.

## 26.11.8

- History jumps recognize a repeated cursor on the last allowed page without losing fetched messages or misreporting a found target. No new header warnings or retry controls.

## 26.11.7

- Consecutive image messages from one sender, at most five seconds apart, share the existing gallery. Protocol albums stay separate; selecting or locally hiding messages keeps the existing individual-message view.

## 26.11.6

- Accepted message-delete notices clear after ten seconds. Pending, failed and uncertain outcomes remain visible; clearing a receipt notice does not confirm remote completion.

## 26.11.5

- Keep very large pasted messages responsive: use greedy wrapping above 8 KiB and bound long shaping paragraphs without changing stored or copied text.
- Keep explicit code/transcript copies literal, including real newlines, and avoid repeated paragraph scans when drawing long list items.

## 26.11.4

- History jumps preserve the actual stop reason instead of replacing every failure with a possible 400-page limit. The limit is local to Solmu, unchanged, and only reported when reached. Good pages remain loaded.

- Wrapped list items use hanging indentation, keeping continuation lines under the item text rather than the bullet or number.
- Chat-list reaction previews distinguish your reaction from reactions to your messages, without showing the original sender or delivery ticks as though the reaction were a new message. English wording first.
- Preserve rich-text headings, paragraphs, code breaks, table fallback, compact HTML lists, literal markers and reversed numbering; safely reconstruct nested-list and hard-break edits.

- Ordered lists in Beeper rich-text messages keep their numbers after sending, including nested lists and non-default starting numbers, instead of appearing as bullets. Outbound Markdown stays unchanged.

- Bridge messages carrying several attachments show them all instead of only the first: the set appears as an album with its caption, and each item downloads, replies, reacts and is deleted together with the message.

- Customize avatar: the Photo tab has a draggable, zoomable circular crop with live sidebar-size previews; on macOS the crop auto-centres on the detected face (native Vision, on-device) and can re-centre on demand, other platforms keep the centre crop. Existing avatars keep their look.
- Sent text bubbles share a run's width only when they are near-equal to its widest text (within 16 points and 15%); media, cards, quotes and forwards keep their own width and no longer inflate short replies around them.
- The chat list shows a contact's full-size picture when their thumbnail fetch missed, instead of bare initials while Contact info already has the photo.
- Fenced code blocks and quotes sit on quiet inset panels with a pale accent bar, inline code gets a small inset, and each code panel has a Copy code button that copies the exact block contents.
- A link preview that fails to load stays quiet: no unavailable row and no retry button under the message.

- Long message bodies stop after 25 rendered lines. Show more gives the hidden-line count, Show less folds them again; copy, reply and forward keep the full message.
- Customize avatars locally from Contact or Group info with an image or initials and colour. The override follows the identity across the sidebar and chat views; reset restores its source picture without changing anyone's profile.
- Context menus show working message and chat shortcut hints. While a menu is open its keys act on that right-clicked item, not the background chat; palette and Saved-list shortcuts stay separate.

- Local and Wyoming transcription now reject audio longer than five minutes instead of retaining unbounded audio or silently truncating video at fifteen minutes. Encoded audio is limited to 64 MB.

- Local transcription setup: explicitly select this computer or your Wyoming server. Download the multilingual Whisper Base model only on request, with progress, cancellation, verification and removal. Existing Wyoming settings are preserved; there is no silent server fallback. Prebuilt runtimes are pinned for all six platforms to the published whisper-helper-v1.9.5 release (macOS signed and notarized; Linux and Windows hash-pinned); actual-app public-download verification runs in CI.
- The chat list has a real Group by section switch beside +. Cmd+G (Ctrl+G on Linux/Windows) does the same; the key appears on hover only. Removed the extra mode explainer line.
- Recent's group sections order themselves by their freshest chat, and a section with unread chats lists only those - a row under it shows the rest. A chat opened from a filtered section stays in it, dimmed, until the view changes.

- Voice shared items can expand and search saved transcripts; in-chat search includes saved transcript matches without starting transcription.
- The sidebar uses named Recent, Unread and Needs me tabs. Recent includes all chats, newest first, without a date cutoff; old Unread 7d settings open Recent. A + beside Groups opens local group creation instead of a permanent input at the end of the list.

- Shared items has separate Photos, Videos and Voice tabs. Voice/audio rows can download and play a clip or jump to its message. Beeper listings now answer instead of spinning, with a clear note when only recent history was scanned.

- Both About views show the full packaged build version, including the manual build suffix, instead of only the base Cargo version.

- Linked-person chat headers keep clear of the Mac traffic lights after Cmd+B hides the chat list, including at different zoom levels.

- The Mac menu bar has a Go menu (Chats, Bookmarks, Starred messages, Archived, Locked, Jump to chat, Command palette, Next and Previous number) and a Chat menu (Archive, Favorite, Reply later, Read later, Quote reply, Forward, Jump to newest, Clear, Leave). The View menu lists the four chat-list modes, Next list mode and the group-sections or flat-list switch. Menu items show the same keys as the keyboard; entries without a key stay blank.
- The bookmark icon at the end of the chat-list mode row is gone, since it duplicated the rail's: Bookmarks opens from the rail, Go > Bookmarks or Cmd+Shift+B. The rail's Saved tooltip now shows the key.
- The chat list has two independent choices: the mode (All, Unread, Unread 7d, Needs me; Cmd+D) and the layout (group sections or one flat list with the group name on each row; Cmd+G). The layout is remembered for each mode, and every mode starts as group sections, as before.
- Opening a chat in Unread, Unread 7d or Needs me no longer drops it from the list: it stays in place, read, until you change the view (switch mode, pick a filter or archive). This worked only for the old Unread chip before.
- The chat-list mode tabs no longer truncate: All keeps its word, and Unread, Unread 7d and Needs me are icons (a filled dot, a calendar with a dot, an alert circle) with the full name as tooltip and screen-reader label.
- A fourth chat-list mode, Unread 7d, sits between Unread and Needs me: unread chats with activity in the last seven days, never a muted one, so an old unread backlog stays out of the way. Cmd+D now steps All, Unread, Unread 7d, Needs me. Unread still lists every unread chat, and a saved mode from before opens as it did.
- Long image titles in the viewer no longer scroll back and forth: they end in an ellipsis and show in full on hover, and they no longer keep the window repainting while visible.
- Ghost groups: select two or more chats in the list and choose "Message … separately" to write one message that goes to each chat on its own. Optionally keep the selection as a ghost group, which lives only on this computer, disbands in one click and expires after 7 days without use (each use restarts the clock). No merge fields, no send limits, and no per-chat result tracking yet.
- The linked-person view's history catch-up no longer repaints five times a second while it waits: each answered page already wakes the window, and the header spinner shows the wait.
- Settings' local-AI translation shows a real spinner while it runs instead of repainting every 250 ms.
- The app lock's try-again countdown repaints once a second, exactly when the shown number changes, instead of every 250 ms.
- Send Later can repeat: every N days, every N weeks on chosen weekdays, or every N months, ending never, on a date or after a number of sends. The dialog previews the next three dates. The queue has a Repeating tab with Skip next, Pause, Edit and Stop series. A missed occurrence waits for your decision and a series never catches up with a burst. A clock icon beside Send (refresh arrows for a repeating one) shows that the open chat has a schedule and opens the queue. Needs the same solmu-scheduler as Send Later; an older scheduler sends one occurrence and does not queue the next.
- Favorite is the one mark: on a Beeper chat it also sets the bridge pin while one is free, and removing the favorite removes the pin, so a pin can no longer keep a chat in your favorites.
- The chat list's modes are All, Unread and Needs me, and Cmd+D steps through them. Unread lists every unread chat, muted ones included; the old Focus mode is gone (favorites stay one click away in the rail and on Cmd+1..9), and a saved Focus setting opens as All.
- A Bookmarks icon after the mode tabs, or Cmd+Shift+B, opens the Saved list; a Starred and Saved switch under its header moves between the two. Cmd+D skips it. Pinned messages are not listed there, since they have no list across chats.
- Group headings fold with a click (Shift-click folds or unfolds all, or use the heading's right-click menu); a folded heading shows how many unread chats it hides, and a reveal unfolds the group it needs.
- Outside Recent, groups with no chats drop their heading.
- Right-click a chat and hover "Assign groups" to see every group at once and pick one; dragging a chat onto a group heading assigns it in every mode, and onto Other takes it out of its group.
- Drag a group heading onto another to reorder groups; the order is saved.
- The shrug ¯\_(ツ)_/¯ keeps its underscores in a bubble: an underscore next to a slash or backslash is not emphasis.
- A macOS Text Replacement whose stored text is still escape text (such as the shrug as `\U00af\\_(\U30c4)_/\U00af`) expands to the characters, not the escape codes.
- Archive multiple selected chats without deleting messages.
- Explicit per-chat bridge-supported message deletion scope and age checks.
- Unsupported-item preflight and request-correlated per-item outcomes, no auto retry.
- The composer's send and record circle no longer touches the field's border: it is inset the same on the right, top and bottom, and centred on the field's centre line.
- Settings no longer shows an About button inside the About section. The button only reopened the About dialog over the section that was already on screen; the dialog remains available from the macOS menu. The section gains a whatsapp-rust chip so the protocol library link the dialog shows only on macOS stays reachable on every platform.
- Emoji-only messages of up to three emoji draw without a bubble, like stickers: one emoji largest, two or three big, and in group chats under a floating sender name. A message quoting another, carrying a link preview, or mixing text with emoji keeps its bubble.
- Latest/Groups list views with local-only many-to-many membership.
- Assign groups with Apply/Cancel, additive drag with Undo, safe group deletion.
- Cmd-D switches views; requires shared keymap #281 (info is Cmd-Option-I).
- The info sidebar moves from Cmd-D to Cmd-Option-I under the shared Postilaatikko/Solmu keymap; Cmd-D is reserved for the upcoming groups toggle. The shortcuts dialog and the macOS menu show the new chord.
- Hide the View once photo toggle on Beeper chats. The send API cannot carry this mode, so offering it led to a refused send. Existing attachment drafts are retained without silently changing their send mode.
- On macOS the message field applies the system's text replacements (System Settings > Keyboard > Text Replacements): a shortcut typed before a space, return, or punctuation expands to its phrase, including when adding a line or sending. Edits in System Settings apply the next time the window gains focus.
- A file name like run_widths.rs is no longer linked as http://widths.rs: a bridge's automatic link on a bare name keeps just the text, and a bare name right after an underscore is not a link. Explicit http(s):// and www. links are unchanged.

## v0.24.21

- Link suggestions: when two one-to-one chats on different networks have the same full name or the same phone number or username, Contact info shows a "Same person?" card with Link and Not the same person, and Filters lists them under "Link suggestions". Linking can be undone for a few seconds, and a dismissed pair is not suggested again. Nothing is linked automatically and nothing leaves your computer.

## v0.24.20

- Cmd-R now quote-replies to the latest loaded incoming message in ordinary chats too, preserving the draft and focusing the composer through the existing Reply action. Cmd-L opens the existing Forward dialog for the selected messages, or the latest forwardable message. Beeper forwarding itself remains unsupported until the separate composed re-send feature is implemented.
- Linked chats use the default network's profile picture, then the other linked networks in their saved order. Initials appear only when none has a picture.
- Accept Beeper send confirmation when a pending message resolves to its final message ID. Successful sends no longer get a false 60-second warning solely because the ID changed. Unknown confirmations are not called pending; nothing is automatically resent.
- Telegram and other media downloads wait in a bounded backlog when the worker queue is full, instead of failing immediately. Downloads start as slots free; exceeding the backlog limit or losing the worker still reports an error. New explicit requests go before automatic backlog work, but the current UI cannot promote an automatic download already shown as Downloading.

- Exported attachment names cannot select NTFS alternate data streams through a colon in the original filename.

- Saving an attachment whose name Windows reserves for a device (CON, NUL, COM1, ...) now keeps its extension: `CON.pdf` is saved as `attachment.pdf`, not `attachment`.
- Automatic chat categories, first slice. Filters now has an Automatic category choice: People (one-to-one chats active in the last 7 days), Quiet people (idle 7 to 30 days), Long quiet (idle 30 days or more) and Notifications (channels and read-only chats). Groups stay in Groups. A chat's menu has Move to… to put a one-to-one chat in a category for good; the rules never re-sort it, and Sort automatically hands it back. The categories are opt-in filters: the default list, its order and its counts are unchanged, nothing is marked read, and nothing leaves this computer. While you search, the names of Quiet people chats fade a little and Long quiet chats fade more, in the chat rows and the message results, never below readable contrast. Your labels remain the tags. See docs/chat-categories.md.

## v0.24.19

- Telegram and other videos that Beeper sends without a file type no longer save as `.bin`. Solmu now takes the type from the file name, the server's content type or the file's first bytes, so they open in the player and your system viewer.

## v0.24.17

- Link person: in Contact info, Link selected is now the filled green button and looks inactive only while no chat is ticked. Link person... and Add chats to this person... are plain outlined buttons. Before, Link selected looked like a disabled toggle, so pressing it seemed to do nothing even though it linked.

## v0.24.12

- Reply with attachments on Beeper: a reply quote now goes with a sent file, document or pasted picture instead of the send being refused. The quote belongs to the first file, as the guide already describes. Mentions and view-once stays refused with attachments.
- Reject URLs and preview links with deeply nested percent-encoded control characters: decoding now fails closed at the layer bound instead of letting a 17+ layer encoded control through.
- Upgrade rusqlite to 0.41.1 (libsqlite3-sys 0.39.1). This turns the RUSTSEC-2026-0459 advisory check green, but the bundled SQLCipher path still builds SQLite 3.53.4 via sqlcipher-src 419.0.6 and stays affected (fixed upstream in SQLite 3.54.0); the archive remains exposed until sqlcipher-src and libsqlite3-sys adopt a patched SQLite. Exploitation needs a locally crafted database and -wal pair.

## v0.24.11

- The command palette (Ctrl+P) shows the key next to each command, lists Jump to open chat (Ctrl+K), and stays open after you pick a filter so you can try several in a row. Commands that open a dialog (New chat, Shortcuts, What's New, Send Later queue, Schedule this message) now really open it; before, the palette closed it again.
## v0.24.10

- Quoted replies, pictures, GIFs and videos now join a run of plain messages anywhere in it, not only at its start, and Sent, Delivered and Read receipts of your own messages no longer split a run. The time-gap rules are unchanged.

## v0.24.9

- Clicking a message's reply arrow, double-clicking a message, or using Reply to latest match in a linked chat now puts the cursor in the message field, the same as Cmd-R.

## v0.24.8

- Reclaim discarded linked-media downloads and old GIF thumbnails, keep native media types with each draft, and allow Send Later when a failed voice note belongs to another conversation. GIF search coalesces edits instead of starting a request thread for every keystroke.

- Voice notes, GIFs and stickers in linked chats use the same default or chosen source. GIFs and stickers stage before Send, keep their native media types, and return to the owning draft after an uncertain upload. The source picker remains available while recording.

- Keep returned linked attachments and captions in a reachable draft, preserve their original reply/source on retry, and refuse Send Later while media is staged.
- Paste, drop, or pick pictures and files in linked chats. They send through the saved default source, or the source you choose from the network/account picker. Missing or unavailable defaults require a choice; attachments never fall back to the visible member chat.

- Follow-up text bubbles use each sender/source's recent cadence instead of a fixed calendar-minute boundary. The last ten minutes of completed gaps set a 1.5x average allowance, bounded to 2-5 minutes. A long pause starts a new burst; replies, metadata and other existing boundaries still stay separate.

- Cancelling a reply with X or Esc in a linked chat keeps the quote cleared, preserves the draft, and sends the next message without the cancelled quote.

- Keep macOS package-signing and notarization passwords out of process arguments and error output during release builds.

## v0.24.7

- Message widths snap to 80-point steps: short text uses 80/160/240-point content widths, cards start at 320 points, and longer text/cards share the same larger steps within the window.

- Cmd-R (Ctrl-R outside macOS) in a linked chat quotes the latest loaded incoming message, selects its exact bridge/account/chat and focuses the composer. Newer outgoing messages and search filters do not change the target; nothing is sent automatically.

- Text streaks overlap with the older bubble in front and keep a triangular speech tail on every bubble. Group speaker changes use contrasting colored drop shadows, including their tails, while names and avatars remain visible.
- Reactions and message time share a compact row that wraps when needed without covering one another.

- Keep outgoing linked-chat network icons outside message bubbles.

- Opening or marking a linked person read clears the exact unlocked source chats shown together, not only the representative chat. Live updates and returning focus use the same scope; incognito and hidden-account protections remain.

- Save all exports are owner-only on Unix, rather than inheriting a world-readable default mode.
- Save all keeps attachments with colliding sanitized filenames separate and checks the batch before writing.

## v0.24.6

- Message clocks sit below the final bubble of each same-sender/source minute, aligned with that sender's edge. The wide right-hand clock gutter is removed.
- Unknown delivery status no longer paints a standalone dash in the transcript; hover still explains that the status is unavailable. Real pending, sent, delivered/read and failed states remain visible. Failed text can be restored to the composer for review by clicking its failure label; nothing is sent automatically.


## v0.24.5

- Day changes have more room above and below their labels in ordinary and linked timelines.
- Message clocks align in a fixed right-edge gutter instead of following each bubble's width. Consecutive same-sender, same-source messages in one minute show the clock only beside the last bubble. Status ticks, edited/failure notices, pin/star marks and exact-time hovers remain available.

## v0.24.4

- Chat header actions now use outlined icon cells beside Search, with green active states and tooltips. Linked timelines use the same single header row, including at narrow widths.
- Background live-update errors stay discoverable in a compact Connection status control instead of painting raw diagnostics across messages. Details explain that messages may be missing while updates retry.
- Favorite avatars include unread state from other unlocked chats linked to the same person. Network badges use a single muted color so unread counts and the active chat stay easy to see. Muted unread badges keep the attention color, only slightly subdued instead of grey.

## v0.24.3

- Conversation clocks and status marks sit outside the bubble toward the centre. Date separators carry the day; hovering the clock keeps the full local timestamp. Photos and albums no longer draw a timestamp over the image.
- Search results now request missing Beeper history instead of silently dropping the jump command. The target stays pending until reached; history failures and a 50-page safety bound are explicit and retryable.
- Global and in-chat Beeper searches offer Load more when the API reports another page. Each click fetches one next cursor page, keeps earlier pages and is capped at 50 pages with a notice, preserving query/day/chat scope.
- Cmd/Ctrl+K keeps recent chats with an empty query. Typing lists matching chat names first, then message text from the existing index plus fuzzy matching of loaded text. Remote Beeper search is literal-word search, so typo matches in unloaded history are not guaranteed.
- The open-chat toolbar duplicates Read later, Reply later, Favorite and Archive actions, including clear/unfavorite/unarchive states. Later flags remain local and use the same existing shortcuts.

- Search shortcuts now have fixed scopes on macOS and elsewhere: Cmd/Ctrl+F searches within the open chat only, Cmd/Ctrl+Shift+F searches all messages and chats, and Cmd/Ctrl+K stays recent chats. macOS Edit menus now match the keyboard instead of routing Cmd+F to the global search. Settings search is reached by clicking its field, not by changing Cmd+F's meaning.

## v0.24.1

- macOS: Cmd-Tab now restores minimized Solmu windows by default after real-device testing of the opt-in. Set `SOLMU_EXPERIMENTAL_RESTORE_MINIMIZED=0` when launching to opt out. Closed-window activation and Dock reopen keep their existing paths.

- Conversation day separators now show Today, Yesterday and Day before yesterday, then short numeric dates in the system locale's order. Dates from another year include the full year. Finnish regions show Tänään, Eilen and Toissapäivänä. Bubble clocks and chat-row timestamps are unchanged.
- The four-way queue toggle can show chat counts for All, Unread, Reply later and Read later. Settings > Chats > Show queue counts is on by default; turn it off for icons only. Counts follow the current search and filters, count linked people once, and are separate from unread-message counts.

- macOS: explicitly subscribe the late-installed Cmd-Tab activation handler with standalone method type encodings so it reliably requests a new window when running headless, and provide direct minimized-window restoration (now on by default; set `SOLMU_EXPERIMENTAL_RESTORE_MINIMIZED=0` to opt out). Dock reopen stays separate.
- Favorites ordering avoids normalizing ordinary ASCII search text just to test emptiness, while preserving Unicode search behavior.

- Sidebar shortcuts follow the visible queue: Cmd+Option+3 (Ctrl+Alt+3 elsewhere) selects Reply later, and 5 toggles Favorites only. Network tooltips now show Option/Alt without Command/Ctrl. Fixed the off-Mac Ctrl+Shift+1 Chats collision and corrected shortcut help and guide references.

- The active avatar in the collapsed sidebar and favorite bar has a clear ring around its circle instead of a thin line at the left edge. Unread and service badges remain on top.

- Chat-list redesign: Search first, then Chats beside an aligned four-way icon queue (All, Unread, Reply later, Read later). Filters combines chat type, favorites, labels, Unreplied and network/account scope; the bottom New message button stays fixed even with no results. Search keeps the selected scope and offers a count of available matches outside it, without listing them until the scope is cleared. Keyboard filter/network/favorite digits keep their assignments.
- Incoming group messages use a fixed avatar gutter and a straight bubble-body column, including follow-up messages from the same sender.

- Clean URL labels on shared links (including Instagram reels) now hide the duplicate parenthesized destination, like named links. Clicking or Copy URL keeps the complete destination and its query parameters; message copy/export keeps the original text.

- Copy image and Save as now work on downloaded attachments in Beeper mode, even while disconnected. Failed decode, clipboard writes and file saves show an error instead of silently doing nothing.

- Message timestamps, day separators and date labels follow the OS regional locale independently of the app language: a Finnish region reads "eilen 20:13", "toissa päivänä 20:13" and "14.11.2023", a US region "Yesterday 10:13 PM" and "11/14/2023". The 12/24-hour clock keeps following the OS clock setting.
- The Dock/taskbar unread badge and the Unread filter now count the same chats: channels and chats from Beeper accounts hidden from the inbox no longer leave a ghost number on the icon. Muted chats still appear under Unread without raising the badge.
- Settings: clearer spacing between sections, consistent row rhythm, and each Beeper account's technical details (account ID, backend, bridge status) grouped under an Advanced heading inside the account panel instead of crowding its title.
- Cmd+D toggles the right-hand info sidebar. Cmd+B still toggles the chat list; Cmd+I still marks Reply later.
- Links whose separators arrive entity-escaped from Beeper Server (Dropbox share links among them) now render and open with a plain `&` instead of a literal `&amp;`. The repair is scoped to link addresses - one level - and text outside links keeps its entities byte-for-byte. Diagnosed from a live payload probe.
- Named links show their title instead of a long raw URL; hover reveals the full address. The message menu now offers "Copy URL to clipboard" for named and standalone links, preserving the full target including query parameters.
- The chat list has more breathing room: default rows are 80 points tall instead of 68, with the same avatars and two-line previews. Settings > Beeper view > Compact chat list keeps the smaller 56-point rows.

## v0.22.0

- Link a person's chats from Contact info: a searchable picker suggests name matches across networks, and the linked conversation shows who sent each message and on which network.
- The left rail is a single compact icon column: favorites and pinned chats are avatar chips with unread badges, filters are one icon row, and networks sit as plates at the bottom with right-click account scoping.
- Voice notes can be transcribed entirely on your own local speech services (no cloud), with a per-message transcription language override from the message menu.
- The conversation background picks up a light tint of the open chat's network color, and each Beeper account can have its own background and conversation theme, linked view included.
- Pinned chats keep their normal row in the chat list as well as their rail shortcut.
- Shortcuts: Command+1..9 opens the nth favorite, Option+1..n picks a filter.
- Quote cards show the original message's excerpt when it is already loaded, and Signal group mentions render as proper chips with real member names.
- Hide and mute indefinitely now holds locally and tells you when the bridge does not confirm the change.
- Send Later: adding a message no longer kills the scheduler, setup failures name the failing stage, and a resend that could duplicate a message asks for explicit confirmation.
- Clicking the Dock icon brings the window forward again on the packaged app.
- Connection warnings in a chat collapse to one line per distinct problem, with the full text on hover.
- Networking update: connections no longer hang on networks with broken IPv6, plus a TLS verification fix (ureq 3.5).

## v0.21.0

- Command palette (Ctrl+P): find chats, apply list filters and run common actions from one keyboard-first overlay.
- Combined sidebar: network and account filters moved into the filter chip row, pinned chats show as regular rows at the top of the list, and Calls stays reachable in the rail with Beeper accounts.
- The chat list's edge can be dragged to resize it.
- Attachment uploads to WhatsApp no longer send the request shape that was rejected; a failed send keeps the staged files.
- The sidebar restores correctly in narrow windows and with the list hidden, and settings rows no longer cut their titles short.

- Add two-stage keyboard menus for reactions and Quick Replies on the latest incoming message.
