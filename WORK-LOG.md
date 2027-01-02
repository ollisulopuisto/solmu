## 2027-01-02: Cmd+K shows a linked person once

Branch `claude/project-thread-vb88ge`. The switcher is older than linked chats and
never grouped them; the chat list did. `switcher::entries` now folds a linked
person's chats (`App::linked_chats`) into the row of the first match. Any of the
chats' names finds the person. The row opens the chat already open, if it is one of
theirs, else the first match; the linked view shows all of them either way. Enter
alone goes to the row after the current one, so it no longer lands on the same
person's other chat. Unlinked chats with the same name stay apart. Demo page
`switcher-linked`. Not verified: macOS by eye.

## 2027-01-01: Version 27.1.1

The version and the CHANGELOG heading only, by `bump-version.py`. It carries #880 to
#883.

## 2027-01-01 Jump to latest skips hidden messages
Owner: "jump to latest should ignore hidden messages". With the newest messages hidden in Solmu, the jump (button, Cmd+Down) landed below them, on their placeholder rows, and the button stayed while only those were below. "Latest" is now the newest message that is not hidden, for where the jump lands, for `App::at_bottom` (so also for following new messages and marking read) and for whether the button shows, including the button over an open reaction bar. Opening a chat uses the same scroll, so it lands there too. The hidden rows stay below, reached by scrolling or with End in the message list. While someone types, the jump still goes to the typing bubble at the very end.
In a linked chat (`src/ui/merged.rs`) egui's stick-to-end does not hold a place above the end, so the offset the jump left is remembered and followed until the reader moves the view.
Tests first (`src/demo/jump_hidden_tests.rs`), plain and linked chat. Not verified: macOS by eye.
Then, at the owner's word: Home, PageUp and PageDown did nothing in a linked chat. They stored the offset under an id made from the salt itself, but `ScrollArea::id_salt` hashes an `IdSalt` once more, so the view never read it. Stick-to-end is also off for the pass that scrolls up, since it would undo the offset. `home_and_page_up_leave_the_end_of_a_linked_chat`.

## 2026-12-29: Every header keeps clear of the traffic lights

Branch `claude/project-thread-d8dg2x`. `ui::caption_room` knew only the caption
buttons Solmu draws, and each header on macOS had to add its own room. Settings,
Wallpaper, the info page, the chat header beside the info panel with the list
stepped aside, and the picture viewer did not. It now counts the traffic lights
too, so a header that asks for its room gets it on every system. The picture
viewer goes under the buttons when its actions do not fit beside them.
`nothing_is_drawn_under_the_traffic_lights` walks the pages at four widths; add
a new page or full-window view to its list.

## 2026-12-29: The rail and the list are one sidebar

Branch `claude/project-thread-d8dg2x`. The rail is 52 points wide and the
macOS traffic lights reach to 84, so the edge between the rail's darker shade
and the list ran through them. Mac apps keep the buttons on one full-height
sidebar, so the rail's own shade is gone (`Palette::rail`): `rail::background`
is the list's colour. With the list hidden, `rail::width` is the room of the
buttons (84 points, less when zoomed in, 52 in full screen) and its icons are
centred under them, so they move 16 points right when the list hides. The same
holds for caption buttons Solmu draws on the left (GNOME).

Tried first and turned down by the owner: painting only the rail's top strip
in the colour beside it. It left a notch above the first icon.

## 2026-12-29: A calm start

Branch `claude/calm-start`. The worker's first loop, before Beeper has listed
its accounts, sends `LinkStatus::Disconnected` only after `START_PATIENCE`, or at
once when the reader has to act (sign-in, address). It asks once a second until
then. A connection that drops later is told of as before.

## 2026-12-29: Version 26.12.17

Branch `claude/bump-26.12.17`. The version and the CHANGELOG heading only, by
`bump-version.py`. It carries #874 to #878.

## 2026-12-28: Failed sends come back whole

Branch `claude/failed-sends-come-back`. `Event::BeeperSendUncertain` carries the
reply and the mentions, and `App::restore_context` puts them back. The bubble of
a file that was not sent is worded by `backend::beeper::media_refusal`; the
server's answer goes to the log. `poll_forward_mark` takes a final id without a
status for an arrival, as text and files already did. `Action::Quit` shows
`Dialog::ConfirmQuit` while `files_being_sent` is not zero; asked again, it
quits. An update that waits for Solmu to close is not held up.

Not done: a voice message on its way does not count as a file being sent, and
closing the window where Solmu does not stay in the tray quits without asking.

## 2026-12-28: What is written, recorded or attached is not lost

Branch `claude/nothing-lost-in-sending`. `App::end_edit` is the one way out of an
edit: it gives the composer back the text, mentions and reply that `before_edit`
kept. With files staged, saving an edit sends the edit only.
`keep_recording` stops a recording when its chat is left and holds it as an
unsent voice message. `unsent_voice` is still the one on screen; further ones
wait in `waiting_voices` until their chat is open. The upload queue in
`backend/beeper.rs` has no limit of its own, as the window stops at 128. Before
the first connection, `BeeperMedia` and `BeeperForward` are answered as not sent.

Not done: a failed text returns without its reply and mentions; a forward to a
network that never reports a status ends as unknown; quitting during an upload
drops what was not sent without a word.

## 2026-12-28: Send Later when something is wrong

Branch `claude/scheduler-hardening`. `scheduler_api::refused` is the one place
that says which HTTP statuses prove that nothing was sent: redirects and 4xx
but 408. Anything else leaves the message `Uncertain`, which is never sent again
unchecked. The write API uses the same rule. `Queue::save` flushes the file and
its folder to the disk, so a claim survives a power cut; no test covers that.
`refusal` builds every error body, and `unusable` turns down empty texts and
times that do not exist, when a message is added and when it is edited.

The scheduled list offers Cancel for everything but a message being sent. Send
now is only for one still waiting: for the others Retry does the same, and the
service refused it for an `Uncertain` one every time.

Not done: sent and cancelled messages stay in the queue file for good. The
service is updated on its own (`contrib/send-later`), not with the app.

## 2026-12-28: Long GIFs, and Retry where something did not load

Branch `claude/long-gifs-and-retry`. GIF and WebP files do not say how many
pictures they have, so `animation::Thinned` drops every other one each time
they are too many, and gives its time to the one before. It reads at most
`MAX_FRAMES * MAX_THINNING`, as for MP4. Clips that only ffmpeg decodes are
still cut at 150 pictures (ten seconds).

`Action::RetryHistory` asks for a chat's first page again. `told_on_screen`
drops a failure that the open chat or the scheduled list already shows. Opening
the scheduled list no longer clears `scheduled_messages`, which the mark beside
Send reads. `Proxy::parse` returns a `Fault` with a translated text.

Not done: a page of older messages that failed is told of in a notice only,
because the state also covers a search result that was not reached.

## 2026-12-28: Plain words when reading, scheduling and playing fail

Branch `claude/plain-failures-2`. `Event::BeeperLiveState` carries a
`LiveTrouble` and `Event::ScheduleFailed` a `Failure`; both have a translated
`text`, and `LiveTrouble::Failed` keeps the server's answer for the log. The
history threads send `Event::Failed` where they sent `Event::Error`.
`DownloadError::Busy` replaces the text that the window recognised a full queue
by, and `Account::downloads_refused` remembers what to ask for again.
`Event::ScheduledFor` is the confirmation. A request that never reached the
scheduler starts with `scheduler_client::NOT_CONNECTED`.

Errors of the system go to the log. An attachment or folder that did not open
logs only the kind of error, because the text can name the file.

Not done: errors of the picture editor, of a proxy address and of linking a
WhatsApp number still show their own text.

## 2026-12-28: Version 26.12.16

Branch `claude/bump-26.12.16`. The version and the CHANGELOG heading only, by
`bump-version.py`. It carries #872.

## 2026-12-28: Settings rows follow the form rules

Branch `claude/settings-selkea`. The seven panes were compared with Selkeä's Settings and Forms rules. `settings_grid` now has `edit`, `button` and `primary_button`; a row in Settings uses those, not `theme::soft_button` or a bare `TextEdit`, so that every control is 32 points tall with the same corners. Tests in `settings_panes_tests` measure every pane.

`media_tools::show` is one row for both programs, also at the first sign-in; paths and errors are in the status text's tooltip. `App::settings_match` is the pane ↓ and ↑ stepped to; a new search clears it.

`show_queue_counts`, `facet_row`, `queue_chat_counts`, `docs/queue-counts.md` and the two queue icons are removed: `facet_row` was only called for the archive and saved messages, where it returned at once.

Not done: VoiceOver reading of the panes on a Mac.

## 2026-12-28: Version 26.12.15

Branch `claude/bump-26.12.15`. The version and the CHANGELOG heading only, by
`bump-version.py`. It carries #867, #868, #869 and #870.

## 2026-12-28: Trial versions as an update channel

Branch `claude/trial-updates`. Promote has an audience: `trial` signs a build and
leaves it a prerelease. `updates::TrialReleases` sits between fastframe-update and
GitHub and answers with the newest signed build, so the crate's checks of the
signature, the checksum and Apple's signature are the same as for everyone. The
channel can be tried on a Mac only once a version that has the switch is installed.

## 2026-12-28: A calmer top for the chat list

The owner found the header too busy: search, a selection line, modes, a rule and a row of section controls. The section controls are now in `flat_groups::options`, one menu beside Search (`Stop::ListOptions` replaces `ListLayout` and `NewLocalGroup`). `batch_actions::selection_row` takes the modes' place at the same height, `MODE_ROW`; `archive_bar` keeps only the debug results.

The modes' cells are now truncated to their thirds. "Needs me" was wider than its cell and widened everything under it by about six points; a shorter Tab cycle in `tab_scrolls_the_focused_control_into_view` found it.

A chat that is a favorite has its menu held open twice by the demo's `open_chat_menu`, in the bar and in the list. A test that clicks in it should clear the favorites first.

## 2026-12-28: Hidden messages in the chat list

Branch `claude/hidden-previews`. `LastMessage` knows which message it came from, and
`App::shown_last` is what the rows, linked people and the chat search read: the last
message, or the newest one not hidden. When the chat is not loaded, Beeper is asked
once (`Command::PreviewBeneath`). The time and the order of the row stay Beeper's.

## 2026-12-28: What happened to a failed send, and recent stickers

Branch `claude/say-what-happened`. Failed sends carry a `Refusal`, not the text of
the error; `refusal_of` sorts the errors and the log keeps them. Only a send whose
outcome is unknown asks the reader to look in the chat first. Stickers are copied to
`recent-stickers` in the account's state folder once Beeper has taken them, 48 at
most. The empty chat list no longer points to contacts, which Beeper does not have.

## 2026-12-28: Commands nobody answered

Branch `claude/no-silent-commands`, merged into `claude/say-what-happened`. The
Beeper command loop ended in a catch-all that dropped what it did not know. It names
every command now, so a new one without an answer does not compile. Gone with their
views and tests: reconnect and reload, account privacy, played receipts, the contact
name editor, starred messages, motion photos and sticker packs. Saved photos and
settings that carry the old keys still load. Still here because demo content shows
them: received sticker packs, polls and sending a location.

## 2026-12-28: Room on the disk of the Ubuntu test job

Branch `claude/ci-disk`. On #866 both test steps passed, then the runner ran out
of disk while the cache was being saved, and the job failed. The rerun passed.
The job now builds with line tables only, and prints the space left before the
cache is saved. No test is left out.

## 2026-12-27: Version 26.12.14

Branch `claude/release-26.12.14`. The version and the CHANGELOG heading only, by
`bump-version.py`. It carries #862, #863, #864 and #865.

## 2026-12-27: Failures in plain words, and CI on main

Branch `claude/known-defects` (#863). `Event::Failed(Failure)` replaces raw
English strings from the Beeper adapter: read and unread marks, favorites, pins,
drafts, clearing downloads, quick replies and actions Beeper chats lack. Details
go to the log. Failed sends and edits from the composer still carry the server's
answer. `app_lock_failures` in the settings keeps the count of wrong passwords.
CI on main was red outside the three required checks: RUSTSEC-2026-0724 (zbus 5,
accepted until the desktop libraries take zbus 6), a test that ran a program it
had just written (now a hard link), and one that needed `xattr` on the Nix Mac.

## 2026-12-27: Code for WhatsApp-only features removed

Branch `claude/mention-far`. Every live chat has `backend_origin` and
`backend_account`, so what needed either to be missing ran only in demo content:
group administration, New group, contacts in search, the native forward, leaving,
clearing and deleting chats, answering interactive messages, pinning messages, the
sticker maker and shared packs. They are gone, with their commands, events and demo
pages. Still here because demo content shows them: polls, sending a location,
starring, pin notices. Known and not changed: `MarkPlayed` and
`FetchAccountPrivacy` are sent but nothing handles them, and an account without
chats is told to message a contact, which Beeper cannot start.

## 2026-12-27: GIFs play smoothly and by themselves

Branch `claude/gifs-play`. `animation::decode_mp4_from` used a decoder that flushed
after every packet and lost most frames of a clip with B-frames (11 of 45 in the
fixture). It now shares `h264_decoder`, `Timeline` and `Reorder` with
`src/video.rs`, and thins a clip longer than `MAX_FRAMES` instead of cutting it.
A GIF in view plays without the pointer (`Play::WithRoom`) while the window is in
front and motion is not reduced. `has_room` keeps the GIFs over the frame budget
still, since pushing each other out made them decode in turns. Stickers still
play under the pointer only. The bubble's planned width and the drawn picture now
both come from `video_size`; replies no longer get a card's width, which was for
the quote block that left the bubble earlier. `list_line` in `beeper.rs` gives the
chat list the labels quotes use. `upload_name` gives files Solmu made a plain name.



## 2026-12-27: Pictures of senders in groups

Branch `claude/sender-pictures`. A chat shown at start asks for its senders'
pictures before the list of chats says who they are; the miss was then kept for
15 minutes. `MissedAvatars` in `beeper.rs` remembers such ids and fetches them when
`map_chat` learns a source. The list names only some members of a large group, so
`App::ask_for_open_members` asks for all of them once when the group opens; that
also fills the mention list. Not verified against a real Signal account: Beeper may
have no picture for some people there.

## 2026-12-27: The way to a mention further back

Branch `claude/mention-far`. `App::seek_mention` asks for older pages, at most
`MENTION_PAGES`, until the first unread mention is loaded or every unread
message is. Beeper says how many mentions are unread, not which messages. A
linked person's joined view does not look further back.

## 2026-12-27: Version 26.12.13

Branch `claude/release-26.12.13`. The version and the CHANGELOG heading only, by
`bump-version.py`. It carries #860.

## 2026-12-27: The list says at once what happened to a chat

Branch `claude/feedback-in-list`. `App::change_row` wraps the actions that change a
row (archive, Needs me, favourite) and compares the list before and after. A row
that left gets a strip in its place (`src/ui/row_feedback.rs`: 540 ms still,
280 ms out to the left, then the gap closes); a mark that came or went leaps.
`visible_chats` drops the chat at once, so counts and the keyboard are right from
the start; only `drawn_chats`, which the two lists draw, still has the row.
Beeper chats are archived locally before the answer: `Account::archiving` holds
off lists Beeper read before it, and a refusal takes the change back. Several
requests for one chat are counted, and the last answer decides.
"Reduce motion" goes through `App::reduces_motion`, which includes the Mac's own
setting; `theme::keep_still` turns egui's animations off with it. Not changed: a
second press of the archive key brings the open chat back instead of moving to the
next one, since opening the next would mark it read. Batch archiving keeps its
own results view and has no strips.
In the open chat, the unread line and a pin notice now end a sender's run, as a
new day does: the name, picture and tail start again under them.

## 2026-12-27: Link cards show their picture

Branch `claude/link-pictures`. Beeper supplies a card's picture as `links[].img`,
which was left out on purpose. `LinkPreview::picture` is a `Media` that downloads
like an attachment: `Command::Download` with `card: Some(LINK_PICTURE)`, through
Beeper's asset service only, at most 5 MB, PNG, JPEG or WebP. An `img` that is a
website's address is left out. `Content::keep_link_picture` holds on to the file
when the same message comes again. A failure is silent, as for local previews.
Demo page: `share-card`. Not tried against a real Beeper: whether every network
gives an address that Beeper serves. Cards fetched from the website (Settings >
Privacy) still have a small square.

## 2026-12-27: Version 26.12.12

Branch `claude/release-26.12.12`. The version and the CHANGELOG heading only, by
`bump-version.py`. It carries #858.

## 2026-12-27: A mention reaches the person

Branch `claude/mentions-reach-people`. A person picked after `@` was dropped before
the send: `encode_composer_mentions` took the part of the id before `@`, and
Beeper's ids begin with it. A test against a real Beeper on Discord showed that
the API ignores a `mentions` field, and turns a Markdown link to
`https://matrix.to/#/<id>` in the text into a mention. Commands carry `MentionRef` (the shown name and the id) and
`mentions::with_links` writes the link as the request is made, so a returned draft
keeps `@name`. The scheduler stores text alone and gets the link at once;
`mentions::without_links` shows it as typed. Discord is the only network tried.
Not done: a mention added while editing, and everyone (`@room`), which is no
longer offered in Beeper chats. `Palette::mention_on` keeps 4.5:1.

## 2026-12-26: Version 26.12.11

Branch `claude/release-26.12.11`. The version and the CHANGELOG heading only, by
`bump-version.py`. It carries the nine bundles merged today, #848 to #856.

## 2026-12-26: Small repairs: menus, failure texts and limits

Branch `claude/small-repairs`, on top of `claude/say-what-failed`.

- The search pane of a linked chat: its progress, Retry, error and note start
  where the found messages do.
- A chat's menu: "Assign section", "Move to…" and "Select for archive" are drawn
  with the same rows as the others. New Lucide icon `folder`.
- The archive has no All/Unread cells: it lists every archived chat, and a click
  on one left it.
- The question before clearing the media cache had an untranslated half that
  always showed, and a translated half that never did. One is left.
- `DownloadError` has `Gone`, `TooManyPixels` and `NotSaved`; `Other` is for the
  log only and reads "This file did not download". A failed edit has one
  sentence, and the server's answer goes to the log.
- Limits: the first line of a voice server's event, and a video sample is not
  read when it says that it is larger than the file.
- Looked at and left: the remaining WhatsApp-only commands (`SaveContact`,
  `EnsureChat`, `LeaveGroup` and others) and their texts are not reachable from a
  Beeper chat; removing them is a change of its own. `src/proofread.rs` and the
  rest of `src/video.rs` were read and need no change. The guide and the code
  agree on what the proxy is for.

## 2026-12-26: Proxy, received files and links, reviewed for safety

Branch `claude/safer-inputs`, on top of `claude/faster-files-and-chats`. Eight
changes. The tests for the proxy, the accounts, the strip pictures, e-mail links
and local services came first; those for GIF search, the push connection and received videos
are in the commits of their changes.

- **Proxy**: `src/proxy.rs` gives a client or an error, never a client without
  the chosen proxy. Use `client_builder()` for reqwest and `ureq_proxy()?` for
  ureq in anything new that goes to the internet. The Beeper API keeps its own
  client: this setting does not apply to it.
- **Local services**: `safety::service_client` makes the client for a service at
  an address, and leaves the proxy out when that address is this computer.
- **Accounts**: `Action::AddAccount` is gone, because each `Account` starts a
  worker on the one Beeper session. Rosters with several numbers still open.
- **Decoders**: `decode_guard::picture` wraps every picture decode. A panic
  outside it ends the app on purpose.
- **ffmpeg**: arguments for a received file come from
  `media_tools::video_input`.
- **E-mail links** keep `to`, `cc`, `bcc`, `subject` and `body`.
- **Push connection**: the handshake answer may have 16 KiB.
- **Receipts and deletions** (`src/backend/beeper/polls.rs`): a chat that is busy
  with another request at its turn is read on the next round of new messages.
  It used to lose its turn, which CI showed as a failing `chat_upkeep` test.

Also read and left as they were: link previews, the app lock, the control
socket, `solmu-reader` and its grants, sign-in, private files, file names and
quarantine marks, logs and panic logs, themes and settings files. `Cargo.lock`
was compared with the RustSec advisories: no known vulnerability, and four
crates are marked unmaintained (`ttf-parser`, `zvariant`, `zvariant_derive`,
`zbus_names`).

## 2026-12-26: What failed is said, and eleven small defects

Branch `claude/say-what-failed`, on top of `claude/unread-and-notifications`,
`claude/search-and-reactions` and `claude/faster-files-and-chats`. Eleven
changes, one commit each, with the tests in the commits before them:

- **Editing:** `rich_edit::Error::Mention`. An edit carries text only, so
  `App::send_text` keeps an edit with a mention in the composer. Sending
  mentions is not touched.
- **Typing:** `COMPOSING_RENEWAL`, six seconds, is chosen from Solmu's own
  `TYPING_TIMEOUT`. Beeper documents no time of its own that we know of.
- **Selection:** `archive_targets` in `src/ui/batch_actions.rs` uses
  `App::chats_of_row`, as the single action does. The dialog still counts rows.
- **Search:** `Action::SearchMore` sets `search_awaited`, so the link in the chat
  list gives way to a spinner. The linked header's button follows
  `chat_search_open`.
- **Stickers:** `shelf_offered` in `src/ui/picker.rs`. The adapter knows only
  favorites; the other tabs return by themselves if it ever fills them.
- **Profile pictures:** the queue to the picture thread has no limit any more,
  because the window asks for each picture once. `avatars_full_missed` has the
  time of each failure.
- **Texts:** the adapter sends constants, the window translates them, and the
  server's answer goes to the log. Errors of a download other than its size are
  still shown as they come.
- **Menu:** `row_menu_width` measures every item. A new item goes in there too;
  `no_item_of_a_chats_menu_is_cut_short` tells when it is forgotten.

Left alone on purpose: the mention sound when notifications hide the message
(it would tell more than the notification may), and accounts hidden from the
inbox, which have a "Notify" setting of their own.

## 2026-12-26: Downloads side by side, and long chats that cost less

Branch `claude/faster-files-and-chats`, on top of `claude/unread-and-notifications`.
Five changes, each with tests that failed first (`tests/download_limits.rs`,
`tests/downloads_side_by_side.rs`, `tests/frame_cost.rs`, `idle_tests` in
`src/ui/mod.rs`, and one in `src/ui/reply_threads.rs`):

- **Limits**: `Event::Media` carries a `DownloadError`. `TooLarge` knows whose
  limit it was and the sizes, and only the other errors are searched for the
  403 or 404 of an expired file.
- **Downloads**: `src/backend/beeper/downloads.rs` has the queue, four threads
  and the room each transfer sets aside in the media cache. One thread leaves
  files over 8 MiB to the others. A transfer that fits only without the others
  waits for them, and asks for its file again afterwards. A profile picture
  never waits: it may put the cache over its limit by 2 MiB for a moment.
- **Reply index**: `fingerprint` in `reply_threads.rs` hashes what the index
  reads. Anything new that `index_loaded` reads must go in there too.
- **Texts**: `RunWidths` measures a text when its row is laid out, with the ones
  before it in its run. Pictures and carousels are measured at once, because
  their width depends on the window at that moment. The first frame of a chat
  with unread messages still lays out every row to place the divider.
- **Days**: `days_of` looks each message's day up once for a frame.

What is drawn was compared before and after for the last three: 2,544 frames
of twelve synthetic chats, and none differed.

## 2026-12-26: What is gone goes, one Needs me list, and guides of our own

Branch `claude/remove-what-is-gone`, on top of the three bundles before it.
Seven changes, one commit each. The four that a test can show have their tests
in the commits before them.

- **Reader:** `solmu-reader` asks Beeper for at most 20 matches a page
  (`MAX_MATCHES` in `src/read_api.rs`). Beeper refuses more.
- **Help:** `GUIDE` and `THEMES_GUIDE` in `src/ui/settings.rs` are pages of this
  repository.
- **Commands nothing answered:** `SetDownloadFolder`, `SetKeepChatsArchived`,
  `SetHistoryPrefetch`, `SetOnline` and `SetProxy` are gone, with the settings
  only they used. The proxy setting stays and works through
  `crate::proxy::configure`.
- **Events that never came:** `ChatUpdated`, `ContactReady` and `ContactFailed`
  are gone, with contact cards, New contact and Reply privately. Tests that used
  `ChatUpdated` go through `Event::Chats` with `relist` and `relist_with_news`.
- **Needs me:** `needs_me_chats` is the one list of marked chats. The file still
  calls it `reply_later`; marks in `read_later` are moved to it when the settings
  are read. The digits 3 and 4 of Ctrl+Alt pick nothing.
- **Locked chats:** the feature, its code and `Chat::locked` are gone. Only chats
  outside Beeper could be locked and the lock was never saved, so nothing is left
  hidden. An old settings file loads, and the next save drops the code. The app
  lock is untouched.
- **Docs:** the README, the guide, the reference and `DEMO.md` say what the Beeper
  client does. Eight pictures and one note that only the old pages used are gone.
- **Left alone:** `SaveContact`, `LeaveGroup` and other commands for chats outside
  Beeper have no answer either. The site's address and name in `docs/_config.yml`,
  and the benchmarks page, are still those of the parent project.

## 2026-12-26: Search in a chat, reactions, and settings that did nothing

Branch `claude/search-and-reactions`, on top of `claude/silent-stays-silent`.
Ten changes, one commit each, with the tests in the ten commits before them:

- **Search in a chat:** `App::chat_search_unanswered` tells that the listed
  matches are another search's. `offers_more` in `src/ui/pane.rs` decides when
  the one button shows. Before the first connection the worker answers these
  searches with a failure.
- **Search in the chat list:** `App::search_unanswered` is the same for the
  list. It outlives `search_running`, which ends when nothing will answer.
- **Reactions:** `Action::Unreact` and `Command::Unreact` name the reaction to
  take back; an empty emoji in `React` no longer means that. A picture is kept
  as `:name:` in `Reaction::emoji`, and the worker finds the network's key for
  it on the message. A key that is only an address has no name and is left out.
  The chat list's preview still leaves pictures out.
- **Screen readers:** `App::speak_message`, for a chat that is being read.
- **Incognito:** the header's chip shows for the setting too. The demo flag is
  `incognito-setting`.
- **Settings:** rows held back by another one say so in their description.
- **Look of an account:** `App::account_look` reads the preferences by
  `Chat::backend_settings_key`, as Settings writes them. `Palette::themed`
  gives the palette for a chat theme.
- **Invites:** `App::open_group_invite` is the one way for a link from outside.
- **Favorite stickers:** `sticker_store::moves` refuses moving GIF and PNG. The
  portable harness has the image crate's `gif` feature for it.

## 2026-12-26: Accounts and connection, eight fixes

Branch `claude/accounts-and-connection`, on top of `claude/silent-stays-silent`.
The tests came first, one commit each, then one commit per fix.

- **You:** `App::own_id_in` gives our id on a chat's own account. The member
  list, the mention picker, names and quotes compared with the first account's.
- **Read-only:** for a Beeper chat the composer's place says only that no
  messages can be sent. Beeper tells `isReadOnly`, not why.
- **Large groups:** a list of chats names at most 20 members of each.
  `Chat::member_count` has the real number when some were left out.
  `Command::LoadMembers` asks for all when the info panel or "Message info"
  opens, and `App::large_groups` keeps them over the next list. The mention
  picker does not ask by itself.
- **Unknown for a moment:** a 404 stopped the timed reads of a chat for good.
  `revive_listed` in `polls.rs` starts them again when the chat list has it.
- **Voice note too many:** `Refusal::Busy`, in place of `Refusal::Offline`.
- **Linked chats on macOS:** their own header now draws the banner under it.
- **Deleted messages:** the half-minute read of an open chat dropped the
  tombstones without a word. It now tells of them.
- **Network not connected:** `backend::account_is_down` decides from the
  account's status. A status that Beeper does not tell counts as fine.

## 2026-12-26: Unread marks and notifications say what is so

Branch `claude/unread-and-notifications`, on top of `claude/silent-stays-silent`.
Seven changes, each with a test that failed first (`src/app/reading_tests.rs`,
`unread_marks` in `src/backend/beeper.rs`, and one in `src/ui/chats.rs`):

- **@**: `Chat::unread_mention` is now the count from `unreadMentionsCount`,
  for groups only. The API does not say which message it is, so
  `App::first_unread_mention` looks among the unread ones, at once or when the
  newest page comes (`mention_wanted`). A mention further back than that page is
  not looked for: the chat then opens as before.
- **Gone messages**: `Conversation::sought` holds the message the last search
  was for, so a new message does not start the same search again.
- **Open chat**: `maybe_notify` asked for an unread count, which the chat being
  read never has.
- **Read as it comes**: `App::arrived` holds the chats to mark. They wait while
  the reader is further up or the chat's history or live updates have an error,
  and a read mark that Beeper refused is not sent again with every list.
- **Without receipts**: `AccountSettings::read_here` remembers how much of
  Beeper's unread count was read here. It is saved with the account's settings
  and forgotten when Beeper counts nothing unread. Beeper still gets no read mark.
- **Marked unread**: `isMarkedUnread` was not read from the chat list.
- **Avatar column** and **read elsewhere**: the column passed the bare count on,
  and only `Event::ChatUpdated`, which Beeper never sends, ended the quiet time
  of limited notifications.

## 2026-12-26: A filtered chat list says what it shows

Branch `claude/name-the-filter`, on top of `claude/mute-a-person`. The filters
are chosen with Ctrl+Alt+1..9 or in the command palette, and nothing in the
window told that one was on. `filter_row` in `src/ui/chats.rs` names them above
the list while there are any, with "Show all chats" beside them. Without a filter
there is no row, so the list looks as before. A chosen network is not named: its
icon in the sidebar is lit, and the button keeps it.

## 2026-12-26: a chat without sound stays silent behind the lock

- "No sound" was forgotten when a notification hides the message: behind the
  app lock, with notification content off, or without previews. It now holds
  there too. A chat's own sound still does not play in those notifications,
  because it would tell who wrote.
- This pull request also carries the ones about muting a linked person and
  naming the chat list's filters.

## 2026-12-26: Muting a linked person mutes all their chats

Branch `claude/mute-a-person`, on top of `claude/cull-undrawn`. The chat list
shows a linked person as one row, and "Mark as read" covers all their chats, but
mute and archive reached only the chat the row stood for. `Action::SetMuted` and
`Action::SetArchived` now go through `App::chats_of_row`, as the sound and voice
speed do. A locked chat of the person is left alone: the row does not show it.
Selecting several chats for archiving is a path of its own and was not changed.

## 2026-12-26: Window code that nobody could reach is gone

Branch `claude/cull-undrawn`, on top of `claude/cull-labels`. Nothing in the app
changes. What went, and why no user could reach it:

- The filter icons of the sidebar (Private, Favorites, Groups, Channels,
  Unreplied, and the menu "Mute all channels"): they were drawn under
  `if hidden` inside `if !hidden`. With them went `Action::MuteAllChannels`,
  `App::unread_chats`, four `Stop`s, and the list title "Chats", which its
  caller never let draw.
- The filter by automatic category: nothing sent `Action::SelectAutoCategory`.
- The search bar inside a linked chat, with its filter by source and "Reply to
  latest match": nothing opened it, because the Search button opens the search
  pane. `merged::search_matches` and the `memchr` dependency served only it.
- The hint about the code for locked chats (`Action::DismissChatLockHint`, the
  setting `chat_lock_hint_dismissed`), `Action::PasteImage`, the spoken
  categories `Typing` and `Sent`, `src/privacy.rs` and
  `Command::SetAccountPrivacy`. An old settings file with the removed key still
  loads.

What stays, because it is used: the filters themselves (Ctrl+Alt+1..9 and the
command palette), "Move to…" and the automatic categories, which fade names in
search, the row of queues over Archived and Locked chats, and the shortcut that
replies to the latest message of a linked chat. `Action::MenuCommand`,
`FocusMessages` and `ActivateWindow` look unused on Linux, but macOS code
sends them. `announcer::Category::Message` stays although nothing says it:
screen readers should hear new messages, and its privacy tests are written.
Group administration, New group, polls, the starred list, contacts and stickers
are later changes.

## 2026-12-26: Chat labels are gone

Branch `claude/cull-labels`, on top of `claude/saved-view-accounts`. Labels were
coloured tags for chats, kept by the old WhatsApp backend. The Beeper backend
could not store them: it answers none of `CreateLabel`, `UpdateLabel`,
`DeleteLabel` and `SetChatLabels`, and only ever sent an empty list. The only
place that still offered them was the menu of a chat in the saved view, until
`claude/saved-view-accounts` fixed that. The label manager, the chip row, the
submenu, the filter, the four commands, `Event::Labels`, `Chat::labels`, the tag
icon and the demo scenes `labels`, `label-chips`, `label-filter` and
`labels-dialog` are removed. The setting `list_filter` stays: an old
`label:` value in it is read as no filter, as before. The letters on messages
(`src/ui/message_labels.rs`) are another feature and stay.

## 2026-12-26: A saved chat acts like a live one

Branch `claude/saved-view-accounts`, on top of `claude/shared-list-current`. At
start, and for as long as Solmu is offline, the window shows the chats it saved
last. They were saved without their account, so the window took them for chats of
the old WhatsApp backend: their menu offered "Lock chat", "Labels", "Clear chat"
and "Delete chat", which do nothing, and not "Remind me". A lock chosen there was
forgotten when the live list came. The account, its server and network are now
saved too, in the same encrypted file. A copy saved by an older version is
dropped once, so the first start after the update shows no saved chats. Knowing
the account, the list also follows its inbox setting: a hidden account's saved
chats stay out, and an account that lists unread chats only shows all its saved
ones, because a saved copy does not say what is unread.

## 2026-12-26: The info panel lists new pictures while it is open

Branch `claude/shared-list-current`, on top of `claude/prepared-text-cache`. The
panel waited for an event that only the old WhatsApp backend sent, so a new
picture, voice message, document or link showed up only after the panel was
closed and opened, and a deleted one stayed. Something new to list now asks for
the list again, one request at a time; a page that brings nothing new does not
ask, because the answer reads the chat's history. A deleted message leaves the
list at once, and an answer that was on its way when it was deleted. Before a
connection the panel says that it could not list the media, rather than waiting
for ever, and the first live chat list asks again. `Event::ChatSharedChanged` is
gone.

## 2026-12-25: The text cache makes room for the chat on screen

Branch `claude/prepared-text-cache`, on top of `claude/cull-events`. A message
is parsed and wrapped once and then drawn from a cache of 1024 bodies. The cache
never dropped any, so after a few long chats every new message was prepared
again on every frame until a restart. A full cache now drops the older half of
the bodies that are not on screen. A selection over more rows than fit still
keeps the same subset, which is why nothing was dropped before.

## 2026-12-25: Events that never happen are gone

Branch `claude/cull-events`, on top of `claude/cull-commands`. `Event` had 34
variants that no code makes, left from the old WhatsApp backend. Sixteen are
removed: `InteractiveReplyState`, `PollCreated`, `PollVoted`, `ForwardLimit`,
`ChatMedia`, `Motion`, `SyncProgress`, `ReceiptsPrivacy`, `AccountPrivacy`,
`AccountPrivacySaved`, `AccountPrivacyFailed`, `DownloadFolderPicked`,
`GroupMembersAdded`, `GroupPermissionSaved`, `GroupMemberChanged` and
`GroupSaving`. What only they could set went too: "Sending reply…", the percent
in the history banner, "Saving…" in a group's info, forwarding to one chat only,
and read ticks hidden by the account's privacy. Nothing in the app changes: the
Beeper backend never sent them. The viewer's tests now send
`BeeperViewerMedia`, which is what the backend answers.

Eighteen stay. Each needs its own change, because its screen or its tests must
go or change with it:

- `Stars`, `StarChanged`, `StarredList`, `Pins`, `PinChanged`, `Typing`,
  `Presence`: the starred list, the pin line, "typing…" and "online" draw from
  them, and the demo shows them.
- `ChatUpdated`, `ChatRemoved`, `ChatCleared`, `ContactReady`, `ContactFailed`,
  `ChatSharedChanged`: many tests of other behaviour use them.
- `StickerPicture`, `StickerPackPreview`, `NewGroupPicture`, `GroupCreated`,
  `GroupInviteLink`: the sticker maker, the pack dialog, New group and the
  invite link row need them.

`Snapshot` looked unused, but `src/archive/snapshot.rs` makes it.

## 2026-12-25: Commands that nothing sends are gone

Branch `claude/cull-commands`, on top of `claude/download-again`. `Command` had
62 variants that no code sent and no backend answered, left from the old
WhatsApp backend. They are removed with seven types only they used, a vote type
in the archive, `is_beeper_mode`, a privacy name and a spinner. Nothing in the
app changes. Commands that are sent but not answered, and events that never
happen, are still there and need their own changes.

## 2026-12-25: A lost attachment can be downloaded again

Branch `claude/download-again`, on top of `claude/who-has-read`. When the file
of an attachment was gone, Solmu said "Download it again" and sent
`Command::AttachmentMissing`, which only the old WhatsApp backend answered. The
message kept the path of the lost file, so there was no download button. The app
now forgets the path itself, in every loaded chat and in the info panel's list,
and the command is gone.

## 2026-12-25: Message info says who has read a group message

Branch `claude/who-has-read`, on top of `claude/invite-links`. The window sent
`Command::WatchReceipts`, which only the old WhatsApp backend answered, so it
said "Loading…" for ever. The Beeper backend now asks for the message once and
answers with the people its `seen` and `deliveredToUsers` name. A network that
names nobody, or a failed request, falls back to the message's own state. Before
a connection the answer names nobody, and the app asks again with the first live
chat list. The saved audience, "remaining" and "Played by" are gone: nothing
supplies them.

## 2026-12-25: Group invite links open in the browser

Branch `claude/invite-links`, on top of `claude/favorite-stickers`. A
`chat.whatsapp.com` link opened a dialog that looked the group up through the
old WhatsApp backend, so it loaded for ever. `safety::group_invite_page` now
gives the address for the browser. A `whatsapp:` invite goes to WhatsApp Web,
because the invite's own page can hand it back to Solmu. The dialog, its
commands, events and demo scene are gone.

## 2026-12-25: Favorite stickers are kept

Branch `claude/favorite-stickers`, on top of `claude/choose-files-again`. "Add to
favorites" said "Added to favorites" at once, but only the old WhatsApp backend
kept the sticker. `src/backend/sticker_store.rs` now copies it into the
account's folder and removes it again, from `local_files.rs`, so no connection
is needed. `Event::FavoriteStickers` answers, and the app says it only then. A
sticker that is not WebP is kept as one; the copy has the hash of the original
as its name, which is how a favorite is recognised in a chat. An animated
sticker in another format keeps its first frame. The favorites are read at start,
before the connection, so a sticker opened from a chat says at once whether it is
one. The newest are listed first. Favorites no longer sync with a phone, and the
picker and the guide no longer say they do.

## 2026-12-26: "No results" waits for the answer

Branch `claude/search-still-running`. The chat list's search said "No results"
from the first letter until the server answered, and kept the last query's
messages under a new one. `App::search_awaited` holds the query that is not
answered yet: until it is, `ui/chats.rs` shows the spinner, and
`scoped_search_hits` keeps an older hit only if it has the new words. An answer,
a failed search or a lost connection ends the wait.

## 2026-12-26: The launcher test notes the tunnel before it says so

Branch `claude/launcher-test-order`. `the_launcher_opens_offline_and_connects_when_the_server_answers`
failed once on a busy macOS runner: the token came before the tunnel. The made-up
`ssh` said READY first and wrote its line in `order` after that, so the client
could write its own in between. The launcher does wait for READY before it hands
the token over.

## 2026-12-26: Searches reach Low Priority chats

Branch `claude/low-priority-chats`. Beeper's message search leaves out messages
in Low Priority chats unless `excludeLowPriority=false` is sent. Only the search
inside a chat sent it. Now the search in every chat, the reader (`read_api.rs`)
and the check before a scheduled message is sent again (`scheduler_api.rs`) do
too. The last one runs in the Send Later service, so it needs that updated.
`tests/low_priority_search.rs` asks a made-up Beeper that has the same default.

## 2026-12-25: Choosing a sound or a wallpaper works again

Branch `claude/choose-files-again`, on top of `claude/open-the-log`. "Choose a
file…" for a notification sound, in Settings and in a chat's menu, and "Choose
image…" for the wallpaper sent commands only the old WhatsApp backend answered.
So did "Remove image": the copy stayed on disk and `account.rs` found it at the
next start. `src/backend/local_files.rs` now answers all four, with the dialogs
the old backend had. `choose` takes the dialog as an argument, so the tests open
none. A copy that cannot be deleted is told, since the next start would show it
again, and a sound picked while the account was changed is kept.

## 2026-12-26: Retry the download of the pinned scanners

Branch `claude/retry-tool-downloads`. GitHub answered 403 once when CI fetched
cargo-audit for #830, and the dependency check failed without running. The two
downloads now try again up to five times. The checksum is still checked.

## 2026-12-25: "Open" beside the log works again

Branch `claude/open-the-log`, on top of `claude/keep-chat-choices`. The button in
Settings, Advanced sent `Command::OpenLog`, which only the old WhatsApp backend
answered. `src/backend/local_files.rs` now answers it, as it does saving and
copying, so it works without a connection. `tests/open_log.rs` asks for a log
that does not exist and waits for the message. `open_or_reveal` starts no program
when neither the file nor its folder is there, so none opens in the test either.

## 2026-12-26: No hole in a chat opened again

Branch `claude/no-hole-in-history`. Opening a chat reads its newest page only,
and the window put it right after the messages it still had. When more than one
page had come meanwhile, the ones between were missing without a trace, and a
chat read to its beginning once never asked for them. The page's first message
now comes ahead of it (`Event::HistoryFrom`). Unless the window has that message
already, it lets the older ones go (`App::restart_history`), and scrolling up
reads them again in order. After a jump to an old message, such as a search
result, everything from there on is read at once. `src/app/reopen_tests.rs` runs
the window against a made-up server.

## 2026-12-26: A message notifies in every chat

Branch `claude/notify-every-chat`, on top of `claude/mentions-on-every-network`.
Only the open chat, and the other chats of the same linked person, ever sent
`Event::Incoming`, which is the one thing that notifies. Everything else moved
its row in the list without a sound. A second fault hid the first message of a
quiet chat: it was dropped because the chat's unread count, which the list
brings later, was still zero.

- `announce` in `src/backend/beeper.rs` tells of a pushed message in any chat,
  once, if it is at most a minute old. The conversation itself is still read
  only when the chat opens.
- Without the push feed, `announce_listed` in `polls.rs` compares each chat's
  newest message with the list before it. Of several new messages in a chat
  between two lists only the newest is told.
- `App::message_came` counts the chat as unread at once, and keeps a message
  whose chat the list does not have yet until it does.
- A list asked for before a pushed message is asked for again
  (`Api::something_changed`): its old "nothing unread" would take the
  notification away.
- A linked person's chats are one conversation, so none of them notifies while
  it is being read.

## 2026-12-26: A mention notifies on every network

Branch `claude/mentions-on-every-network`, on top of
`claude/open-the-log`. Settings promise that mentions and replies to you still
notify when group messages are off. Solmu knew only the first account's id
as yours, never read the mention list the server sends, and left the author of a
quoted message empty, so the promise held for marked-up mentions on one account.

- `Api::addressed` marks the message of an `Event::Incoming`: a mention under
  the account's id, under an id the chat marks as ours, or of "@room", and a
  reply to our own message. An original that is not on the same page is asked for
  once. The conversation's copy is left as the network sent it.
- `App::addresses_us` compares with the id of the chat's own account
  (`App::own_id_on`). An id nobody told is empty and no longer matches an
  unknown author, which had made every reply count as a reply to us.

## 2026-12-25: A chat keeps its own sound and voice speed

Branch `claude/keep-chat-choices`, on top of `claude/no-dead-controls`. A chat's
own notification sound and voice message speed were sent to the old archive,
which nothing answers any more, so the next reading of the chat list (15 s at
most) took them away. They are now in `Settings::chat_choices` and put back on
each chat that arrives, as `Settings::silenced` is. "Default" removes them. The
chat menu offered the two only for chats of the old backend, which no live chat
is; it now offers them for every chat. A linked person's choice goes to all their
unlocked chats (`App::chats_of_row`). Found in the review of the queue.

## 2026-12-25: No controls that do nothing

Branch `claude/no-dead-controls`. The Beeper backend ignores the commands of
the old WhatsApp backend, so a control that sent one did nothing, or worse:
"Leave group" marked the group as left until the next chat list, and "Reload
earlier messages" left the chat waiting so that no older history loaded.

- In a chat's own menus, Leave, Clear chat, Star, Reload earlier messages and
  Send location are not offered for a chat with a `backend_origin`, the rule
  Create poll already had.
- `App::on_beeper` hides Starred in the rail and beside Saved, and New group
  and Add contact on the New message page.
- Removed with the code only they used: the sticker picker's "+" page,
  Account privacy, editing the name, About and photo, choosing a download
  folder ("Open folder" stays, and opens where files really go), "Fetch older
  history" and "Keep chats archived".
- Gone from the macOS menu bar: Starred Messages, Clear Chat and Leave. The
  Star shortcut (Ctrl+Alt+S) and its help row are gone too.
- "Message" for a group member or a phone number opens the one-to-one chat we
  already have with them, else it is not shown.
- The proxy setting no longer says it covers messages and media.

`demo::beeper_controls_tests` walks these places and names what it finds. Left
for a clean-up: the unused `Command`s and their events, and the group, contact,
location and starred views, which now show only for demo chats without a
network. `docs/_guide` still describes them.

## 2026-12-25: Picked GIFs and stickers are sent in every chat

Branch `claude/gifs-in-every-chat`. Outside a linked person, picking a GIF sent
`SendGif`, which the Beeper backend ignores: the picker closed and nothing was
staged, sent or said. A sticker gave "not supported". Both now take the path
linked people already had: the item waits in the composer and goes out with
Send as `SendTypedMedia`. The reply stays until then, and an open thread's
latest message is looked up at Send, not at the pick. The launch tour presses
Enter to send its sticker. `Command::SendGif` and `Command::SendSticker` have
no sender left; they go with the other unused commands.

## 2026-12-25: A test's token no longer meets the counter

Branch `claude/steady-token-test`. `linked_read` tests compared new tokens with
a fixed 17, but every test in the process draws tokens from the same counter,
so the seventeenth request could fail the test. They now hold a token the
counter does not reach.

## 2026-12-25: Asking for news no longer wakes the window

Branch `claude/quiet-polls`, on top of `claude/one-layout-per-scroll`. While a
chat is open, Solmu asks Beeper for new messages every three seconds, and each
answer sent `BeeperLiveState` even when nothing had changed. Every event draws
the window again, so an open chat never let it rest. The polls now remember what
they last told about each chat (`State::told`) and tell only a change. The
chat list (every 15 s) and the receipts (every 30 s) still send what they read
each time.

## 2026-12-25: One unknown setting no longer costs the rest

Branch `claude/settings-keep-the-rest`, on top of `claude/private-files`. A
settings file with one value this version does not know, as after going back
from a newer version, was refused whole: linked people, names and saved messages
went with it, and an account's read receipts came back on.
`settings_start::read_known` now leaves out only the unknown parts, also inside
lists and accounts, and keeps the file as it was in `settings-unreadable.json`.
The password checks of the app lock and of the locked chats must still be known,
or the file counts as damaged. A damaged account file is kept too, and leaves
receipts and typing off, because nobody can tell what it said. New settings can
use enums freely now; older versions that lack this still lose everything.

## 2026-12-25: The chat list copies only the rows in view

Branch `claude/visible-chats-only`, on top of `claude/one-layout-per-scroll`.
The grouped list and the narrow list copied every listed chat in every frame,
to have them at hand while the widgets change `App`. They now keep the ids, plan
the sections from `App::listed_chats`, which borrows, and copy a chat when its
row is on screen. Two smaller costs per chat are gone too: the account's
settings key, which is a JSON text and now made once per account, and the
identities for the sections, which are compared by reference.
`tests/frame_cost.rs` holds the rule: a chat out of view costs less than 6
allocations per frame (it was 28, and more with real names and messages).
Search results were drawn one and all; `flat_groups::rows_in_view` now draws the
visible ones there too. Heap allocations per frame with made-up data, before
and after:

| Scene | Before | After |
| --- | --- | --- |
| 300 chats | 35,000 | 10,000 |
| 1,000 chats | 94,000 | 11,000 |
| searching all of 300 chats | 61,000 | 18,000 |

## 2026-12-25: Code nothing calls is gone

Branch `claude/cull-uncalled`, on top of `claude/cull-old-archive`. The library
is public, so the compiler does not report functions no program reaches. Actions
nothing sends, drawing code nothing draws with and helpers nothing calls went,
mostly left over from the WhatsApp connection, the call screen and earlier
designs, with the tests and two examples that checked only them. Helpers only
the tests need are now built only for tests. Found on the way and left for
their own changes: transcripts of deleted messages stay saved and searchable,
and `docs/queue-counts.md` and the guide still describe the Reply later and Read
later shortcuts.

## 2026-12-25: The wheel lays the window out once

Branch `claude/one-layout-per-scroll`, on top of `claude/lighter-frames`. The
scroll area applied the wheel after the rows were laid out, so `messages` in
`src/ui/conversation.rs` asked for a second pass to show them there in the same
frame. It now moves the view before the layout and takes the wheel from the
scroll area. A step of `f32::MIN_POSITIVE` still tells the area that the user
scrolled, so it lets go of the newest message. Scrolling 1,000 made-up messages
takes 48,000 heap allocations per frame, before 85,000.

## 2026-12-25: Less work in each frame

Branch `claude/lighter-frames`. A still window no longer copies chat names to
compare them with linked people, measures closed menus, or looks up a chat's
hidden messages once per message; the composer and the messages share one
reply index per pass. `ui::tally` counts such work in tests. Heap allocations
per frame with made-up data, before and after:

| Scene | Before | After |
| --- | --- | --- |
| 300 chats, 10 linked people, 300 messages | 158,000 | 35,000 |
| the same without linked people | 48,000 | 34,000 |
| 1,000 chats | 485,000 | 94,000 |
| 3,000 messages in the open chat | 214,000 | 60,000 |
| scrolling 1,000 messages | 354,000 | 85,000 |
| searching all chats | 271,000 | 61,000 |

What is left, largest first: every loaded message is measured when a chat
opens or the window's width changes, and the prepared texts are never evicted.

## 2026-12-25: A deleted voice message takes its transcript along

Branch `claude/deleted-transcripts`. `Store::remove` was there for this but
nothing called it, so the text of a deleted voice message stayed on disk and in
the search. `Event::MessageDeleted` and a revoked message now go through
`App::forget_transcript`, which also drops the language chosen for the message.
A deletion can come at any time, so only the marking happens on the window's
thread; the saved text goes on a thread of its own. The history pages told the
app nothing about messages deleted while Solmu was closed. They now do
(`emit_deleted`), so older leftovers go when their chat is read again.

## 2026-12-25: Private files are closed to other users

Branch `claude/private-files`, on top of `claude/lock-stays-locked`.
`src/private_files.rs` is the one place that makes private folders and files;
new code that writes private data should use it. The app's folders were
already closed to others, but two kinds of files lay outside them: pictures and
voice messages waiting to be sent, in the shared temporary folder, and the
queue of `solmu-scheduler`. Files from earlier versions are closed at start. An
installed scheduler changes only when it is updated.

## 2026-12-25: The app lock stays on without readable settings

Branch `claude/lock-stays-locked`. The app lock's password check was only in
`settings.json`, so a damaged file started Solmu with the default settings and
no lock, and the next save replaced the file. `src/settings_start.rs` reads the
settings at start and keeps a second copy of the check in `app-lock` in the
state folder. Readable settings always win over that copy. A damaged file is
kept as `settings-unreadable.json`; one that cannot be opened is left alone and
not saved over. The guide no longer describes the "Forgot password?" button,
which is gone.

## 2026-12-25: The old message archive is gone

Branch `claude/cull-old-archive`. Only drafts, the favourites bar and the
startup view still used `src/archive*`; the rest was the message store of the
old WhatsApp backend, reached by nothing but its own tests. It went from 10,150
to 1,645 lines, with 121 tests of removed code. New `drafts.db` files hold only
the tables in use. Files from earlier versions keep every table and row, and
files opened in both directions between this and 26.12.9 with drafts,
favourites and startup view intact. The test helper `message` moved to
`model::tests`. `docs/_reference/settings-and-files.md` still describes the old
archive.

## 2026-12-25: One slow request no longer holds up the scheduler

Branch `claude/scheduler-slow-client`. `solmu-scheduler` serves requests and
sends messages in one thread. Its five-second limit was per read, so a request
that arrived in small pieces and never ended kept it waiting, and nothing
scheduled went out. The limit is now for the whole request, the answer has one
too, and draining requests stops after five seconds so the sends get their
turn. An installed service changes only when it is updated.

## 2026-12-25: Received files are marked as coming from outside

Branch `claude/safe-files`. Attachments that Solmu downloads, saves or opens
from its cache carry the system's mark for files from the internet
(`safety::mark_written`, `mark_unmarked`): `com.apple.quarantine` on macOS and
`Zone.Identifier` on Windows. The user's own files are not marked when opened,
and a file that cannot be marked is still saved. Received names lose invisible
direction and control characters (`safety::visible_file_name`) when they enter
the app and again on saving; a saved name no longer starts with a dot. Files
cached before this change get their mark when they are opened or saved.

## 2026-12-25: What outside code can reach in CI

Branch `claude/ci-supply-chain`. Every action in `.github/workflows` is pinned
to a commit, with its version in a comment; a test keeps it so. In the release,
only the signing step gets the Apple secrets, and only the build step the GIPHY
key; the packaging workflow in another repository gets four named secrets, not
all. Checkouts drop their token and write access is given per job. The advisory
check can now fail (`.github/scripts/check-advisories.py`): a pull request for
advisories it brings in, the daily run and `main` for any that
`.github/accepted-advisories.toml` does not list. `serde_json`, `rustix` and
`url` moved to fixed versions. Open: nothing updates the pins until Renovate is
enabled for the repository, and the release still builds and signs on one
machine.

## 2026-12-25: No camera, and no libraries for calls

Branch `claude/unused-crates`. Seven libraries in `Cargo.toml` were used by no
code since calls went away: `async-channel`, `sonora`, `sonora-aec3`,
`linuxvideo`, `nokhwa` (macOS and Windows), and direct lines for
`openh264-sys2` and `libwebp-sys2`, which other crates still bring in.
`Cargo.lock` loses 34 packages and gains or changes none. The Mac app also
gives up its camera entitlement and its camera permission text, and `verify.sh`
now refuses an app that has either; the Flatpak gets the GPU instead of every
device. The guide in `docs/_guide` still describes calls; that is left for a
change of its own.

## 2026-12-24: Pick a message with a letter

Branch `claude/message-labels`. Ctrl/Cmd+J puts a letter on every message in
view, the newest first from the home row. The letter opens the reaction bar on
its message, so the bar's own keys and Ctrl/Cmd+R act on it. Escape, another
key, a press or a scroll takes the letters away. Not offered while a thread is
open. The code is `src/ui/message_labels.rs`. The idea is from beepertui's
labels (github.com/nkapila6/beepertui), which shows no licence; no code was
read or copied.

## 2026-12-24: Reminders that wait for a reply

Branch `claude/remind-if-no-reply`. "Remind me" in the chat menu also offers
"If no reply in 24 hours" and "If no reply in 3 days": Beeper drops the
reminder if someone writes in the chat first (`dismissOnIncomingMessage`). The
idea is from ChatLoom's reminders "only if they don't reply"
(github.com/siudajakub/chatloom, AGPL-3.0); no code was read or copied. README
now credits such ideas under "License and credits". The menu's texts and the
answers to a reminder go through gettext.

## 2026-12-24: Version 26.12.9

Branch `claude/bump-26-12-9`. Carries #801 (removing an account), #802 (retry
of a scheduled message) and #803 (Solmu opens without a connection). Released
to installed apps only after "Whole Mac update" (from 26.12.8 to 26.12.9)
passes both its cases; "unreachable" is stricter since #803.

## 2026-12-24: Solmu opens without a connection

Branch `claude/open-offline`. The Mac launcher asked the computer that runs
Beeper for its connection before it started the app, and quit after one failed
try (six after an update). Now it starts the app at once, and the background
keeper that already reopened a lost tunnel opens the first one too. The app
starts offline with its saved view and gets the token on standard input when
the tunnel is up (`SOLMU_TOKEN_ON_STDIN`, `BeeperConfig::expect_token`); it is
never on disk or in arguments. The app answers the update helper itself, so
the launcher no longer has to. A typed address is tried before it is saved, and
the form comes back if it does not answer. `packaging_macos.rs` runs the real
launcher against a made-up `ssh`; `late_sign_in.rs` runs the backend. The
"unreachable" case of "Whole Mac update" now wants the app open before the
computer answers, and the same app connected after it.

## 2026-12-24: Removing an account works, and the dead unlink buttons are gone

Branch `claude/remove-account`. The Beeper backend ignored `RemoveAccount` and
`Unlink`, so "Remove this account", "Unlink this computer" and the lock
screen's "Forgot password?" did nothing. Removal now deletes what Solmu keeps
for that account, connected or not; nothing changes in Beeper. `Unlink` is
removed with both its buttons: the last account has nothing to go to, and a way
past the app lock would open the chats, which come straight back from Beeper.

## 2026-12-24: Retry of a scheduled message checks the chat first

Branch `claude/scheduled-once`. A scheduled message whose sending was
interrupted is "unknown". Retry on it always failed with a technical error: the
scheduler service refuses it until the chat is checked, and the app never asked.
The check itself could not find delivered messages, because it read `is_sender`
where Beeper sends `isSender`. Retry now checks first and sends only when the
message is not there. A service from before this change cannot give that answer,
so the app then sends nothing and says so. The end-to-end script
(`contrib/send-later/e2e`) had stopped building; it runs again, with a new case
for a message that arrived before the service died.

## 2026-12-24: Version 26.12.8

Branch `claude/bump-26-12-8`. Carries #794 (Cmd+R in a thread) and #798
(limits for received media). The build is released to installed apps only after
"Whole Mac update" (from 26.12.7 to 26.12.8) passes both its cases.

## 2026-12-24: Tests for faults the suite did not notice

Branch `claude/test-the-gaps`. 102 small faults were planted in the code, one
at a time, and all tests run against each: 78 were noticed. New tests notice 16
of the other 24. Each was checked with its fault put back. Still open: three are
in functions nothing calls (`Archive::videos_with_raw`,
`proxy::for_downloads`, `Chat::is_group_creator`); `decode_with_ffmpeg` needs
ffmpeg, `clipboard_image` a clipboard, and the 12-hour clock setting depends on
the machine; one is in demo-only code (`send_later::button`); and keeping the
place in a linked chat while the pointer rests on a message (`merged::show`)
has no test.

## 2026-12-24: No outside workflow gets every secret

Branch `claude/no-shared-secrets`. `board.yml`, `released-fixes.yml` and
`issue-assessment.yml` passed all repository secrets to workflows in another
repository, by a tag its owner can move. They did nothing here: the board and
Copilot tokens are not set, and assessment was disabled. They are removed, with
the assessment preflight. `triage-open-backlog.yml` stays: it names its secrets
and pins a commit. `test-ci-workflows.py` refuses `secrets: inherit` to another
repository unless a commit is pinned.

## 2026-12-24: A broken file fails by itself

Branch `claude/broken-media`. Release builds aborted on a panic, so the
`catch_unwind` around the media decoders did nothing outside tests. Release
builds now unwind, and `src/decode_guard.rs` ends the app on any panic outside
a decoder, as before. It also holds the size limits for received pictures and
animations: what a file declares is read before it is decoded, a picture longer
than the graphics driver takes is drawn smaller, and an animation too large to
keep shows its first frame. New code that decodes received files goes through
`guarded` and checks the size first.

## 2026-12-24: Tests that failed at odd hours

Branch `claude/tests-any-day`. The whole suite was run in other time zones,
across midnight and New Year, on daylight saving and leap days, on a Finnish
system and on a busy machine. Three tests failed. The "what's new" tour looked
for a day that ended while it ran, and now has a fixed clock. The proofreading
test took a slow frame for an early check. The album test found "Yesterday" in
the chat list, not over the messages, so it did not check the divider; it now
looks at the messages only, with a fixed clock. `.github/workflows/odd-hours.yml` repeats midnight,
Finnish and busy weekly on main.

## 2026-12-23: A Mac update stays when the Server does not answer

Branch `claude/update-keeps-offline`. The owner's update from 26.12.5 to 26.12.6
was undone. Reproduced on macOS runners with the released apps: the launcher
connects over SSH before it starts the client, and only the client answers the
update helper, so without a Server the helper restores the previous version. The
launcher now has the client answer with `--keep-update` (no window, lock or
profile) on the first failed attempt or after 30 s, and retries for about half
a minute before its message box. Failed updates and downloads are in the log.
`.github/workflows/mac-update.yml` updates a released version on a real Mac with
a made-up Server that answers or does not; run it on a prerelease before
promoting it.

## 2026-12-23: Tests that could not fail

Branch `claude/honest-tests`; test code, CI and CONTRIBUTING only. The owner
asked that every test test the right thing. Found by a scan and by reading:
- `the_settings_button_says_it_closes_settings` and
  `a_second_click_on_the_settings_button_closes_settings` left out the gear on a
  Mac because "the macOS header has no settings button". The rail has had one
  since it was added. Both now use it in both layouts.
- `every_setting_of_the_long_page_is_in_exactly_one_pane_and_fits` replaced its
  first list of problems before reading it. No problem was hidden.
- `long_message_source_names_wrap_in_a_narrow_dialog` asserted nothing itself,
  and gave the long sender name to a message the dialog does not show.
- `an_mp4_made_by_ffmpeg_decodes_in_process` passed without ffmpeg. It is now
  `an_mp4_decodes_in_process_and_keeps_its_timing`, on the clip in the tree.
- `unconfigured_local_runtime_is_explained_in_settings` never ran on a platform
  with an engine to download. Each platform now checks its own half.
- `widths_probe` only printed. Removed.
`.github/scripts/check-tests.py` (policy job) refuses these patterns. It reads
text: a test can still assert the wrong thing.

## 2026-12-23: Version 26.12.7

Carries #789 (Needs me in the chat menu), #790 (a sender's colour), #791
(Option+7) and #792 (a Mac update survives a Server that does not answer).
The build is a prerelease until "Whole Mac update" (`mac-update.yml`, 26.12.6
to 26.12.7) passes both its cases; only then is it promoted.

## 2026-12-23: Option+7 on a Finnish keyboard

Branch `claude/option-seven`. Owner's report: Option+7 in the reaction bar typed
`|` instead of opening the picker, while Option+1 to 6 worked. egui names a key
by the symbol it types when that symbol has a key of its own (`|`, brackets) and
by its place otherwise. `keys::digit_key` reads the digit from the key's place;
the reaction bar, the network digits and the filter digits use it. Presses in
tests had no `physical_key`, so the difference did not show.

## 2026-12-23: Cmd+R answers the open thread

Owner report: with the thread view open, Cmd+R quoted someone whose message is
not in the thread. `latest_incoming_action` (keys.rs) and `incoming_reply`
(merged.rs) looked at the whole chat; only a plain send (`default_reply`) knew
the thread. Now both ask `reply_threads::open_replies` first: the thread's
newest incoming message, or its newest one when all are the user's own. A
keyboard cursor outside the thread is ignored. `menu_actions` takes the
context for the Chat menu's reply command. The pointed-at message
(`reply_to_highlight`) still comes first. Cmd+L is unchanged and not checked
for the same fault.

## 2026-12-23: A sender has one colour, on the name

Branch `claude/one-sender-colour`. The owner agreed to drop the sender-coloured
line under every bubble (#683) as long as the colour shows somewhere: it is on
the name in groups, and on the picture when there is no photo. The line itself
stays, in the theme's shadow colour, with the same place and size. The name no
longer changes colour from run to run (`sender_streak_hues` is gone): it uses
`util::hue`, as the picture does. Neighbouring speakers can now have similar
hues; the name and the picture still part them. `Palette::sender` changes the
lightness until the name reads at 4.5:1 on a received bubble; 160 of 360 hues
did not in the light theme.

## 2026-12-23: Needs me in the chat menu

Branch `claude/chat-needs-me`, on top of `claude/bump-26.12.6`. Owner's request: the chat menu
marks the chat's latest message, so the earlier rule that the chat menu sets no mark
is gone. `Action::SetNeedsMe` replaces `ToggleDealLater`; "Clear Needs me" clears the
marks of the chat's messages and the older chat-level ones, across linked chats. When
the latest message is not loaded, `Command::LoadLatest` asks for the newest page without
making the chat the open one, and the mark is set when it arrives.

## 2026-12-23: Version 26.12.6

Branch `claude/bump-26.12.6` from main 49ce52b, with #786,
#787 and #788 merged in; it is merged after them. Ran
`.github/scripts/bump-version.py`: Cargo.toml and the Cargo.lock `solmu` entry go
from 26.12.5 to 26.12.6, and the notes of all five changes since move under it. No other
code change.

## 2026-12-23: The clock beside a reaction stays below the bubble

Branch `claude/clock-below-bubble`. Owner's screenshot: the clock of a received
message with a reaction was drawn over the bubble's bottom edge. #559 centred it
on the chips, which ride that edge. It is still beside them, but as far below the
bubble as without a reaction (`group_footer_rect`).

## 2026-12-23: Dialogs cover the message outline and the reaction bar

Branch `claude/modal-over-hover`. Owner's screenshot: with the update dialog
open, pointing at a message drew its outline over the dialog. Both the outline
and the bar are on a foreground layer, and nothing asked whether a dialog was
open. `conversation::messages_covered` does now, and drops the target.

## 2026-12-23: A Mac update that started is kept

Branch `claude/mac-update-receipt`. The owner's update from 26.12.4 to 26.12.5
was undone after a minute: "The receipt belongs to a different installation".
fastframe-update's helper names the bundle's `CFBundleExecutable` (`solmu`, the
launcher) in the job and accepts the answer only from that program, but the
window is in `solmu-client`. So no Mac update could be kept. `updates::acknowledge`
now names the client in the job first, when both are in the same folder. The new
version does this, so 26.12.4 and 26.12.5 can update to it.

The helper also restarts the restored version's client without its launcher, so
it stayed offline. A client started with `--update-error` now becomes the
launcher. That helps from the next version on: the restored version runs it.

Tests: `src/updates.rs`, and `tests/mac_update_receipt.rs`, which runs the real
answer from a bundle on macOS. Not covered: a whole update on a Mac.

## 2026-12-23: The still-transcript test waits for its pictures

Branch `claude/still-transcript-test`, test code only.
`demo::select_bounce_tests::selecting_leaves_the_transcript_still` failed now and
then on a busy machine (last on #783's macOS job). Pictures are decoded on other
threads and ask for a frame when done; the test drew a fixed number of frames and
took a late picture for a restless view. It now waits until egui has no pending
images. With each decode slowed by 60, 150 or 400 ms the old test failed every
time, and the new one passed at 60 and 400 ms.

## 2026-12-23: Reduce transparency

Branch `claude/reduce-transparency`. macOS's Reduce transparency (System
Settings, Accessibility, Display) makes every surface solid. The window reads it
each frame into `App::reduce_transparency`, and it reaches drawing as
`Palette::solid`, so tests set it without a system. `Palette::see_through` is the
one place that gives a surface its opacity: use it, not `gamma_multiply`, for
anything that lies over other content. The bar keeps its grey rather than
Selkeä's `surface-raised`, which is the colour of a light theme's incoming
bubble. `--demo-page messages,reduce-transparency` shows it. Not covered: the
dark discs of playback controls over pictures, and the same setting on Windows.

## 2026-12-23: The scheduler waits for a request that comes late

Branch `claude/scheduler-late-request`. `tests/scheduler_http.rs` failed now and
then on macOS with a broken pipe (last on #778). Not a flaky test: on macOS an
accepted connection inherits the listener's non-blocking mode, so
`solmu-scheduler` answered 400 and hung up when the request was not there yet.
A message could then not be scheduled. The connection is set to blocking, with
the 5 s read timeout it already had. Linux does not inherit the mode, so the
test is red on macOS only.

## 2026-12-23: Version 26.12.5

Branch `claude/bump-26.12.5` from main 09f5c21 with #778, #779 and #780 merged
in, so its checks cover them together; it is merged after them. Added their
three CHANGELOG notes and ran `.github/scripts/bump-version.py`: Cargo.toml and
the Cargo.lock `solmu` entry go from 26.12.4 to 26.12.5. No other code change.

## 2026-12-22: A long history error no longer hides the own messages

Branch `claude/partial-timeline-line` from main 7b12e90. Owner report: the
yellow "Partial timeline..." line of a linked chat ran past the window, and the
own bubbles disappeared. The line sat in a `ui.horizontal`, which does not
wrap, so it widened the column and the transcript right-aligned to that width.
It now wraps, reads "Some {source} messages could not be loaded." with Retry,
and uses the palette's warning colour. The backend's reason goes to the log
instead (`Event::BeeperHistoryState` in `src/app.rs`). Demo page
`linked-history-error` shows it. Tests, red on main first:
`demo::tests::a_long_history_error_keeps_the_own_messages_in_view` and
`linked_header_copy_tests::a_history_error_names_the_network_and_nothing_internal`.

## 2026-12-22: m4a recordings with their index at the end play

Branch `claude/m4a-playback` from main 7b12e90. Owner report: an audio file
sent from an Android phone fails with "The format of the data has not been
recognized." `rodio::Decoder::new` does not know the file's length, and
symphonia's MP4 reader then cannot reach a `moov` box after `mdat`, where phone
recorders put it. `audio::decoder` opens files with `Decoder::try_from(File)`,
for playback and transcription. Test (red first):
`audio::tests::an_m4a_with_its_index_at_the_end_is_decoded`, with the synthetic
fixture `tests/fixtures/audio/synthetic-tone-aac.b64`. The owner's own file was
not examined, only its extension. Still unsupported: AMR, FLAC, WebM audio.

## 2026-12-22: One row of reactions on the message

Branch `claude/reaction-bar` from #773. The owner chose it from
sketches: the 3x3 grid beside the bubble and the ⌘T dock above the composer were
two menus for one thing. Behaviour: `docs/reaction-bar.md`.
- `hover_actions::Geometry::place` and `Rest` replace `beside_pointer`,
  `OpenIntent`, `EntryAnchor` and the safe triangle: the bar overlaps its
  message, so there is no gap to cross.
- `HoverSnapshot` exists from the first movement over a message (`open` false,
  grey outline), so ⌘R and ⌘T have a target before the bar opens. `keyed` marks
  a bar opened by ⌘T.
- `message_key_menu` is Quick Replies only. `react` opens the bar on the
  outlined message, else `request_reaction_bar` waits for the newest incoming
  one to be in view.
- `glass::pane` blurs within rounded corners. The headless tests have no GL, so
  only screenshots cover the blur.
- Tests pushed first on their own: `src/demo/reaction_bar_tests.rs`.

## 2026-12-22: One mark per thread message, dimming on demand

Branch `claude/thread-marks` from main 7b12e90, PR #773. The owner picked this
from sketches: the hover lines, stubs and chain icons made the chat restless.
- `conversation::thread_mark` draws one `Icon::Link` beside each bubble of a
  loaded thread (`reply_tail::mark_beside`), or on an album picture's own tile
  (`mark_on_picture`). It replaces `quote_chip` and `source_reply_chip`; the
  rect key is `thread-mark`, the widget id is still `chain-open-thread`.
- `reply_threads::on_mark` lights the whole thread (`reply_graph::connected`)
  after 150 ms, at once by keyboard focus; `bubble` paints messages outside it
  at `DIMMED` (45 %). A bubble repainted under the next one of its run keeps
  its own opacity (`JoinedBackdrop::opacity`).
- The mark's target is 40 x 33 pt from the bubble's edge (`reply_tail`), larger
  than the 28 pt that shows; 26 pt was hard to hit (owner). Bubbles of a run are
  a point apart, so it cannot be taller. 36 pt in a picture's corner.
- The 3x3 quick actions opened over the place of the mark; they now open
  outside it.
- Removed: `src/reply_router.rs`, all line, stub and slot code, the 48 pt above
  replies and the 132 pt floor of album rows with replies. Their tests went
  with them (connector, stub, line-clip, line-scroll and chain-tooltip place
  tests), including #772's. Tests that still describe behaviour were kept and
  read the new mark. `test-ci-scope.py` uses `message_info.rs` as its example
  of a module with few scenes, because the router was the old one.
- New tests: `src/demo/thread_mark_tests.rs`, pushed first on their own.
- `a_lone_name_centres_on_the_avatar` empties its chat: the shorter transcript
  put an emoji message behind the Messages header, and the test counted it.
- Seen, not fixed: `selecting_leaves_the_transcript_still` fails now and then
  on a loaded machine ("frame 7 asked to be drawn again at once"). Eight copies
  at a time on four cores: 17 of 80 without this change, 12 of 80 with it.
- Lines on demand (owner, after trying the sketch): a lit thread also draws a
  line from each original's mark to its replies' (`ui/thread_lines.rs`).
  `reply_threads::reserve_lines` keeps a shape slot under the bubbles before
  the first row; `finish` fills it from the marks and bubbles of this pass. The
  thread's own bubbles hide a line; under a dimmed one it is a blurred strip (a
  mesh). It takes the first of three ways round that crosses neither message:
  down then across, across then down, or a turn 4 pt above the reply. The last
  one makes it work in a narrow window. This is not the old routed-line code.
  Three demo tests pushed first on their own.
- Decided next, in a PR of its own: one row of six reactions on the bubble's
  top edge replaces the 3x3 grid, and ⌘T opens the same row.

## 2026-12-22: Choose the app for WhatsApp links in Settings (#578)

Branch `claude/whatsapp-link-handler` from main 672e3b3.
- New `src/link_handler.rs`: the state rules are plain Rust with tests; the
  macOS half asks `NSWorkspace` on a thread of its own. `block2` was already in
  the tree; it is now a direct macOS dependency for the completion handler.
- The row is `whatsapp_links` in `src/ui/settings.rs`; the app reads the state
  each time Settings opens (`tick_link_handler`), never at launch.
- After a change Solmu reads the state back instead of trusting the answer, so
  a declined question needs no special case.
- The issue asked to point to macOS when the old app is gone. macOS has no
  setting for this, so the row says that the app is gone and has no button.
- Demo flags `links-elsewhere`, `links-here` and `links-stuck` show the row.
- Not checked: the real question and change, which need a Mac
  (`docs/whatsapp-handoff.md`).

## 2026-12-22: A fading reply line ends in its chain icon

Branch `claude/chain-icon-quick-menu` from main 499c332, PR #772. Owner
report: no chain icon when the 3x3 quick actions are open. The menu was not
the cause; the same hover on the bubble opens both. With the original in
view, `reply_threads::finish` painted the line, the icon and the piece down
to the bubble. With it out of view or not loaded, the line that fades out at
the edge hid the resting stub but painted neither, except when the pointer
was on the icon itself. Both cases now use `paint_reply_end`, and a short
piece joins the fading line to the icon. Test (red on main first):
`demo::tests::a_fading_line_from_a_hovered_bubble_ends_in_its_chain_icon`.
Owner is also weighing a calmer hover (quick actions on request, fewer
resting stubs); nothing of that is decided or changed here.

## 2026-12-22: Timed reads have a thread of their own (#581, S3)

Branch `claude/background-polls` from main 672e3b3. The open chat's poll, the
chat list and the receipts were read on the thread that sends, so one slow
answer held up every message. They now run on `beeper-polls`
(`src/backend/beeper/polls.rs`), which the control loop tells what is open and
watched. The longest overdue read goes first. A chat list or poll read while
something was being changed is stale: `Api::settled` reads it again, three
times at most, rather than show the old state over the new one. Sends keep
their order. Not measured on a real account. Tests, red on main first:
`backend::beeper::history_lane::a_slow_*` and `a_chat_list_from_before_*`.

## 2026-12-20: Version 26.12.4

Branch `claude/bump-26.12.4` from main 1ca0603. Ran
`.github/scripts/bump-version.py`: Cargo.toml and the Cargo.lock `solmu`
entry go from 26.12.3 to 26.12.4, and the Unreleased note (Check for updates
by hand, #770) moves under `## 26.12.4`. No code change. After merge the
owner's build makes the `v26.12.4` prerelease. 26.12.3 was promoted to the
latest release on 2026-12-20 (`promote.yml`, `since=26.11.18`).

## 2026-12-22: A burst of events is spread over frames (#581, S2)

Branch `claude/ui-event-budget` from main 672e3b3. `App::handle_events` applied
every queued event in one frame. A frame now takes `backend::FRAME_ROWS` rows
(400), or a sixteenth of a longer queue; the rest waits in `Backend::backlog`,
in order, and asks for the next frame. Rows are counted (`Event::weight`), not
timed, so tests are the same everywhere. An event is never split and at least
one is applied. The account on screen goes first. A hidden window takes
everything at once, and shutdown empties the backlog. Not measured on a real
account. Tests, red on main first: `demo::event_budget_tests`.

## 2026-12-20: Check for updates by hand

Branch `claude/check-updates-now` from main 62955d9, PR #770 (owner request).
- `Action::CheckForUpdates` asks the backend now (even with the daily check
  off) and remembers the user asked (`App::update_check_asked`). The backend
  now answers every check: `Event::UpdateCheckDone(None)` when nothing is
  newer, `Some(error)` when the check failed. Only an asked-for check shows
  "Solmu is up to date." or "Could not check for updates."; one that finds a
  release opens the update dialog. The daily check stays quiet.
- Entry points: macOS Solmu menu "Check for Updates…" (`check-for-updates`
  in `MENU_COMMANDS`), the palette command "Check for updates", and a Check
  Now button at the right end of the "Check for updates" checkbox line in
  General (`Control::CheckWith`; on its own line when the column is too
  narrow). It shows "Update to {version}" once a release is known. The
  button shares the checkbox line because General on macOS already ends at
  768 of 780 px; a row of its own would push Proxy and Storage off-screen.
- Tests: `src/app/update_check_tests.rs`,
  `update_command_tests::a_check_reports_the_newest_release_and_a_failure`
  (replaces the "stays quiet" test), and
  `settings_panes_tests::general_has_a_check_now_button_under_updates`.

## 2026-12-22: Pictures are decoded on a few threads (#581, S4)

Branch `claude/picture-decode-pool` from main 0fc01f5. egui's loader starts a
thread for each picture at once. `picture_loader::PictureLoader` is asked before
it and decodes with the same `egui_extras` code on half the cores, one to four.
The newest request goes first, a forgotten one is not decoded, and the threads
end when nothing waits. Animations and SVG stay with their own loaders. JSON is
already mapped on the lanes of S3 and the bounded history workers, so it needs
no pool. Plain threads instead of `spawn_blocking`: the loader runs without a
tokio runtime. Tests, red with a thread for each picture first:
`picture_loader::tests`.

## 2026-12-20: Version 26.12.3

Branch `claude/bump-26.12.3` from main 5883fbe. Added the missing CHANGELOG
note for #768 (settings text fields centred, Accounts as a list with the
chosen account's choices) under Unreleased, then ran
`.github/scripts/bump-version.py`: Cargo.toml and the Cargo.lock `solmu`
entry go from 26.12.2 to 26.12.3 and the note moves under `## 26.12.3`.
After merge the owner's build makes the `v26.12.3` prerelease.

## 2026-12-20: Settings text fields centred, Accounts pane fits

Branch `claude/settings-fields-fit` from main a38691f, PR #768. Owner
reports on 26.12.2: the voice-note fields showed their value at the top of
the field, and the Accounts table ran past the column and stretched long
account names letter by letter.
- `settings_grid::text` centres the value vertically (it is 32 px tall
  through `add_sized`; egui drew the value at the top).
- The Accounts table is now a list of accounts (network, then account name,
  wrapping on plain lines) with the chosen account's choices beside it on a
  small Forms grid (under it below `grid::NARROW`). Same strings, same
  per-account settings; the chosen account lives in egui temp memory.
- Demo page `voice-server` fills in a server address and spoken language.
- Tests: `settings_grid::tests::a_text_field_centres_its_value_vertically`,
  `settings_panes_tests::the_accounts_pane_fits_its_column_with_a_long_account_name`
  (both red on main first). Noted, not changed:
  `every_setting_of_the_long_page_is_in_exactly_one_pane_and_fits` shadows
  its first `problems` list, so its first scrolling check never asserts.

## 2026-12-19: Version 26.12.2

Branch `claude/bump-26.12.2` from main 4ab9d8a. Ran
`.github/scripts/bump-version.py`: Cargo.toml and the Cargo.lock `solmu`
entry go from 26.12.1 to 26.12.2, and CHANGELOG `## Unreleased` (the
Settings panes, #766) moves under `## 26.12.2`. No code change. After merge
the owner's build makes the `v26.12.2` prerelease.

Also noted: #765's log entry said "No code change", but that PR also fixed
`test_the_real_tree_bumps_as_a_version_only_change` in
`.github/scripts/test-release-scripts.py` to add a note under Unreleased in
its copy (the real Unreleased is empty right after a bump).

## 2026-12-19: Settings in seven panes (Selkeä)

Branch `claude/settings-panes` from main 25a1ba5, PR #766. Settings stays a
page in the main window (owner decision: no separate window; the existing
Ctrl/⌘+, , the sidebar button and the back arrow still open and close it).
- One pane at a time under a toolbar: General, Appearance, Chats,
  Notifications, Privacy, Accounts, Advanced (`theme::Icon` Settings, Sun,
  MessageCircle, Bell, Shield, Users and a new `SlidersHorizontal`, added as
  Solmu's own Lucide asset because fastframe-icons 0.15.2 has no
  sliders-horizontal). The title is the pane name. The pane is persisted
  (`Settings::settings_pane`, JSON `settings_pane`), Ctrl/⌘+1–7 choose a
  pane, ←/→ move along the focused toolbar; the buttons are AccessKit tabs.
- Rows use the Forms grid (`src/ui/settings_grid.rs`): right-aligned 200 px
  label column, field column, help under the field; on/off settings are
  checkboxes; groups split by a thin rule. Narrow windows put the label above.
- "Beeper view" is gone: Incognito → Privacy; compact list, previews, unread
  counts, network labels → Appearance > Chat list; its notify rows →
  Notifications; Debug mode → Advanced > Troubleshooting. Files → General;
  Local AI, Try it, media tools and voice notes → Advanced. Account privacy
  and Translation set-up open as dialogs (`Dialog::AccountPrivacy`,
  `Dialog::Translation`). Per-account chat backgrounds are a column of the
  Accounts table. Storage bars became one "Storage used" row with a
  breakdown.
- About left Settings: the command palette has "About Solmu"; the macOS app
  menu already had About.
- Search covers every pane: a pane name opens it, otherwise the first pane
  with a match opens and matching rows are marked; no match says
  "No setting matches “…”.".
- Demo: `--demo-page settings-pane=<name>`; tours updated (Ctrl+2 instead of
  scrolling to Appearance).
Tests: `src/demo/settings_panes_tests.rs` (six tests, committed first; red on
their own assertions at 3b5f17e, jobs 155792356739 ubuntu and 155792356658
macOS), plus updated `ui::settings`, `settings_grid`, palette and tour tests.
Local: fmt, clippy (both), `cargo test --lib --all-features` 3378 passed, doc.
First CI run (b8382c6): macOS failed the fit test; General and Privacy were
taller there (App Nap, Touch ID, long temp paths), so Storage used and Locked
chats needed scrolling. Fixed by the sketch's shorter Privacy copy, a shorter
App Nap, Touch ID and Lock after help, the proxy and folders in one group
(as in the sketch), a one-line storage breakdown and paths kept to one line
(shortened in the middle). The fit test now checks every painted text of a
pane, help included. Measured on Linux with the macOS rows forced on.
Unverified: macOS by eye (⌘ shortcuts, VoiceOver reading the tabs as tabs);
↓/↑ stepping through search matches is not implemented; PO catalogs not
regenerated (maintainer does that on main).

## 2026-12-18: Version 26.12.1 (first build on the new channels)

Branch `claude/bump-26.12.1` from main 3ed6744. Ran
`.github/scripts/bump-version.py` (next version from origin's tags: 26.12.1):
Cargo.toml and the Cargo.lock `solmu` entry go from 26.11.18 to 26.12.1, and
CHANGELOG `## Unreleased` moves under `## 26.12.1`. No code change. After
merge the owner dispatches release.yml on main for the first `v26.12.1`
prerelease; promotion (`since=26.11.18`) waits for the owner.

## 2026-12-18: Builds and promoted releases (update channels, part B)

Branch `claude/build-release-channels` from main 02a3167 (part A, #763).
Owner decisions: CalVer `YY.M.N` with N bumped by every DMG build; builds
are public prereleases `v<ver>` without checksums; only promoted releases
reach installed apps (fastframe-update reads `releases/latest`); macOS arm64
only; one signing key.
- `.github/scripts/bump-version.py`: next N from origin's `v<YY.M>.*` tags
  (UTC) and the Cargo version, sets Cargo.toml and the Cargo.lock `solmu`
  entry offline, moves CHANGELOG `## Unreleased` under `## <ver>`, refuses an
  empty Unreleased. Run on a branch, merged as a normal PR (no workflow
  pushes to main). `.github/scripts/release-notes.py`: a version's section,
  the sections since a previous version, and the previous/newer promoted tag.
  Tests: `.github/scripts/test-release-scripts.py` (added to CI's selection
  tests step).
- release.yml: workflow_dispatch on main only. A `version` job fails if tag
  `v<ver>` exists; the DMG is `solmu-v<ver>-macos-<arch>.dmg` with no
  `-manual`/`-alpha` suffix; the macOS job checks `solmu --version`, attests,
  and publishes a non-draft prerelease `v<ver>` at the built sha with
  `make_latest: false`. Removed: the `push: tags: v*` trigger and the
  Linux/Windows/Flatpak/publish jobs it ran (a hand-pushed tag would have
  rebuilt over a build and signed a latest release around promotion), and the
  `manual-macos` draft drop.
- `.github/workflows/promote.yml`: dispatched on the tag, environment
  `release-signing`. Checks the tag/Cargo version/main/prerelease/DMG,
  `gh attestation verify` (repo, release.yml, refs/heads/main, tag sha),
  refuses a build older than the latest release, builds notes since the
  previous promoted release (input `since` overrides; the first promotion
  needs it, the last full `v*` release is v0.24.0), signs with sign-release
  at the same native-packages pin, uploads checksums first, then PATCHes
  `prerelease=false`, `make_latest=true` and checks `releases/latest`.
- What's New: an upgrade with no newer CHANGELOG section is acknowledged
  without opening the dialog (`whatsnew::on_launch`), so old notes never show
  as new; the dialog uses `whatsnew::shown`. CHANGELOG scheme text and the
  whatsnew test say N counts builds.
- Docs: packaging/UPDATE_SIGNING.md "Builds and releases", PACKAGING.md,
  README install text. No version bump here; the first bump PR (26.12.1)
  follows the merge.
- Not verifiable without a real run: softprops creating the tag and
  prerelease, `solmu --version` on the runner, `gh attestation verify` flags
  against a real attestation, the `release-signing` deployment on a tag
  dispatch, asset upload/PATCH, and the updater picking the promoted release.

## 2026-12-18: Check Solmu's own releases for updates (part A)

Branch `claude/updater-solmu-releases` from main e54332a.
- The four update commands (CheckForUpdates, InspectUpdate, DownloadUpdate,
  InstallUpdate) had no handler since the WhatsApp worker was deleted in
  07e7d8b: the Beeper loop dropped them in its catch-all. Ported from
  `07e7d8b^:src/backend/worker.rs` into the new `src/backend/update_commands.rs`,
  called from src/backend/beeper.rs. A module of its own because the portable
  harness (`check_adapter.py`) stages beeper.rs but has no updater or anyhow:
  `harness/src/backend/update_commands.rs` stubs it (ignores the commands).
  The Beeper worker has no tokio runtime, so each
  command runs on its own `std::thread` instead of `spawn_blocking`. Also
  answered while Beeper is unreachable (both waiting loops), since updates
  come from GitHub. Tests in `update_commands::update_command_tests` use a stub
  `Transport` (no network).
- src/updates.rs: `ollisulopuisto/solmu`, slug `solmu`, legacy names
  `zapfast`/`fastsapp`, bundle id `fi.sulopuisto.fast-beeper`, executables
  `solmu`/`solmu-client`, `MacTarget::Arm64Only`, the owner's new publisher
  key, no additional keys. `assets/update-public-key-next.hex` (ZapFast's
  next key) deleted.
- BeeperLauncher.swift answers `--version` first by running
  `solmu-client --version` with inherited stdout (fastframe-update checks a
  downloaded bundle's CFBundleExecutable this way). Not compiled here (no
  Swift on Linux). verify.sh only inspects signatures and architectures and
  runs no binary, so no `--version` check was added there.
- release.yml signing uses `secrets.SOLMU_UPDATE_SIGNING_KEY` throughout.
- Left for the release-channel PR: release.yml publishing
  `solmu-v<version>-macos-arm64.dmg` with a signed `checksums.txt`, and an
  end-to-end update on a Mac.

## 2026-12-17: Finish the deletion sweep (PR #762, supersedes #758)

Branch `claude/deletion-sweep-rest` from main b6b74b5, with #758's head
50a30af merged in (merge commit; #758's own branch untouched). #758's
description lists 63 deletions and 5 modified files; its head had 35
deletions (19 harness copies, `REPAIR-1105.md`, `.ui-batch-notes.md`,
`assets/networks/`).
- Added here: `repair-1105-backup/` and `zapfast-repair-1105/` (27 files),
  and `harness/src/text_replace.rs`, the 20th stale harness copy:
  `check_adapter.py` lists `text_replace.rs` in `LIVE_MODULES` and
  overwrites it from `src/` at staging.
- Dead functions removed: `App::send_files` (src/app.rs), `recording_path`
  (src/audio.rs, with its now-unused `PathBuf` import), `action_row`
  (src/ui/chats.rs), `has_messages`, `status_label`, `chat_of`
  (src/ui/conversation.rs). `git grep -w` over the whole repo found each
  name only at its definition (the `send_files` local in conversation.rs is
  a different binding); `chat_of_argument` and `send_files_through_stub`
  are different functions and stay.
- No live code path changes. Excluded as in #758: `harness/assets/i18n/`,
  demo, tests, POT/PO.

## 2026-12-17: Selecting messages leaves the transcript still (PR #761)

Selkeä, branch `claude/select-mode-stable-layout`, based on main 10fc68b.
Owner: "after selecting messages, the screen starts bouncing around,
redrawing bubbles often and shifting their location back and forth".
- Cause: `bubble_frame` (src/ui/conversation.rs) registers the bubble's
  click target early from the rect it had the frame before, and while
  selecting it returned that early response as is, so the row was laid out
  from last frame's bubble rect. A row with reactions placed its reaction
  block from `body.rect.bottom()` and reserved the overhang past the cursor,
  so its height changed by however far the row had just moved; that moved
  the rows again, the measured transcript height changed every frame and
  `request_repaint` kept the loop going. In the demo it is `ada-photo`
  (reactions) far above the viewport that bounces, which moves every row.
  Outside selection the returned response was `inner.union(early)`, with the
  same stale part, but stationary rows hid it.
- Fix: `this_frame` sets the returned response's rect to this frame's
  layout rect on both paths; the check box reads `response.rect` instead of
  the "rect" temp it used as a workaround.
- Tests first in `demo::select_bounce_tests` (demo feature): ten frames
  with no input in selection mode, light and dark, card selected or none,
  pointer gone / over the last bubble / off it: bubble rects and the run's
  painted clocks identical frame to frame, the card keeps its clock, and
  no immediate repaint in the last frames. A control runs the same frames
  without a selection (layout only: the focused composer's cursor blinks).
  Red on a90db37: Ubuntu 154383639618, macOS 154417466132 (rerun after
  the scheduler_http flake), each on its own assertion only.
- `the_separate_send_dialog_sends_with_an_accent_button` now renders a few
  more frames before reading the Send button's fill: its frames give egui no
  time, so its dialog fade only finished thanks to the extra passes the
  moving transcript caused (alpha 0xFD without them).
- Demo page `select-card` (DEMO.md, `every_surface_lays_out`): three sent
  messages ending in a tall card, the card selected.
- Not verified: the owner's missing clock line under the card is taken to be
  the same bounce (the card's footer pushed under the selection bar on
  alternate frames), not reproduced as such; the small overlay on the
  bar's right side in the owner's shot (likely macOS) was not looked at.
  The card shows no check box although selected (Interactive content is not
  `can_select`); unchanged. Captures: Linux Xvfb, 2x, demo content; the
  before pair is two runs 40 ms apart, not consecutive frames. POT/PO
  untouched. No merge without owner yes.
## 2026-12-17: Search's notes are worded by the app; the page limit is quiet (PR #760)

Selkeä, branch `claude/search-strings-gettext`, based on main 10fc68b
(includes #759). Follow-ups from #759.
- Before: the Beeper worker (`src/backend/beeper.rs`, `emit_message_search`
  and `emit_chat_search`) sent English sentences: "Message search
  unavailable: {error}" and "Showing the first 50 pages. Narrow the search
  (or choose a day) for older matches.". The chat list drew either one at
  the top in the warning colour. The results' headings Chats, Messages and
  Contacts and the empty state ("No results", "Message search failed", "Try
  another name, number, or message text.") were not gettext calls.
- Now: the worker sends `backend::SearchStop` (`PageLimit` or `Failed`),
  like #756's `Refusal`, and logs the failure's detail with `log::warn!`
  (the user cannot act on it). `BeeperSearchState.error` and
  `App::beeper_search_state` carry the typed value; `src/ui/chats.rs` words
  it. A failure stays at the top in the warning colour: "Message search is
  not available right now." The page limit is a line in
  `palette.secondary` at the end of the Messages section, where the Load
  more link sits (`page_limit`): "Older messages were not searched. Narrow
  the search to find them." With no hit at the limit, the Messages section
  still shows with that line instead of the "Message search failed" empty
  state. The in-chat search (`BeeperChatSearchError`) gets its words from
  the app's event handler via gettext ("…Narrow the search or pick a day to
  find them." for its limit); its presentation in `src/ui/pane.rs` is not
  changed. Headings and the empty state go through gettext; "Chats" reuses
  the catalogued msgid, the others are new. POT/PO untouched.
- Demo page `search-more-limit` (and `,light`), added to
  `every_surface_lays_out`. `examples/search_state_checks.rs` sends the
  typed reason.
- Tests (`src/demo/search_more_tests.rs`, demo-gated): limit draws no
  warning-coloured text, is secondary-coloured and last in Messages (both
  themes); limit with no hits is not a failure; failure is warning-coloured
  with the app's words and still retries (both themes); in Portuguese the
  Chats heading reads "Conversas"; every heading and note is a literal in a
  gettext call (a small extractor over chats.rs, app.rs and pane.rs, reading
  the first literal after the locale argument as xgettext does). The worker
  test for a failed search now matches `SearchStop::Failed`.
- Not verified: translations of the new msgids (none until the maintainer
  regenerates catalogs); the in-chat limit line's look; macOS by eye.
  Captures: Linux Xvfb, 2x, demo content; before = main plus the demo page.

## 2026-12-17: Search's Load more is a quiet link at the end of the messages (PR #759)

Selkeä, branch `claude/search-load-more-quiet`, based on main 4d10833.
Owner: "the yellow message is inelegant, we need not see it like that."
- Before: while Beeper message search had more pages, `results` in
  `src/ui/chats.rs` drew a warning-coloured sentence ("More message results
  are available. Load more to search older matches.") and a framed "Load
  more message results" button above the Chats section; neither through
  gettext.
- Now: no sentence. `load_more_messages` draws one frameless link in
  `palette.link` (the transcript's "Show more" style), "Load more messages"
  via gettext, as the Messages section's last line, under the hits' text
  (76 pt in). Click queues `Action::SearchMore` as before. With more pages
  and no hit yet, the Messages section shows with only the link instead of
  "No results".
- A failed page keeps its warning-coloured error at the top (an exception);
  its retry moved to the same end-of-messages spot as the same link,
  "Retry loading messages" (gettext).
- No in-flight state: the app does not track a pending global SearchMore,
  and none was added.
- Demo pages `search-more` and `search-more-error` (DEMO.md,
  `every_surface_lays_out`).
- Tests first in `demo::search_more_tests` (gated to the demo feature):
  link last in the Messages section in both themes, no warning-coloured
  text, click queues SearchMore, link with no hits, error + retry, no link
  on the last page. Red on 8f63e40: Ubuntu 154136024933, macOS
  154136024884, only those five on their own assertions. After the red
  run the test helper's Messages band was bounded by row gaps (it took in
  the floating New message button when no Contacts heading followed).
- Not changed: "Saved transcript results are partial…" (already gettext, not
  a paging control); backend error strings ("Message search unavailable:
  …", "Showing the first 50 pages…") are not translated, and the latter is
  drawn as an error though it is a limit. POT/PO untouched.
- Captures: Linux Xvfb, 2x, demo content; before = main plus the demo page
  only. No merge without owner yes.

## 2026-12-16: Forwarding results leave the chat list once nothing needs attention (PR #757)

Selkeä, branch `claude/forward-status-clears`, based on main 1174b33.
- Cause: `forward_status` (src/ui/dialogs.rs) showed "Forwarding results" /
  "View forwarding results" whenever `forward_items` was non-empty, and those
  are only cleared when the next Forward dialog opens, so the entry stayed
  for the rest of the session after any forward.
- Now: "Forwarding in progress" while any item is Waiting, Sending or
  Accepted (`App::forward_in_flight`; Accepted ends Confirmed or Uncertain
  within the worker's 60-s confirmation wait). After that the entry shows
  only if an item is FailedBeforeSend or Uncertain
  (`App::forward_needs_attention`) and the results view has not been drawn
  since the forward settled (`Account::forward_results_seen`, set by
  `forward_results`, cleared by a new forward, a dialog open and both
  retries). All confirmed: nothing; no toast, as the WhatsApp forward path
  has none either. `composed_forward_running` (retry gating) is unchanged.
- Results stay in `forward_items` until the next Forward dialog opens, but
  once the entry is gone the UI has no other way back into the view (it only
  reopens on an account switch if it was open then).
- Demo parts `forward-done` and `forward-failed`: the view closed before the
  forward finished, all confirmed or with a not-sent and an unknown item.
- Tests (demo feature): running/accepted keeps the entry, all confirmed
  hides it, failures stay until seen then go, an unknown-only result stays,
  a retry brings it back and its failure shows again, a failure watched to
  the end in the open view leaves nothing.
- Not verified: Windows/Nix; real Beeper forwards (synthetic items only).

## 2026-12-16: Review fixes for #727 (caption mentions) and #752 (save from the player) (PR #756)

Selkeä, branch `claude/review-fixes-727-752`, based on main 1d196eb.
- Pending caption mentions (#727): the placeholder row of a file or picture
  waiting to send had `mentions: Vec::new()`, so its caption showed
  "@<number>". `dispatch_pending_media` now sets `mention_refs(&mentions)`,
  and the pasted-picture preview (which drew `job.caption` with a bare
  `ui.label`) names mentions through `markup::plain`.
- View-once refusal copy (#727): the Beeper worker no longer words "Not
  sent: view-once is not available in this chat; files kept" itself. It
  emits `SendRefused { Unsent::Files { view_once }, Refusal::UnsupportedViewOnce }`
  and `App::send_refused` words it with gettext: "Not sent: view-once is not
  available in this chat." in a Beeper chat (an existing msgid), the old
  one-photo copy elsewhere. Files come back still view-once, as the app's
  own refusal keeps them (before, the backend's path dropped view-once).
- Failed upload and mentions (#727): not a loss in practice. Composer files
  in a Beeper chat always go as `BeeperMedia` jobs (every Beeper chat has
  `backend_origin`/`backend_account`, so `Member::of` is Some), and a failed
  job is retried from `pending_media` with the same job, mentions included
  (guard test). The upload worker's `BeeperFilesUncertain` path does drop
  mentions, but the app never sends it a mentioned `SendFiles`/`SendImage`.
- Upright video seek bar (#752): at 9:16 the track was 0 pt wide (234 and
  181 pt wide videos), and in the 181-pt one the speed chip overlapped the
  time. `video_controls` now keeps the track at least `SEEK_MIN_WIDTH`
  (40 pt): the time drops its total first, then the speed chip steps back
  while at 1x, then the time itself.
- Unplayed video save (#752): a downloaded video that has not played had no
  save button (the bar only shows with a player session). The bubble now
  draws one at its bottom corner (`video_save_button`, 26-pt dark disc as
  the duration chip, "Save as…") until the clip plays; a video still to
  download has none.
- CHANGELOG: blank line inside Unreleased removed; bullets updated.
Tests first: `a_pending_caption_names_the_person_it_mentions`,
`a_downloaded_video_saves_before_it_plays` (demo),
`a_beeper_view_once_refusal_says_it_is_not_available_in_this_chat`,
`view_once_files_are_refused_for_the_app_to_word` (gated to the demo
feature in the red commits so portable stays green, gate removed in the
fix), `an_upright_video_keeps_a_usable_seek_bar`; guard
`retrying_a_failed_captioned_file_keeps_its_mentions`. New demo pages
`video-portrait`, `video-portrait-playing`. Not verified: a real Beeper
server; a pasted view-once picture is still refused by the older
"not supported by the Beeper client" path (`refuse_unsupported_payload`).

## 2026-12-16: Code panel copy: review fixes for #730 (PR #755)

Branch `claude/code-copy-click-fixes` from main 1d196eb. Copied text is
unchanged (#749, #750). In `ui::conversation::code_panel_copy` the click's
waiting copy (double-click delay) now carries the frame that last saw its
block: any new press, a drag start, or the block not being on screen
(scrolled away, chat switched, a skipped frame) drops it, so it can no
longer copy the whole block mid-drag or fire later over the clipboard. A
copy still fires if the pointer leaves a visible panel within the delay.
`markup::code_hint_rect` gives the "Click to copy" spot; the pointer on it
counts as on the panel (`code_panel_at`), so the hint stays while hovered
and a click there copies. `paint_code_hint` keeps the hint and "Copied"
inside the panel width: too narrow a panel shortens the text with an
ellipsis, and painting is clipped to the band. The `code-copy-preview` demo
page adds a one-line own block. Tests first (97c6022, red on main):
`demo::code_copy_tests` drag after a click, press after a click, block
leaves the screen, block scrolled out of view, hint hovered and clicked;
`markup::monospace_tests::the_copy_hint_stays_inside_a_narrow_panel`.
Not verified: the narrow-panel clamp in a capture (an English hint fits the
100 pt minimum panel; it shows with longer translations or very narrow
bubbles), and real-pointer behaviour outside the headless tests.


## 2026-12-16: Save a voice message or video straight from its player (PR #752)

Instinct, branch `feat/media-player-save-icon`, based on main 7d4c9a7. Owner
request: media elements should have a download icon next to the player, so
saving doesn't need the context menu. A downloaded voice message or audio
file keeps a circle download button ("Save as…") at the end of its player
row, after the speed chip, level with the waveform; the video player bar in
a bubble gains a download button between the sound switch and the
fill-the-window button. Both push the message menu's existing
`Action::SaveAttachmentAs`; `attachment_name` now takes `Option<&Content>`
so the bar (which has no Content) reuses it. The full-window viewer already
has the same button in its toolbar, so the bar keeps its layout when
expanded. Tests first: `downloaded_audio_saves_straight_from_the_player`
(demo, button present iff downloaded, inside the bubble at two widths, click
sends `Command::SaveAttachmentAs`) and
`player_save_button_tests::the_video_player_bar_saves_the_clip_without_the_message_menu`
(unit, click drives the action; expanded keeps no duplicate). Not compiled
locally (no Rust toolchain/GUI libraries in this checkout), CI is the
check; red evidence for the test-only commit and demo captures are linked
from the PR when CI finishes. No merge by the author.

## 2026-12-14: A reply and its original in view are joined wherever the list is scrolled (PR #751)

Selkeä, branch `claude/thread-stub-consistency`. Owner report: "the stub
isn't being drawn consistently with connecting lines" (one-to-one chat,
replies both ways; scrolling changed which relations showed a line and
which only stubs). The rule (unchanged): resting stubs always; a line only
while a message is hovered (its body, stub or chain icon, #556/#709), to
its parent and to its loaded replies, when both ends are at least partly
in view; a reply whose parent is out of view or not loaded gets the line
up to the edge that fades out instead. Cause of the inconsistency:
`reply_threads::finish` routed every line in the transcript's viewport,
and `reply_router::route_to_tip` returns no route when either bubble (or
the line's start, 22 pt below the original's top) reaches past it. So an
original partly under the header, or a reply partly under the composer,
left the pair with stubs, and a hovered reply drew the fading line up to
the edge beside an original that was on screen (the owner's long line
down the gutter with an L at its foot). Own originals (`route_down_gutter`,
which only checks its own points) were not affected. Fix: the line is
routed in the transcript's width and as tall as both bubbles and the
chain icon need (`ROUTE_MARGIN` around them), among the bubbles in that
area, and painted clipped to the transcript as before. The tooltip part of
the report: on main the chain tooltip over an incoming reply that starts
right under its icon covers no bubble (27 placements, three window sizes,
icon 4, 60 and 160 pt below the top); the owner's tooltip text ("Open
thread replying to You (Cmd-click ...)") is the pre-#741 one, so that
build predates #741. Tests first: new demo page `reply-threads` and
`src/demo/thread_line_scroll_tests.rs` (`a_pair_in_view_is_joined_wherever_the_list_is_scrolled`,
red on 10 of 34 cases in af02562: jobs 151670275783 (test, ubuntu-latest)
and 151670275757 (test, macos-latest), only that test, on its assertion;
quality 151670275927 green; `the_chain_tooltip_over_an_incoming_reply_covers_no_bubble`,
green on main as a guard). Not verified: macOS by eye; the linked
timeline (same `finish`); a route that leaves the view and comes back is
possible when it is the cheapest, only the part in view shows.

## 2026-12-14: A bridged code block's language stays out of the copied code (PR #749)

Selkeä, branch `claude/code-copy-no-language`. Owner report: clicking a
received code block to copy it pasted the language name (`zsh`) as the
first line. Cause: the WhatsApp bridge sends a fenced block as
`<pre><code>` holding exactly the text between the sender's backticks, so
"```zsh" on the opening line arrives as `<pre><code>zsh\n...\n</code></pre>`.
`plain_rich_text` (`src/backend/beeper.rs`) wrote a bare fence and kept
`zsh` as the first code line; `code_block_details` (#448) only strips a
language on the fence line itself. Now a `<pre><code>` without an explicit
language whose content starts with a lone language token (the
`opens_fence` charset, starting with a letter), has code after it and ends
with a line break (closing fence on its own line) puts the token back on
the fence line: the panel shows it as the label and Copy code copies only
the code. A bare fence (content starts with a line break), a block without
its own closing line, a one-line block, `<pre>` without `<code>` and a
first line that is not a token stay code. Tests first:
`markup::fence_language_regression::a_bridged_fence_language_stays_out_of_the_copied_code`
(HTML to copied block, red on CI on its own assertion) and
`a_bridged_first_word_without_a_fence_label_stays_code`, plus mapper cases
in `backend::beeper::code_language_bridge_tests`. Not verified: a live
Beeper payload (the shape comes from the bridge's source, `<pre><code>%s`
of the text between the backticks); other networks whose `<pre><code>`
starts with a one-word line and ends with a line break would show that
line as the label. Not changed: a bare WhatsApp fence still copies a
leading empty line (`<pre><code>\n...`).

## 2026-12-14: Transcript tooltips open off the bubbles (PR #748)

Selkeä, branch `claude/tooltips-off-bubbles`. After #741 placed the chain
icon's tooltip, the other hover tooltips in the transcript still opened
where egui puts one, under the widget. Audit in demo content (1180x780):
the hover grid's Star button's tooltip lay over the next bubble's text
(`hover-actions`), its Reply button's touched that bubble's edge and its
React button's was clear; a reaction chip's tooltip ("Dorothy Vaughan")
lay over the next bubble's text (`reaction-clearance`, the incoming row's
second chip; the own row's chips were clear); an own source's stub
tooltip ("Open thread · known loaded replies only") was pushed left by the
window edge over its bubble's bottom edge and footer time
(`regular-tail-incoming`; an incoming source's was clear). All three now
use #741's placement: `reply_tail::tooltip_rect`'s picking is split out
as `clear_spot` (first spot inside the viewport clear of every bubble and
of the widget, else the least covered), and `reply_tail::tooltip_beside`
gives other widgets their spots: under the widget where egui puts it (and
shifted), above it, beside it, beside its bubble on the open side, above
and under the bubble. `reply_threads::ChainTip` is now `Tip` with a
`TipPlace` (`Chain` or `Beside`); stub and chip tooltips are deferred to
`finish` like the chain icon's, the grid's are placed at once (the grid is
drawn after every row) and also keep off the grid. Tooltip text now wraps
at egui's tooltip width (a reaction with many names), measured the same
way it is laid out. Copy unchanged. Tests first
(`src/demo/tooltips_off_bubbles_tests.rs`). Not verified: macOS by eye;
linked timeline reaction chips (same code path); first-use hints were
not audited or touched.

## 2026-12-14: A reply's thread line stays inside the transcript (PR #747)

Selkeä, branch `claude/chain-line-into-header`. With a reply at the very
top of the open conversation, hovering its chain icon (or its bubble) drew
the line towards its original up out of the transcript and into the chat
header, between the info button and the "…" button. Cause:
`reply_threads::finish` runs in the conversation pane's `ui`, header
included, not in the scroll area's; it took `ui.clip_rect()` as the edge of
the view and painted with `ui.painter()`. A parent scrolled up under the
header still "intersected" that clip, and the fade-up line to an original
out of view ran to the pane's top. Now each `reply_threads::row` records
its clip rect (the transcript) in the frame, and `finish` routes, tests
and paints every line, the parent-end chain icon and the reply-end pieces
inside it (`viewport`). Resting stubs were already clipped per row.
Tests first (`src/demo/chain_line_clip_tests.rs`, own and incoming reply
scrolled to the top of a 1180x480 window, hover on the chain icon and on
the bubble; no 1.8 pt line piece or chain link may show above the
transcript). `an_unloaded_original_fades_the_line_out_at_the_viewport_edge`
measured the edge as the topmost clip of any shape (the window top), which
encoded the bug; it now expects the transcript's top. A few `demo::tests`
helpers are `pub(super)` for the new module. Not verified: macOS by eye;
the linked (merged) timeline, which calls the same `finish`, is covered
only by the shared code path.

## 2026-12-13: Composer lines up with the message column, nothing cut off (PR #742)

Branch `claude/composer-bubble-align`. Owner report (macOS): the composer's
right edge and an outgoing picture bubble's did not line up, and the bubble
footer and the composer's More and microphone were cut off at the right.
Causes: (1) the transcript kept `MESSAGES_SIDE_MARGIN`/`WHATSAPP_SIDE_MARGIN`
(18) from the chat's edge to a tail's tip, the composer `COMPOSER_MARGIN`
(16), so the field stood 2 pt past every tail on both sides; (2) the chat
list keeps the width it was dragged to (up to 520 + the 52 rail), so near
the narrow threshold the chat could be 48 pt wide: the composer's row ran
past the window, cutting off its right controls, and footers left the
transcript. Picture and text bubbles share the same column and tail room.
Edge chosen: the outermost edge, a tail's tip (a tailless body sits a tail
width inside, as every bubble reserves tail room). Fix: the conversation's
composer keeps `conversation::transcript_side` on the left, right and
bottom (`composer_with_capabilities` takes the margin; the linked timeline
still passes `COMPOSER_MARGIN`); the list gives way down to its minimum so
the chat keeps `ui::CHAT_MIN_WIDTH` (`NARROW_WIDTH - rail::COMPACT -
settings::DEFAULT_SIDEBAR_WIDTH`, 268: what the default layout leaves at
the threshold), via `chats::list_width`; the saved width is untouched and
returns when the window widens. Named the list limits `LIST_MIN_WIDTH` /
`LIST_MAX_WIDTH`. Tests first: `src/demo/composer_align_tests.rs` (3 tests,
WhatsApp dark/light and Messages, 1180/760/620/400 pt, scrolling or not,
default or widest list), red in 0bc4f01 and 5f25a4b on both test legs.
Updated `the_composer_keeps_one_margin_from_the_window_on_three_sides`
(16 -> the transcript margin). Not verified: the owner's exact macOS window
and list width; the linked timeline's composer alignment (unchanged).
Follow-up: the owner's window was about 1000 pt with the list at its
default width (the chat not squeezed), a group chat ending in our large
picture, the old hover tooltip showing; cause (2) does not explain it.
Added `a_group_chat_ending_in_our_picture_keeps_the_composer_in_the_column`
(1000x700, default list, the in-field keys hint in English, German,
Russian and French): it passes on this branch. Not reproduced headless in
either the current code or a pre-#739 build (tooltip shown and wrapping,
macOS preview style, 2x scale, a long group name and 60 members, captioned,
portrait and dimensionless pictures, a window shrunk from 1400-2400 pt to
1000): the composer, the picture's footer and every control stayed inside.
Open: the real system font (tests use Inter), the real chat's state, and
the owner's measurements leave 68 pt of the window unaccounted for.

## 2026-12-13: Opening a capped search result again continues the jump (PR #746)

Branch `claude/resume-capped-search-jump` (ROADMAP "Resume a capped
search-result jump", owner-approved; the entry is removed). A search jump
stops after 400 history pages. Opening the result again reloaded the chat's
newest page, which reset the older-history cursor, so the next jump walked
the same 400 pages and stopped at the same place.
Fix (backend only): `load_until_message` returns a `JumpStop` (the cursor
below the last walked page and that page's message ids) only when the
400-page limit ended the walk; Beeper errors, repeated or missing cursors and
exhausted history return none. The history pool keeps one stop per chat
(`State::stops`), and the next `LoadUntil` for that chat puts the cursor back
when the app's oldest loaded message (`before`, already sent by the app) is
one of the stop page's messages, so the app still holds every page down to
the stop. A trimmed or replaced transcript misses that check and restarts
from the newest page, skipping nothing. A new connection starts a new pool,
so no stop or cursor carries over. Each attempt keeps the 400-page budget.
The app path is unchanged: `OpenMessage` still goes through `open_chat`'s
locked-chat check before any `LoadUntil`. Diagnostic text unchanged: in a
single chat, leaving it trims the transcript, so the copy does not promise a
resume.
Tests (`backend::beeper::history::tests`, driving the history pool against a
stand-in history with the result on page 600): reopen continues from `c400`
without refetching a page; a trimmed transcript restarts from `c0` and a
further open continues; another chat's jump neither takes nor drops the
stop; a new connection restarts and then continues. Red on 38f39ca (tests gated to the native all-features suite, since a red portable adapter job skips the native legs; the first push a8d824c failed only that job, 151283183073): Ubuntu 151285224022, macOS 151285224006.
Green: quality and both test legs on the fix (job ids in PR #746).
Not verified: a real Beeper Desktop history walk; after switching chats a
single chat is trimmed, so the resume applies there only to a retry in the
open chat or a linked person's member.

## 2026-12-13: Incognito chip on the chat header's status line (Selkeä S-21, PR #736)

Branch `claude/selkea-incognito-chip`. First version put a chip for the
Beeper `incognito` setting after the chat list's search field; the owner
moved it. Now: while the open chat's account sends neither read receipts
nor typing (`AccountSettings.send_read_receipts` and `send_typing` both
off; `conversation::incognito`), the chat header's second line shows the
status, then an "Incognito" chip. The account's own settings decide: the
window-wide `Settings.send_read_receipts`/`send_typing` are only the
legacy defaults `AccountSettings::from_legacy` copies into a new account,
and nothing reads them at runtime, so there is no global case to restore.
The chat list's search row is main's again (`ui/chats.rs` unchanged).

Chip (`conversation::incognito_chip`): `medium(11.5)` label (11 on
vibrant), its own opaque fill (`panel` blended with 16% `warning`), label
`warning` moved toward `text` only as far as 4.5:1 on it
(`theme::readable_on`); same fill in every state, hover adds a 1 pt
outline, focus the usual ring. The status line is one row: the status is
elided before the chip (`widgets::rich_text` with the remaining width),
the chip is as tall as the status line, so the header and status keep
their height and place. Registered after the header's info block so it
takes its own clicks. Tooltip "Others don't see when you read their
messages or when you're typing. Click to turn both back on."; accessible
name (button) "Incognito: others don't see … Turn both back on." Click or
Enter sets both account settings on, marks the account's settings dirty
and queues `Action::SettingsChanged`; after Enter focus goes to the
composer. New `Stop::Incognito` before `Stop::ChatSearch`. Demo flag
`incognito` turns both off for the sample account.

Tests (`demo::incognito_chip_tests`, red 0f8df37/8ca29ed): chip after
"online" with both off; none for either on, no chat open, window-wide
defaults alone, or in the search row (search field spans the list again);
tooltip; click and Tab+Enter restore both, queue SettingsChanged, focus on
the composer; label ≥ 4.5:1 at rest, hovered and focused in the 4
built-in themes and the 8 bundled palettes (lowest 4.51:1, Catppuccin
Latte); a long "last seen" status at 400 pt and 1180 pt is elided before
the chip, the chip clears Search and Back, the header and status line
keep height and place.

Round 4 (red d5fb612): no lone ellipsis. `conversation::status_line`
keeps the status whole, or cut short as long as its first word and "…"
fit; otherwise it leaves the status out and the chip starts the line with
no gap. The status then stays in the header block's accessible name
("{name}, {status}") and its tooltip. Tests: at 400 pt "online" and a long
"last seen …" give way to the chip; at 480 pt "last seen …" is shortened
before it. The linked-person header (`ui/merged.rs`) shows the chip after
"N linked chats" by the same rule, for the account that sends from the
chat in focus (`state.destination`, else the representative chat;
`conversation::sending_account`); click restores both. Mixed settings
across linked chats cannot occur: linked chats are Beeper accounts inside
one Solmu account, which holds the receipts and typing settings. Tests:
merged header with the chip, and without it while either is on.

Round 5 (owner: "align the line vertically better"; red 40851f7):
`status_line` laid the second line out in a `ui.horizontal`, which is at
least `interact_size.y` (28 pt) tall with the text centred in it, so the
status or chip rose 6.5 pt in the chat header and the merged header grew
by 5.5 pt. It is now exactly one text line tall. Main's plain (not glass)
header also sat 2 pt above the avatar's centre, for a lone name too: its
column started at the row's top. Both now centre on the avatar. Tests:
name + second line centred within 1 pt of the avatar and buttons, second
line at the same height with status, chip or both (dark and Messages, 1180
and 400 pt), a lone name centred, the linked header's lines unmoved.

Not verified: a long translation of "Incognito" itself
is not elided; macOS native and drawn title bars by eye; screen reader
output. Local test runs used a private target dir (shared-target
fingerprints collide across worktrees). No merge without owner yes.

## 2026-12-13: The chain icon's tooltip opens beside the icon, off the bubbles (PR #741)

Selkeä, branch `claude/thread-link-tooltip`. Hovering a reply's chain icon
showed "Open thread replying to {sender} (Cmd-click to jump to the original
message)" where egui puts a tooltip, below and right of the pointer: over
the reply's text (on an own reply by the right edge it covered the bubble).
Now `conversation::chain_tooltip` shows it with `egui::Tooltip::always_open`
at a place from `reply_tail::tooltip_rect`: beside the icon in the slot above
the reply (left of an own reply's icon, right of an incoming one's), else the
other side, else above the icon, each pushed inside the conversation's
viewport (the rows' clip rect) and kept 4 pt off every bubble laid out so far
this pass (`reply_threads::bubble_rects`, plus the reply itself); when none
is clear, the least covered wins. Same delay and show rules as before
(`Tooltip::should_show_tooltip`); the global tooltip delay is unchanged.
Copy: "Open thread", then a dimmer Small line in the palette's secondary
colour, gettext "Ctrl+click jumps to the original message" through
`keys::label` (macOS "⌘ click jumps to the original message"). The sender
name is gone (the reply line shows who is quoted). "Load original message"
and "Original message not available" are unchanged and use the same
placement. (Round 1 below restores the full accessible name.) Tests
first (ef8f6eb, red on Ubuntu on their own assertions):
`demo::tests::the_chain_icon_tooltip_covers_no_bubble` (own and incoming,
dark and light) and `the_chain_icon_tooltip_names_the_action_then_the_jump`;
`ScrollRoute::placed` is a test-only accessor. Not changed, same egui default placement and
possibly the same problem: the source stub's tooltip at the line's other
end ("Open thread · known loaded replies only"), the hover action pill's
buttons and the reaction chips' name tooltips. Not verified: macOS.

Review round 1 (Muse, comment 7676229149). The tooltip is now placed by
`reply_threads::finish`, after every row is laid out (`defer_chain_tip`;
placed at once where no conversation frame runs `finish`), so rows below
the reply count. New places after the slot and above the icon: beside the
reply on its open side, then under it, for a reply at the top of the
conversation. The size is measured from the lines every time, and the
labels are laid out unwrapped at that width (an open tooltip's area kept
its previous text's width and wrapped "Original message not available"
into two lines). The accessible name is back to the gettext "Open thread
replying to {sender} (Cmd/Ctrl-click to jump to the original message)";
the visible tooltip stays two lines without the sender, and the
unloaded-original test expects that name again. Tests first (1399477, merged
with main as da89827): reply at the very top of the conversation (window
1180x480, scrolled there by the wheel), narrow window (560x900),
Load/Unavailable tooltips, first frame after a text change placed as it
settles, accessible name. The text-change test compares each frame's
tooltip against its own chain icon in the fix commit: the list moves 12 pt
a frame after the transcript completes, which the red commit's absolute
comparison also caught.

## 2026-12-13: Test scripts written without a descriptor in the test process (test only)

Branch `claude/media-tools-timeout-flake`.
`media_tools::executable_checks::rejects_wrong_non_executable_and_hung_files`
failed on Ubuntu for #744 (151207296973):
`verify(&hung, "ffmpeg").unwrap_err().contains("timed out")`. So `verify`
returned an error other than the timeout. Cause: ETXTBSY. The test wrote its
fake executable with `std::fs::write` in the multithreaded test process. A
process spawned by another test thread at that moment inherits the writable
descriptor until its own exec, and executing the script then fails with "Text
file busy (os error 26)". Reproduced by keeping a writable descriptor open in
a child (`sleep 2`) while calling `verify`: same assertion, error "Text file
busy (os error 26)". The app is not at fault: `verify` only runs files the user
picked, and Solmu does not write them (the whisper runtime is unpacked by a
`tar` child). Fix: `media_tools::write_test_script` writes the script through a
child `sh` (`cat > path && chmod 700`), so the test process never holds a
writable descriptor on it. Same pattern, same fix: `proofread/tests.rs` `script`
(fake `punakyna`). `transcriber_engine` tests already use checked-in fixtures
for this reason. Earlier asserts in the same test (`verify(&wrong).is_err()`)
passed even when this went wrong, because any error satisfies them. Not
verified: the race itself on CI (it cannot be injected without the old write
path); the error text on the failed run is not in the log.

## 2026-12-13: history_lane side-by-side test: the stand-in's barrier stays open (test only)

Branch `claude/history-lane-flake`.
`backend::beeper::tests::history_lane::a_linked_persons_chats_load_side_by_side`
failed on macOS for #737 (151027544105) and #743 (151190388988), both with
`answered.iter().any(first_page(ALICE))` and `held_most == 2`. Cause: the
test's stand-in Beeper (`SlowBeeper`). Each held request waited for the live
count `now >= barrier`, then left 20 ms after seeing it. A second request
descheduled for over 20 ms between its `fetch_add` and its first check found
the count back at 1 and waited 8 s, past the test's 3 s window. Reproduced
by sleeping 50 ms after the second request's increment: two of three runs
failed with the CI message. The app is not at fault: both pages were
requested at once (`held_most == 2`), and the first was answered. Fix: wait
on the monotonic `most >= barrier`, so the barrier stays open once
reached; the 20 ms grace sleep goes. With the same injected delay: 10 of 10
pass. One-at-a-time loading still fails the test (the first request then
waits 8 s). Other tests with this pattern: none (the other `SlowBeeper`
users pass `usize::MAX` and wait for `release`; no other test barrier
decrements a shared count). Not verified: the macOS runner's scheduling
itself; that the 20 ms stall is what happened there is inferred from
`held_most == 2` plus the missing second page.

## 2026-12-13: Save as draft kept while an autosave is being written (PR #743)

Branch `claude/send-caret-draft-flake`. Root cause of the intermittent
`demo::tests::the_send_caret_menu_sends_now_and_saves_a_draft` failure
(Ubuntu 151113679940 on #739, 151163461785 on #741, loaded local runs): a
real app bug, not test timing alone. The composer's autosave falls due 650 ms
(`draft_state::State::due`, `Instant`) after the last change; `App::tick` then
sends `WriteDraftState` and sets `pending` until `DraftWritten`.
`State::keep_text` (send caret Save as draft, Ctrl/Cmd+Shift+S) refused while
`pending` was set, so the click closed the menu and saved nothing. The test's
recording backend never acknowledges, so whenever the ~10 frames before the
click took over 650 ms the save was dropped. Reproduced by a 700 ms sleep before
the click: `WriteDraftState { revision: 1 }` recorded, `pending == Some(1)`,
shelf empty. Users hit the same window between the autosave and its
acknowledgement; the backend handles draft writes on its single command loop,
so a busy loop or a slow disk widens it. The text stays in the box, but the
draft is not saved.
Fix: `keep_text` no longer refuses during a pending write; `ack` already keeps
a newer staged shelf over a stale acknowledgement, and `DraftWritten` clears
the composer only for the matching revision. Tests first:
`save_as_draft_keeps_the_text_while_an_autosave_is_being_written` (backdates
the autosave `Instant`s, no sleeps; red on 88e3105, Ubuntu 151181345112, macOS 151181345174) and
`draft_state::tests::keep_text_during_an_unacknowledged_write_goes_out_next`
(stale ack ok and failed). The unit test was in the first tests commit
(0abb9b0), failed the portable job (151177355611) and so skipped the native
legs. It was taken out in 88e3105 and comes back with the fix. Other tests
with the same pattern: none found. `delete_draft`/`undo_delete` still refuse
during a pending write, which is deliberate for their undo bookkeeping, and no
UI test drives them after frames. Not verified: a real backend under load (only
the state machine and the demo UI path); `delete_draft` behaviour during a
pending write is unchanged.

## 2026-12-13: Focus ring 2 pt, 2 pt outside the control (Selkeä S-24, PR #737)

Branch `claude/selkea-focus-ring`. `theme::FOCUS_STROKE_WIDTH` 1 -> 2 and new
`FOCUS_RING_OFFSET` (2) / `FOCUS_RING_REACH` (4). `theme::paint_focus_ring`
strokes `rect.expand(2)` outside, corners radius + 2, so it follows the
control's own corners; the replied-to bubble's borrowed ring follows. Still
only after keyboard navigation (or a text field the user focused).
Clipping: `ui::focus_ring` paints in the control's own layer (not a top
layer, which would rise above dialogs and menus) with
`theme::focus_ring_clip`: the registered clip widened by 4 pt on each side
where the control lies inside it, so a ring in a scroll area, bar or the
composer is never cut, and a side scrolled out of view stays cut. Fallback:
full-width list rows drawn with `widgets::row_highlight` (chat list rows,
locked/search-hit/action/person rows, the flat-group expander, chat search
hits) register `widgets::row_focus`: an inset 2 pt ring on the row's card
(`row_card`, `CARD_RADIUS`), coloured `readable_on(card, accent, text, 3.0)`
because Messages light's accent is 2.4:1 on its selected row. Unregistered
egui widgets (buttons, framed text fields, menu items) use the widgets'
corner radius (6) instead of 4; egui's own 1 pt inside stroke on a focused
framed text field is gone (`selection.stroke` is 0 wide; its colour still
marks selected text), so those fields get the same outside ring. An
app-focused frameless field marks itself with `theme::no_focus_ring` and
keeps its neutral edge, as before. Rail plates register their card. New
shot pages `focus-header`, `focus-search`, `focus-row` hold keyboard focus
for captures (`demo::hold_shot_focus`). Tests first (3acfd92, map 51531d4):
`demo::focus_ring_tests` (3, red on Ubuntu 151007508990, macOS
151007509067) and `theme::tests::the_focus_ring_reaches_three_to_one_on_every_built_in_surface`
(guard). Updated: `composer_edged`, `a_clicked_separate_send_field_is_edged_in_the_accent`,
`the_replied_message_wears_the_focus_outline_while_the_composer_keeps_focus`,
`assert_single_focus_border`. Not verified: menu items by test (same default
path as buttons); the media download stroke in `conversation.rs` (now 2 pt
inside) and the message menu outline keep their own drawing. No merge
without owner yes.

Review round (request changes on 4a8ad1d), tests first in bd3d2d5:
menu items (unregistered widgets on an open popup's layer) ring inside
the item, readable on the menu; the ring colour is `Palette::focus_ring`,
the accent nudged toward the text until it keeps 3:1 on every
`Palette::focus_grounds` colour (panel, window, surface, menu, chat,
composer, and the Messages glass composited over an opaque window): only
Messages light moves (its blue is 2.9:1 on its surface). Inset row rings
are readable on `Palette::card_shown` (the Messages tint as it shows). The
list's switch registers its pill radius (11, was ringed at 8). The carousel
picture's download edge has its own `MEDIA_FOCUS_STROKE_WIDTH` (1.0). New
tests: `a_focused_menu_item_rings_inside_the_item_and_its_menu`,
`a_card_picture_download_keeps_its_one_point_focus_edge`,
`theme::tests::selected_text_and_buttons_keep_the_accent_on_the_selection_wash`;
the geometry tests now check the ring against the focused widget's rect or
what is drawn there and the drawn corner radius, in all four themes. Not
verified: contrast over the desktop when the Messages window is
see-through (macOS).

Heart-gutter round (owner: the row ring crossed the favourite heart):
tests first in 57c7cdc, `a_focused_chat_rows_ring_crosses_none_of_its_icons_or_text`
(a favourite row plain, hovered and selected, four themes: everything the
row draws lies wholly inside or wholly outside the ring; 3:1 on the card
and the list beside it), red on Ubuntu 151126040201 and macOS
151126040131. Fix: the chat row's ring (`chats::chat_row_ring`) is the
card widened left to the row's edge, still inside the row since the
list starts flush against the rail, and the heart is 10 pt
(`FAVORITE_MARK`, was 12) at a point from the avatar, so it sits a point
inside the ring. Other row kinds have no gutter icon and keep the card.

## 2026-12-13: Composer keys hint is first-use text inside the field (PR #739)

Branch `claude/composer-hint-first-use`. Owner: the hover tooltip over the
whole message box ("Enter sends · Shift+Enter for a new line · *bold*
_italic_ ~strike~ · Ctrl+V pastes a picture" and variants) was distracting.
Removed it. Until the first message sent from Solmu is confirmed
(`Event::BeeperSendConfirmed`), the empty message box shows the keys as dim
text after its placeholder, on the placeholder's row: "Enter sends ·
Shift+Enter for a new line · *bold* _italic_ ~strike~". When that does
not fit (760 pt windows, down to the 400 pt minimum), the short form
"Enter sends · Shift+Enter for a new line" replaces the placeholder
instead (owner's decision), so a new user always sees a hint
(`ui::conversation::composer_keys_hint`; Ctrl+Enter variants when Enter
does not send). It goes as soon as the field has text. New persisted
setting `composer_hint_done` (default off; old files load as off). The four
old tooltip strings are gone; four new gettext strings. Keyboard help gains
"*bold* _italic_ ~strike~" / "Format text" after the Enter row. AGENTS.md
UI rules gain the owner's first-use hint rule. Tests first (acdd09a, red on
both test legs): `demo::tests` new user sees the keys inside the field,
gone with text, gone after the first send, no tooltip on hover in any
state, composer height unchanged; settings round trip; app send confirmation
sets the flag; keys help row. Second tests-first commit (2fd804e) for the
narrow case: short form in the placeholder's place at 760 and 400 pt, one
row, same height; "Type a message" back after the first send. Not
verified: languages other than English (strings not yet in the catalogs),
where a longer translation of the short form could wrap at 400 pt. No merge without owner yes.

## 2026-12-13: Sign-in, connection and delete-limit copy in plain words (PR #738)

Branch `claude/selkea-user-copy`, Selkeä S-49, S-34 and S-22. Sign-in
screen (`ui/login.rs`): the "One client for your Beeper accounts." slogan
is gone (`login::card` takes an optional line; the lock screen keeps
its own), the button reads "Sign in with Beeper", signed out reads
"You’re signed out of Beeper." without the spinner and "Reconnecting"
(nothing reconnects a signed-out account), offline and failed say what
happens and what to do, the endpoint/token lines are gone.
`LinkStatus::connection_copy` now takes the locale and goes through
gettext ("Connecting to Beeper…", "Loading your chats…", "Offline.
Messages can’t be sent until Solmu reconnects.", "Can’t connect to your
Beeper account."); the technical reason or failure moved to a hover
tooltip (`LinkStatus::detail`, `login::with_detail`) on the sign-in card
and the banner (`ui/mod.rs`, no more `format!`). Offline sends are
refused and kept in the composer (`Refusal::Offline`), so the copy does
not promise they send later. Delete for everyone (`ui/dialogs.rs`):
`delete_window_line` states the limit in the largest whole unit (days,
hours, minutes, seconds, rounded down) with ngettext; a non-positive
limit shows nothing. `batch_actions::refusal_text` shows the delete
refusals without "bridge" (the model's reason keys are unchanged).
Tests first (2bc4afa, scene map c1c900c): `demo::user_copy_tests`
(9 tests: login signed out/connecting/offline/failed, offline banner
and its tooltip, failed banner, delete limit units, too-old message;
jargon check by whole word); `backend::tests` updated. Not changed,
listed in the PR: the sign-in dialog (`beeper_signin.rs`), backend
failure texts, About, merged-chat and message-info strings. Lead review: the state line now
sits above the Sign in with Beeper button, and signed out draws no
icon (tests first in 49b16eb; `theme::icon` records its icons in test
builds). Review round (comment 7671074195), tests first in 9d20b79: a
known cause shows as a visible line (`LinkStatus::cause`,
`ConnectionCause::copy`: not signed in, sign-in rejected, can't reach
Beeper, address setting), an unknown one guesses nothing; the raw
detail opens from a focusable Details control (`login::details`, also
in the banner and the delete/archive reviews for unworded refusals)
instead of a hover tooltip; the delete limit is exact up to two units
and 0 or below reads "This chat doesn't allow deleting for everyone."
(the backend refuses every such delete); unworded refusals and the
WhatsApp failure show generic copy; offline reads "Your chats will load
when Solmu reconnects." on the sign-in card and points at Retry on the
WhatsApp banner. No merge without owner yes.

## 2026-12-13: Destructive buttons neutral at rest, danger on hover (PR #735)

Selkeä S-17 with S-52, branch `claude/selkea-danger-button`.
`dialogs::danger_button` was a red pill with white text at rest; white on
the dark theme's danger (#f15c6d) is 3.23:1 and on Messages dark's 3.41:1.
Now it rests exactly as the secondary `pill_button` beside it does (no
fill, the 1 px `theme::secondary_outline` both now share, text-colour
label; lead review: the first try, a faint surface fill, nearly vanished
on the dark dialog) and takes the solid danger fill on hover or press, with the
label from `Palette::on_danger`: white where it reaches 4.5:1, else the
theme's dark (window in a dark theme, text in a light one), else black.
Shape, size, focus outline, AccessKit info and the five callers (confirm
dialogs, leave group/channel, info panel leave, lock unlink) are
unchanged. Tests first: dialogs `a_destructive_button_rests_like_the_secondary_button`
(same rect, fill, outline and label colour as `pill_button(.., false)`) and `a_destructive_button_turns_red_on_hover_and_press` (all four built-in
palettes), the AA test in theme.rs gains the label on danger for all four,
and `preset_danger_fills_keep_readable_labels` covers the bundled presets
(Catppuccin was 2.32:1). Not changed: the egui `Button` filled with danger
in dialogs.rs (not `danger_button`). Keyboard focus shows the accent ring
around the resting outline; focus alone does not turn the button red.

## 2026-12-13: Viewer strip shows Beeper photos as pictures (PR #740)

Owner report (Beeper group chat, macOS): every tile of the image viewer's
album strip showed the generic photo or clip icon, even with the photos
loaded on the stage. Root cause: the strip drew only `MediaItem.thumbnail`
(the stored thumbnail), and no Beeper message has one. `map_message`
(src/backend/beeper.rs) sets `thumbnail: None` because the bridge's
attachments carry no inline preview, and the gallery worker builds items with
`None`; the app copies the path and the (empty) thumbnail from the loaded
message. Fix: `image_preview::StripPictures` (App field
`viewer_strip_pictures`) makes a 112 px square (middle crop, EXIF upright,
JPEG or PNG with alpha) from a downloaded photo on one worker thread
(`viewer-strip-pictures`), asked for only by visible tiles, once per
(chat, message, card) and file, at most 256 kept; the frame that asks gets
`None` and draws the icon until the worker asks for a repaint. Only the small
encoded picture is kept; it is drawn under its own `bytes://thumb-...-strip`
URI through the existing image cache. `ui::image_preview::Tile` gains `Made`;
stored thumbnails still win; clips without a thumbnail and items not
downloaded keep the icon. Tests first (0dc07f1):
`demo::viewer_strip_tests::a_beeper_album_strip_shows_downloaded_photos_as_pictures`
(album built through `backend::beeper::album_of_page`, a cfg(test) wrapper
over the real mapping and gallery `Album::load`, delivered as
`Event::BeeperViewerMedia`); red on both test legs (jobs 151046178755
ubuntu, 151046178696 macOS) on its own assertion. Fix commit adds
`image_preview::strip_picture_tests` (decode runs on another thread than
the asking one, once per file, unreadable files not retried) and rewrites
`tile_tests` to pin that a tile never reads the file. Captures (Linux Xvfb,
2x, `--demo-page preview`, demo stock photos) handed to the lead. Not
verified: on macOS by hand or against a real Beeper chat; stored thumbnails
are still drawn fitted, not cropped, as before.

## 2026-12-12: Accent-insensitive search ported from ZapFast

Branch `muse/solmu-accent-search`, owner-approved. Upstream crmne/zapfast
2dcf4ead (message search, #1309), f1dd902c (forward, everyone-mention and
sticker pack searches, #1154), 3193aad3 (ß against ss, #1111) and 80157595
(Turkish dotless ı, #1330). Chat/contact/settings/switcher search already
folded through `util::search_key`; that key now also folds ß/ẞ to ss, ı/İ to
i and ς/Σ to σ, so Finnish ä/ö/å, ß and ı match with or without accents in
every surface that uses it. New coverage: archive message search (a
registered SQLite `search_key` function over the searched text, rusqlite
`functions` feature; literal-hint stripping kept), search-result preview
line and highlight range, merged-view loaded search, saved messages,
command palette titles, link-picker name scoring and chat search, forward
picker needle, everyone-mention alias, sticker pack names and composer
mention candidates. `util::search_needle` keeps a lone accent matching
nothing instead of everything. Beeper's remote linked search still sends
the query as typed, since folding it could lose server-side matches; the
loaded merged search folds locally. Emoji picker names/shortcodes stay
plain lowercased (English names). Tests added in util, archive, model,
pane, mentions, sticker_search, merged, saved, palette, ui/merged and
app mention candidates. No merge without owner yes.

## 2026-12-12: Code panels copy their block on a click (PR #730)

Owner chose variant D of the copy-control sketch (artifact
https://claude.ai/artifact/EFf9dqxmBkw9rU8sCgGxa7): no copy icon; a plain
click anywhere on a fenced code panel copies exactly its block. Hover
lifts the panel (its own 5% tint painted twice, under the text), shows a
hand cursor and "Click to copy" (new gettext string) right-aligned in the
band above the panel, in the language label's 12 pt and the secondary
colour; after a copy it reads "Copied" with a check for 1.2 s
(`COPIED_FEEDBACK`). The language label moved fully into the same band
(`markup::code_label_band`, `CODE_LABEL_HEIGHT` 20 pt) and shortens or
hides to keep `CODE_LABEL_INSET` clear of the hint. No layout change: the
band overlaps only the opening fence's blank row (`CODE_HEADER` 20 pt
kept). `copy_button_rect`, `put_copy_icon` and `put_copy_button` are gone.
Click vs drag vs selection (`ui::conversation::code_panel_copy`): uses
the body's click-and-drag response; egui's `clicked()` excludes drags; a
drag end or double/triple click marks the body as holding a selection
until egui's selection is gone or moves, and a click while marked only
clears it; a plain click waits egui's double-click delay on the input
clock before copying. "Copy code" is a focusable widget on the band
(Enter/Space copy); on the panel it took hover from the body and egui
dropped the selection on every press (no double-click word selection).
Tests first (082e1e1): `demo::code_copy_tests` (4 red on main: plain
click copies, click after a selection then plain click copies, nothing at
the panel corner at rest, hint above the panel clear of text and
language; 4 guards) and
`markup::monospace_tests::a_code_panel_that_opens_a_message_keeps_its_label_band_inside_the_body`.
Old icon tests replaced (see PR). Demo `quote-paragraph` adds a `yaml`
reply above a reaction and a bubble that opens with code. Captures:
https://claude.ai/artifact/QJPsXkcEdLm14dLBZeX3na. No merge without owner
yes.

## 2026-12-12: Quote blocks: one bar, hanging inset, no empty edge lines (PR #728)

Owner screenshot (real content, not reused): an intro line plus a quoted
paragraph showed a grey "▎ " glyph next to the painted quote bar,
glyph-only rows at the panel's top and bottom, wrapped quote rows under
the bar, extra blank lines before the quote and a space before the quoted
text. Causes: `markup::parse` pushed a "▎ " span per `> ` line while
`paint_row_panels` also paints the bar; quote rows had no inset; bridge
HTML with empty `<p>` and source line breaks inside `<blockquote>` became
empty `> ` lines in `plain_rich_text` (src/backend/beeper.rs), and the
renderer showed them. Fix: the glyph stays in `plain` (copy text, reply
snippets, a11y) as a `mark` span but the body layout skips it; quote rows
are set in by `PANEL_INSET` (10 pt, the code inset, now named) in
`spaced_code_galley`, wrapped rows included, and the wrap width reserves
it. New `literal_hints::tidy_quotes` (used by `markup::parse` and at the
end of `plain_rich_text`; in `literal_hints.rs` because the portable
adapter build, contrib/beeper-tools/check_adapter.py LIVE_MODULES, does
not include markup.rs; `opens_fence` moved there with it): drops blank
quote lines at a quote's edges, collapses runs inside a quote to one,
keeps one blank line between a quote and other text and none at the
message's ends; fenced code untouched. `parse` trims a quoted line's
leading spaces unless they indent a list item; the mapper skips spaces
that open a quote line. A remaining blank
quote line inside a quote gets an empty quote range so its row stays in the
panel. The mapper also skips whitespace-only source runs before
`<blockquote>` and between tags inside a quote. Nested quotes: the mapper
still flattens them to one level as before. Tests first (63b902a):
`markup::monospace_tests::a_wrapped_quote_hangs_clear_of_its_bar_without_empty_edges`,
`markup::monospace_tests::blank_quote_lines_collapse`,
`backend::beeper::tests::a_quote_after_an_intro_has_no_empty_lines_or_leading_space`;
red on 63b902a in job 150580668906 (Portable adapter and packaging, the
mapper test on its assertion). New demo page `quote-paragraph`. Captures
(Linux Xvfb, 2x, demo content): https://claude.ai/artifact/R3pYB25ZPvgKxE81xA8emo.
The first fix push (2140d49) failed the portable adapter build
(`tidy_quotes` was in markup.rs); check_adapter.py now passes locally.
No merge without owner yes.

## 2026-12-12: Assign section opens as a submenu in the chat menus (PR #729)

Owner report: in the chat list's right-click menu, "Assign section" seemed
to do nothing and had no submenu arrow, unlike "Move to…".
`flat_groups::assign_menu_button` always built a top-level `MenuButton`;
inside a menu that has no arrow, no hover-open, and opened nothing useful.
It now uses `SubMenuButton` (with `SubMenuButton::RIGHT_ARROW`) when
`egui::containers::menu::is_in_menu(ui)`, as egui's own `Ui::menu_button`
does, and `MenuButton` otherwise. In menus: chat list row menu
(`chats::context_menu`) and chat header menu (`conversation.rs`). Outside
menus, unchanged: the pinned open-chat row's Section button and the Contact
info Section row. Menu contents unchanged (pick sets the home group and
closes; "Choose in a window…" opens the assign window). Test first:
`demo::tests::the_chat_menu_assigns_a_section_through_a_submenu`
right-clicks a row, expects the arrow, hovers, picks Work, and checks the
section and that the menu closed. Red run on fd0362b: jobs 150616545748
(test, ubuntu-latest) and 150616545808 (test, macos-latest) failed only
that test, on the arrow assertion; quality 150616545779 green. Note: the
demo's chat list shows section chips, so the test only counts section
names to the right of the menu row. Captures (Linux Xvfb, 2x, demo
content, `--demo-page flat-groups,chat-menu --demo-hover 150,211`):
https://claude.ai/artifact/HuZjwkk7Ubcu8ogcXZLfiD. Not verified on macOS
by hand. No merge without owner yes.

## 2026-12-11: Bubble joints, design F (PR #726)

Owner approved design F from the bubble joints sketch (artifact
SKnu5KuVLVXqGJdkG5UJuo) for same-sender runs of overlapping bubbles in the
WhatsApp skin. Where two bubbles of a run meet on the side they line up on
(left for incoming, right for own), the upper bubble's bottom corner and
the lower one's top corner are `theme::RADIUS_SMALL`; outer corners keep
`BUBBLE_RADIUS`. The upper bubble's own hairline and the seam the lower one
casts up stop `BUBBLE_RADIUS` + the hairline's reach (offset 1 + blur 2)
= 13 pt short of that corner; the seam is drawn at half strength
(`SEAM_STRENGTH`), the hairline over the wallpaper and under a run's last
bubble keeps full strength. A bubble pushed down by a reaction chip
(previous row has reactions, same run) starts with a new tail; corners
beside that gap stay round. Mechanics: `BubbleEffects::joined_above` /
`joined_below` and `widgets::joined_corners`; each painted bubble keeps a
`JoinedBackdrop` (slot, layer, clip, pass, joined shape) and the newer row
repaints the older's slot that pass (`join_older_bubble`). Messages skin
unchanged (Apple balloon outline, no hairline; no tail after a reaction
gap). Hover/keyboard outlines (`bubble_outline_points`) still use radius
10 at joined corners: not part of F, left for a follow-up if wanted.
Tests first in `demo::bubble_layer_tests` on the new `bubble-joints` demo
page (DEMO.md, `every_surface_lays_out`): joined corners, hairline trim,
half-strength seam, tail after a reaction chip. Three older tests that
encoded the full-width, full-strength seam were updated to F
(`only_a_covering_bubble_marks_its_seam`,
`every_bubble_of_a_run_shows_the_same_hairline`,
`the_drop_shadow_falls_below_every_bubble`). Screenshots: artifact
7UpdXTZU5Kb7htCuaUArgC. No merge without owner yes.

## 2026-12-11: Edit in a linked chat edits in the message's own chat (PR #724)

Owner report: in a linked chat, Edit on an own WhatsApp message showed
"Open this source chat separately for that action; linked routing was not
guessed". Cause (main 89d50b2): `requires_source_conversation` in
`src/ui/merged.rs` refused Edit, SelectMessage and SweepMessages from
linked rows, and `Action::Edit(id)` only knew the open chat. Fix: new
`Action::EditIn { chat, id }`; a linked row's Edit becomes `EditIn` with
the row's own member chat, and `App::begin_edit` (shared with `Edit`)
prepares the edit in that chat (`PrepareEdit`/`PreparedEdit` accept the
open chat or a chat linked with it, `App::linked_with_open`). The app
records the edit's chat (`edit_target`, read through `App::edit_chat`);
while it lasts the linked composer's destination is that member
(explicit, reply dropped as in a single chat), and once the edit is saved
or cancelled the earlier destination returns (`State::before_edit`; a
reply-made route ends with the reply). Arrow Up / Ctrl+E in a linked view
edit the newest editable own message across members
(`merged::latest_own_editable`, `EditIn`). The edited bubble keeps its
accent in its own member row. Still refused: selecting messages (the
selection holds one chat's ids; delete/forward/copy of a selection are
per chat), new toast "You can't select several messages in a linked chat.
Use each message's own menu." Restoring failed text into a busy composer
keeps its guard and now says the single chat's existing words "Keep or
clear your current draft before restoring this text." Both via gettext;
POT/PO untouched. Tests first (6a5265b) in `demo::tests`, demo linked
person with WhatsApp as default:
`edit_from_a_linked_row_edits_in_the_messages_own_chat`,
`arrow_up_in_a_linked_chat_edits_the_newest_own_message_of_any_member`,
`cancelling_a_linked_edit_restores_the_destination`,
`select_in_a_linked_chat_says_what_to_do_instead`; red on 6a5265b, job
149906698374 (test, macos-latest), only those four on their own
assertions. Seen locally, unrelated and not fixed:
`linked_read::tests::every_operation_is_defined_for_every_state` fails
about half the time when its module's three tests run in parallel (it
asserts a token is not 17 while the shared `NEXT` counter can reach 17).
Demo page `linked-edit` (DEMO.md) shows the edit state for captures
(`App::demo_edit`; the offline demo answers no `PrepareEdit`), tested by
`the_linked_edit_page_edits_the_signal_message_in_its_chat`. Captures
(Linux Xvfb, 2x, demo content; before = main with xdotool right click,
Edit): https://claude.ai/artifact/5NiXzaFWUaQ5gYJZQJgLfg.
No merge without owner yes.

## 2026-12-11: Recently opened, linked and favourite chats stay in memory; queue-wait timing (PR #723)

Owner report: opening chats, linked people especially, is slow. On main
89d50b2 `App::open_chat` kept the open chat plus five others in `HashMap`
order, so which five survived was effectively random, and only the linked
person's representative chat was protected: its other members could be let
go (and refetched) as the person opened. Fix (owner-approved scope):
`Account::opened` stamps each open (`opens` counter); every member of a
linked person (`read_chat_ids`) shares the stamp and counts as active, so it
is neither let go nor cut to 200 messages while the person is open.
`transcripts_to_keep` keeps the active chats (open chat, open person's
members, pending media), then up to `FAVOURITES_IN_MEMORY` = 10 most recently
opened favourites (`Chat::favorite`), then every chat from the
`RECENT_IN_MEMORY` = 5 most recent opens (a person's open counts once). A
favourite past the cap competes for the recent places; a never-opened
transcript goes first. The chat restored at start (shown without
`open_chat`) is stamped as opened before the next one, so it is not let go
first (found by `private_reply_refusals_do_not_recreate_deleted_destination_drafts`;
guard test `the_chat_restored_at_start_stays_in_memory_after_the_next_open`). Memory: inactive transcripts stay cut to 200 messages;
`Message` is 576 bytes inline plus text and layout rows, so the favourite cap
bounds the extra at about 2,000 messages, a few MB at worst. Offline demo
exemption unchanged. Perf: `perf::QueueClock` (made only with SOLMU_PERF) is
stamped by `Backend::send` and taken by the Beeper worker at each of its
three receive points (`beeper::run_timed`; `run` keeps its signature for
tests), reported as `solmu-perf worker-wait <kind>`; documented in
`src/perf.rs` and `docs/performance-diagnostics.md`. Worker threading and
disk caching untouched (separate PRs). No new files, so no module-map change.
Tests first (d61f549): app::tests `opening_chats_keeps_the_five_most_recently_opened_in_memory`,
`favourite_chats_stay_in_memory_after_many_other_chats_are_opened`,
`favourites_kept_in_memory_are_capped`, person_tests
`opening_a_linked_person_keeps_all_its_member_chats_in_memory`, perf
`the_summary_lists_how_long_each_command_kind_waited_in_the_queue`,
`the_queue_clock_pairs_each_started_command_with_when_it_was_sent`
(signature-only stubs in that commit); CI red on d61f549 in "Portable
adapter and packaging" (job 149903108626) on the two perf assertions, which
gates the native jobs, so the app tests' red was shown locally (all four
failed on their assertions). Not visual. No merge without owner yes.

## 2026-12-10: Send Later calls no longer hold up opening a chat (PR #722, after #703)

Owner report (manual.119, main a780069): switching to a chat takes several
seconds since about 8 December. Cause: since #703, regaining window focus
60 s or more after the last queue list marks the queue stale, and the
composer asks for it (`ListScheduled`). Every scheduler call
(`ListScheduled`, `ScheduledAction`, `ScheduleSend`) ran inline on the
Beeper control worker, a blocking call with a 10 s timeout, and the same
loop serves `LoadChat`; the owner's scheduler is behind an SSH tunnel.
Fix: new `src/backend/beeper/send_later.rs`, a `beeper-scheduler` thread
like the gallery and shared-items workers. The control worker only hands
the three commands over; results are the same Events, sent with the waker.
One call at a time, in the order asked, so a list after scheduling or
cancelling still sees it; an action's own follow-up list runs next.
Lists waiting right behind another list for the same scheduler are answered
by one request (report: the loudest of them; Silent for an action's
follow-up, Quiet = `ScheduledListFailed { quiet: true }`, Loud = toast plus
`quiet: false`), so a slow tunnel cannot pile up requests. Shutdown drops
the channel and joins the thread: a schedule or cancel handed over just
before quitting is still made, queued lists are skipped; an in-flight call
can still delay quitting by up to 10 s, as before. Unchanged: focus refresh
(60 s), backoff (30 s doubling to 5 min), the startup refusal of quiet
lists while Beeper is not connected. Map: scene-map.json (full coverage),
check_adapter.py LIVE_MODULES. Tests first in `backend::beeper::tests`
(slow stand-in scheduler): `a_slow_scheduler_does_not_hold_up_opening_a_chat`,
`queue_refreshes_waiting_behind_a_slow_one_are_asked_once` (red on 15af797,
job 149141334844, their own assertions), and the guard
`a_queue_refresh_after_scheduling_or_cancelling_reflects_it`. Not visual.
No merge without owner yes.

## 2026-12-10: The ArrowUp edit test pins its clock (PR #721)

`demo::tests::arrow_up_in_an_empty_composer_edits_the_previous_own_message`
failed on CI between about 00:15 and 00:30 UTC (main 7f689b4 at 00:14,
macOS; #720 at 00:26, macOS and Ubuntu). Cause: in a day's first
`SAMPLE_SPAN` (30 min) `sample_now` (PR #707) dates the demo rows just
before midnight, while `App::can_edit` checks the 15-minute
`EDIT_WINDOW` against the real clock, so the newest own text
(`ada-link`, 30 s before the sample time) is too old to edit and Up does
nothing. The test now sets `util::fixed_clock` to noon UTC. The demo
itself is unchanged: rows that span 30 minutes cannot both stay on one
day and keep an own message under 15 minutes old just after midnight, and
losing Up-to-edit in a hand-run demo for a quarter hour is the lesser
cost. No other test reaches `can_edit` with demo rows (`Action::Edit`
does not check it). Red first on 3a3dd76 (clock pinned at 00:20 UTC): jobs 148977647524
(test, ubuntu-latest) and 148977647591 (test, macos-latest) failed only
this test, on its `app.editing` assertion; quality green.
No merge without owner yes.

## 2026-12-09: A failed send says why and can be discarded (PR #719)

Owner report: a ~4,000-character Discord message shows "Not sent · Try
again", a retry never gets through, and it cannot be removed. Causes:
(1) Beeper's `sendStatus` carries `status` (FAIL_RETRIABLE /
FAIL_PERMANENT), `reason` and `message`; `BeeperSendStatus` read only
`status` and `deliveredToUsers`, and `delivery_of` mapped every FAIL_* to
`Delivery::Failed`, so every failed text got "Try again" (which only puts
the text back in an empty composer). The chat capability `maxTextLength`
was not read either. (2) For a never-sent message the menu offered only
the server deletes (Delete for everyone with `delete == 2`, Delete for me
with `deleteForMe`), which the API cannot do (it refuses pending IDs); the
worker's guard compared lower-case "pending"/"failed" against the
Server's upper-case statuses, so it sent the DELETE anyway, and its
failure is shown only in Debug mode. With neither capability (the demo,
and likely the owner's Discord chat) there was no delete at all; More… >
Hide in Solmu was the only way, leaving a "···" row.
Fix: `Message::refused` (FAIL_PERMANENT, serde default, skipped when
false); `MutationCapabilities::max_text_length` (`maxTextLength`);
`app::known_text_limit` (Discord 2000, used only when the bridge reports
none). Footer (`not_sent_reason` / `not_sent_label` / `not_sent_hint`):
too long -> "Not sent: too long for {network} ({limit} characters)",
refused -> "Not sent", both without the retry click; the hover says why
and that Discard gives the text back. Menu: a not-sent message has no
Edit, Delete for everyone or Delete for me, and gains "Discard"
(`Action::DiscardUnsent`): removed locally through the `MessageDeleted`
path, remembered in `settings.beeper.discarded_unsent` (the bridge lists
its failed copy again; it stays out while still failed), text back to an
empty composer (`composer_takes_text`, the Try again rule) or, beside a
draft, to the clipboard with a toast. Worker guard: `never_final` (any
case, FAIL_*). `footer_width` takes the chat. New demo pages
`failed-too-long`, `failed-discard`. Tests: `src/demo/failed_send_tests.rs`
(new module, mapped in `scene-map.json`), beeper
`a_permanent_send_failure_is_kept_apart_from_a_retriable_one`,
`the_chat_text_limit_is_carried`, `a_failed_or_pending_message_is_never_final`.
Proposed, not built: a composer warning before sending past the limit.
No merge without owner yes.

## 2026-12-09: A reply inside a thread is named once (PR #716)

Owner: tidy the double naming ("kyllä"). Since #713 the thread view's
composer (`composer_with_capabilities`, reused by
`reply_threads::modal_overlay`) draws both the thread's own "Replying in
this thread" label with its target's summary and the composer's reply
line, so a reply to one message named it twice. The label block in
src/ui/conversation.rs now also requires that the composer holds no
reply line: it is skipped while `reply_to` resolves the same way the
reply line does (a private reply, or `reply_preview` finds the
original). Writing into the thread with no picked message keeps the
label and the default target's summary unchanged; when the reply is
sent or cancelled (`reply_to` cleared) the label returns. Which thread
it is stays in the thread header (title from the root, "n / N").
`reply_line` itself is untouched; no new strings or constants.
Test first (619bcb5): `ui::reply_threads::tests::a_reply_to_one_message_in_a_thread_shows_it_once_in_the_composer`
(no label while replying to one message; below the header its text
appears only in the reply line and its own bubble; label back once
`reply_to` is cleared). Red run on 619bcb5: jobs 148579681851 (test,
ubuntu-latest) and 148579681997 (test, macos-latest) failed only that
test, on its label assertion; quality 148579681761 green. Note for
agents sharing `/home/user/solmu/target`: cargo treats another
worktree's build as fresh for yours when your sources are older, so
`touch` the changed files before building or you test someone else's
binary. Captures (Linux Xvfb, 2x, demo content):
https://claude.ai/artifact/Pgagud7LqKMvcK4G9P3REt. No merge without
owner yes.

## 2026-12-09: Separate send removes a recipient with the X icon (PR #715)

Owner: "korjaa". The separate-send dialog's recipient rows
(src/ui/ghost_groups.rs) removed a chat with `ui.small_button("✕")`, a
text glyph in a button frame. Now `theme::icon_button(ui, Icon::X, 12.0,
palette.secondary, palette.text, "Remove {name}")`, as the New message
dialog's attachment rows (`new_message.rs`, 12 pt) and its recipient
chips' X; "Remove {name}" (gettext, existing msgid) is the tooltip and the
accessible name. Behaviour unchanged: a click removes that recipient.
Tests first (ef49df3): `a_separate_send_recipient_is_removed_with_the_x_icon_button`,
`clicking_a_separate_send_recipients_x_removes_only_it`. Red on ef49df3,
only those two on their own assertions: PR run jobs 148565581530 (test,
ubuntu-latest) and 148565582706 (test, macos-latest), dispatch run jobs
148565414359 and 148565414309; quality 148565581613 green. Other text
glyphs still used as controls (not changed here):
src/ui/reply_threads.rs:605 (`small_button("×")`, dismisses the jump-back chip). Captures:
https://claude.ai/artifact/RBbvQoyg4fvNKgLiuVRJY8. No merge without
owner yes.

## 2026-12-09: A run stays together; an own source's line goes down the outer gutter (PR #720, after #709)

Owner's pick for issue 3 on the #709 review page ("i'm digging the proto!").
The 54 pt gap under a message with replies was `SLOT_HEIGHT + 6.0` after
`source_reply_chip` (from #522), kept for a hover-only badge
(`reply_tail::paint_source`). Badge, slot and the "source-quote" target are
gone (bubbles and album rows); the stub beside the message is the thread
entry (hover, click, Enter on "source-stub-open-thread"). Every source's
stub and parent-end icon leave its right edge (`source_dir` and the `own`
parameters of the source functions removed); beside own bubbles that is the
26 pt gutter. An own source's line: `reply_router::route_down_gutter` (down
the icon's column, across 8 pt above the reply's icon, onto it; 5 pt from
other bubbles; router fallback). Stub target ends 22 pt out (4 pt inside the
window beside own bubbles). Gutter column is about 12 pt from the window
edge; the edge-inset test allows it for own sources only (>= 8 pt). Demo
pages `run-reply-other` / `run-reply-own`. Tests first (1a602f8): red on
6 tests in test (ubuntu-latest) 148671904704 and test (macos-latest)
148671904427, each on its assertion; quality 148671904482 green. Colours
untouched (claude/reply-line-contrast works on those). Captures:
https://claude.ai/artifact/6cNpJD82sxC5pzDYfmP12s, section "PR 720".

## 2026-12-09: The hover reply line stands out from the wallpaper (PR #718)

Owner: "yeah this needs to have better contrast" (the pale green line on
the light theme's beige wallpaper). Colour only; the route is #709's and
untouched. The line took `palette.raised_edge(fill)`, which a light theme
moves toward white: 1.1 to 1.4:1 on the wallpaper (WCAG non-text target
3:1). New `conversation::connector_ink`: a light theme draws the line in
`accent_hover` (the accent's darker tone, about 5.2:1; plain accent would
drop to 2.94:1 on Messages light where the chain icon is drawn at 85%), a
dark theme keeps the raised edge, moved toward the text by
`theme::readable_on` only as far as 3:1 on the wallpaper (window colour
under a Messages wallpaper's translucency). Light themes also draw both
chain icons in the line's colour (dark keeps the sender/text ink, which
passes). The solid pieces at both bubbles already used the line colour;
resting stubs (`stub_ink`, 1.6 target) are unchanged. The colours come
from a new `View::chat_palette` (the conversation's palette), because
`View::palette` is the bubble's contrast palette there: light Messages
draws white on your own bubble, which made the line white on white.
Numbers before -> after (line on wallpaper): light in 1.20 -> 5.19, own
1.13 -> 5.19, icons 2.35-2.53 -> 3.95; dark in 1.89 -> 3.21, own 3.10
unchanged; Messages light in 1.10 -> 5.26, own 1.40 (icon 1.00) -> 5.26
(icon 4.04); Messages dark in 2.17 -> 3.14, own 6.64 unchanged.
Test first (247d566): `demo::tests::a_hover_line_stands_out_from_the_wallpaper`.
Red run on 247d566: jobs 148639311942 (test, ubuntu-latest) and
148639311928 (test, macos-latest) failed only that test, on its
assertion; quality 148639312120 green. Captures:
https://claude.ai/artifact/QhGW86Yd2PGNo5UkKsyPRF. No merge without
owner yes.

## 2026-12-09: The edit line's X sits over Save edit; the line jumps (PR #717)

Owner's answers to #714 ("yes to all"): while editing, the edit row's X
is centred over Save edit (the reply row's X stays over Send/mic); the
grey pencil stays; clicking the edit row jumps to the original like the
reply row. `top_line` takes `slot`, the width of the last control's hit
area that the X centres over: `send_slot` (Save edit plus its padding)
while editing, `TOOL_HIT` for a reply and in the recording composer.
`TopLine::Edit` now carries the edited message's `id` (when loaded in the
open chat) with the original; the row is then clickable, like a reply's
(`jump_within_thread`, else `Action::ScrollTo`), only when the composer's
chat is the open chat. The edit, its text and focus are kept. Save edit's
rect is recorded under `save_edit_id()` for tests. No new strings.
Tests first (fd31e70, `demo::strip_radius_tests`):
`the_edit_lines_cross_sits_over_save_edit_and_a_replys_over_send`,
`clicking_the_edit_line_jumps_to_the_original`; changed
`the_edit_line_is_the_reply_line_with_a_pencil_and_the_original` (compares
the pencil with the reply arrow and only the cross's row and size, since
the cross now moves across). Red run on fd31e70: jobs 148628613384 (test,
ubuntu-latest) and 148628613295 (test, macos-latest) failed only the two
new tests, on their assertions; quality 148628613297 green. No merge
without owner yes.

## 2026-12-09: The reply line comes down the reply's stub (PR #709, refs #636)

First version (12-08, ffc3db3): every source left its right edge, own
bubbles moved 28 pt left (`SOURCE_RAIL_ROOM`, 54 pt margin) to make a
right rail, and the reply-end icon hung over the tail's tip. Owner on the
captures: "line connecting bubbles in a thread should start where the STUB
starts in the Before image; ie move the line to align with the STUB".
Now (merged with main 81dc7a0): own bubbles are where main has them (26 pt
from the right edge; `SOURCE_RAIL_ROOM` and the margin in
`conversation::bubble` are gone). The reply's chain slot is main's
(`chain_geometry`: 15 pt inside the corner on the tail's side, over the
resting stub). The line ends on the icon's top (`reply_tail::CHAIN_ICON_HALF`)
in that column, and the solid piece under the icon runs straight down onto
the bubble's top where the stub rises; the old piece along the tail's top
to its tip is gone. `reply_tail::tail_tip` removed; `geometry` is test-only.
Router (`route_to_tip`, `exit_left` back): the sketch (out of the source
and straight down the stub column) when that column lies beyond the
source's exit edge and is clear; else the rail beside the source down to
8 pt above the icon, across, and an 8 pt drop down the stub column; else
the cheapest clear route. Never across a bubble. Consequence of dropping
the margin: an own source has no room on its right (the icon alone takes
22 of 26 pt), so its stub, icon and line leave its left edge again, as on
main (main's `source_dir` and the `own` parameters are back). Owner
decision pending: keep that, or bring back a margin for a right exit.
Tests first (b8a6074): new `a_hover_line_comes_down_the_replys_stub_column`,
`an_own_source_leaves_its_left_edge` (demo), `reply_tail::the_reply_end_icon_hangs_over_the_resting_stub`;
changed `the_sketch_layout_is_out_down_and_in_with_one_column` (its column
is the stub column), `hovering_a_sources_stub_draws_the_connector_to_its_reply`
and `a_connector_to_a_separated_source_crosses_no_other_bubble` (land on the
stub column; own sources leave left); main's versions back for
`messages_skin_keeps_its_sender_edge_without_whatsapp_tail_insets` (26 pt),
`refined_reply_tails_belong_to_each_exact_reply_outside_the_body`,
`a_line_to_an_unloaded_original_crosses_no_bubble`,
`sender_bubbles_share_left_edge_with_and_without_reply_chain`. Router tests
(with the fix, signature change): `the_sketch_route_is_out_and_down_the_stubs_column`,
`an_own_source_leaves_its_left_edge_for_a_left_reply`,
`a_stub_column_under_the_source_is_reached_from_the_rail`. Removed with the
fix: the right-rail and tail-tip tests of the first version.
Red run on b8a6074: jobs 148455831847 (test, ubuntu-latest) and 148455831763 (test, macos-latest) failed only the 9 new/changed tests, each on its assertion; quality 148455831678 green. Green runs on the fix are in the PR description.
Captures: https://claude.ai/artifact/6cNpJD82sxC5pzDYfmP12s. No merge
without owner yes.
## 2026-12-09: The edit is the composer's top line (PR #714)

Owner decision after #713: the edit-message strip (`edit_strip`, a raised
`strip_frame` card with a pencil and "Editing message" in the accent, the
original on a second row in text colour, X at its right) is now a row
inside the composer exactly like the reply row. `reply_line` became
`top_line`, one function for both, with `ReplyLine` renamed `TopLine`
(`Quote`, `Unavailable`, new `Edit(String)`, built by
`TopLine::editing`): same height, insets, hairline (`composer_pill(..)
.stroke`), X place (centred over Send/mic's hit area, so while editing it
sits over the right part of the wider Save edit) and constants
(`REPLY_ICON`, `REPLY_TEXT`). The edit shows `Icon::Pencil` (the app's
edit icon) in secondary where the reply arrow is, then the original as
stored (`markup::plain` of `summary_in`, mentions resolved) on one line,
ellipsized, in secondary. No heading. The X keeps gettext "Stop editing
(Esc)", `Action::CancelEdit` and `tab_stop(Stop::Composer)`; Esc, Cancel
and Save edit are unchanged. The row does not jump (only a reply's does);
its tooltip and accessible label are gettext "Editing message:
{message}" (new string; catalogs left to the maintainer). The edit row's
rect is recorded under `edit_strip_id()`. `strip_frame` stays for the
unsent-voice strip and the drafts shelf. Edit and reply: starting an edit
already dropped a reply and replying already ended an edit; if both are
ever set (only demo flags do it) the edit row shows and the reply row
does not (`replying_in` already hid the replied bubble's ring). New demo
page `edit-group` (editing "Heading over @all" in Rust Berlin).
Tests first (6dc3589, `demo::strip_radius_tests`):
`the_edit_line_is_the_reply_line_with_a_pencil_and_the_original`,
`the_edit_is_a_line_in_the_composer_not_a_card`,
`the_edit_lines_cross_and_escape_stop_editing`,
`the_composer_shows_the_edit_line_or_the_reply_line_never_both`. Red run
on 6dc3589: jobs 148561618511 (test, ubuntu-latest) and 148561618410
(test, macos-latest) failed only the first, second and fourth, on their
assertions (the cross/Esc test passes on main by design, a guard);
quality 148561618555 green. With the fix one of my own assertions was
corrected: the long/light case read the palette before the first frame
applied the light theme. No merge without owner yes.

## 2026-12-09: The reply is the composer's top line (PR #713)

Owner-approved sketch B. `reply_strip` (a raised `strip_frame` card with a
3 pt accent bar, "Replying to {who}" via `format!` and the summary on a
second row) is replaced by `reply_line` (src/ui/conversation.rs), drawn
inside the composer pill as its first row, on its fill, in the normal and
the voice-recording composer: `Icon::Reply` in secondary, the sender's
name semibold 12.5 in `palette.sender(hue(sender))` ("You", via gettext,
in the accent), then the summary (`markup::plain`, mentions resolved) in
secondary, both `widgets::line` one row with an ellipsis; the X
(`theme::icon_button`, gettext "Cancel reply (Esc)") centred over the
Send/mic hit area; a hairline in `composer_pill(..).stroke` (the
composer's own edge colour) under the row, from the text inset to the
same inset on the right. The arrow starts at the typed text's inset. The
"Original group message unavailable" case is the same row without a name.
Clicking the row (not the X) jumps to the original (`jump_within_thread`,
else `Action::ScrollTo`), same-chat replies only; a private reply's group
original is not jumped to (it would leave the DM and its reply). Tooltip
and accessible label: gettext "Replying to {name}: {message}". Composer
metrics moved to `composer_line` / `composer_insets` (unchanged values).
`reply_strip_id()` records the row's rect. `strip_frame` stays for the
edit and unsent-voice strips (unchanged). The replied-to bubble wears the
keyboard-focus look: `View::replying` (`replying_in`: same-chat reply, not
while editing) makes `bubble_frame` paint `theme::paint_focus_ring` (new,
now also used by `ui::focus_ring`) over the rect and radius the bubble
registers with `focus_outline` (that call's literal 10.0 is now
`BUBBLE_RADIUS`, same value), 1 pt `FOCUS_STROKE_WIDTH`, accent; focus
stays in the composer. Thread view follows (it reuses `composer`), its
"Replying in this thread" label unchanged. New demo pages `reply-group`
and `reply-in-thread` (after `refined-thread,quick-look-reply`).
Tests first (6ed2ee6): `the_reply_line_sits_in_the_composer_above_the_text`
(replaces `the_reply_strip_sits_close_above_the_composer`),
`the_reply_is_a_line_in_the_composer_not_a_card`,
`the_reply_line_names_the_sender_then_the_message_on_one_row`,
`clicking_the_reply_line_jumps_to_the_original`,
`the_replied_message_wears_the_focus_outline_while_the_composer_keeps_focus`;
changed: `the_composer_is_lifted_above_the_bubbles_in_a_dark_theme` (the
line lies in the composer instead of a strip filled like it),
`the_composer_and_its_strip_keep_their_lift` -> `the_composer_keeps_its_lift`
(no strip to lift); removed `the_reply_strip_is_as_round_as_the_composer`
(no card). With the fix two of my own new assertions were corrected: the
one-line check compares with the composer's height (an empty field's text
rect is 0 high) and the no-card check treats the composer's lit top edge
(1 pt above its frame) as the composer. Red run on 6ed2ee6: jobs
148424401336 (test, ubuntu-latest) and 148424401440 (test,
macos-latest) failed only those six, on their assertions; quality
148424401339 green. Screenshots:
https://claude.ai/artifact/92yCFkEnbY5Hjmhb5SpjWm. Open: the edit strip
is still a card. No merge without owner yes.

## 2026-12-09: Separate-send dialog writes and sends as the composer (PR #711)

Owner: "we'll think about the reply chip separately, but otherwise
implement the composer changes as discussed" (after #708). Audit of every
surface that writes or sends a message against #708's fill, user-focus
edge and accent Send: the main composer, its edit mode (same field;
Save edit stays a labelled accent button), the recorder (composer pill,
accent Send circle, no field), the Send caret menu, the drafts shelf and
the strips (`strip_frame`), the thread view and the linked-person
composer (both `composer_with_capabilities`) and the New message dialog
(`text_field`, accent "Send to N chats" pill) already follow it. The
media send preview has no field of its own; its caption is the composer.
The reply strip/chip is left exactly as on main (owner redesigning it).
Polls, the location dialog and settings/search fields are forms, not
message writing, and are out of scope. One surface did not follow: the
dialog that messages chats picked in the chat list separately
(`ui::ghost_groups::dialogs`, "Message N chats separately…" and a saved
audience's "Message…"). Its message and audience-name fields now use
`conversation::text_field` (composer fill and neutral edge, accent edge
only for the user's own focus; before, egui's own stroke showed for any
focus), and "Send to N chats" is `theme::pill_button` in the accent, as
the New message dialog's, with Cancel the plain pill beside it. The
count stays in the label, so no bare circle here. No new colours; shadow
code untouched. New demo page `ghost-compose` opens the dialog.
Tests first (`demo::tests`): `the_separate_send_dialog_writes_in_the_composers_field`,
`a_clicked_separate_send_field_is_edged_in_the_accent`,
`the_separate_send_dialog_sends_with_an_accent_button`. Red run on
a8ca95b: jobs 148196705632 (test, ubuntu-latest) and 148196705589 (test,
macos-latest) failed only those three, each on its own assertion;
quality 148196705590 green. With the fix the fill test renders a few more
frames first, so the dialog's fade-in is over before colours are compared.
Captures: https://claude.ai/artifact/DD8XXc9awf8qw395myuHip. No merge
without owner yes.

## 2026-12-09: Flat message bubbles, lift only for floating surfaces (PR #712)

Owner decision: bubbles lie flat (as macOS Messages draws them) with a
WhatsApp-desktop-like hairline; floating surfaces keep their lift.
`Palette::bubble_shadow` (theme.rs) is now offset [0,1], blur 2, spread 0,
`lift_shadow()` (alpha at most 50); it was [0,2], blur 6,
`denser(lift_shadow, 1.04)` (alpha 52). Those old values moved unchanged
to the new `Palette::raised_shadow`, used by `widgets::raised` (composer,
reply/edit/voice strips, suggestion lists), the pending attachment tiles
(`pending_strip`) and the chat list's `highlight_card`; `float_shadow`,
`modal_shadow` and the "Jump to latest" pill are untouched. Bubbles lose
the raised top edge (`BubbleEffects::flat_edge` removed); date chips
(`widgets::chip`) follow bubbles (hairline, no raised edge). The
sender-coloured shadow (all WhatsApp-skin bubbles, as #683 decided) is
the same hairline in the sender colour: offset 1, blur 2, sides tucked 1
(was 3 down, blur 10, tucked 2, tail blur 4), alpha 150 in both themes
(`SENDER_HAIRLINE_ALPHA`; light was 105, too faint for olive/yellow
senders as a hairline). Seam: a covering bubble no longer gets a raised
edge or a neutral soft cast; it casts its own hairline mirrored upward
(same colour and blur, 1 up), clipped to the older bubble's span
(`View::covered` is now the older bubble's rect, was `covered_top`), so
every bubble of a run shows the same line under it. Messages (vibrant):
unchanged, pixel-identical in the demo capture: balloons stay shadowless
and keep their seam cast (black alpha 55/40, blur 6, 2 up, tucked 3); a
neutral hairline there vanished on the dark greys. message_info and the
typing indicator use `bubble_shape`, so they follow. Red run on ba14f8b:
jobs 148203441655 (test, ubuntu-latest) and 148203441598 (test,
macos-latest) failed only the 7 new/changed tests, on their assertions;
quality green. Screenshots: https://claude.ai/artifact/MNcUWPajg4jeVYprwTWirv
Tests first (ba14f8b): `theme::tests::a_bubble_casts_only_a_hairline_and_floating_surfaces_keep_their_lift`,
`ui::widgets::tests::a_raised_frame_keeps_its_lift_and_a_bubble_lies_flat`,
`demo::bubble_layer_tests::every_bubble_of_a_run_shows_the_same_hairline`,
`demo::strip_radius_tests::the_composer_and_its_strip_keep_their_lift`
(passes on main, guards the composer). Changed on purpose:
`only_a_covering_bubble_marks_its_seam`, `the_drop_shadow_falls_below_every_bubble`,
`every_bubble_casts_its_senders_coloured_shadow` (alpha 150),
`the_newer_bubbles_shadow_falls_on_the_older_one` (reaches 2 pt up, not
more), `whatsapp_bubbles_are_unchanged` (new fingerprint), and the
bubble_shadow block moved out of `raised_surfaces_get_a_lit_edge_and_a_denser_shadow`.
No merge without owner yes.

## 2026-12-08: Composer lifted in dark themes, accent edge while focused (PR #708)

Owner-approved from a sketch (variants A, B, C). A: new
`Palette::composer_fill` (theme.rs): in a dark palette `bubble_in` moved
`DARK_COMPOSER_LIFT` (0.07) toward `text`, as `raised_edge` does; a light
palette keeps `bubble_in` (white on the tinted chat, already lifted by its
shadow), so the light theme is unchanged. `composer_pill` (normal and
recording states, and through `text_field` the New message dialog's
fields) uses it; the vibrant/glass branch is unchanged. `strip_frame`
(reply, edit, unsent voice, private-reply-unavailable) and
`suggestion_frame` (emoji and @mention lists) take the same fill, since
they stack on the composer. C: while the user has the field in focus
(see the correction below), `field_focus_ring` registers the field's
outline, so `ui::focus_ring` edges the whole field in 1 pt
`palette.accent` (`FOCUS_STROKE_WIDTH`) over the neutral 1 pt edge, the
same treatment as the dialog's fields; no glow. B was
already on main: with non-whitespace text, pending attachments or an
unsent voice message (`ready` in `composer_with_capabilities`) the last
button is `theme::circle_button(Icon::Send)` in the accent; empty, the
mic. Only a test was added for it.
Tests first (`demo::tests`): `the_composer_is_lifted_above_the_bubbles_in_a_dark_theme`,
`a_clicked_composer_is_edged_in_the_accent`,
`the_composer_offers_send_only_with_something_to_send` (passes on main,
guards B), and `composer_focus_uses_the_whole_field_and_tab_uses_a_circular_record_ring`
flipped to expect the accent ring on pointer focus. Also updated with the
fix: `the_composer_has_a_thin_neutral_border_and_an_accent_edge_while_focused`
(was `..._unless_the_keyboard_focused_it`). Red run on 5881392 (b59a05b
named the wrong editor id in the click test, so that one stopped before
its assertions): jobs 147374142028 (test, ubuntu-latest) and
147374142030 (test, macos-latest) failed only those three, each on its
own assertion; quality green.
Owner correction (same day, "of course only then"): the accent edge
shows only for focus the user gave. `field_focus_ring(ui, id, key, rect)`
keeps a `UserFocus { focused, user }` in egui temp data under
`key.with("user-focus")` (never saved; the composer's key is per chat,
so a chat the app opens with its field focused starts neutral). It turns
on with a pointer press inside the field, an edit (Text, Paste, IME
commit, Backspace/Delete), or, as focus arrives, plain Tab/Shift+Tab
pressed within two passes (`theme::tab_frame_id`, set in
`ui::track_keyboard_focus`); it turns off when focus leaves. The New
message dialog's fields follow the same rule. Tests first on 62a413c:
new `opening_a_chat_leaves_the_composer_its_neutral_edge` (auto focus,
click, switch chat) and `typing_in_the_composer_edges_it_in_the_accent`
(type, lose focus, app refocus stays neutral); the programmatic-focus
assertion in `composer_focus_uses_the_whole_field_...` is back to
`assert_ne` (Tab and Shift+Tab still expect the field's ring); the border
test is now `the_composer_has_a_thin_neutral_border_until_the_user_focuses_it`
and expects only the neutral border for app focus. Red run on 62a413c:
jobs 147616425886 (test, ubuntu-latest) and 147616425805 (test,
macos-latest) failed only those four, each on its own assertion; quality
green.
Captures (Linux Xvfb, 2x, demo content):
https://claude.ai/artifact/DKcq3vR49sEgcuwGuk6hJ6; the after2 typed
captures use xdotool to type into the demo window. No merge without
owner yes.

## 2026-12-07: A failed older history page is not re-requested every frame (PR #700, issue #699)

Cause: after a Beeper older page fails, the worker replies
`BeeperHistoryState { error }` and `Messages { older, [], complete: false }`
(backend/beeper.rs ~5005, ~5083); both clear `loading_older` and leave
`complete` false, so the conversation view's `near_top || fits` block
(ui/conversation.rs ~5149) pushed `Action::LoadOlder` again on every frame.
Each `load_older` sets `scroll_anchor` (app.rs ~9112), which turns on
`lay_out_all`: 100% CPU, 270-950 ms frames.
Fix: while `beeper_history_errors` holds the chat, the view does not ask
for older pages by itself; reader scroll input at the top
(`reader_scrolled`) retries. A successful page clears the error as before.
The linked-person catch-up (ui/merged.rs ~410) does not loop: a request
that brings nothing older stops that chat (`Stopped::NoProgress`), and its
Retry button is unchanged. Not visual.
Test first: `app::tests::a_failed_older_page_is_not_requested_again_every_frame`
(800 messages, complete=false, at the top, each older page answered with an
error and an empty incomplete page; at most one request in 30 frames; a wheel
scroll retries and stops with the gesture). Red run on 10b8914: jobs
147013887456 (test, ubuntu-latest) and 147013887568 (test, macos-latest),
"asked for 30 times in 30 frames", all other tests passed; quality green.
No merge without owner yes.

## 2026-12-07: New message dialog redesign (PR #704, issue #702)

Owner-approved design (canvas https://claude.ai/artifact/SBFRpoq2wt8YFferKGjuYi).
`src/ui/new_message.rs` rewritten: header with close (`dialogs::title`),
a To field with the chosen recipients as removable chips (scrolls past
three lines, so 50 fit), pill buttons New group / Add contact / Note to
self (`Action::MessageYourself`, shown when `offers_self`), and one list
that fills the dialog: "Chats" (bridge chats, most recent first, plus
WhatsApp chats from `contact_choices`) and "Contacts, no chat yet". A
linked person (`settings.beeper.people`) is one row whose network pills
choose the chat (primary first); avatars and badges reuse
`chats::network_badges`. A click or Enter opens (`PrepareNewMessage`, or
`StartChat` for a contact); the round check or Space selects. The list is
one `list_nav` ListBox Tab stop (arrows, Home/End, PgUp/PgDn, Left/Right
switch a linked row's network); in the To field the arrows move the
cursor and Enter opens it. The message field, attachments, "Keep as
audience for 7 days", "Send to N chats" and the separate-copies note show
only with 2+ selected; that path, the 50 limit, the audience name, the
picker thread and "Selected chat unavailable" are unchanged.
Field styling: `conversation::text_field` (the composer's `composer_pill`,
raised, with its keyboard focus ring) now serves the composer and the
dialog's fields. Note: on main the composer is radius 10
(`BUBBLE_RADIUS`) with a 1 pt outline at rest, not 24 and borderless; the
dialog follows the composer. `widgets::paint_round_check` split out of
`round_check`. New demo pages `new-message`, `new-message-several`. Tests
first in `ui::new_message::tests`; red run on 68ca844 (after merging main
for `Person::other_names`; the first test commit 913819c failed to
compile in CI's merge build): jobs 147047707557 (test, ubuntu-latest)
and 147047707495 (test, macos-latest) failed only those 5, on their
assertions; quality green. Locally `demo::tests::the_send_caret_menu_sends_now_and_saves_a_draft`
failed once in the full lib run under load and passed alone. No merge
without owner yes.

## 2026-12-07: Retry the scheduled queue after a quiet failure (PR #703, issue #701)

Owner: a message was scheduled, but the composer's clock appeared only
after opening "Scheduled messages", whose queue took about 15 s. Cause: the
composer asked for the queue once per session (`scheduled_requested` set for
good by `Action::RefreshScheduled`), and the Beeper worker dropped a quiet
`ListScheduled` error (`Err(_) if quiet => {}`), so a failed first request,
or a failed re-list after `ScheduledAccepted`, left the mark stale or hidden
for the session. While Beeper was not connected yet, a queued
`ListScheduled` was also swallowed with the generic "not connected" toast.
Fix: the worker emits `Event::ScheduledListFailed { quiet }` (non-quiet
requests keep their toast; quiet ones log one `warn` without error text or
URL). The app clears the in-flight mark, marks the queue stale and waits
30 s, doubling, at most 5 min (`scheduled_backoff`) before
`App::scheduled_refresh_due` lets the composer ask again; a success resets
it. The `ScheduledAccepted` re-list uses the same path. Coming back to the
window 60 s or more after the last list marks the queue stale. The 15 s:
`ListScheduled` runs serially on the Beeper control worker (beeper.rs main
command loop), whose Beeper API calls each have a 30 s timeout, and the
scheduler client gives up after 10 s (scheduler_client.rs:13). A list that
appeared after ~15 s without an error toast therefore spent at least ~5 s
queued behind other worker commands before the scheduler was contacted.
Moving scheduler calls off the worker is left for a follow-up. Not visual.
Tests first in `app::tests`:
`a_failed_quiet_queue_request_is_retried_after_a_backoff`,
`a_failed_relist_after_scheduling_is_retried_until_the_mark_shows`. Red run
on 413357e: jobs 147031926781 (test, ubuntu-latest) and 147031926824
(test, macos-latest) failed only those two on their assertions. No merge without owner yes.

## 2026-12-07: Linked chat header gets Info and More (PR #698, part of #643)

Owner: "no info button in the ui to open the chat sidebar, only kb shortcut?".
Sketch A's view group for linked chats. The plain header's Info and More
moved into `conversation::view_group` (plus `view_group_width`), and both
headers call it at the right end of their right-to-left row, so the two
cannot drift: same icons, tooltip with the `info-sidebar` chord, active
state from `app.info_visible()`, glass on vibrant windows. Linked order,
left to right: star, Search, Clock (find), Info, More (view); plain: Search,
Info, More. Info is `Action::ToggleInfoSidebar` on the open member chat,
whose Contact info already holds the Linked chats section
(`merged::sidebar`). More is the same `header_menu_items` acting on the
open chat (as the header star and the chat list row already do), minus
Select messages (the linked timeline has no message selection) and Clear
chat (Beeper chats; the chat list withholds it too); the separator before
Leave/Clear shows only when something follows. Not added: Unlink (no
Action variant; it stays in Contact info), Rename (renames the member chat,
not the linked title), Hide and mute, Remind me (not in the plain More
either). Tests first, `merged::linked_header_view_group_tests`:
`the_linked_header_info_button_opens_and_closes_the_sidebar_and_shows_it_open`,
`the_linked_header_more_menu_holds_the_open_chats_actions`,
`both_headers_end_in_the_same_view_group_after_their_find_group`. Red run on
504f851 (tests plus a merge of main): job 146927265269 (test, macos-latest),
only these three failed, on their assertions; quality green. Still open in
#643: the linked star beside the name (it is still a framed button), avatar
and subtitle chrome, #651. Not verified on macOS natively; captures are
Linux Xvfb at 2x. No merge without owner yes.

## 2026-12-07: Name a chat yourself and find it by other names (PR #692, issue #688)

Owner-approved #688. "Name in Solmu" (own name) and "Also find by" (other
names) in group/contact info, directly above the members (after the
description, media and permissions rows; right under Section it pushed
the description out of a 600 pt window, CI job 146841956142).
One display-name function: `App::chat_title` = `chat_own_name` or
`chat_real_title` (the old body: group subject, person name, ...). Every
display site already read `chat_title`; the delete/clear confirmations and
Send Later's recipient read `chat.name` and now read it too. Search:
`chat_names_text` (real + own + other names) feeds `chat_search_names`
(chat list, quick switcher) and `chat_name_matches` (forward picker, new
message), all through `util::search_key`. Storage, keyed by chat id in
settings next to sections: own name reuses `settings.beeper.chat_names`
(the existing local name of Beeper direct chats, so there is one own name),
other names in new `beeper.chat_other_names`. A linked view's names are the
person's: `Person.name` and new `Person.other_names` (serde default; every
`Person` literal names it). The server's subject lives in `Chat.name`, so a
rename never touches the own name. Actions `SetChatName`,
`AddChatOtherName`, `RemoveChatOtherName` only edit settings. The hero's
pencil editor for Beeper direct chats (`merged::hero_name`, "Local name
only" tooltip) is gone; the field replaces it and the chat menu's Rename…
focuses the field. Info Tab stops: media 10, permissions 11, name 12,
add 13, then Add members 14 as before. Two group-panel tests
(`the_invite_link_is_copied_and_reset_from_the_panel`,
`the_member_menu_follows_each_members_role`) draw 1000 pt instead of 780
pt, since the spec puts two fields above the members; their assertions are
unchanged. Demo pages `chat-names`, `chat-names-search` (synthetic
`#vikasietotila` group). Tests: `app::chat_names_tests`,
`demo::chat_names_tests`, `chat_search_names::tests`. Red run: job
146811619631 (test, ubuntu-latest) on 558f32d, 12 new tests failed on
assertions, 3064 passed (the first tests-only head 4b0bcda missed the
examples' `Person` literals and did not compile: shared-target clippy was
stale; touch the crate roots before trusting a local check). Locally,
`cargo test --lib linked` fails `linked_read::tests::
every_operation_is_defined_for_every_state` by test order (global token
counter vs literal 17); `--lib linked_read` alone passes. Not verified: a
real Discord/Beeper account, macOS look. No merge without owner yes.

## 2026-12-07: Clear an older Needs me mark from any chat of a linked row (PR #697, issue #696)

Owner: a linked person's row sat in Needs me through an old chat-level
reply-later/read-later mark, and its list menu had no "Clear deal with
later". Cause: `visible_chats` filters each member chat by the list mode,
then keeps the first surviving member of each person (tie-break: chat id),
so the row's chat need not be the member holding the mark (in Needs me,
when the other member is there for its own reason, such as a message marked
Needs me; in Recent, simply the lower id). The menu (src/ui/chats.rs:3589)
and `Action::ToggleDealLater` (src/app.rs:13436) looked only at
`later_key(row chat)`, so they missed the other member's mark, and a clear
left it there. Fix: `App::deal_later_keys` / `deal_later_marked` cover the
row's own chat plus every unlocked linked chat. The menu shows the item when
any of them is marked, and the clear removes them all. Unlinked chats and
locked rows are unchanged. The row's clock/list badges still read only the
row's chat (not changed). The message menu's "Clear Needs me" and the Saved
list clear message marks only, by design. New demo part
`linked-later-menu` (after `linked`) for the before/after captures. Tests
first in `ui::chats::context_menu_key_tests`. Red run on 0b8f277: jobs
146905838592 (test, ubuntu-latest) and 146905838642 (macos) failed only
`a_linked_row_offers_to_clear_an_older_mark_on_its_other_chat` and
`clearing_a_linked_row_clears_every_linked_chats_older_mark`, on their
assertions. Not verified: the owner's real data (which reason put the
unmarked member in Needs me). No merge without owner yes.

## 2026-12-07: A linked chat's draft shows where its row says it is (PR #694, issue #642)

Cause: a linked person's drafts are keyed by one member, the first
unlocked member in the saved list (`open_chat`, app.rs:9296 on main), but
three places used another member's key. (1) The linked composer is drawn
for the destination member (merged.rs:727, the primary by default,
merged.rs:388), and conversation.rs keyed its edits, Drafts button and
panel by that chat (`chat.id`, conversation.rs:1699, 2153, 2246, 2488):
typing saved the text under the destination member too, and the panel
read that member's shelf, so it said "No saved drafts". (2) `restore_text`
/ `restore_beeper_text` (app.rs:8552, 8529) put unsent text under the
member it was sent to. (3) Stored drafts from an earlier session stay
under whatever key they were saved with (app.rs:5559). Any such draft
makes that member the row (draft priority sort, app.rs:4739), so the row
showed `Draft: ...` (`draft_preview`, app.rs:5092), while opening the row
read the key member's draft: an empty composer.
Fix: the composer keys draft state by `linked_draft_owner(chat)`; restored
text goes to that owner; opening a linked person moves text parked under
its other unlocked members into the composer (two drafts are kept both,
joined by a blank line) and clears their stored copies; a stored draft
arriving while the person is open fills the composer; the row shows no
draft while its person is open, and otherwise reads the person's key first
(the row can stand on any member: in Recent order members tie on the
person's activity and the lower id wins, so CI's first fix run, job
146910150809, showed an empty row after leaving). Attachment drafts were already keyed by
the owner (`restore_attachments`); a member's saved Drafts shelf is not
merged. Not visual. Tests first in `app::tests`:
`a_draft_parked_under_a_linked_member_opens_in_the_composer`,
`a_member_draft_arriving_while_the_linked_chat_is_open_fills_the_composer`,
`unsent_text_to_a_linked_member_returns_to_the_open_composer`,
`linked_composer_and_drafts_panel_use_the_open_chats_draft`. Red run on bfc7c9b:
jobs 146892312440 (test, macos-latest) and 146892312433 (test,
ubuntu-latest), those 4 failed on their assertions, 3068 passed (macOS). No merge without owner yes.

## 2026-12-07: WhatsApp send links clicked in a message open the Solmu chat (PR #695, issue #576)

The `Action::OpenUrl` -> `target::parse` -> `Action::OpenWhatsApp` route was
already on main from PR #577 (merged Dec 1, "Refs #576", so the issue stayed
open); that PR's test covered only the happy path. Remaining gap found: a
`whatsapp://send?phone=...` URI in message text was not a link at all, and
its digits were underlined as a `tel:` link instead, so the issue's second
repro had nothing to click. `markup::link_at` now links a `whatsapp:` token
only when `target::parse` accepts it (other `whatsapp:` URIs stay text);
`bare_after_word_character` treats it as explicit; `markup::links` (web
addresses: previews, info panel, copy) leaves it out like `mailto:`. No
change to `OpenUrl` or the handoff route. New tests pin, through the click
path: every send link shape (wa.me, wa.me/+, api/web.whatsapp.com,
whatsapp://send, with link tracking removal on and off); the reading chat's
draft is kept and a target chat draft wins over `text=`; an untouched
template is not stored as a draft; no loaded matching chat = nothing goes to
the system, no placeholder, reader stays in place with their draft, toast
"WhatsApp chat unavailable..." after the existing 30 s inventory wait
(handoff behaviour kept as is); wa.me links without a number
(`wa.me/message/...`, `wa.me/?text=`) still go to the browser. Docs:
whatsapp-handoff.md "Links clicked in Solmu". Red run: job 146892594995
(test, ubuntu-latest) on e52af08: 3 failed on assertions
(`app::whatsapp_handoff_tests::a_whatsapp_send_uri_in_a_message_is_a_link_that_opens_the_chat`,
`markup::whatsapp_link_tests::a_whatsapp_send_uri_in_a_message_is_a_link`,
`markup::whatsapp_link_tests::a_whatsapp_send_uri_is_not_a_web_address`),
3080 passed; quality green. Not visual for demo content (no demo message
holds a `whatsapp:` URI). Not run on a Mac. No merge without owner yes.

## 2026-12-07: Newer bubble on top in runs; sender shadow everywhere (PR #683)

Owner decisions, final after three rounds of rendered variants (comparison
page linked from the PR); the owner picked B3. (1) In a same-sender run the
newer bubble lies 3pt over the older one (STREAK_OVERLAP 6 -> 3, no extra
top padding on the covering bubble), so every bubble shows 6pt of fill over
and under its text. The old repaint of the older seam over the newer bubble
(2026-11-20 "restored overlap") and its seam gesture target are gone. The
newer bubble owns primary click, command-click and double-click in the
overlap. Its right-click area stops the older row's: the newer row stores
its rect on the older one ("covered-by"), read the next pass. Beside the
newer bubble in that strip the row stays the older row's. A last-pass rect
is still clamped to the overlap top. Seam (B3): a covering bubble alone
keeps the 1pt raised top edge (fill lightened) and casts a soft neutral
shadow up onto the older bubble (black alpha 55 dark / 40 light, offset 2
up, blur 6, from its top 14pt, sides tucked 3pt). That stays inside the
older bubble's 9pt text padding (STREAK_COVER_INSET). Messages gets the
cast only. (2) Every WhatsApp-skin bubble gets a soft sender-coloured drop
shadow below it: offset 3 down, blur 10, tucked 2pt, alpha 150 dark / 105
light, tail shadow blur 4. That covers own bubbles (hue of `view.me`, or
the run hue in groups) and direct and linked chats, both sides. The raised
rim is otherwise gone; tails are unchanged; linked fills keep their network
tint. Linked timelines refuse selection by design, so command-click there
is a no-op. Tests: demo::bubble_layer_tests, red first in CI each round.
Changed: overlapping_bubbles_keep_their_own_menu_and_selection_targets and
both overlap_seam_* tests (newer message, 3pt overlap, settled frames), the
Messages balloon test (looks inside grouped shapes). Reaction chips are
#687's (merged here before the final captures), untouched by this PR. No
merge without the owner's yes.

Hover outline (owner: "we can't draw the parts of the highlight line that's
covered"). Hovering bubble 2 of 3 drew 2's whole target outline over 3,
because the outline sits on its own Foreground layer
(`hover_actions::target_outline_layer`, from 3c95d5a: "keeps all target
edges above later message rows"). Chosen fix: keep that layer, and cut the
stroke where a newer bubble lies over the target. The covering row stores
its silhouette (`widgets::bubble_outline_points`, grown by the stroke's
half width) on the older bubble as "covered-by-shape" with the frame
number; `finish_hover_grid` walks the outline in half-point steps and draws
only the runs outside it (`uncovered_runs`), through the existing chip clip
pieces. Not chosen: painting the outline in the bubble's own paint order.
Later bubbles would cover it exactly, but so would everything else later
rows paint (the next bubble's drop and upward cast shadows, row
backgrounds) where they do not cover the bubble, which the layer exists to
prevent. Not chosen either: clipping out the covering bubble's rect, which
would also hide the visible notch between the two rounded corners. Tests
first: `the_hover_outline_hides_where_the_newer_bubble_covers_it` (no
stroke inside bubble 3, outline kept on 2's top, sides and the sides down
to 3) red on its assertion in CI job 146881390403 (test, ubuntu-latest) on
b2020dc, 683 stroke points over group-stack-4; 3085 others passed.
`the_hover_outline_stays_above_later_rows_where_nothing_covers_it` (last
bubble of a run with chips: whole outline, chip gaps, painted after every
row) green before and after. Unit test
`a_cover_cuts_the_outline_into_the_runs_left_outside_it`. Before/after demo
captures (group-stacks, hover on "Which account should we use?", 2x, dark
and light) were made for the PR description, not committed.

## 2026-12-07: Reopen the launcher's SSH tunnel instead of quitting Solmu (PR #693, part of #640)

Owner's debug log for #640 showed `signal 15 (SIGTERM)` with the Mac awake:
`packaging/macos/BeeperLauncher.swift` polled the tunnel every 0.25 s and,
once ssh exited (ServerAlive 15 s x 2 after sleep or a network change), sent
SIGTERM to the client and quit. Now a `TunnelKeeper` waits on ssh's exit on a
background thread (no polling), logs `tunnel lost`, ends the old ssh (SIGTERM,
SIGKILL after 3 s) so nothing stale holds 23374, and reopens through the one
`openTunnel` (same READY handshake, 15 s timeout, ExitOnForwardFailure) with
the forwards it had at launch (never 23376 if that was not ours), backoff
`tunnelRetryDelay` 1, 2, 4, 8, 16, then 30 s, forever; a wake notification
retries at once. Diag lines: `tunnel lost`, `tunnel reopen attempt N failed`,
`tunnel recovered on attempt N`, no host/user/token. Quit path:
`applicationWillTerminate` stops the keeper's tunnel and the client; client
exit still quits the launcher. Rust side already treats the unreachable
endpoint as transient (`refresh_inventory` emits `LinkStatus::Disconnected`
and the 15 s chat poll retries; startup `accounts()` loop retries), no change.
Tests first: `contrib/beeper-tools/test_launcher_tunnel.py` (7 source-contract
tests) and macOS-only `the_tunnel_backoff_doubles_from_one_second_to_a_thirty_second_cap`
in `tests/packaging_macos.rs`, which compiles and runs the Swift backoff
function. Red run: job 146850619011 (Portable adapter and packaging) on
8440501, the 7 new tests failed on their assertions, 109 others passed. Swift
not compiled locally; CI's macOS test leg typechecks the launcher. Not
verified natively: an actual sleep/wake reconnect. No merge without owner yes.

## 2026-12-07: Strips above the composer as round as the composer (PR #690)

Owner: "make em the same roundness". `STRIP_RADIUS` (reply, edit and
unsent-voice strips, emoji and @mention suggestion lists) was 16 against
the composer's 10 (`COMPOSER_RADIUS` = `widgets::BUBBLE_RADIUS`, #682). It
is now `COMPOSER_RADIUS` itself; `SUGGESTION_ROW_RADIUS` follows (12 -> 6,
still list radius less the 4 pt inset). Punakynä's popup is untouched.
Tests: `demo::strip_radius_tests` reads the painted shapes of the `reply`,
`emoji-complete` and `mention` demo pages (strip and list radius equal the
composer's; a highlighted row is concentric with its list, inset measured
from the rects). Red run on 676edb5: job 146645850427 (test, ubuntu-latest)
and 146645850413 (macos) failed only the two radius tests, on their
assertions. Only the constants and a new test module change, to stay clear
of #683 and #687. No merge without owner yes.

## 2026-12-07: Keep the previous run's log and say how it ended (PR #691, issue #641, part of #640)

Production version of the run record from the throwaway debug PR #674 (not
merged, its release.yml change and verbose logging not taken). New
`src/run_log.rs`, called once from `main` before the logger opens the log:
`solmu.log` -> `solmu.previous.log` and an existing `panic.log` ->
`panic.previous.log` (rotation, one generation; a start without a new panic
leaves `panic.previous.log` alone). fastframe-log 0.15.2 already renamed the
log inside `init`; Solmu now does it first so it can read the old log and so
the behaviour has Solmu tests. The first log line is fastframe-log's start
line (time, version); the logger now gets `version::display()` (full build
identity) instead of `CARGO_PKG_VERSION`. Clean-exit marker: main's existing
last line `exit: the event loop ended normally` (`run_log::CLEAN_EXIT`). The
next start logs `previous run (started T, Solmu V): ...` with ended cleanly /
ended after an error / panicked / did not end cleanly and recorded no panic,
so killed or crashed (warning unless clean). No heartbeat, no timer, no idle
writes. Demo runs skip it. Docs: settings-and-files.md "The log". Scene map:
`src/run_log.rs` full coverage with its hash. Red run: job 146646809067
(test, ubuntu-latest) on 7787809, the 8 `run_log::tests` failed on their
assertions, 3064 others passed. Not verified: whether macOS Cmd+Q or a
system-initiated terminate reaches main's exit line (if AppKit exits the
process directly, a clean quit would read as "did not end cleanly"). No merge
without owner yes.

## 2026-12-07: Compact given-reaction chips (PR #687)

Owner: "fix the reaction chip size". Chips were 50 pt tall against an 18 pt
body line (36 px emoji). Now a WhatsApp-like pill as tall as the hover
reaction control: `GIVEN_REACTION_HEIGHT` = `REACTION_AFFORDANCE_SIZE` (26,
was line height + 6 = 50); `widgets::REACTION_EMOJI_SIZE` 36 ->
`MESSAGE_TEXT_SIZE` (14.5, the emoji paints one body row, 17.6 pt; the
constant is used only by `reaction_line`, i.e. the chips; the picker and
hover control do not use it); counts stay 13 px; `GIVEN_REACTION_PADDING_X`
12 -> 10; `GIVEN_REACTION_RADIUS` 8 -> height / 2 (13); `GIVEN_REACTION_RING`
3 -> 2; `GIVEN_REACTION_GAP` 6 -> 2 x ring (4); `GIVEN_REACTION_TUCK` 12 ->
10 (also the reacted bubble's extra bottom margin); `GIVEN_REACTION_INSET` 8
unchanged. Tests first: new `demo::reaction_chip_tests` (chip height equals
the control and is at most 1.5 body lines; it crosses the bubble edge by at
most half its height; chips touch neither each other nor the next message;
clock pinned). `given_reactions_use_36px_emoji_and_keep_13px_counts` renamed
`given_reactions_use_body_size_emoji_and_keep_13px_counts` (owner override
of 36 px); `large_given_reactions_wrap_and_keep_exact_targets` asserted
height >= 36 and wrapped at 220 pt, now the chip height at 120 pt. Bubble
shapes, shadows and overlap (PR #683) untouched. macOS look not checked.
No merge without owner yes.

Owner review of the 26 pt chips: "circles around emojis are good. can we
make em a BIT bigger"; the emoji picker stays large. Chips are now 30 pt:
`GIVEN_REACTION_HEIGHT` 30 (its own value, no longer the control's 26);
`REACTION_EMOJI_SIZE` 17.25 (paints a 20.9 pt row, about 21 pt; 17.5 would
make a 21.19 pt row that the galley rounds down to 21, below the emoji);
padding 10 -> 11.5; ring 2 -> 2.5, so gap 4 -> 5; tuck 10 -> 12; radius
stays half the height (15). The emoji picker never read
`REACTION_EMOJI_SIZE` and is unchanged. Tests first again: the control test
became `a_reaction_chip_is_thirty_points_tall` (30 pt, taller than the
control, at most 1.75 body lines), the emoji test
`given_reactions_use_21pt_emoji_and_keep_13px_counts`. Owner: "ok 30pt
chips look good, go". Merged main (#685, #686) into the branch; merge left
to the owner's side once CI is green.

## 2026-12-07: Punakynä proofreading in the composer (PR #686, issue #681)

Issue #681, owner-approved, suggestions as underlines in the composer text.
New `src/proofread.rs` (client, no UI) and `src/ui/proofread.rs` (underlines,
popup); composer hooks are two calls in `composer_with_capabilities`, no
bubble painting touched. Discovery mirrors Postilaatikko's
`internal/proofread/manager.go` (read from its repo): `PUNAKYNA_BIN`, the two
`Punakynä.app` launchers, absolute `PATH` entries, `~/.local/bin`,
`/opt/homebrew/bin`, `/usr/local/bin`; Homebrew libvoikko env when unset.
A worker thread starts `punakyna --serve --port 0 --token-stdin
--exit-with-parent` on the first check after a 700 ms typing pause, writes a
32-byte hex token to stdin, reads the ready line within 10 s, keeps stdin
open, coalesces queued texts, stops it after 5 idle minutes, when the
setting goes off, and on exit (`on_exit` waits up to 2 s). HTTP: existing
blocking reqwest with `no_proxy()`. Any failure disables checking for the
session with one log line naming the failure kind only; turning the
setting off and on retries. Answers for changed text are dropped; IME
preedit is neither checked nor underlined. Offsets: code points = `char`
indices (tests with ä, flag, ZWJ family, combining mark). Wavy underline in
palette danger/warning/accent/secondary; click opens an egui Popup with
the message and up to six replacements; only a click on one changes the
text (exact range, cursor after it). Setting `proofreading`, off by
default, in Settings > Chats; "Punakynä is not installed" from a background
probe. Demo pages `proofread`, `proofread-popup`, `proofread-draft` use a
synthetic fake checker. Tests: `proofread::tests` (fake fs, fake script
process, fake HTTP server) and `demo::proofread_tests`. Scene map: two
full-coverage modules with contracts, two test-only modules. Not verified:
real Punakynä on macOS, a real IME, popup look on macOS. Red run: CI job
146574249872 (test, ubuntu-latest) on 0d964de, 25 proofread tests failed on
their assertions, 3030 others passed. No merge without owner yes.

## 2026-12-07: AGENTS.md UI rules

Docs only. The owner approved a short "UI rules" section in AGENTS.md, based
on the "LLM UI Smells" checklist: literal copy, no implementation leakage,
status marks only for exceptions, no emoji in controls, no decorative chrome,
and reuse of existing palette and constants. The "linked chats · local only"
header string is fixed in its own PR.

## 2026-12-07: Composer tidy: window margins, one content edge (PR #682)

Owner: "clean up the composer ui, align items, leave space between window
border". Root cause of the field touching the window's right edge: with an
empty field the hidden Send options still got an empty `last_line` band,
which cost one 8 pt item gap the row's width budget did not count, so the
row (and the bottom panel) laid out 8 pt wider than the window (panel
352..1188 in a 1180 window). Send options are now allocated only when shown.
One `COMPOSER_MARGIN` (8) for left/right/bottom. Tools: one `TOOL_ICON` (22)
in one `TOOL_HIT` (34) for Drafts, paperclip, emoji, More, mic, view-once,
schedule; hit areas meet (`TOOL_GAP` 0, icons 12 apart; paperclip/emoji used
to share 4 pt). Icon centres sit as far from the field's side as from its
bottom; text starts at the first icon's edge (9 pt in, was 14; icons were 9),
the mic mirrors it. Mic is a plain icon in a tool hit area (was a 30 pt
surface disc with a 13.8 pt icon); Send's 30 pt circle centres in the same
slot. Placeholder starts 4 pt after the caret. Tests:
`demo::tests::the_composer_keeps_one_margin_from_the_window_on_three_sides`,
`the_composers_text_and_tools_share_one_edge_and_its_mirror`,
`every_composer_tool_has_one_icon_size_one_hit_area_and_even_gaps`,
`the_caret_stands_before_the_placeholder` (test hook: painted icon rects in
cfg(test)). Old pair/drafts-placement assertions updated. Owner follow-ups
in the same PR: corner radius 24 -> `widgets::BUBBLE_RADIUS` (10; the
suggestion strip keeps 16); window margin 8 -> 16; a 1 pt neutral border
(`palette.outline`, or `glass_edge()` on vibrant) instead of the accent
ring every focused text field got (`focus_ring` in ui/mod.rs paints any
registered `FocusOutline` while a text edit has focus; the composer now
registers its field outline only under keyboard focus). The frame's
stroke is taken out of `COMPOSER_INSET` so content does not move. Test
`the_composer_has_a_thin_neutral_border_unless_the_keyboard_focused_it`.
macOS look not checked. No merge without owner yes.

## 2026-12-06: Reply line on hover from the body of either end (PR #556)

Revived the old #556 branch on top of main's #669 to #673 reply-line code. Main
already draws a source's line to every loaded reply and a reply's line to its
parent when the pointer or focus is on a stub or the chain icon; the branch's
own drawing change and test are dropped as superseded (its old test also failed
CI on an undrained TexturesDelta, and its code failed rustfmt). What stays is
the missing trigger: hovering the body of any message with a loaded parent or
loaded replies now shows the line, up to its parent and down to every loaded
reply (a stub or chain hover keeps its single-direction behaviour and wins).
Rows under the header or composer do not trigger it. Stubs, dots, the parent
chain icon and Load original are untouched: the line still hides the stubs at
its two ends. Test: demo::tests::hovering_a_bubble_body_draws_the_line_from_either_end
(clock pinned; red on main's behaviour, first in CI, then green). Hover cannot
be captured headlessly; native hand check on macOS not done. No merge without
owner yes.

## 2026-12-05: Reply and source stubs take the bubble's colour (PR #668)

Recorded after the fact on 2026-12-07; the PR merged without an entry.
Prompted by an owner screenshot in which a green stub sat beside a mauve bubble.
The reply and source stubs (the code calls them reply tails) used to take the
quoted sender's hue or the accent. They now take the colour of the bubble they
leave, so a network-tinted bubble keeps its tint. The colour is nudged toward
the text colour only as far as `theme::readable_on` needs (src/ui/conversation.rs).
The test `reply_and_source_stubs_take_the_bubbles_colour` (src/demo.rs)
replaces `reply_stubs_take_the_quoted_senders_colour` and also covers the
source stub. It went in as its own commit (01c567b) before the change
(0f5eabd). Merge commit 84a7683. Not verified on macOS. The PR noted that
before/after demo screenshots were still owed.

## 2026-12-05: A button in the list strip shows the open chat (PR #667, part of #629)

Recorded after the fact on 2026-12-07; the PR merged without an entry.
The strip under the chat list, beside "Group by section", gets a button. It
scrolls the list to the open chat and unfolds its section, using the list's
existing reveal request (src/ui/flat_groups.rs).
Tests came first. The first was `the_list_strip_has_a_button_that_shows_the_open_chat`
(97cdefc); it was then isolated from the list as
`the_strip_has_a_button_that_shows_the_open_chat` (e811290). The button
followed in e25a093. Merge commit ebe1376. Not verified on macOS. Making the
pinned row a real list row (instead of the overlay) was left as a separate step.

## 2026-12-05: Send Later queue keeps one height (PR #666, part of #647)

Recorded after the fact on 2026-12-07; the PR merged without an entry.
The Send Later queue's viewport used to shrink with a short list and grow
with a long one, so the dialog changed shape as the list changed. It is now
a fixed-height scroll area that does not shrink to its content
(src/ui/dialogs.rs). The test `the_send_later_queue_keeps_a_fixed_height`
(src/demo.rs, 621188c) gives a list of one item and a list of fourteen and
requires the dialog to be the same height for both. The test went in first
and was expected to be red in CI; the fix followed in b10caa7. Merge commit
0c07f04. Not verified on macOS.

## 2026-11-29: Push-feed payloads update chats instantly

The Beeper WebSocket feed no longer only wakes the poller: message.upserted
events carry hydrated entries, now applied without an HTTP round trip. Every
chat's row preview updates at once; an open or watched chat also gets the
messages and any notification at once; message.deleted removes at once.
Unusable payloads (ids only, partial, misrouted) and chat.* events fall back
to the existing polls, which are unchanged, and the throttled inventory
refresh still follows events for unread counts. Feed and forward poll record
notified message ids so the later sighting of the same message stays silent.
Local cargo test could not start: no cargo/rustup installed; CI runs the
Rust checks. Own review traced poll/preview/notification consumers plus
dead-chat, wrong-chat, old-message and deleted-entry paths. No UI change;
no merge without owner yes.
## 2026-11-29: Attached given-reaction chips (approved sketch R3)

Owner rejected the detached reaction row ("the emoji reactions should connect
with the bubble") and picked sketch R3 over R1/R2 on WhatsApp. Chips now ride
the bubble's bottom-right edge: same-tone fill (the bubble's own surface,
accent-tinted only for our chosen reaction), a chat-background ring stroked
outside each chip cutting its silhouette out of the bubble, and a 12px tuck
into the edge. Padded bubbles grow the same 12px bottom margin when reacted,
so the chip crosses only empty margin, never text or media; bare pictures keep
zero margin and the chip overlays the picture corner. The ring colour is the
resolved conversation wallpaper colour threaded through View as
chat_background (palette.chat would miss custom backgrounds and network tints).
36px native emoji and 13px counts unchanged; hover names and click-toggle
unchanged. Tests: rewritten tuck/padding geometry test (both directions),
updated own-tint expectation to the tinted chip fill, new fill+ring shape test.
Local: rustfmt clean; the 2-CPU sandbox cannot finish a solmu crate build
(rustc is killed mid-codegen), so unit tests run in CI. Rebased over merged
#499/#500 (code copy icon, bridge URL dedupe); conflicts limited to
WORK-LOG.md. No merge without owner yes.

## 2026-11-29: Code-block copy icon

Replaced fenced-code Copy code text with a Copy icon and Check feedback, keeping
translated tooltip/accessibility labels and exact block clipboard text. Stable
20pt hit region stays above code selection; feedback schedules one expiry wake
instead of polling. Tests cover icon-only paint, accessibility and header bounds.
Own review traced all helper call sites, clipped panels, RTL/header language pills
and exact-block copy. Native test execution pending; no merge without owner yes.

## 2026-11-29: Degraded linked-person fallback

A saved local person link with fewer than two exact available members no longer
owns an empty conversation pane. Render the ordinary source chat; keep the saved
link for a quiet translated Remove local link action in Contact info. Do not
infer replacement bridge identities. The surviving multi-member partial note is
translated and no longer yellow. Shortcut/menu ownership, attachment destination
and cached-reply detection follow the effective view, not just saved membership.
Locked/invalid source attachment routing still refuses.

Added fallback cases for missing, locked, changed-account, changed-origin and
duplicate peers plus restored-member and ordinary-reply checks. Local cargo test
could not start: no cargo/rustup installed. No red/green or native screenshot
claim; existing CI must run Rust checks. Own review traced conversation gate,
keyboard/menu consumers, attachment callers, cached replies and Contact info.
No schema, credential, workflow or version change. No merge without owner yes.

## 2026-11-26: Recovery countdown, selected sketch1

First new text starts10seconds; thin quiet progress edge. At zero dismiss the
unsaved offer with no automatic draft creation. Further typing does not reset
it; attachments do not affect it. Navigation keeps and pauses the in-memory
snapshot/timer, returning resumes. Separate from ordinary composer persistence.
Native captures/tests pending; no merge approval.

## 2026-11-26: Transient draft recovery controls

Separate four-item cleanup, no shelf layout change. Hide ordinary saving/saved
status and persistent Keep action, keep real save failures with Retry. Cleared
text has Save deleted text as draft / Restore text / Dismiss only. Exact Cmd/Ctrl-Shift-S
is registered and shown on Save as draft; registry collision test covers both
platforms. It stages existing transactional persistence rather than claiming
a save or clearing the composer early. New edits start the selected countdown; attachments preserve the cleared text
and its controls; deletion gesture accumulation stays intact. Traced edit, tick,
WriteDraftState, ack, stage, keyboard overlay guards, prefill and shelf resume.
State, native keyboard and attachment-preservation regression tests added; not yet executed
on native CI. Rustfmt and diff checks pass locally. Open PRs487-492 contain no
draft cleanup; prior shelf/recovery feature is reused. No schema, workflow or
credential changes. Shelf layout remains separate. Merge needs owner word.

## 2026-11-26: Ordinary composer durability, separate from recovery UI

Move encrypted draft load before initial Beeper accounts connectivity and
route local draft commands through the same helper both disconnected and
connected. Continuous typing now queues a save after at most2seconds instead
of resetting the650ms debounce forever. Only one transaction remains in flight;
stale acknowledgements keep newer edits pending and failure stays visible.
Draft-only database connections use FULL sync; no schema/key format change.
Chat/account/normal-quit flushing is unchanged. New state, local-command and
encrypted reopen/full-sync tests added. Local state harness14tests, selector
23tests, workflow13tests, fmt/diff pass; native tests are CI-only so far.
Network worker may still delay a queued local write while a request is blocked,
up to the existing30second request timeout. No instant-power-loss guarantee;
keyring/disk failures never use plaintext. Recovery countdown/persistence is
explicitly excluded. Own review traced edit/tick/ack, local retry dispatch,
shutdown FIFO/join, archive connection flags and endpoint namespaces.
Main/open/recent merged PRs inspected:493 changes recovery UI only; this
change is not duplicated. New PR only, no merge without exact CI/review.

## 2026-11-25: Given reactions overlay the bottom-right bubble edge

Follow-up on PR460: owner clarified the reaction row, not message indentation. Move given reactions out of the incoming-left footer into an independently wrapped bottom-right edge overlay in both directions; retain 36px background-free glyphs, exact message/emoji targets and album member identity. Reserve only the overlay overhang before separate metadata so clocks cannot collide. Added actual bubble render regression for both directions before edit. Native execution blocked locally: offline cargo cannot fetch the pinned egui fork, no precompiled GUI tree; regression added but not claimed red/green. Rustfmt and diff check pass. No workflow/schema/credential/crypto edits; merge held. Screenshot not yet verified locally, existing native screenshot evidence does not exercise this changed row.

## 2026-11-25: Preserve document extensions in media cache

Branch fix/document-cache-extensions from mainfb217d1. The shared attachment
extension whitelist omitted CSV and other already-openable document formats,
so correct fileName/mimeType still became .bin on any network. Extend only the
existing safe document types; generic text/plain defers to recognized filename.
No arbitrary suffixes, byte guesses for text, open-file policy changes or bridge
claims. Existing .bin files are not renamed; a new download uses the new suffix.
Exact-source std-only Rust harness reproduced2failures before,2passes after.
Added authenticated HTTP CSV-download/byte-preservation regression for native CI,
not run locally. Traced download_media_at, model filename/MIME decode, cache path,
existing-cache lookup, local open safety and all-network dispatch. No workflow,
DB, credentials, crypto or UI geometry changes. Check open/recent PRs:483changes
download scheduling only,469cache eviction only; no extension fix found.

## 2026-11-25: Side-only hover grid at pointer height

Owner asked Nov25 15:40 for cursor placement,15:45 for target highlight,15:48 for side instead of above/below, repeated21:09-11. Existing461 anchored to bubble center and preferred below/above. New pointer-Y side-only placement tests visible neighboring bubble rectangles from current/previous frame, freezes while active, marks target with accent outline, clamps vertically and falls back to context menu/keyboard when no safe gutter fits. No permanent gutter or bubble-width change. Startup waits one frame for obstacle geometry. Keyboard fixture now gives a genuine side gap; exact-control test uses new geometry. Native tests added first but offline pinned egui unavailable, so not claimed executed; extracted arithmetic4cases pass, rustfmt/diffcheck pass. Native rendering, changing-row obstacles and screenshot remain unverified, needs CI/own review. No workflow/schema/credentials/crypto changes. Separate PR from460given reactions. Protected439untouched.

# Work log

## 2026-11-24: Quick Replies in the message context menu

Approved Lokikirja sketch (item solmu-quick-replies-sketch-20261123: sketch seq272, owner "Looks good, build" seq287). The message menu gains a Quick Replies submenu (Yes / No / Later) between Reply privately and Star. A choice reuses the existing Action::PrefillComposer path: the text lands in the composer marked as an untouched prefill with the composer focused, an already written draft is never overwritten (the reader gets the existing keep-or-clear toast), and nothing is sent. From the starred list the chat opens at the message first, the same as Reply. The composer text follows the interface language, so the new gettext keys ("Quick Replies", "Yes", "No", "Later") await the maintainer's catalog extraction; the two menu-language tests exempt "Quick Replies" meanwhile (the submenu rows are not drawn closed, so they are outside those fixtures). Demo tests: hovering the row opens the submenu with Yes/No/Later (found as one column, so a Yes elsewhere on screen is never clicked); clicking Yes fills and focuses the composer, closes the menu and records no SendText; a written draft is never overwritten (keep-or-clear toast); a second choice while the first sits untouched is refused the same way, matching the share-link prefill rule; from the starred list the choice opens the message's chat first and lands in its composer. No version bump: Unreleased collects the bullet until the next release. Not compiled locally (no Rust toolchain in this checkout), CI is the check. A deterministic capture scene ships with it: the quick-replies-menu demo page opens the message menu while the shot harness holds a synthetic pointer on the Quick Replies row, whose rect the submenu records under its label (the same mechanism as the link menu's web-link-hits), so the shot shows the open Yes/No/Later column. No merge by the author.

## 2026-11-25: Review PR #478 resumed-draft send cleanup

Reviewed current head `11ca523d` and the six-file diff. No verified code
findings: the shelf identity travels with the accepted Beeper pending-send ID,
only explicit send confirmation emits its removal, stale write acknowledgments
reapply it, and park/clear/media paths detach it. Devin Review status is
successful with no open inline threads; Policy passed. Exact-head CI run 2186
is still in progress (run 2184 was cancelled after the head advanced). No local
tests run and no code or remote PR changes made.

## 2026-11-25: Adversarial review of open PRs #456, #460, #464 and #477

Reviewed the current PR heads and source diffs. #464 has a verified shortcut
mismatch: its documented Cmd-Shift-Y Quick Replies chord is registered as
Cmd-Y (`src/ui/keys.rs`), including the native menu accelerator. #477 and #460
still have exact-head CI running; #460 advanced to 3b6bf43 during review, so the
older 2691a03 CI result does not gate the current head. #456 and #464 CI passed
on their current heads, but GitHub reports both branches merge-conflicted with
main. Devin Review status is success and there are no open inline review threads
on the four heads. Synthetic before/after UI evidence is still outstanding per
the PR descriptions/review notes. No PR was merged: the shortcut finding,
unresolved UI evidence, incomplete CI, and merge conflicts leave the repo's
current-head merge gate unmet. No code or remote PR changes made.

## 2026-11-25: Keep earlier album files during small downloads

Branch fix/album-cache-eviction. Manual downloads reserved the entire maximum transfer allowance before writing, making the default256MiB cache empty itself on each tiny image. Reserve each received chunk against the actual cache size instead, exclude the active partial and staged uploads, fail closed if protected bytes exhaust the budget. Per-file64/500MiB limits and the account budget remain. Added three-image HTTP regression and partial-budget test; existing unknown-length oversize test retained. Local extracted std-only reservation harness fails under the old eviction model and passes the new helper (2tests), but full HTTP/native regressions not run locally because no cached dependency build and209MiB free. Native CI must run those before merge. Traced cache_files, trim_cache callers (unchanged), temporary cleanup, media limits and download completion. No auto-download policy, workflow, DB, credentials or version change; PR only.

## 2026-11-25: Mac message focus without Spaces collision

Branch fix/mac-message-focus-shortcut rebased onto merged main61ceed71 after466. Version26.11.13. Message focus uses registry Command-Shift-2 instead of physicalControl-2; exact modifiers and physical digit fallback preserve Finnish shifted symbols. Favorites/network/filter chords unchanged. Traced keyboard routing, help registry and native message-focus action. Rustfmt check passes locally. Rust unit and native routing tests added, not executed locally: no prebuilt GUI dependency tree and limited disk; CI must compile/run. No workflow, DB or credentials changed. Protected439 and held464 untouched. PR only, no merge approval forA3.

## 2026-11-24: Hide action results behind Debug mode

Owner direction (2026-11-24): no action-result or failure UI by default; a
Debug mode preference (off by default) shows failures; failures stay logged.
The batch archive/delete results bar above the chat list (including the
"Dismiss action results" and previous-connection blocks) now renders only with
the preference on; selection and review flows are unchanged. Backend archive/
delete failures no longer raise a separate toast: the app logs every mutation
failure and, for results no batch entry tracks (single deletes), toasts them in
Debug mode only. Demo scene `batch-results` gains a synthetic failure item and
a `debug` flag, feeding four new macOS smoke captures (dark/light × off/on).
Version 26.11.10; 26.11.9 is left to the pending bump PR #465. Duplicate check:
open PRs 456/460/462/464/465 unrelated; merged #422 (plain states, chat names)
and #444 (receipt auto-clear) are the related prior work and keep their
behavior behind the preference; branch fix/delete-result-banner is merged #444
work, fix/preview-fail-quiet is empty. Unit tests cover hidden-by-default,
Debug-mode visibility, receipt expiry while hidden, untracked/tracked failure
toasts and the settings round-trip. Native tests and captures run in CI, not
claimed locally.

## 2026-11-23: Passive linked-network overflow badge

Approved two overlapping service marks then a plain plus on the right. Reused exact existing badge geometry and timer slot offset. Distinct-network collection remains unchanged; third and later distinct networks cause the passive mark. No click/focus/tooltip/list. Own adversarial review traced all three chat-row callers, timer-slot preservation, source-index ordering and unlimited linked member counts. Local exact-source harness covers slots0..9 with timer/no timer and passive paint allocating no widget; native CI pending. Separate from floating action bar and older threading controls.
## 2026-11-23: Approved cross-under hover toolbar

Separate floating action-bar outcome, not the earlier enter-sign/Original threading work. Replaced pointer hover discs with six existing quick reactions plus the full picker, reply and star. The rear vertical strip stays continuous behind the foreground reaction bar, with square right joins. All actions target the same hovered message. Existing keyboard controls and narrow-viewport discs remain. No avatar or interleaving changes. Own adversarial review traced hover lifetime, clipping, thread-salted IDs, selection/pending-media early returns, reaction toggle/picker dispatch and star/reply consumers. Exact-helper harness interaction and geometry tests pass; full app tests and native screenshots remain for CI/runtime, not claimed locally.

## 2026-11-23: Keep cursor fix, remove new header warnings

Reworked existing PR445 per maintainer direction. Merged current main f7216d9,
removed the added history-warning widget/module and ordinary/linked header
changes. Kept final-page cycle detection, found-target precedence, retained-page
HTTP regressions and truthful internal cap copy. No new user-facing surface,
autoretry implementation or larger history budget in this patch. Existing
linked-history errors predate this PR and remain separate quiet-recovery work.
Version26.11.8 follows gallery26.11.7. Four exact-source harness groups pass; the main-source run fails before the fix.
Native lib check passes, fmt/diff checks pass. Full native HTTP fixture tests
remain for CI, not claimed executed locally. Full CI and current-head review required.
No direct main push or merge.

## 2026-11-20: Thread navigation and visible right-click target

Latest Mac CI passed 2461 tests, failed ordinary OpenMessage thread-exit and the
existing right-click-beside-document fixture. The normal OpenMessage action now
leaves the thread; the earlier insertion only covered its locked-app deferral.
The right-click fixture now scrolls to its tested row before reading the target
rect, rather than assuming both old rows remain visible after loaded-reply
controls add transcript height. No production context-menu behavior was relaxed.
This fixture explanation still needs the new CI run; it is not labeled flaky.
Local full-test compilation again exceeded the execution window, so these tests
are not claimed passed locally. The previous album/texture failures are absent
from the latest Mac result. No screenshot or release change.

## 2026-11-20: Combine approved one-tail groups with restored overlap

This branch combines one tail per grouped bubbles with restored overlap.
Integrated the four overlap-restoration commits from PR407 on the avatar-tail
branch, retaining current main and its newer hidden-message handling. The tail
rule now applies to ordinary outgoing/direct runs and linked runs too. Incoming
Messages avatars remain bottom-aligned with their existing tail geometry; the
WhatsApp-style head has the approved one-third mouth-height rule.

Own review of407's failed CI found global bottom-padding inflation changing
isolated voice/image geometry and a seam command-click without a dedicated
owner. Non-text padding stays unchanged; replay is clipped to each older row's
actual safe bottom inset. Added stable older-seam primary gesture ownership
(command-click selection and double-click reply); newer body targets remain
clipped below the covered seam. Updated the old every-bubble-tail assertion to
the requested one-tail-per-run behavior. These repaired interaction regressions
still require full CI execution; they are not claimed passed locally.

Native all-target/all-feature Clippy and demo build pass. Inspected actual dark
wide, light narrow, group-stacks WhatsApp and Messages captures. Overlapping
steps are visible; text is readable; followers have no separate tail. Existing
geometry unit helper ran1pass earlier. New screenshots remain private; no
waiver assumed, PR not opened.407 is not closed until the combined PR supersedes
it with validated CI and review. No release.

## 2026-11-20: Avatar-aligned incoming tail (feat/avatar-mouth-tail)

Build option1 from the approved synthetic sketch: retain the existing downward
nub, with tip y = avatar bottom minus avatar height/3. Incoming ordinary group
heads use the actual top-aligned avatar allocation; same-sender followers have no
tail. Outgoing and direct-chat tails are unchanged. Messages skin retains its
existing head-tail geometry because it bottom-aligns avatars; moving this
same downward nub there would extend below short bubbles. Linked-view avatars
are not changed by this ordinary-conversation patch.

Added a geometry unit test with translated/resized avatar rectangles. Executed
the exact helper and exact unit test against the built egui dependency:1 pass.
Full native test compilation exceeded the command window; no full-suite pass
claimed. Native demo build and all-target/all-feature Clippy pass. Added an
avatar-tail synthetic demo page with short and tall heads plus two followers.
Inspected actual dark wide and light narrow captures: heads meet the avatar at
the requested height; followers remain tailless. No external image hosting or
screenshot waiver assumed. Parent has captures and the waiver/audience question.
## Quiet hidden placeholder,20 November

Implement approved artboard4: no permanent visible label, compact32px seam/ellipsis target with Show message on hover and keyboard focus, click restores. Accessible button name remains explicit; custom Tab/reveal logic retained. Added no-label layout regression; existing keyboard restore/reveal regressions retained. Full native test execution and both-theme pixels await CI. No network delete or hide semantics changed.

Keyboard review follow-up: focused restoration text now replaces the ellipsis inside the seam, never outside the row where outgoing alignment could clip it. Narrow incoming/outgoing focus-label coverage added. Native test-target compilation passes. Actual Linux keyboard navigation exercised from the composer through Tab stops; Show message is visible within the focused seam in dark and light captures. Mac execution remains unverified.

Regression follow-up: inspect both accessibility label and value, with a negative control that recreates a separately painted static-text announcement and proves detection.

Reviewer follow-up: the seam paints its visual hint without a second accessibility label. The focused regression rejects elided galleys, checks painted glyphs, and asserts one accessible restore name. Formatting passes; local Clippy exceeded the bounded run without diagnostics, so execution and compile validation await fresh CI.

## 2026-11-20: One receipt per automation request, bounded receipt history

The follow-on review found HTTP and the shared write handler both recording a
receipt, and denied traffic exhausting the receipt cap. HTTP now calls an
internal already-recorded handler; direct callers keep the audited entry point.
The metadata receipt history retains the latest 10,000 receipts plus a saturating
lifetime count. It does not evict durable idempotency claims, whose separate
10,000-entry cap still fails closed. This prevents unauthenticated receipt traffic
from consuming claim capacity. Rotation is explicit here, not an automatic purge
of send outcomes. Existing old journals load with a default receipt counter.

Executed 114 production-module acceptance tests, including a full receipt window,
an unauthorized attempt, an authorized send, and an idempotent retry: exactly
one receipt per request, one retained claim and one synthetic upstream send.
Native all-target/all-feature Clippy passed. No real credentials or messaging.

## 2026-11-20: Maximum audience counted-send regression

Added a full-view regression that selects 50 synthetic distinct recipients,
checks no queue exists from selection alone, clicks Send to50chats, then checks
all50 exact destinations are queued in order. This preserves the existing
explicit counted one-click send design, not an extra confirmation screen.
All-target/all-feature Clippy passes; test execution awaits native CI, no pass
claimed locally. No live account or send used.

## Distinct editing target,20 November

Implement approved artboard3 on top of shortcut-target fix #408. Edited message gets a3px contrast-adjusted outline and reserved EDITING header line (does not paint over a neighbor). Composer shows original preview, named Cancel and Save edit controls. Add visible-tag regression and both-theme edit-state Mac captures to CI. cargo check --lib --tests --features demo -j1 passes; test execution and app-pixel inspection still pending. No send behaviour or network action performed.

## 2026-11-19: Beeper bridge messages show every attachment (fix/beeper-multi-attachment-messages)

Olli reported bridge messages with several attachments showing only the
first. The Beeper API delivers a multi-attachment send as ONE wire message
with an attachments array, and attachment_content() mapped only
attachments.first(). map_messages() now splits such an event into one row
per usable attachment sharing the bridge id as their album, so the existing
album row draws them together; the first part keeps the bridge id, caption,
quote, reactions, mentions and edit mark, later parts get "{wire}#att<n>"
ids (model::attachment_part / attachment_part_id) that resolve back to the
bridge message and their own attachment index. Boundaries resolve the part
id: get_message (edit, react, delete identity checks, forward planning,
quote resolution), the reaction/edit/delete URLs and emitted MessageDeleted
(delete of any part removes the whole bridge message; app-side the delete
event removes every part and moves the cursor past the album), the media
worker (a part downloads its own attachment via download_media_at's
existing index parameter), and replyToMessageID on send. Poll notifications
fire once per bridge message, not per part. Viewer gallery and the
shared-items panel list every part. No local compile on this box (no GUI
toolchain); fmt/clippy/tests run in CI, plus an evidence workflow with
failing-first test proof and before/after demo captures (bridge-album page
through the real mapper, synthetic content only). No merge by the author.

Devin review round one: forwarding a chosen part now validates against the
bridge id and sends only that attachment instead of failing the identity
check or expanding to the whole set; a jump to an unloaded later part
compares bridge ids so it stops on the right page; selecting several parts
of one bridge message for delete coalesces to success per part when the
first delete's tombstone answers the rest; poll notifications pick the
first displayed row per bridge message (the first usable attachment is not
always attachment 0) and quote jumps land on it through
Conversation::message_or_first_part; the viewer gallery orders a message's
parts by attachment index instead of id text ("#att10" after "#att2").
Regression tests cover each, including a mock-server tombstone delete and a
mock-server forward of "album-1#att2" through planning and submission.

## 2026-11-19: Avatar crop editor with macOS face centring (feat/avatar-crop-reframe)

Branch feat/avatar-crop-reframe off main 7d4b87a, version 26.11.2. The
customize-avatar modal is now Photo | Initials tabs (sketch D, approved
2026-11-19): the Photo tab has a 240pt crop canvas (drag to move, scroll or
slider to zoom, circular outline), an "Auto: face" chip and "Re-centre on
face" button when detection found a face, live previews at 48/32/24 pt, and
Reset left / Cancel+Save right in the footer. Appearance::Image gains
crop {x, y, zoom} and source_aspect, both serde-defaulted so entries saved
before cropping keep their exact old look (old files are the pre-cropped
512x512 squares; default crop renders them identically). The picker now
stores the bounded full source (max side 1024) instead of a centre-cropped
square; the square window is a texture UV rect at paint time, so the #377
thin-image blowup stays impossible (no upscale-to-square anywhere; tests
cover 8192x1 both ways). Face detection (src/face_detect.rs) is macOS-only
via native Vision (VNDetectFaceRectanglesRequest through the objc2 runtime,
no new crates, Vision framework linked); every other platform returns None
and keeps the centre crop. Detection runs in the picker thread. Not compiled
locally (no full Rust toolchain deps on this box: PipeWire); the pure crop
math and serde tests were verified in a scratch crate against the real
image/serde versions, fmt via rustfmt; clippy and the full suite run in CI.
macOS detection itself is unverified (Linux box): the macOS CI leg compiles
it, runtime behaviour needs a Mac. No merge by the author.
## Sidebar person names,20 November

Implement approved sidebar sketch: remove linked suffix from chat title and network-count subtitle. Existing source-network avatar badges and combined timeline remain unchanged. Add title/subtitle regression. No new replacement icon. Native execution/pixel review pending.

Pixel review caught a residual network-count suffix after removing linked. Removed that suffix from the merged-person preview; source badges stay intact. Both-theme synthetic Linux captures inspected with the full person name visible. Native Mac execution and review evidence publication remain separate gates.

## 2026-11-19: Captioned media bubbles settle to the picture (fix/captioned-media-bubble-width)

Olli reported sent bubbles going "all funny" with a narrow media attached:
the bubble settled to max(picture frame, caption measure at the cap) while
the caption drew wrapped to the drawn picture width, so a long caption
inflated the bubble past the picture (dead strip beside it) and a slim
portrait shot squeezed its caption into a one-word column. Fix in
src/ui/conversation.rs: natural_content_width settles a captioned picture
or video to max(frame, min(caption measure, max(frame, CAPTION_MIN_WRAP)))
with CAPTION_MIN_WRAP = 200pt, and the new caption_wrap helper gives the
drawn caption the same floor (quoted messages still span the settled
width). Also asked: whether a neighbour message resizes an earlier bubble.
From the code: only plain-text own bubbles share a run's width
(planned_widths shares_width, #282 tolerances); a media bubble repaints at
a new width only when its own inputs change, and WidthBook::plan plays the
retarget animation only when a row is appended, so a late width correction
lands on the next message's arrival and looks caused by it. Failing-first
tests (commit before the fix): caption measure vs picture width, portrait
floor, caption_wrap bounds. Not run locally: no Rust toolchain on this box
(PipeWire headers too old); fmt, clippy and tests run in CI.

## 2026-11-19: Code panels mark content rows only (fix/code-panel-row-kinds)

#382 merged with five failing monospace tests (its CI was still queued when it
landed). row_kinds hit-tested glyph clusters against per-span content ranges
correctly, but then marked EVERY glyph-less row with the previous row's kind.
Parse drops fence marker lines, so each marker leaves a blank row; those blank
rows inherited Code, stretching panels past their blocks and merging adjacent
fences' marks (a_blank_line_inside_a_fence_stays_code,
adjacent_fences_stay_two_code_runs, multiline_fences_keep_one_block_index_each).
Now blank rows are placed by the character position of their newline against
per-block content bounds (end inclusive, since an empty content line is its
span's empty range): in-fence blanks stay code, dropped-marker rows stay
plain. Two test expectations were wrong, not the code: the bridge escapes only
an exact fence line, so a native backslashed line keeps its bytes in the copy
text; and the width test now tolerates the pixel or two the galley's
pixel-snapped glyphs add over the planner's summed advances while still
rejecting an unwrapped line. Verified by rustc parse-check only; fmt/clippy/
tests run in CI (this Ubuntu box cannot build the crate: PipeWire headers too
old).

## Hide unsupported message pin controls,20 November

Hide message-pin menu, chord/help, and production banner while Beeper adapter has no pin read/write support. Favorites unchanged. Pins browse sketch parked, not cancelled: pins still meaningful for groups, owner uses favorites instead. No Matrix state route exists in Solmu; SDK endpoint list/schema inspected with no message-pin route found. Not a live Server capability probe. Revisit only with a verified source and owner instruction. Regression covers Cmd-Alt-P dispatch being absent; native execution/pixels pending CI.

## 2026-11-18: Repair #379 fallout that left main red

Branch fix/context-menu-shortcut-fallout off main 2192fd3. #379 (context-menu
shortcut hints, head d54bb0a) merged red: quality clippy failed on
route_native_actions (dead outside macOS builds), and four tests failed
(chat-menu width floor, key help-rows literal, keyless-menu catalog, and the
native-command demo regression). Repairs: route_native_actions is now cfg-gated
to macOS or test+demo builds, the chat context menu keeps the compact 190pt
width floor in both places #379 had widened it (hinted labels already
truncate), the key-catalog tests learn that context menus own the
message-star/pin/save chords and the three new help rows, and the demo
regression holds the chat menu open through the native-action frame the way
egui memory does in production. Not run locally: no Rust toolchain on this
box (libspa-sys needs libpipewire); fmt, clippy and tests run in CI.
## 2026-11-18: Sidebar falls back to the full-size avatar (feat/avatar-full-fallback)

Cause: App::avatar (src/app.rs:4508) served non-linked chats from the
thumbnail cache only, while Contact info (src/ui/info.rs:300) already falls
back to the full-size picture. A failed thumbnail fetch caches its miss
(Event::Avatar full:false path None, src/app.rs:5711) and only the Beeper
account path rechecks after 15 minutes (src/account.rs:397-408), so the
sidebar could keep showing bare initials for a contact whose full-size
picture had in fact arrived. Fix: avatar() now falls back to the
cached full-size picture, the way the info panel shows it; it never starts a
new fetch, so the avatar worker's small queue sees no extra pressure.
Failing-first test covers miss-then-fallback and a real thumbnail winning.
Verified by rustc parse-check only; fmt/clippy/tests run in CI (this Ubuntu
box cannot build the crate: PipeWire headers too old).
## Emoji avatar initials,20 November

Retain existing three-symbol limit, count extended grapheme clusters rather than scalar chars. Accept emoji (family/ZWJ, skin tone, flags, keycaps) and letters with combining marks. Remove the TextEdit scalar12 cap that could cut a third long cluster before normalization. Shared color-emoji line renderer explicitly paints the avatar, with width fit unchanged. Tests cover clusters, limit, punctuation/control filtering and JSON persistence; native pixel verification pending.

## 2026-11-18: Code and quote panels with Copy code (feat/code-quote-panels)

Styling PR, second half (markup groundwork was commit 0c1d1b9): markup.rs now
also paints the panels (paint_row_panels: low-alpha fill across the body
width, pale accent bar on the leading edge, code panels returned in source
order) and keeps a blank row inside a fence marked Code so the panel stays
one piece. conversation.rs rich_body_full paints the panels under the text
and puts a frameless Copy code button at each code panel's top right; it
copies markup::code_blocks(text)[k] exactly (fences, prose, timestamps and
link annotations excluded, collapsed lines included) and swaps to Copied for
about a second via temp data + request_repaint_after. Selection drags are
untouched. The long-code-line overflow is covered failing-first by
fenced_code_rows_fit_the_layout_width (wrap.rs already force-breaks overlong
tokens); verified only by rustc parse-check locally, since this Ubuntu box
cannot build the crate (PipeWire headers too old) - fmt/clippy/tests and any
visual check run in CI.
## 2026-11-21: Linked sidebar title hover follow-up (#411)

Shared-boundary follow-up: reserve a one-point neutral gap between title and preview hover targets. The native handoff regression requires a strict positive gap; negative controls reject touching, overlapping and reversed regions. Click/drag still belongs to the full row.

Hover arbitration follow-up: title tooltip uses its own non-overlapping top-line hover target, leaving the full row click/drag target unchanged. Extended preview regression opens a networkless name tooltip before moving directly into its message preview.

Reviewer follow-up: retain the full-name hover tooltip without a network subtitle. Focused helper regression covers name-only and unchanged network cases. Formatting passes; runtime validation awaits CI.

## 2026-11-18: Failed link previews stay quiet (fix/preview-fail-quiet)

local_link_previews (src/ui/conversation.rs) painted a prominent "Preview
unavailable" + "Retry preview" row when a fetch failed. Now a Failed status
is skipped before any card space is reserved: no row, no button, no 5pt gap.
The match arm stays as a documented no-op. preview_worker.rs gains a
test/demo seed_failure next to seed_fixture. Failing-first test
a_failed_local_preview_paints_no_row drives local_link_previews with a
seeded Failed worker through the shared still-view fixture (generalized to
with_still_view_and) and asserts drawn == false and no actions. Verified by
rustc parse-check only; fmt/clippy/tests run in CI (this Ubuntu box cannot
build the crate: PipeWire headers too old).


## Larger reaction emoji,20 November

Initial13px label inherited from initial commit0cd79a8, no documented size constraint found. Use17px emoji, keep count13px, same chip padding/click semantics. Measurement and painting share the exact mixed-size line. Footer metadata receives26px reacted row height so it does not constrain larger pills. Added font regression; native pixels/execution pending.

## 2026-11-18: Final helper pins from the published whisper-helper-v1.9.5 release

Olli approved publication 14:49. #375 merged (matrix now uploads unsigned
Linux/Windows archives after installer verification). Release
whisper-helper-v1.9.5 published with six assets + metadata JSONs, marked
not-latest: macOS from signed run 44301781725, Linux/Windows from matrix run
44320859629. Every asset anonymously re-downloaded; size and SHA-256 match
the in-job metadata exactly, executable hashes re-verified. artifact() now
carries the real release URLs and recomputed pins; Linux executables are
byte-reproducible across runs, Windows ones are not (pins taken from the
published bytes). Docs updated. Not run locally: no Rust toolchain here.

## 2026-11-18: Pin the six prebuilt Whisper runtimes (publication pending)

Branch feat/local-whisper-pins off main 40ea68e (after #359 and #370 merged).
Wired whisper_runtime::artifact() for all six shipped targets from the
packaging handoff: macOS arm64/Intel from the signed + notarized main-branch
run 44301781725, Linux/Windows from the unsigned matrix build. Verified the
macOS pins independently against the run's metadata JSON and by hashing the
downloaded archives and their whisper-cli executables; the Linux/Windows
values could not be re-verified yet because the main-branch matrix run
44301777978 was still queued and the PR-branch run's artifacts are gone -
they must be confirmed against that run or the published assets. Download
URLs are placeholders (https://invalid.invalid/pending-helper-publication/...)
by design: the helper release is not published, publication needs the owner's
explicit approval, and every size/hash must be recomputed from the published
assets before merge. Docs and changelog updated to say so. Not run locally:
no Rust toolchain on this box; fmt/check/clippy/tests run in CI.

## Restore saved voice and video transcripts,20 November

The private on-disk store already persisted transcripts. Bubble status only read hot memory, so after restart saved text could be searchable while the same bubble offered Transcribe again. Restore exact account/chat/message text asynchronously with bounded concurrent reads, versioned hit/miss cache, and deletion/drop checks. Use the archive reader for bubble text even with the speech engine off. Save/drop/reopen voice/video display and search regression failed against the old getter and passes after the fix. All focused worker tests pass in an isolated production-module harness; native test-target compilation passes. Full app/Mac runtime unverified. No new GUI or release.

## 2026-11-18: Recent grouped sections: activity order, unread filter, dim-on-read

Branch feat/recent-unread-sections. Read README/WORK-LOG; no root agent/board
file present. Approved design (user picked option 4A of the sketches, with the
4C read transition as the default): in the Recent view's grouped list, sections
sort by their freshest chat (stable; Other pinned last), a section with unread
rows lists only those rows plus a "Show all N in {group}" row that opens the
full member list (and folds back), quiet sections list every member, and a
chat opened from a filtered section stays in the filtered list - dimmed via
unread_kept - until the view changes. Unread and Needs me modes keep the saved
drag order and full member lists; the flat Recent list is unchanged. Drag
reorder of headings is disabled in Recent (order is computed); member drops,
folding and keyboard navigation follow the drawn plan, and revealing a chat
lifts a section's filter when the chat sits outside the filtered rows.
controls() untouched (owned by another branch). Tests: section activity order
with Other last, saved order in other modes, unread filter plus expander
toggle, dim-on-read until SetListMode, flat list keeps nothing, keyboard walks
shown rows only. Verified locally: cargo fmt only - this Linux box lacks the
libxkbcommon/alsa/pipewire dev packages, so cargo check/test/clippy run in CI.
No DMG, no release.


## 2026-11-17: Wyoming transcript read as empty (data_length framing)

Branch fix/wyoming-data-length. Read README/WORK-LOG; no root agent/board file
present. Root cause of "wyoming returned an empty transcript" against a working
Parakeet-MLX Wyoming server: the reference rhasspy/wyoming library writes event
data out-of-line (header line carries `data_length`, raw JSON data bytes follow
the header with no newline of their own); the reader only handled inline `data`
and binary `payload_length`, so `data.text` was always empty. Fix consumes and
merges `data_length` bytes for every event before matching, mirroring
async_read_event. Tests: exact-framing repro (fails on main with the observed
error string), framed non-transcript events skipped, framed empty text still an
error; existing inline-data tests kept. Verified in a standalone crate against
the real module sources (this Linux box cannot link the full egui/pipewire lib);
full suite runs in CI. No DMG, no release.

## 2026-11-11: scoped archive/delete batches

Separate feature branch from main. Read README/CONTRIBUTING; no root agent/board/
roadmap/todo/bugs file was present. See docs/archive-delete-batches.md.

Added live capability mapping; all-item UI preflight; explicit scope and final
confirmation; per-item request-correlated results; no automatic retry or silent
local fallback. Removed optimistic Beeper message revocation and archive hiding.
A local Silence promise is recorded only after archive confirmation, not on a
refused/uncertain request. Existing non-Beeper handling remains separate.

Checks passed: cargo check --locked --lib, library clippy -D warnings, formatting,
isolated unchanged capability source test. Full tests, actual UI screenshots,
real bridges and macOS are unverified. New/updated tests need native/adapter CI.
No merge, DMG or live chat mutation. beeper.rs edits limited to capabilities,
map_chat, archive/delete handlers and their fixtures/tests. Pending-media owns
uploads/sends; rebase after it lands. Draft until all validation gates pass.

## 2026-11-11: local flat groups

Branch feat/local-flat-groups, stacked on keymap #281. Implemented one-level
local membership, additive drag with Undo, assignment Apply/Cancel, original-chat
aliases and deduplicated unread totals. Group deletion cannot issue a backend
command. Read README and CONTRIBUTING; no AGENTS/BOARD/CODEX/roadmap/todo/bugs file
exists at the checkout root. See docs/flat-groups.md for behavior and limits.

Passed: membership tests in a standalone crate using the unchanged model source,
cargo check --locked --lib, cargo clippy --locked --lib -- -D warnings, formatting.
Native check used local current PipeWire headers because host headers are old;
no repository dependency or lockfile change. Full tests, Mac runtime and pixels
remain unverified. No merge or release build. Shared-keymap const compile repair
reported to its owner and repeated in this stack.

## 2026-11-11 - Beeper view-once composer visibility

Approved scope: hide the misleading photo View once toggle on Beeper chats. No send/upload changes and no merge order.

- Composer visibility now checks Beeper origin/account identity before showing the existing photo-only control, including restored selected drafts.
- No draft state is cleared or downgraded. The existing backend refusal is unchanged.
- Red-green: compiled the unchanged production visibility leaf as a standalone Rust test module. The Beeper test failed with the old predicate and both tests passed after the guard. This does not claim full native test-suite execution.
- Native demo build passed on Linux. Full native test compilation exceeds this environment's 2 GB memory; final CI and macOS/live-network interaction remain unverified.

## 2026-11-13 - Failure-only media send status

Branch ui/send-status, separate from group redesign. Sending/Accepted/Confirmed
media records paint no pending-status text. NotSubmitted paints an alert with
detail and Retry. Unknown paints an alert with Check history and the detail,
without a blind Retry because the original POST may have been accepted. Normal
sent/delivered/read receipts are unchanged. No send transport changes.

Red-green: a standalone test compiling the unchanged production State failed
for the absent failure presentation method; with the method it passes all five
states. cargo check --locked --lib passes. Full native tests and screenshot are
pending; no macOS/live-network verification claimed. Self-review checked that
Unknown cannot gain a duplicate-send path and that #322's media preview hunk
and #323/#324's contrast/line-wrap hunks are untouched.

Send-status native CI follow-up: one baseline Beeper fixture test failed with
ConnectionReset while 2,149 tests passed. The stub polls a nonblocking listener
but assumed accepted streams are blocking when using read timeouts. Explicitly
set accepted fixture sockets blocking so a preconnected or newly accepted
socket waits for request data rather than being closed on WouldBlock. This
changes test infrastructure only, not Beeper transport or send-status behavior.
## 2026-11-13 - Final group redesign

Branch feat/group-modes implements the approved consolidated sheet: Recent,
Focus, Needs me; static group sections; one group per chat; Other last; merged
manual later mark; next-local-08:00/forever mute; widening find and names-only
switcher. Beeper timed mute is local because the bridge has no duration API.
Old multi-memberships use the first saved section, with single-home assignment
on edits. No hide/collapse/group-focus controls remain.

Self-review caught retained old group toggle shortcuts, stale keyboard tests,
global-search network filtering, mode restore retaining the old queue, and
missing expiry repaint scheduling; addressed before push. Existing #322/#323
conversation changes and line-wrap work are untouched. #286 overlaps app/model/
keys/chats and may need a later rebase.

Validation: cargo check --locked --lib and --tests passed. Standalone assignment
probe fails on the unchanged baseline and passes on this branch; production
next-08:00 probe passes midnight/exact-08:00/DST cases. Initial production edits
preceded tests, so strict red-first is not claimed for the whole feature.
Full test linking/native demo code generation exceeds the local 120-second
execution limit; no test-suite or pixel-verification pass claimed. CI and
runtime capture remain required. No merge or release claimed.

Follow-up: maintainer removed the pre-existing Filters row after the first
capture. It exposed type/favorite/unreplied/category/network/account/label scopes
and link suggestions. Shared palette actions and predicates remain, while
mode selection clears extra scope and startup no longer restores hidden
type/favorite filters. Captures refreshed and visually inspected in both themes.
Updated obsolete favorite/draft ordering tests to the approved latest-first
Recent semantics, preserving legacy favorites-filter ordering. Native demo
build now passes after local shared-library setup; full tests remain on CI.

Maintainer picked sketch A for group headers: static 16-point thin dividers
with 11-point labels. Implemented the same treatment for Other, preserving
single-home row order and drop targets, with no click or collapse action.
Added a geometry/non-click regression (compile-red before helper, check-green
after). Refreshed native dark/light captures; no B/C/D sketch code shipped.

Native-suite follow-up: the grouped path now shares the list's persisted scroll
ID, slide-copy offset, gesture routing, near-top send behavior, and row geometry
instrumentation. Keyboard reveal accounts for static headers before drawing,
including virtualized rows. Recent/Focus/Needs me join the deliberate Tab order.
Migrated retired-chip/mute-duration/favorite-priority assertions to the approved
modes, 08:00 mute, and activity ordering; kept interaction and viewport coverage.
The retired saved scope is cleared from account settings as well as session state.

A standalone headless input probe also reproduced ordinary Tab getting stuck
at the grouped viewport edge on Settings. Rows now retain neighboring geometry
only while a list row holds focus outside the main chat cycle; group-creation
controls reveal their focus too. The same probe now reaches previously hidden
rows with fully visible focus rectangles. The resize-centering test waits for
sidebar/scrollbar settling rather than sampling a transient layout.

The same test-only Beeper fixture socket-mode fix as send-status PR #327 is
included here to keep the independent native CI legs deterministic. Production
Beeper transport is unchanged.

Devin correctly flagged the focused Settings-row fallback as unbounded. Replaced
it with three overscan rows on each viewport edge. The standalone forward Tab
probe still reaches hidden rows; the 1,000-chat benchmark now explicitly focuses
a row on Settings and checks four more frames stay below 20 widgets (13 built).

Second native suite: 2,153 passed and two failed. The resize test grabbed a row
edge, which varies with scrollbar width, instead of the panel resize boundary;
it now reads the panel edge directly. The mute test's retired Always label now
matches Mute forever, and the timed choice explicitly says Until 08:00 rather
than tomorrow (which was inaccurate before today's 08:00). Both new labels use
literal gettext calls.

Third native suite: 2,156 passed, only left-resize failed. A standalone real-input
probe reproduced actual width growth, so the previous test-coordinate explanation
was incomplete. Content minimums were widening egui's resizable Panel during a
left drag. The existing wider pointer strip now exclusively owns resizing, with
the panel fixed to its current saved width (260-520 bounds). Probe: starting
panel edge352, then352/347/342/337/332/327 as the pointer moves left, no widening.
Rebased onto merged send-status main, preserving both work-log entries and code.

Fourth native suite: 2,157 passed; resize passes. Fixed the final focused-row
visibility failure: the scroll area's content rectangle can be wider than its
clip while its scrollbar changes width. Grouped row widgets now cap their
right edge to the actual viewport clip, preserving fully visible keyboard focus.
The standalone forward-Tab probe passes after this change.

Fifth native run: all 2,158 library tests pass. The subsequent portable source
contract still required the retired Filters-menu suggestion list verbatim.
Chat-level Same person? cards remain in merged.rs, capped at three with accept
and dismiss actions. Migrated the contract to assert that shipped bounded path
and that the removed menu stays removed. Standalone rustc execution passes.

## 2026-11-17 About build identity

About reads the package-owned Resources/build-version.txt, written by bundle.sh before signing. Initialization runs before the event loop; About rendering reads memory only. The numeric Info.plist version and update ordering remain unchanged. Non-bundled binaries fall back to Cargo version. Package regression was red before the metadata writer, green after; all 8 package tests and standalone version-selection Rust test pass. Native CI and full packaged UI capture are still required.

## 2026-11-17: Cmd+B linked header

The linked-person renderer did not apply the traffic-light clearance used by ordinary chat headers. With only the 52-point icon rail left after Cmd+B, the green button overlapped the linked name. Added real-input coverage for repeated hide/show at three zoom levels in both themes. Capture and test results are recorded in the PR; never use private chat data as review media.

About build identity is tracked in a separate PR.

## 2026-11-17 - Local Whisper setup (approved sketch C, in progress)

Separate branch feat/local-whisper-setup based on main18416af. Explicit Build
approval follows the first-run sketch; no automatic model downloads. Current
work is a pinned, hash-verified, bounded atomic model installer using the
existing HTTP/hash crates and tempfile already in the lockfile. Move tempfile
from dev-only to regular dependency for private audio and atomic installation.

Planned: engine selection preserving Wyoming, model controls and progress,
signed bundled runtime from upstreamv1.9.5 commitd1be6fde11ac6e0407606b4e42fe72d34add8037,
explicit-auto language, portable bounded process output, shared decoded audio,
real-recording actual-app verification. Source policy/packaging, licensing
notices and all native validation remain to be completed. Not a working feature
yet; no PR or DMG claimed. #357/#358 stay on their separate release track.

Installer checkpoint: production installer test passed in an isolated crate.
Covers bad hash, truncation, oversize, cancellation, atomic success and cleanup.
No network/model download performed. Full library/tests compile was killed for
memory here; no whole-app compile pass claimed. Use serial jobs next time.
Model revision and exact size verified against the live distributor API.

Whisper source-independent checkpoint: explicit Off/Local/Wyoming selection
with legacy Wyoming migration, opt-in settings controls, progress/cancel and
remove actions, background download completion, shared decoded PCM to private
WAV, CLI auto-language, portable bounded output and timeout kill/reap.
Disk-space checks use existing libc on Unix and the OS API on Windows; no new
locked dependencies. Switched download transport to existing ureq for bounded
reads. Local cargo check/clippy --lib --features demo pass with one job.
15 installer/engine production-module isolated tests pass. Full test compile
is too large for this worker and was interrupted after 120 seconds. Native
CI, visual evidence, runtime source decision/bundling and real audio in actual
app remain open. No model download or bundled upstream code yet.

Owner correction 2026-11-17 18:41: download platform-specific prebuilt runtime
and model only on user action; no bundled runtime or Whisper build-time
dependencies. Original phonemsg-01M7N65ZM205EJ3XQEZM659VCK recovered.
Runtime path moved outside signed app bundle into app state. No executable
provider selected yet: official b5454 has Apple dynamic-library XCFramework,
not a macOS CLI. Archive inspected and published SHA256 matched. Linux/Windows
archives exist. Main has reported choices; do not silently choose a third-party
Mac CLI or add a helper distribution. No xattr bypass or weakened validation.

Separate optional helper prep: manual-only workflow fetches pinned official
source, builds standalone helper app, signs/notarizes/staples, checks quarantine
without stripping it, and emits exact archive metadata. No Solmu build invokes
it and no release asset is published automatically. Workflow and build script
are only prepared, not run. Publishing helper plus pinning output URL/size/hash
and implementing verified runtime installation still pending. Existing app
engine controls remain disabled until that runtime exists.

Helper arm64 run44130161632 passed build/sign/notarize/staple/Gatekeeper with
quarantine present and --help execution. Intel still pending. Archive metadata
/downloads/whisper-helper-arm64 captured; no release published. Runtime module
now stages archive, checks exact hash/size, signature+team requirement and
Gatekeeper, then atomically installs outside app bundle. Provider remains None
until a real published URL is available. Download button intentionally disabled.
Model worker now downloads/verifies runtime first, then model. No model fetched.
Actual-app real-recording test still unrun. Public helper download needs a
publish decision separately from unpublished DMG; parent notified.

Adversarial review follow-up: restrict helper job AND caller to public default
branch before signing secrets are used. No more branch dispatch signing.
Arm64 artifact passed; Intel build succeeded but notary credential setup failed
without exposing credentials; remains unverified. Runtime retry replaces invalid
version directory only after fresh verified archive is staged. Runtime signature
and hash rechecked for every transcription, model hash once per worker. A fully
malicious same-user process can still race file paths; no stronger claim made.
ProviderNone and actual-app/mac-specific installer tests remain merge blockers.

## 2026-11-17 - Local Whisper settings presence review

Moved the model-presence metadata probe out of settings drawing to a background
cache with generation-checked results and a repaint notification. Refresh on
startup, engine selection, completed/cancelled/failed install, and model removal.
The view reads only cached state and shows checking while a probe is pending.
A model can be removed even while the runtime provider is unavailable.

Failing-first: the blocked-probe regression failed against synchronous refresh
(refresh waited for a blocked filesystem probe), then passed after background
execution. Three standalone Rust tests pass: blocked probe plus repeated cached
reads, stale blocked result cannot overwrite newer removal, and real file
create/remove refresh with wake. Native rendered-settings regression checks that
file deletion cannot change a repaint until explicit background refresh. Local
library/tests demo clippy and formatting pass. Native execution and new synthetic
light/dark before/after captures are pending. This PR remains unmerged and is not
part of the current DMG; no helper build or publication was resumed.
## 2026-11-17 - Readable sidebar, approved sketch A

Recent replaces All, with no unread/age/mute restriction. Removed the seven-day
unread mode and migrate its saved value and legacy native command to Recent.
Three named buttons and their descriptions replace icon-only tabs. Local group
creation moves to a + beside Groups, with an on-demand, cancellable name popup;
all changes are local and preserve original chats. New native synthetic capture
scenes cover both themes. Existing Unread/Needs me logic and grouping stay intact.

Validation: cargo fmt, cargo check --lib --tests --features demo and library
clippy -D warnings passed locally. Full native tests and pixels await CI.
Regression coverage exercises named labels, popup creation/cancel in both
layouts, old saved-mode migration, mode cycling and no date/unread/mute cutoff.
No sidebar release build yet; combine with About #357 after review and CI.

Sidebar review follow-up: localized the + tooltip/accessibility label and moved
its focus stop after Needs me to match visual and tested order. Both library
and test-target clippy passed locally before this small correction. Screenshot
evidence still awaits native CI; the review gate remains open.

Native #358 gate found popup focus requested during an invisible sizing pass,
a tour cue still seeking the retired All mode label, and a tooltip fixture
whose target moved below the viewport with the fuller header. Focus now waits
for the visible popup pass; tour targets the semantic Recent stop; tooltip
fixture explicitly uses compact rows, matching its existing row-stride math.
Rerun native gate before treating these corrections as validated.

Second native gate: tour and hover fixed; group popup focus/input/create pass.
Escape remained consumed by TextEdit before Popup saw it. Capture Escape
before drawing the field, clear the draft and close explicitly; regression
also checks popup state rather than only a previous-frame widget response.

## 2026-11-17 - Voice and video shared-item sections

Separate Photos/Videos/Voice tabs, bounded metadata-only Beeper listing worker (the old command was ignored), explicit refresh, and audio download/play/jump rows. Per-kind caps cannot let photos crowd out video or audio. Download results update panel rows even outside the loaded transcript. No schema/settings migration. Local library clippy passes; native tests, before/after synthetic screenshots and actual Devin gate remain pending. No private screenshot reused, no release built.

## 2026-11-18 - Optional runtime all-platform follow-up

Merged current main without reverting its transcript, sidebar or workflow
changes. Runtime remains unavailable until approved published URLs and measured
hashes exist; no release publication is part of this checkpoint. Cross-platform
installer now accepts the separately built bin/whisper-cli or bin/whisper-cli.exe
layout, with pinned archive/executable hashes and staged repair. macOS keeps
Developer ID and Gatekeeper checks. Runtime tree fingerprints protect subsequent
jobs without rerunning OS assessment each time.

Review follow-up: reuse valid models, disable unavailable Local selection, clean
owned crash leftovers under an advisory lock, remove runtime and model off the UI
thread, retain the selected engine on removal failure, and avoid creating install
directories for users who never downloaded. Bounded transcription preserves Ogg
fallback and downsamples incrementally before the five-minute PCM cap. Changelog
states that this limit applies to Wyoming too. Local demo library/test Clippy
passes; 27 production-module engine/installer tests and ten workflow tests pass.
Native regressions and all-platform real application verification remain pending.
## 2026-11-18 - Whisper helper packaging matrix

Six-platform packaging pipeline for the optional Whisper helper (#359 option A), separate from the signed default-branch macOS workflow: `packaging/whisper-helper/` (pins, fetch, Linux/Windows builders, smoke tests, metadata emitters, runtime README template) plus `whisper-helper-matrix.yml`. Linux builds in a debian:12 container (Debian 12 baseline, ldd allowlist guard, OpenMP off so no libgomp), Windows links the MSVC runtime statically and packs .tar.gz with system tar.exe, macOS reuses the existing unsigned bundle script. Every leg runs an inference smoke test (pinned tiny model + JFK sample) and prints per-target metadata JSON; Linux and Windows also run the #359 installer's real-app smoke test (pinned installer commit) with the produced archive, verified Base model and public JFK sample; unsigned macOS legs skip it because Gatekeeper verification must not be bypassed. Nothing is uploaded, cached or published, and the workflow requests no secrets. The linux/x86_64 path was run end-to-end locally (fetch, build, archive, smoke, metadata); the other five legs are CI-verified on the PR. Final pins for `src/whisper_runtime.rs` are computed from the published archives (signed/notarized on macOS) when the maintainer publishes.

CI round 1 fixes: PowerShell pin parsing now strips pins.env's bash single quotes (shared read-pins.ps1; the phrase check had failed on a correct transcript); Windows ARM64 builds with GGML_NATIVE unset (pinned GGML requires MSVC ARM native; MSVC targets the ARMv8.0 baseline anyway); Linux metadata step chowns the root-owned docker output first. macOS legs were already green.

## 2026-11-18 - Group by section header switch

Approved option A: removed mode explainer text and replaced the passive Grouped/Flat list label with the shared switch widget. Existing Cmd/Ctrl+G and the switch use ToggleListLayout and keep per-mode settings. Shortcut appears only on hover; + remains independent. Focus order and pointer/keyboard behaviour have regression coverage. Tests, synthetic before/after pixels and reviews pending. Incoming-message section sorting is separately coordinated.

## 2026-11-18 - Long bubble collapse, approved label A

Separate feature branch. Bodies over 25 rendered rows are clipped after row 25,
including blank lines, with Show more (+N lines) and Show less. Expansion is
session-only and scoped to local account, source and text revision. The complete
message/markup/transcript stays intact for copy, reply and forward; link targets
are clipped with the body. Hidden count is recomputed at the actual wrap width.
Failing-first row-limit test observed, then fixed. Native pointer toggle, resize,
blank-line and full-transcript coverage plus real dark/light collapsed/expanded
capture scenes added; native results pending. No avatar, menus, #359 or DMG work.
## 2026-11-18 - Local avatar customization (Contact info entry)

Approved option A: Customize avatar in Contact/Group info opens a local editor
with image or initials/colour, preview, Save/Cancel and Reset to default. No
right-click entry added. A shared avatar-painter override covers sidebar,
favourites, chat rows, headers and info without changing source profile photos.
Keys include the local account and exact source/account/chat identity; linked
members share the override. Image import is bounded, decoded and re-encoded as
a metadata-free square PNG off the UI thread. Prepared-image write must succeed
before settings adopt it. Files stay outside the disposable source-photo cache.

Failing first: production image import tests rejected the pass-through stub on
invalid image data. The fixed image/identity module passes three isolated Rust
tests. Native UI tests cover opening from info, cancellation, save/reset,
pending-picker cancellation, image persistence and linked identity handling.
Native compile/tests and real dark/light demo shots are running through the
existing shots-only workflow; no native result or visual verification claimed
yet. No #359, helper packaging or release/DMG work included.
## 2026-11-18 - Context menu key hints, approved sketches

Separate feature branch. Message menu owns exact Reply Cmd-R, Star Opt-Cmd-S,
Pin Opt-Cmd-P, Save Opt-Cmd-B and existing Forward Cmd-L chords against its
message. Chat menu owns Archive Cmd-E, Deal with later Cmd-I and Info Opt-Cmd-I
against its chat, not the open background chat. Global shortcuts defer while a
popup is open. Hints use the shared shortcut registry/platform notation. No
avatar right-click entry. Native target/collision tests and dark/light capture
scenes added; results pending. No release, #359 or DMG work.

## 2026-11-19 - Code panel row kinds repair (#388), hyphen-in-code root fix

PR #388 fixes the five code-panel test failures #382 merged with. Row kinds
now place blank rows by their newline's character position inside a block's
content bounds instead of inheriting the previous row's kind, so the dropped
fence markers' blank rows stay plain while a blank line inside a fence stays
code. Code tokens no longer hyphenate, since a hyphen in code shows a
character that was never typed. That did not fix the width failure: CI on
4ea9c98 still measured 22-char rows at 201.3125pt in the 200pt panel. The
real cause sits in the balancing planner. Every mid-word split charged
FORCED_SPLIT_PENALTY (1M), so packing an unbreakable string into more lines
cost millions per extra line, while overflowing the cap by 1.4375pt cost
slack^2 x OVERFLOW_PENALTY, about 2000, per row. The planner saved lines
and overran the cap on every row. Now only a word's first forced split
pays the penalty; splits of an already-split word are free, so a fitting
plan always beats an overflowing one. A short word wider than the cap
still overflows in one piece rather than splitting. Reproduced against the
real fonts and egui layout in a local lab (rows now 192.1875pt) and pinned
by a failing-first planner test at the exact CI metrics. The width test is
back to a 0.5 px bound, and a new test fails on any hyphen glyph in a
laid-out code block. No release, #359
or DMG work.

## 2026-11-19 - Copy code button floats above the panel (overlap repair)

The Copy code button painted at the panel's top right inside it, over the
code text whenever a row reached the right edge (visible on narrow panels
like two short shell commands). It now hangs off the panel's top right, in
the blank row the opening fence's dropped marker leaves, so it can never
cover code. A first version hung it below the panel, but a collapse clip
cuts a long block mid-panel and the clamped panel bottom sits at the clip,
which left the button outside the visible body and unreachable (Devin
finding on d0034ec). Top placement stays visible whenever any of the
block is. The panel geometry is shared (code_panel_rects/
copy_button_rect); one test asserts the button rect intersects no code
row, another that it stays above a mid-block clip. A third pins the
button's actual response rect: Ui::put expands a themed Button to the
28pt minimum interact height, which leaked nine points into the first
code row and intercepted selection drags (Devin finding on e4286bc), so
the label was first painted by hand over an exact allocation in the
reserved band, but that control had no accessible label (Devin finding):
it is now a real Button in a child UI whose interact height is capped at
the band, pinned by an accesskit tree test. No release, #359 or DMG
work.

## 2026-11-19 - Outgoing collapsed text alignment

Owner screenshot shows long outgoing text left of its bubble. The collapsed
body painted a child at the cursor minimum before the right-aligned parent
allocated the row. Allocate first and use that exact rect for painting and
clipping. Incoming and outgoing containment regression added, plus synthetic
outgoing demo fixture and an explicit before/after evidence workflow. No local
Rust toolchain; CI and evidence run must validate before merge. No DMG dispatch.
## 2026-11-19 - Local message display masks

Distinct Hide in Solmu action, not bridge Delete for me. A small placeholder
keeps Unhide available after restart. Only exact source/message identities are
persisted beside local bookmarks; original messages are not deleted. Hidden
chat albums use individual rows so masks cannot hide sibling attachments.
Tests cover identity isolation, serde round trip and no backend command.
No local Rust toolchain; CI and synthetic before/after evidence still pending.
No DMG dispatch.

## 2026-11-19 - Reveal focused local Unhide controls

The hidden-message early return skipped the conversation focus reveal path.
Call reveal_focus on Unhide before custom Tab registration and preserve
keyboard-navigation mode, so offscreen placeholders scroll into view. Added
a small-scroll-area regression that tabs to a placeholder below the viewport.
No appearance change; prior inspected synthetic captures remain representative.
Local Rust execution unavailable; CI must validate this regression.

## 2026-11-19: Fix PR #402 CI (clippy + album viewer regression)

- Clippy: the `Api::download_media` convenience wrapper is only called by
  unit tests, so `cargo clippy` flagged it as dead code. Marked it
  `#[cfg(test)]`.
- `the_album_follows_a_chat_while_the_viewer_is_open`: the rewritten
  `MessageDeleted` handler collected removed ids only from the loaded
  conversation, so a message present only in the viewer's album (the
  fixture's case, and real chats whose page is not loaded) stayed in the
  viewer. The handler now also collects matching ids from `viewer_media`
  before forgetting them.

## 2026-11-19: Keep the selected attachment across forward retries (Devin security finding)

Devin's re-review found that a failed plan dropped the attachment selection:
`plan_forwards` canonicalized the source id and only then fetched the message,
so a fetch failure left the retried item with neither its suffix nor
`item.attachment`, and the retry expanded to every attachment. The selection
is now recorded on the item before the fallible fetch, and a regression test
drives a failed plan followed by a retry through the mock server.

## 2026-11-20: Remove the bridge album evidence workflow before merge

Owner decision: the per-PR evidence workflows are not kept. The
`bridge-album-evidence.yml` workflow (failing-first test plus before/after
captures in both themes) served its purpose on this PR and is removed before
merge; the mapping and regression tests it proved remain in normal CI.

## 2026-11-20 - Reject false-green server inventory diagnostics

During the existing-server reliability audit, the read-only endpoint checker
accepted an error-shaped chat or history response as an empty successful page.
Validate account and chat identities, items arrays, pagination flag and cursor
types, and sampled history structure before printing a summary. Invalid server
JSON yields a nonzero exit with no private payload. Failing-first regressions
cover these cases, valid empty inventory, and the CLI exit/output boundary.
No real accounts queried, no native Mac run, no release or DMG dispatch.

## 2026-11-20 - Keep state when Server pages omit items

The reliability audit found the app adapter also accepted error-shaped HTTP200
JSON as an empty final page because items defaulted to an empty vector. Require
the items array so existing error paths preserve the last good chat list,
history and search continuation. Tests cover disconnected inventory without a
Chats replacement event, legitimate empty inventory, malformed history, and
search retaining results/cursor across refusal and successful retry.
No real Server query or UI-layout changes; native/live acceptance unverified.
## 2026-11-20 - Unknown reconciliation on malformed Server search

## Attachment-pencil handler,20 November

Production previously neither compiled the picture-edit module nor routed InspectPicture/ApplyPictureEdit. Both now run through the existing local attachment-action worker, independently of Server/offline status, emitting targeted results. Output goes to uniquely named disposable beeper-edited-* files at the account media cache root, registered for ownership, trimming and clearing protection, never over the original. Thread-start failures answer the waiting action. Existing attachment-ID checks still reject stale results.

Native library/test-target compile passes.418 portable adapter tests pass, including real routing that inspects an8x6 PNG, applies3x4 crop, verifies output dimensions and untouched source, and receives a missing-file error while disconnected. Harness stages real picture_edit/sticker_store sources. No live Mac pencil/crop/save roundtrip or new UI design claimed. A local disk-cache-full interruption was recovered by clearing disposable build caches before rerunning the suite.
The Server reliability audit found that the scheduler interpreted a missing
search items array as NotFound. That is not evidence that an uncertain send
has no existing copy. Require items so malformed search leaves reconciliation
Unknown. A failing-first real-HTTP regression reproduced NotFound before the
fix; valid-empty pages still report NotFound. No automatic resend policy is
changed, and no real messages or Server configuration were touched.

## Shortcut edit targets,20 November

Owner reports Up selected an older message. Source confirms the shortcut deliberately skips non-text rows (Beeper attachment edits are unsupported), not an index decrement. Conversation merge sorts by timestamp/history order. A separate real gap reproduced: hidden, Pending and Failed own text rows could become shortcut edit targets. Reject unsent rows in can_edit and hidden rows in the shortcut. Failing-first extracted production-method fixture:3fail/1pass before,4pass after. Added native App regression for hidden/pending/failed, latest sent/read and captioned album-member boundaries. The extraction uses simplified model scaffolding, not the full App suite. Full native CI remains required. Original older-target screenshot cause not proven; no cache/off-by-one claim. No editing-highlight UI changed.
## Code block breathing room,20 November

Fenced code has10pt horizontal inset, extra bottom space,1.4x line height and a reserved20pt accessible Copy code header inside the panel. Layout row positions, not copyable indentation/blank lines, supply the spacing, in cached and fresh paths. Actual synthetic before/after Linux screenshots inspected in dark/light: header separates from code, left/bottom no longer crammed, prose remains outside. New geometry/copy regression plus updated response-height assertion compile; execution/Mac/PR-hosted evidence remain gates. No release.
## Transcript reading alignment,20 November

Ready voice/video transcript text now forces left alignment independently of outgoing bubble placement and has plain double quotation marks. New layout regression checks quoted multiline text has a common left edge under an outgoing layout. Both-theme actual synthetic Linux outgoing voice captures inspected. Native test-target compile passes; native test execution and Mac pixels remain gates. Richer transcript styling/collapse and moving the action outside the bubble remain sketch-only.
## Finder media-tool resolution,20 November

Video transcription invoked ffmpeg by bare name; Finder-launched macOS apps may lack Homebrew in PATH even when the tool is installed. Resolve executable absolute paths from PATH then macOS Homebrew Intel/ARM and MacPorts bin directories. Use the same resolver for animation ffmpeg and ffprobe. Missing transcription tool errors list searched directories. No existing ffmpeg override was found. Focused resolver tests pass with fake install directories, precedence, missing-tool diagnostics and relative-directory rejection; the fallback discovery test failed before resolution was implemented. Native library/test-target compilation passes. Real attached MP4 audio extraction passed with the same ffmpeg arguments separately; packaged Mac acceptance is unverified. No new UI or package publication.
## Readable batch-result banner,20 November

Batch archive/delete result notices use resolved chat titles and explicit Archive chat/Delete message for me/Delete message for everyone labels, not raw room/message IDs. Accepted is explicitly not completion confirmation; waiting and failed/uncertain states say not to blindly retry. Technical error details collapse, and dismiss clearly says action results. Previous-connection history never resolves an old identity against the current session. Missing chats say Unavailable chat.

Native test-target compile passes, regression covers labels/states/no raw IDs; execution pending native CI. Actual synthetic Linux dark/light screenshots inspected: wrapped label and dismiss button are readable within the sidebar. No Mac pass.

## Group-member chat search,20 November

Cmd-K, global/sidebar chat matching and palette include full loaded member display names and bridge-provided names for named groups, without changing the visible group title or fetching metadata from paint. Locked groups stay excluded from switcher/palette. Unknown or unloaded membership cannot match yet. Contact alias editing remains sketch-only.

Production helper regression fails with the previous title-only terms and passes after including members. Native test-target compile passes with app-level regression covering Cmd-K/global/palette/title/locked exclusion. Full native test execution was attempted before the fix but exceeded local build timeout, so no claim that the actual end-to-end regression has run red/green; CI must execute it. No Mac pass.

## Loaded reply threads and routed connectors,20 November

Original messages show their known loaded reply count, opening an in-place thread with Back to full chat. The full-chat scroll state is retained separately. Reply graph identities include source chat and message; hidden/revoked/unloaded sources do not contribute. Shared rendering covers ordinary and linked views. Hover/focus connectors use exact inner-facing bubble-border ports and an orthogonal visibility grid with bend/length costs and padded obstacles; corners are rounded within clearance. No safe route or offscreen endpoints produces no line; Original jump remains available.

Three production graph tests and three production router tests executed directly, all pass. Native library/test-target Clippy passes with warnings denied and actual Linux binary builds. Full native app test execution did not finish within local compilation timeout. Actual synthetic app count/filter/hover/back pixels inspected; no live account use. Review media remains private; maintainer waived the screenshot requirement for this PR only at14:27. No merge or release.

## Authenticated automation product decision,20 November

Updated PRODUCT.md and CONTRIBUTING.md to permit scoped authenticated API, CLI and MCP read/send access including WhatsApp, replacing the previous blanket exclusion. Read grants do not authorize writes. Revocation, explicit destination limits, loopback default, request validation, metadata-only auditing and remote-transport decisions remain requirements. Documentation only; no server, grant, token, installation or send created.

## Thread CI follow-up,20 November

Mac CI executed the thread changes and found new test texture-delta cleanup
mistakes plus album accessibility/navigation regressions: using any reply link
to force every message into a separate row split unrelated media albums. Keep
the normal album grouping and register each member's exact thread identity on
the album's shared painted bounds. Clear texture deltas in the new seeded
fixtures. Native all-target/all-feature Clippy passes; local targeted application
test execution exceeded120 seconds during compilation and has not run. CI must
recheck the three existing demo failures, including right-click-beside-message.

## Restore overlapping consecutive bubbles,20 November

Regression traced to #355, which replaced #246 seam overlap with separated rows. Restore6px overlap using current-pass predecessor geometry, older-edge repaint and covered hit-test clipping. Keep current width bands and every-body top tails. Selection and hard-boundary rows remain separate. Native tests updated for geometry, scroll and covered menus, and both-theme group-stack app captures added to the existing Mac CI smoke path. No real chat sent, no package published. Local native build/check execution remains pending after missing Linux development dependencies and bounded compile-time attempts.

Review follow-up: clip enlarged text-selection targets below the overlap cover, including command-click and double-click gestures. Reserve the full nine-point replay strip as bottom padding in both skins so background repaint cannot erase older content. Added seam gesture and padding regressions. Actual Linux synthetic both-theme group-stack captures inspected: final glyph rows and colored shadows remain readable. Native test linking exceeded the local execution bound; test-target compilation and fresh CI are distinct checks, not a claimed runtime pass.

### 2026-11-20: combined tail and overlap regression fixtures

The macOS failures exposed two obsolete per-message tail assertions and a
synthetic command-click that omitted egui's held-modifier event. Assert tails
only on run heads, require tail-less follower shadows, and emit
ModifiersChanged before the seam click. No production behavior changed.
All-target, all-feature Clippy passes. Native targeted test compilation timed
out while rebuilding dependencies; CI must execute the tests before merge.
## 2026-11-20: Reconstruct Markdown when editing rich messages

Owner requested retaining editable Markdown, then explicitly chose reverse
conversion rather than duplicate source storage. Prepare edit reads the current
exact own message, reconstructs Markdown from rich HTML, and verifies a local
CommonMark semantic round-trip. Unsupported or lossy constructs refuse before
changing the composer. A request generation, local account, chat, target and
unchanged draft guard reject late replies. No write occurs until explicit send.
Both fresh sends and edits pass Markdown in the API text field. Beeper's current
docs say both use the same rich-text conversion. Retrieval exposes rich text,
not original marker spelling. No source store or schema migration was added.

412 portable production-source tests pass, including rich reconstruction and
exact message/account/ownership refusals; native all-target/all-feature Clippy
passes. Four converter tests include13 markdown-rich-markdown-rich cases with
byte-identical CommonMark rich output. This is not live Beeper/WhatsApp proof.
Full native UI tests unrun. Demo compilation was killed by the environment;
visual capture remains unverified, not waived. No real message/account touched.

Review follow-up: validate every rich element and attribute before conversion,
including code wrappers and list items. Refuse nested code-block breaks/links,
styled code/list items and reversed lists. Preparation errors are structured
Unsupported/Unavailable values, translated with literal gettext at the UI
boundary; backend detail strings do not reach the toast. 412 portable tests pass
again and native all-target/all-feature Clippy passes. Private actual app
before-dark, after-dark and narrow-light pixels now inspected after a reduced
debug binary build. Composer shows Markdown hyphens and bold markers rather than
rendered bullets. No screenshots published; per-PR media gate remains held.

Added an executed local HTTP wire regression: fresh POST and edit PUT both
submit the same Markdown text byte-for-byte in the JSON text field, never
display bullets/renderer markers. 413 portable tests pass; Clippy passes.
This verifies Solmu's transport contract, not Beeper's downstream conversion.
## Scoped message automation,20 November

Implemented exact account/chat messages:send grants, old-read-token refusal,
bounded authenticated loopback POST, metadata-only durable claim/outcome audit,
revocation rechecks after identity lookup and disk claim, and no automatic retry.
Added solmu-control text-file CLI and stdio solmu-mcp using the same API. Modern
MCP2026-07-28 per-request metadata/discovery plus2025-11-25 compatibility; no
remote MCP listener. Clients disable redirects, proxy routing and transport retries.
Current app code constructs only the Beeper backend, so this serves the configured
network connections including WhatsApp through Beeper. Earlier inherited native
WhatsApp-mode notes do not describe a second live backend in this fork. Multiple
origins and direct/standalone protocol login remain out of scope for this slice.

Executed109 tests in an isolated build using actual production modules (only
merged Person/Member data shapes stubbed):85 unit tests,16 existing readHTTP,
4 writeHTTP/actualCLI,4 MCP/CLI protocol tests. Native lib/bins/test-target Clippy
passed. Own review found and fixed POST pagination leakage, unbounded total socket
read time, stale-grant check after disk claim, invalid token options, and Windows
directory-sync incompatibility. Final all-target/all-feature native Clippy, formatting and diff checks pass;407 existing portable adapter tests also pass. Own adversarial review found no remaining issue in these paths.
No real token, service, account query, live send, media upload or release created.
Full application tests and native Mac execution not run locally.

## Automation independent-review fixes,20 November

Devin found five real issues on8b46654: stale PID-lock recovery could delete a
new owner's lock and lose send claims, Windows PID locks never recover after a
crash, empty relative parent broke Unix directory sync, local people paths were
rewritten to the upstream root, and early denied HTTP sends missed receipt audit.
Journal transactions now hold a cross-platform OS file lock, never unlink it,
and release automatically on process exit. Local people paths stay local, empty
parents mean current directory, HTTP POST receipts precede denial paths and
unclassifiable malformed heads get anonymous receipts.113 production-module tests
pass, including a killed lock-holder subprocess followed by eight concurrent
receipt/claim writers proving one retained claim, relative-path restart, denied
HTTP receipts, and actual-client people/history routes. Native all-target/all-
feature Clippy passes. Windows runtime and fresh independent CI/review pending.

## New-message Mac CI follow-up,20 November

Mac CI executed2466 passing tests and found two failures: the background composer
still inserted Enter while audience results owned shortcuts, and a new viewport
fixture dropped texture deltas. Disable the background composer UI and surrender
its text focus while results are visible, rather than merely blocking Send.
Clear the fixture's deltas. Native all-target/all-feature Clippy passes; these
actual app regressions await CI rerun, not claimed executed locally.

## Compact list layout,20 November

Claim: Instinct, branch `feat/compact-list-layout`, worktree
`/home/sandbox/solmu-compact-lists`. Owner chose sketch1. Wrapped list rows now
hang under their content rather than the bullet. Marker width is measured once
per prepared body and retained with its cached metadata. The balanced and
greedy paths reserve the indent; inserted break bytes still map to unchanged
copy text. Ordinary/RTL text is unchanged; monospaced rows are not shifted.
The separate Markdown fidelity PR owns source HTML's doubled list newlines,
not this branch. No invented spaces inserted into the message or bold spans.

Four helper tests executed against actual egui galleys: prefix identification,
non-list refusals, greedy continuation rows, balanced inserted-newline handling.
Native library and test-target compilation passed; new complete markup tests
compiled but not executed locally. Private before/after pixels from a smaller
synthetic egui renderer fixture were inspected: continuation rows align with
content. These are not native app captures; whole-app layout, interactions and
PR-media requirement remain unverified. No screenshot waiver assumed for this
new PR; no committed or externally hosted review images. No native link retry.

#436 first macOS run: 2496 tests passed, one new fixture failed before its
assertions because it used the default context without installing the app's
named Inter bold font. Both new fixtures now call `theme::install`, matching
the existing prepared-layout tests. No production fallback or assertion was
removed. All selected CI jobs and Devin must pass again on the new head.
## Markdown fidelity audit follow-up,20 November

Claim: Instinct, branch `fix/markdown-fidelity-audit`, worktree
`/home/sandbox/solmu-markdown-fidelity`. Owner approved fixing the audited
losses as one separate PR. This branch is based on #434 pending its merge;
not part of #434, #435, or the separately approved compact list layout.

First failing-first regression reproduces hard-break and mixed nested-list
edit refusal. Source signatures were counting CommonMark serialization
newlines after br and before nested lists as inline spaces. Normalize those
boundaries only, retaining actual inline spaces. Both fixtures now pass,
with all six reverse-converter tests passing in the production-source
portable harness, including the original13 CommonMark round-trip cases and
unsafe-markup refusals. No display-adapter audit fixes yet. Full native
CI/review and broader audit regression suite still required.

Display-audit progress: failing-first tests reproduce heading-level loss and
pretty-list blank lines. Preserve heading level as explicit # prefixes,
paragraphs as blank-line-separated blocks versus a single br, nested br in
pre as code newlines, table cells as a readable delimiter-separated fallback
without leaked HTML tags, and ignore whitespace-only HTML list source runs.
Updated three existing paragraph fixtures for the intentional separation.
429 portable production-source tests pass with this in-progress branch.
Escaped-literal markers and reversed ordered lists are still unresolved; no
claim that the full audit is fixed and no PR opened before that work is ready.
## Preserve ordered rich-text lists, 20 November

Claim: Instinct, branch `fix/preserve-ordered-rich-lists`, worktree
`/home/sandbox/solmu-ordered-lists`. Reported numbered sends appeared as bullets.
Root cause is the display adapter: `plain_rich_text` ignored ol/ul context and
forced every li to a bullet, with an old fixture explicitly blessing that loss.
Outbound `send_text` already posts the original Markdown without this converter.
Track nested list counters and numeric start/value attributes, preserve ul
bullets, and share the existing conservative attribute scanner with href.
Indentation is capped and counter overflow saturates. No bullet spacing or bold
layout implementation; those remain sketches awaiting the owner's choice.

Failing-first extracted production-function reproduction: nested ol start=3
returned bullets before the fix, then passed with numbering. Full portable
adapter suite passed 422 tests, including a local HTTP wire check that numbered
Markdown is identical on send POST and edit PUT. Applying this patch to #434's
current source passed 427 portable tests, including the reverse converter and
its CommonMark round trips. Full native Clippy hit the execution time limit
twice, without a diagnostic; not claimed passed. Actual downstream WhatsApp
receipt was not inspected and no real message was sent. No screenshot waiver
for this PR assumed; separate ready PR with its missing review media noted.

## Actor-aware reaction previews,20 November

Preserve original ownership separately from aggregate reaction actors. Incoming reactions to own message say to your message, our reaction to theirs says You reacted ... to the message. Mixed/unknown identities use neutral Reactions wording, never infer latest from array order. Chat inventory and history/poll mapper use account identity; own originals can identify self from their sender. No delivery tick or original group-sender prefix on reaction previews. Owner approved English-only reaction wording now and full i18n as future roadmap work, not implementation. Native compilation passes; tests and app pixels pending CI.

Owner confirmed English-only reaction wording and later full i18n on20November.
Recorded future i18n in ROADMAP.md only, no locale implementation or catalog edits.
Each English string has its own literal gettext call for later extraction.
Exact portable staging passes429 tests, including actor/ownership, unknown/mixed
identity and reaction-order regressions. Native test-target compilation passes.
No native app captures are available and no per-PR screenshot waiver assumed.
No claims of latest reactor from an unordered aggregate, no real messages or release.

#438 review follow-up: both sidebar search predicates now match reaction
emoji metadata separately from the original summary. Added a native regression
for emoji-only queries, scoped outside-match counts and locked-chat exclusion.
Native test-target compilation passes; native execution awaits fresh CI.
The media-only finding remains open, no waiver assumed.
## Markdown fidelity audit completion,20 November

The audit fixes each reported readback loss separately: heading prefixes,
paragraph separation versus a hard break, breaks within preformatted text,
table cells/rows without leaked HTML tags, source-whitespace-only list runs,
reversed ordered counters (including direct-item-count defaults and minimum
integer saturation), and literal HTML style markers. Literal characters carry
a nonprinting renderer hint distinct from emitted semantic styles; inline
parsing removes the hint for rendering, copy and link detection. Native
backslashes and the shrug's slash-adjacent underscores stay untouched. Link
label comparison strips only those marker hints before comparing destinations.

Nested mixed lists and single hard breaks now reconstruct safely for editing.
Each refusal change has a failing-first regression and safe/unsafe round-trip
checks. Unsupported semantics still fail closed. Exact source spelling is not
recovered; original HTML remains the source, not a second stored Markdown copy.

Validation: 437 portable adapter/reverse-edit tests pass. Replacing the harness's
markup leaf stub with extracted, unchanged production text-parser functions and
actual mention-token helpers, plus one mapper-to-parser acceptance test, passes
463 tests, including 25 text-parser tests. This is not a whole-app test run.
The reverse-list and literal-marker new tests failed before their fixes. Native
`cargo check --locked --tests -j1` passes with incremental disabled; native tests
are compiled, not run. A preliminary check exhausted disk space; old local
build caches were removed and the check completed. No native linking retry.
Review screenshots and actual Beeper/WhatsApp bridge round trips remain absent;
no new per-PR visual waiver is assumed. Existing #434 and #435 waivers do not
cover this follow-up. No review media committed/hosted and no real sends.

#437 review follow-up: literal marker hints are now normalized at loaded
history search, archive SQL matching and result-snippet boundaries, not only
at painting/copy. A shared borrowed normalizer keeps unhinted loaded search's
no-allocation path. SQL removes only marker-plus-hint pairs, preserving native
separators elsewhere. Added mapper-to-loaded-search/snippet regressions and
native archive global/scoped-search tests. Actual production SQL was executed
against text, caption, URL and literal-marker rows. Native test-target check
passes; portable suite with actual parser/search functions passes. Full native
archive-test execution still awaits CI. Rendering representation is unchanged.

#437 second review follow-up: text_matching now normalizes only its matching
predicate and retains the protected source line for preview_line's one parse.
Added a native application regression through text_matching and preview_line
for literal stars, standalone backticks and filenames. The shared normalizer
is now a small real module staged by the portable checker instead of a helper
hidden behind its util stub. The repository's exact portable staging command
passes438 tests; native test-target compilation passes. Retargeted to main
after #434 merged; retained all follow-up fixes while reconciling its squash.
#433 Linux all-features run passed2514 tests and failed the linked-minute
fixture's first-clock assertion. Its WhatsApp times are fixed at today's18:40,
while Signal was still relative to wall time; near18:40 those samples
interleaved and correctly split the source run. The linked-minute fixture now
places Signal after the replaced WhatsApp run, preserving both sources. The
regression freezes18:40UTC, the problematic period, without loosening any clock
assertion. Native test-target compilation passes; full execution awaits CI.
Production bubble/footer logic is unchanged.

The same linked-minute fixture failure affected #437 Ubuntu (2523 passed, one failed). Reused the identical fixture-only correction from #433; no audit or production code changed. All exact-head CI/review gates restart.

#424 review follow-up: natural width planning previously omitted the new code inset, then rendering subtracted it from the already settled text width. Fenced bodies now use the same cached padded layout for both timeline planning and per-bubble fallback. Added a14-line conversation width regression keeping the snippet below the collapse threshold. Native all-feature check passes; runtime remains CI-gated.

#424 Mac runtime:2546 passed,2 failed. The compact-list fixture still expected the pre-inset180pt code cap; it now expects160pt while retaining zero list-indent assertion. New narrow-code regression caught shaped overflow after balancing disabled wrapping. Fenced prepared jobs now retain their hard inner shaping cap, including trailing whitespace. No assertions removed; width/copy regressions rerun in CI.

#424 zoom review: prepared and break-plan caches now key the current pixel scale as well as point width and font generation. Regression cycles five scales at unchanged widths and compares cached row classifications/geometry with freshly prepared layout. This prevents scale rounding from reshaping a finite-width code job against old row metadata.

## Terminal read synchronization404,20 November

Linked-person reads fan out to each exact source. The read command used the generic Info toast for every HTTP failure, unlike history/poll terminal404 handling. A missing source now becomes unavailable for read synchronization until reconnect, logged once without identifiers. Local read clearing remains independent; no remote receipt is claimed. Other sources still synchronize;403/500 and transport errors stay visible. Read-only never posts. Three focused production-module tests pass, with the404 test first failing against the previous generic-failure behavior. Native test-target compilation passes; no live Server or Mac validation. No package publication.
## 2026-11-20 - Send Later uses the chat bridge identity

The app sent its local profile number as account_id, so the scheduler correctly
rejected real bridged chats before queuing. Resolve the account from the
selected chat instead. Unknown or blank identities stop locally without
clearing the draft, and linked-person preferences cannot change the account.
App regressions cover routing, quote/replacement preservation, and refusal.
A real-daemon fixture test verifies a separate enqueue client exits before
due time and the daemon still delivers once and persists Sent. This does not
verify the user's live Studio installation or real-network delivery.

## Scheduler persistence failure,20 November

Daemon now exits nonzero on any queue.save failure, before dispatch proceeds or control HTTP success is sent. Durable Sending recovers as Uncertain, no retry. Subprocess regression verifies save failure cannot return to caller. Existing closed-client acceptance verifies direct queue.json and restart/no-duplicate. Runtime test execution pending focused harness.

## Favorite marker placement,20 November

Implement approved sketch5: paint-only hollow heart in avatar left gutter; existing network badges stay right. No independent click target or favorite toggle. Pure geometry regression checks compact/regular rows and no avatar overlap. Executed native tests/pixels pending CI.

## Restore saved voice and video transcripts,20 November

The private on-disk store already persisted transcripts. Bubble status only read hot memory, so after restart saved text could be searchable while the same bubble offered Transcribe again. Restore exact account/chat/message text asynchronously with bounded concurrent reads, versioned hit/miss cache, and deletion/drop checks. Use the archive reader for bubble text even with the speech engine off. Save/drop/reopen voice/video display and search regression failed against the old getter and passes after the fix. All focused worker tests pass in an isolated production-module harness; native test-target compilation passes. Full app/Mac runtime unverified. No new GUI or release.

## Encrypted derived transcripts,20 November

Production transcript readers/writers now use a local_transcripts table in each account's existing SQLCipher archive, with the archive's existing OS-keyring key and no plaintext fallback. Legacy text migrates by account in a transaction, commit with synchronous FULL, exact text readback, then plaintext-file unlink. Failed unlock, conflict, verification or purge prevents migration from silently counting as done. Existing backups/snapshots and storage-level deleted plaintext are not retroactively erased. OS-keyring access by apps already running as the user, admins and compromised logged-in sessions are not prevented by encryption at rest.

Account unlink/logout purges only that account, invalidates queued results and closes our DB handle before account removal. Chat deletion/clear/search/restart retain their worker paths. Global text byte cap stays32MiB across accounts. Tests: three real SQLCipher module tests pass for wrong-key fail-closed/unkeyed read refusal/no plaintext markers, voice+video restart/search/account scope/removal, and verified migration/purge/conflict/no-account preservation.20 production worker tests pass including account logout late-result suppression. Native test-target compile passes; native app test execution and Mac Keychain/migration remain unrun. Existing source fixture harness uses test keys, not a real OS keyring.

Review follow-up: fresh Beeper profiles may have only beeper-drafts/drafts.db, not archive.db. Transcript storage now safely initializes the encrypted archive.db only inside an existing non-symlink account directory, retaining removal refusal. Quota and insert now share one account transaction, avoiding a committed save becoming failed/stale because another account cannot unlock. Tradeoff: quota is32MiB per account, not a global shared quota. This isolates accounts. Four SQLCipher tests pass including fresh Beeper directory selection/initialization with injected test key and an unavailable other account; actual OS-keyring constructor remains a Mac gate. Removal warning translated at UI boundary. Native test-target compile passes.
## Encrypted transcript store review fixes,21 November

Devin review of #420: account removal no longer purges transcripts before the backend's unconfirmed removal command (a confirmed logout still purges; a completed removal drops the account archive folder with its archive.db). Delete-all now attempts every account archive and surfaces the first failure in Settings instead of hiding partial deletions. Legacy plaintext migration moved off the settings thread onto the worker's store-serialized migration thread. Encrypted search matches the file store: an unscoped empty query returns nothing, and hits carry full transcript text without the display snapshot's clipping (the Voice panel's scoped empty query still lists transcripts). The account-deletion test now proves row removal by reopening the keyed fixture database instead of relying on a failed real-keyring reopen. Over-quota eviction stays silent by design, matching the plaintext store's cap eviction. Follow-up: Delete-all also removes unmigrated legacy plaintext so a pending migration cannot resurrect cleared transcripts. Per-message, per-chat and account removals now delete pending legacy plaintext too, for the same reason.

## Empty migration no longer wakes views,21 November

macOS CI caught two worker tests asserting exact scan counts failing after legacy migration moved onto a worker thread: `migrate_legacy_on_thread` woke the view unconditionally on success, so an empty archive_with_wake store still produced a third wake and raced the stale-completion test's wake counting. `Encrypted::migrate` and `Store::migrate_legacy` now return the number of transcripts moved; the migration thread wakes the view only when something actually migrated, and `Store::migrate_legacy` bumps the cache generation only then. The two exact-count tests (already in the tree) cover the regression: they failed before this fix on macOS.

## Per-account legacy migration isolation,21 November

Reviewer follow-up on #420: `Encrypted::migrate` returned on the first failing legacy account directory (missing archive folder or conflicting archive row), so every later account's plaintext stayed on disk and the migration failed identically on each launch. Migration now runs per account: a failing account keeps its plaintext for the next attempt and its first error is reported, while later healthy accounts still migrate and purge. `Encrypted::migrate`/`Store::migrate_legacy` return the migrated count plus the first per-account error; the worker wakes the view when anything moved and logs an incomplete migration. Regression: a bad account sorted before a healthy one no longer blocks the healthy account, and the conflict case now proves the archive row survives.

## Partial-migration view coverage,21 November

Devin follow-up on #420: the per-account migration regression verified the archive and the source files but not the view invalidation path. New regression drives a partial migration through the worker's migration thread: with one failing account and one healthy account the view wake still fires and the store version bumps, so cached results are invalidated and migrated text becomes searchable; the failing account's plaintext stays. Negative control: a retry with nothing left to migrate reports the failing account but does not bump the version again.

## Clear partial-failure coverage,21 November

Adversarial pass over the #420 diff (state transitions across files: select/edit/clear/retry/partial failure/ordering/restore). Held up: queued transcriptions die only on their own generation mismatch, so remove_account's repaint signal cannot drop other accounts' jobs; migration and clear/remove serialize on store_io in either order with final-correct results; clear_legacy still purges pending plaintext when an archive removal fails. New coverage: clear() reports a failing account but still clears the healthy account, purges pending legacy plaintext, and bumps the store version so views invalidate.

## Deterministic clear order,21 November

Devin follow-up on #420: the clear partial-failure test depended on filesystem directory order - a healthy account sorted first would pass even if the account loop stopped at the first error. Store::clear now attempts accounts in sorted order, and the test covers both orders: failing account first proves the loop continues past the error (healthy account still cleared, legacy plaintext still purged, version still bumped); failing account last proves the error still surfaces after successes.

## 2026-11-21: Free-only security pilot

Review: Instinct, branch `agent/security-pilot-free`, isolated security-pilot worktree. Adds report-only, pinned scanners and weekly staggered public-hosted runs. See `docs/security-pilot.md` for coverage, output and limits. No app behavior/version change, fixes, releases, private CI, or merges.

Security pilot review follow-up: include merge-resolution patches, tolerate null RustSec advisory warnings, fix native Go scan tags, and conform to repository lint. Added two regressions (both failed against the old implementation). CodeQL pin resolves in hosted CI; no change based solely on an external 404 claim.

## 2026-11-22: Preserve history jump stop reasons

Branch `fix/search-history-stop-reason`, based on main 91f596a. Owner screenshot
showed a partial-timeline warning, without logs. No private conversation content
was used in fixtures or copied here. The 400-page budget belongs to Solmu's
search/quote jump, not a WhatsApp/bridge quota. The old loop replaced every
unsuccessful exit with one generic possible-budget warning, including exhausted
history, unavailable/nonadvancing/repeating cursors and HTTP failures. Preserve
one real terminal cause, mentioning the local cap only after 400 pages. Keep
loaded pages and retry cursor, no budget increase or new network behavior.
The screenshot cannot reveal which underlying stop actually occurred, and this
patch does not claim to restore history the upstream service does not return.

Added synthetic HTTP fixtures for error causes, missing cursor/exhaustion,
cycles, the real budget and retained pages. An isolated Rust harness extracted
the exact production loop with stubbed transport; three meaningful test groups
failed before the change and pass after it. This is not the native app suite.
Native Rust 1.98 compilation reached libspa-sys and failed because the local
libpipewire-0.3 development package is absent. Installing prerequisites needs
unavailable sudo access. Native suite, Clippy and docs are not claimed passed.
Rustfmt and diff check pass. Public CI must run the complete native checks.
Version bumped to26.11.4. No UI layout change, real-account reproduction, release
or merge. Olli's explicit word is required before merging this PR.

## 2026-11-22: Bound large-message layout work

Branch fix/long-message-layout from main91f596a, independent of diagnostics PR442.
A reported startup/constant beachball was tied to a newly pasted ~377KB message;
the owner reports deleting it restored responsiveness. Current and yesterday's
manual69 sources share the same quadratic balancer. Manual70 only adds441, not
a new text shaping path. No commit regression is proven. The supplied macOS
sample shows sustained main-thread work but stripped frames prevent naming its
Rust function. No real message or sample is included here.

A synthetic420KB multiline log took~3.1s for layout in an isolated optimized
Linux harness using current production markup/wrap and pinned egui, with
unrelated emoji/theme/bidi leaves stubbed. The deterministic failing-first
assertion verified the expensive path was taken. The fixed same layout took
~81ms. A 504KB single paragraph exceeded a40s bound before paragraph partitioning;
afterward~68ms. A400KB single word laid out in~45ms. These are isolated numbers,
not macOS acceptance or a complete native app benchmark.

Above8KiB, use cached greedy layout for painting AND natural-width planning.
Only for these large bodies, partition shaping paragraphs every1024graphemes
in the display job using existing inserted-break/copy/link remapping; full
stored text, copy text, markup and actions remain intact. Borrow inline URL
parser suffixes rather than allocating the remainder at every word. Normal
messages keep balanced wrapping. Regression groups cover complete text/copy,
links, cache reuse, Unicode and long paragraphs. Two source regression groups
pass in the isolated harness. Native suite/Clippy/docs still require public CI
because this environment lacks PipeWire development files and sudo access.
Version26.11.5 avoids colliding with26.11.4 on the independent diagnostics PR.
No merge without explicit owner word.

2026-11-22 18:20: Rebased443 after442 merged at4f9cfe5 under the owner's
explicit merge-order instruction. Kept sequential26.11.5 and preserved26.11.4
release notes without duplication. Previous full native CI failed only the new
cache pointer assertion: parallel font reinstalls invalidate cached bodies by
global generation. Default Mac native tests passed; all-features Mac/Ubuntu/Nix
reached the pointer assertion. Match existing cache tests by checking reuse only
in an unchanged epoch, with bounded retries and a failure if none stays stable.
No production test expectation or performance path is weakened. Added an exact
1024-grapheme boundary/combining-mark/hard-newline regression. Fresh CI required.

2026-11-22: Current-head Devin review of443 found two real follow-ups. A literal
Copy code command could collide with a synthetic-break occurrence in a visible
body; the global transcript hook then removed a real newline from copied code.
Distinguish explicit app copies from selection cleanup with per-viewport,
per-pass command-index/value exemptions. Pair input/output hook scopes, including nested viewports, hidden logic and
multipass coverage; logic-only copies create no pending exemption. All existing explicit
app copy routes use the literal helper; unmarked selections still restore
emoji, inserted breaks and transcript boundaries. No new clipboard retention
outside transient context state, logging, request or dependency.

A long list item also ran a backwards paragraph scan for every visual row,
including cached draws. The earlier plain-text harness stubbed list_layout and
did not validate that path. Index logical paragraph prefixes once per draw,
look up rows independently, and binary-search ordered format sections. Keep
real versus synthetic boundaries, continuation indentation and copy bytes.
With the actual list leaf, a synthetic420KB list measured715ms first layout
and647ms cached before,65ms first and0.63ms cached after. These remain isolated
Linux numbers, not native Mac acceptance. A separate old/new exact-list-layout
fixture compared all6667 visual row positions, text and bounds: identical.
Before/after pixels were inspected, synthetic isolated list fixture only.

Copy-output and actual large-body/code-block collision tests failed first;
then37 focused tests passed using exact production markup/list/transcript/wrap
sources and the pinned egui, with only the peripheral theme/emoji/bidi leaves
stubbed. Old unrelated native-font tests were excluded from this focused
harness, not patched into fake passes. Isolated Rust1.98 Clippy passes, with
warnings denied. Added per-pass, next-frame and hidden-logic exemption tests,
long-list geometry/copy checks and real-versus-display-boundary indexing.

Devin's third note is the disclosed lack of native light/dark demo captures.
Isolated pixels are not claimed to satisfy that evidence request. No additional
screenshot waiver inferred; the owner's existing Solmu green-merge instruction
was recovered with its follow-up to read/fix Devin comments first. Fresh
current-head native CI remains mandatory, and Devin is requested again.

Own pre-push review also caught egui popping its viewport stack before output
hooks. A nested-child literal-copy test failed first. Pair input/output pass
scopes instead of looking up the already-popped viewport in the output hook;
this preserves the parent exemption too. All37 focused tests then passed.

2026-11-22: The next443 review marks the copy/list defects fixed and finds a
narrow marker-only display-line difference. Confirmed with a failing-first
geometry regression: a synthetic break after "12. " added26px to the next row,
where the original code kept0px. Keep the original first-display-line prefix
check inside the once-per-logical-paragraph index. Covers ordered, ASCII and
Unicode bullets, real versus synthetic breaks, without changing copy bytes.
The hook-order note is informational: native setup registers CopyAnnotator
before DetachedLinks removes URL commands on Linux/BSD. No current defect was
reported there. Full native demo captures remain unrun, not claimed satisfied.
Fresh CI and Devin are requested on this new head; do not use de8c3c3 checks.

## 2026-11-22: Expire accepted-delete receipt notices

Branch fix/delete-result-banner from main91f596a, independent of442 and443.
The accepted/unconfirmed batch-delete banner had no later confirmed state and
persisted until manually dismissed. Owner requested a banner PR. Keep honest
receipt wording and clear only accepted message-delete notices after10seconds.
Start the per-item monotonic timer on the matched successful backend result,
not on submission. Both delete-for-me/everyone are covered. Pending, failed,
uncertain, untimed, archive and previous-connection results are retained.
No remote completion is asserted and no mutation/retry/network request is added.

One repaint is scheduled for the next expiry, no animation/polling timer.
The existing account/request/item guards stay unchanged; the hidden-account
result test now also checks the acceptance timestamp. An exact-source Rust1.98
model harness showed the new expiry test failing first, then passing with the
existing session-replacement test. Boundary and mixed-batch assertions cover
expired/recent accepted notices and retained pending/failed/archive/history.
Inspected before/after actual egui meshes from isolated source archive_bar
rendering: the expired receipt disappears, pending/error rows remain. This is
not a full-app demo capture or real-Mac test. Full native suite/Clippy/docs await
public CI because local PipeWire development files and sudo are unavailable.
Version26.11.6 is distinct from442/443. No merge without explicit owner word.

2026-11-22 18:23: Native Mac and Ubuntu tests passed for444; quality rejected
only field_reassign_with_default in the new expiry test fixture. Initialize
both fixture vectors in BatchState directly, no lint allowance or production
change. Prepared locally pending the required rebase after443 merges; fresh
CI on that final rebased head remains mandatory.

2026-11-22 20:18: Rebased444 onto merged443 at38ab029, following the owner's
442/443/444 order. Preserved the earlier changelog/work-log sections and the
sequential26.11.6 version. Included the prepared direct-initialization lint fix.
Re-read the acceptance timestamp guards and expiry path after the rebase: only
matched successful message-delete receipts acquire a timer; retained pending,
failed, archive, untimed and previous-session results cannot expire here.
Current-source model/session tests pass in the isolated Rust1.98 harness, with
rustfmt and diff checks. Full native app tests and Clippy require fresh public
CI on this rebased head; previous native passes do not validate it. No release
or merge in this update.

## 2026-11-22: Keep delete-failure disclosures stable during expiry

Reviewed all three current Devin notes on444. Expiring an earlier accepted
receipt shifted positional disclosure IDs, closing an expanded failure or
moving expansion to another failure. Current results now key the disclosure by
account owner, request and exact chat/message/action target. Previous-session
history keeps its existing separate namespace and indexing; it is not expired.

Added a real archive_bar input/render regression: click the first failure's
Technical details, expire an earlier accepted receipt, then check that the same
failure stays open and the second stays closed. The exact production-function
harness failed that final assertion before the fix and passes after it. Both
model tests also pass. This isolates the UI/model code with a minimal App, not
the complete native application. Full native tests remain for fresh CI. Local
rustfmt and diff checks pass. Native before/after demo captures remain unrun.

The narrow-window note is a timer-policy tradeoff: chat-list notices can age
while the conversation hides that pane. Kept the existing explicit acceptance-
time contract rather than silently change it to first-visible time. No new
network request, deletion or retry is introduced.

## 2026-11-22: Trace receipt-removal consumers and keep keyboard focus

The original review verified retained contents and static pixels but missed
state carried across removal. Traced every production batch_ui, acceptance-
timestamp and expiry reference, including current/previous disclosures,
dismiss controls, following header controls, selection/ghost-group consumers,
pending guards and session replacement. The PR body has the consumer ledger
and explicitly separates source tracing from executed interaction coverage.

A corrected failing-first Tab regression reproduces focus moving away from
both dismiss controls and a following control on7473e42. It allows another
layout pass before reading hit-test rectangles. Explicit persistent IDs are
needed for the dismiss buttons: this egui revision mixes position into auto
IDs even in a salt-scoped child. An isolated bar child reserves a constant
parent ID sequence, including when its final receipt disappears. A regression
also caught and prevents an empty child adding3px of header spacing.

Five exact-function/model tests and isolated Clippy with warnings denied pass.
The interaction tests include pointer-driven disclosure preservation, Tab focus
with retained rows and an empty result list, and empty-bar layout. They use the
app's non-selectable-label setting. Native full-app tests, complete header/
scroll/accessibility integration and native demo captures remain unrun locally.
Previous-history disclosure slots remain index-keyed in their append/whole-clear
collection; expiry does not reorder or remove those rows. No blanket identity-
keyed or whole-app validation claim is made. Acceptance-time policy is unchanged.

For future collection/state changes, list and trace consumers outside the diff,
check positional IDs/selection/expansion/scroll/focus, add failing-first
interaction coverage for defects, and state untraced scope before review.

2026-11-22: Consecutive-image gallery fallback, owner requested22:14.
Duplicate check before code: current main38ab029, all open PRs444/445,100
recently updated PRs through Nov16, and every current branch name. Merged402
already maps multi-attachment bridge messages into the existing gallery. This
change extends that row planner, not mapper/data/transport/gallery duplication.
Five-second adjacent gap, same chat/sender/direction/local day; protocol IDs
never mix with fallback images. Failed/pending/unknown, quotes, reactions,
forwarded and edited images remain separate to preserve independent metadata.
Consumer trace covers row_starts/row_of, anchor membership, navigation, menus,
selection/hidden paths, captions, accessibility labels and member tile IDs.
Found position-derived tile focus IDs; use persistent chat/message IDs and
remove row/column from thumbnail cache identity. Native tests cover insertion
retaining tile focus, individual selection and clicked-member Reply. Pure
exact grouping test fails on main, passes after;2 extracted tests passed with
minimal Message scaffolding. Full native tests not run locally, CI required.
Existing Mac smoke loop gains synthetic light/dark before/after burst scenes.
No artifact upload setting enabled, no new workflow or upload path. Not yet
validated: native interaction tests/captures, live WhatsApp bridge payloads,
full keyboard traversal after splitting a burst, scrollback during paging,
linked thread timelines (existing linked path draws individual messages).
No Solmu threading implementation. Version26.11.7 awaits ordered444 merge
and rebase before merge; held445 will need next version on its own rebase.

## 2026-11-23: Finnish domestic WhatsApp link numbers

User requested+358default after domestic040test. Normalize0prefix,00international,andshortbareinput, preserve explicit international codes and established nonzero URL targets/longbareinternational input. Exact source parser/routing harness22tests pass; theme/model/server are stubbed, full app and actual Mac matching remain unverified. Own review traced parse/IPC roundtrip/exact destination/draft behavior and foreign-link compatibility. No speculative phone metadata fallback, account guessing, default handler change or automatic send. Latest runtime unavailable toast remains unexplained and separate.

Avatar final review: preserve original service mark paint order for count0/1/2and overflow, rather than reversing the existing overlap layering. Plus alone paints last on right.

Native evidence follow-up: dedicated existing demo page adds a synthetic third distinct source to the linked avatar, dark/light captures in existing smoke loop. No new workflow/job/upload setting. Fresh exact-head checks required; generic two-service capture was not overflow proof.

2026-11-23: Focused refined reply tails, branch feat/refined-reply-tail.
Replaces the internal enter-sign quote chip and separate Original button with
one attached chain-tail per actual quoted reply, preserving the connecting
pipe and exact source jump/back behavior. No chronology or overlap redesign;
loaded-reply footer remains separate. Albums anchor each exact member to its
own two-column media row. Stable source-aware keyboard IDs, current-pass
pointer/focus evidence, selection/pending suppression, source-name accessible
labels and quoted-sender contrast remain. No new state collection, transport,
network calls, dependencies, jobs or upload mechanisms. Existing public demo
smoke gains dark/light refined-thread scenes.
Duplicate check: live main fe3e8b5 and open449/451/452, all separate scopes.
Own review traced ordinary/linked/thread callers, album membership, cached
geometry, narrow gutters, selection, pending media, focus and exact cross-chat
routing. Isolated exact egui helper tests pass pointer/keyboard and mirrored
geometry (2 tests); full-app target/source, album and native visuals pending
CI. Local exact paint inspected as geometry only, not native acceptance.

PR453 native regression follow-up: after removing nested focus-lock access,
2655 Mac tests passed and two real text gestures failed. Traced downstream
rich_body_full selection expansion: it still treated cached quote geometry
as an internal card, clipping the first body line below the now-external
tail. Removed that stale quote exclusion; preview-card exclusion stays.
Existing failing command-link and cross-message-copy tests are the regression
gates. This is an observed consumer bug, not a retry or weaker assertion.

PR453 next native pass confirms both earlier link/copy regressions now pass.
Two sender-name Info click tests exposed the enlarged text hit target covering
the sender header after removal of the internal quote card. Cache the actual
current-frame sender-name rectangle (clear it before each bubble) and exclude
only that header from text selection. Existing Info/locked-member tests stay
unchanged, no speculative delay or weakened assertion.

## Quiet thread entry

Separately approved loaded-reply cleanup, stacked after #453, not part of it.
Removed the visible count row and moved exact-parent thread navigation into a
reserved timestamp-adjacent slot. Hover/focus changes ink only, not layout.
Added exact production helper pointer/Enter/geometry regression and full-app
exact-thread/timestamp-stability regression. Helper passes, nonclickable
mutation fails, restored passes. Full-app/native verification pending.
Floating actions follow-up: native second run 2646 passed, five failed. A failing-first real-egui lower-edge click test received zero of two clicks with clamped overlapping geometry and both clicks with a no-overlap placement guard. Full bar now falls back if edge clamping covers its own message. Added equivalent native helper regression; original full-app failures remain the acceptance gate, not waived.

Native evidence follow-up: add existing demo capture pages for the actual grouped helper in dark/light, with a synthetic resting-pointer position on one designated fixture message. Normal app and tests never enable it. No workflow/job or upload setting added; existing smoke loop and artifact path reused. Fresh exact-head checks required.

## 2026-11-24 - first-run top tail (Instinct)

Supersedes the held last-message proposal after the selected first-message
sketch. Ordinary transcript, linked timeline and thread pane now agree on
source/sender/direction/calendar-day run starts. Tail shape, avatars, existing
overlap and separate thread spacing stay unchanged. Messages incoming tails
no longer follow the final-row avatar. Thread run identity is separate from
its deliberately absent overlap predecessor. Reply-chain controls unchanged.

Exact-source helper test passes with minimal model/day stubs; removing day
boundaries fails. Added native full-App Messages group geometry regression.
Fmt/diff checks pass. Local cargo check --tests --features demo reached the
application but did not finish two bounded windows; no native pass or actual
app pixel verification claimed. No workflow change, release or merge.
## Unsent draft indication

Approved option A from the 23 Nov draft sketches (label above the composer,
chat list unchanged) plus a one-line inline preview of the draft. Shows a
pencil, "Draft" and the first non-blank line of the composer text while
nothing is being edited. Checked first: no open or merged PR adds a draft
label; restore-on-open drafts already exist. Native compile and capture not
run by this agent, CI is the first compile.

## Reply chain above tail (2026-11-24)

- Moves the exact-source chain target and glyph into a reserved slot above the filled reply tail. Hover/focus alone reveals the local drop and the loaded-parent connector.
- Router receives the exact chain port rather than deriving a child body midpoint. Source identity, jump-back and per-album-member destinations remain separate.
- Quoted albums reserve vertical tile height for two distinct chain/tail pairs without increasing narrow tile width.
- Review: traced body/painted/quote rect consumers, current-pass hover state, linked keys, album anchors and clipping. No workflow changes, no release. Native feature capture and full-app CI remain required before merge; local pure-router tests and formatting do not substitute for that proof.
## One message action grid (2026-11-24)

Approved 3x3 action grid: six quick reactions, section gap, picker/Reply/Star.
Remove the old side-control renderer, not just its paint. Grid uses visible
transcript clip excluding composer, tries below/above/right/left without covering
its message, freezes its rect while active and retains a pointer bridge. If no
placement fits, context-menu actions remain, no legacy controls return. Keyboard
message/control focus uses the same grid. Added geometry bottom/tall/no-fit,
disjoint cells and side-only no-legacy tests; original exact control dispatch
regression stays. Own pre-push review traced source IDs, modal layers, focus,
viewport and hover lifetime. Fmt/diff pass; native tests and pixels still needed.
## Linked-view local translation staging

The linked timeline rejected TranslateLocally together with source-bound editing
and selection. That action only carries selected text to Local AI settings for
review; it does not resolve a destination or call the translation endpoint.
Allow that text-only action while retaining the edit/select/sweep guard.
Added a full-App linked-person regression with a different default destination,
exact selected text, preserved composer/source/default and no bridge command.
An isolated exact-predicate harness fails with the old translation rejection and
passes after the fix. This is not a full native test pass. Native CI and actual
review-form pixels remain required; no workflow changes or merge authority added.
## Message info source identity

Approved sent/received dark sketches: show Bridge, Account and original source
To/From, with group context rather than an arbitrary group member. Incoming
messages gain Message info access; outgoing receipt behavior stays separate.
Beeper account lookup is scoped by exact origin and account id. Reported handles
are optional; missing account names fall back to source account id. No linked
primary destination is used to infer historical identity. Values wrap at narrow
widths inside the existing bounded scroll pane. Incoming timestamps are called
Message time, not invented delivery times. No incoming outgoing-receipt watcher.
Added synthetic source fixtures, cross-origin same-account-id regression,
incoming group watcher test and updated received footer click regression. The
old short-info no-scroll contract changes because the approved metadata adds
height, so viewport test now covers bounded scrolling instead. Exact-source
metadata harness compiles/passes with minimal model stubs; no full native build
or pixel claim locally. Workflow capture changes need separate approval.

## Issue463 keyboard message menus

Added two-stage latest-incoming reaction and Quick Replies menus. Reuses existing reaction/pre-fill actions and PR456 Quick Replies, no automatic text send. Snapshots exact target and options, invalidates stale ownership, consumes bare numeric selection before composer. Cmd-T and Cmd-Y in shared registry/native menus/help. Olli explicitly approved replacing the extra Cmd-Y Redo alias; Cmd-Shift-Z remains Redo. Interaction tests cover target stability, navigation cancellation, Escape and draft preservation. Local formatting passes; native compile/tests/screenshots are still pending CI. No merge.

## Non-covering keyboard dock (2026-11-24)

Owner488 approved reserved dock with discovery icons/context-menu shortcuts and
no explanatory labels. Replaced centered Modal with space inside composer panel;
added icon routes and exact-message context entries with registry CmdT/CmdY hints.
Context action snapshots explicit target, keyboard/icon routes latest incoming.
Normal timeline scroll anchor and linked-row exact-source scroll keep target in
remaining transcript, including virtualized linked row. Linked no-destination
case has its own reserved bottom dock. Native menu accelerators while context is
open are rerouted to that menu. Invalidation frame consumes text/digits too.
Own review traced downstream Action matches, linked routes, draft guards, context
width and translation tests, keyboard/native routing and popup lifecycle. Added
explicit older-context-target regression. Fmt/diff checks pass. Native compile,
full tests and actual updated dock captures pending CI. No merge/release.

Independent delta review follow-up: linked target reveal is now consumed once on
open; its virtualization exemption stays until close without forcing scroll each
frame. Discovery icon names and Close tooltip now pass through gettext. Added
reveal one-shot and invalidation-frame digit/text-consumption regressions. Context
older-target test remains. Full native icon/context click pixels still pending CI.

464 CI follow-up: kept the plus/emoji/text spacing unchanged by moving the compact discovery pair after the text field, measured explicitly and vertically aligned through the existing last-line helper. Album menus now capture their exact member on secondary press as well as release and preserve that press target across a release frame with no tile hit. Existing album pointer regressions failed at cc7f619 and remain the native gate, alongside composer geometry tests. Collapsed the Quick Replies destination guard per Clippy. Local fmt/diff checks pass; native retest pending, no merge.

FIND-solmu-464-4: extracted the album-target transition so two standalone Rust regressions could run without the full native dependency build. Both failed with the previous transition (floating-layer retarget and stale no-hit release), then passed after requiring row/layer ownership for press and release and clearing target on every owned no-hit transition. The live caller computes the same layer guard as right_clicked. Native full-frame album tests remain required and pending; isolated transition tests are not a native interaction pass. Approved trim-only workflow untouched.

464 native evidence follow-up: b2d23cf passes composer geometry and private-source-strip tests but still fails the two exact album context-menu interactions. Do not claim the press-state change fixed those tests. Add explicit post-press/release member assertions to locate whether loss occurs before or after menu selection; keep the final reply assertion. Fix Linux demo capture's FnMut move error by computing the Copy menu option before the closure. Native diagnostic run pending.

464 album diagnostics b22: both exact-target assertions pass on secondary
release, final Reply still selects album0. Consumer trace found a second Reply
control in the still-held hover grid, bound to the album row's first member;
menu additions change geometry enough to expose it in the accessibility click
path. Hide foreground hover actions while any context popup owns input. The
existing failing two album tests are unchanged at their final target assertion;
they now also require exactly one Reply control. Fresh native results needed,
not claiming fixed from this trace alone. No workflow or capture changes.

## Reply tail matches the regular bubble (2026-11-24)

Owner rejected the oversized six-vertex reply neck in native captures. Removed
that separate shape: ordinary quoted messages use the normal bubble renderer,
and quoted album members use its extracted exact same triangular tail helper.
Chain target remains 30px above, independent from the smaller 8x11 tail bounds.
Hover elbow now reaches the actual tail tip. Traced album per-member anchors,
painted bounds, router chain ports and pointer/keyboard target consumers.
Added regression forbidding a filled Path in the chain painter, which the old
polygon violates. Existing mirrored geometry and exact-target interaction tests
retained. Fmt/diff checks pass. Isolated real-egui test build could not complete
because local disk filled compiling dependencies; own temporary build removed.
No local native pass or pixel claim. CI/native captures remain required.

Owner visual follow-up: the reply connector now uses the exact raised-edge color of its reply bubble, rather than accent, including both short chain-to-tail segments and the routed original-to-chain line. The chain icon's sender ink is unchanged. Color is taken from the actual on-bubble palette/fill in each theme. fmt/diff pass; fresh native CI/captures required before readiness, no merge.

## 2026-11-24 - version after reply-chain merge

Bump Solmu26.11.8 to26.11.9 following owner-approved459 merge7e0e465.
Cargo package/lock agree; move accumulated unreleased notes under26.11.9
and include the reply-chain change. No dependency resolution, workflow or UI
code change. Own review traces package version to existing bundle generators
and changelog parser. CI still required before merge; no release tag or DMG
created by this commit.

## 2026-11-24 - numbered draft tab redesign

Owner-selected draft icon beside Send opens a numbered one-line draft list
above the composer. Each row resumes a copy only into an empty composer;
nonempty working text is never replaced. Long and multiline text is ellipsized
within a fixed-height row, with full retained text unchanged. Close and delete
are icons. Existing confirmed-save status, keep and clear-recovery actions stay.
Reuses the current shelf and revision acknowledgements, no new persistence or
workflow change. Main, branch and all open PRs checked for overlap: #456 is
Quick Replies and #464 is its keyboard menu, neither is a draft picker.
Native interaction regression adds actual pointer toggles, occupied/empty
resume behavior, retained count and list/composer geometry at two widths.
Local native compile/test and actual current-head captures still pending.
No merge; existing workflow trims and DB-layer scope still await owner word.

## 2026-11-25 - draft shelf integration

Rebased462 onto cec6f020. Conflict resolution limited to capture-list and
append-only work log. Preserved main chain-above-outgoing,dark and
regular-tail-outgoing,light scenes while applying the reviewed draft capture
list trims; no smoke timeout increase. Existing draft shelf source applies
without manual source resolution. Version26.11.11 skips26.11.10 reserved
by open466, with matching Cargo.lock and What's New entry. Own delta review
traces account draft-state transitions, backend write command and archive
transaction, composer geometry, recall/recovery and current-main integration.
No fresh native result claimed before CI and real pixels.

Independent FIND-462-6: corrected26.11.11changelog placement after a section-boundary regression reproduced the malformed intro insertion. Retest verifies real heading/body and intact intro. No executable change.

## 2026-11-25 - explain disabled delete confirm while a batch is pending

Reviewer note on 466: with Debug mode off the pending batch lines are hidden,
so the message-delete confirm button could sit disabled with no visible reason
(the archive review dialog already explains this state). The delete dialog now
shows the same "An earlier batch still has pending results." line while an
earlier batch awaits results. No new i18n string; the label already exists.

## 2026-11-25 - action-result integration

Rebased466 on main255f9c4 after owner merge approval. Kept main's entire
current smoke list, adding only the four approved batch-results scenes and
retaining the approved 8-to-10-minute smoke timeout. Both Cargo version fields
and the correctly ordered changelog now take26.11.12, after main26.11.11.
No manual executable-code conflict resolution. Own adversarial review reran:
traced result emission, request/account matching, pending confirm gates, hidden
receipt expiry, session replacement and debug preference persistence. Silent
single-operation failure remains the owner's chosen behavior. No new finding.
Integration assertions pass for capture preservation/version/changelog order;
no local Rust toolchain, so fresh CI and native pixels remain pending.

### Mac message-focus exact modifier follow-up
Native macOS CI caught egui matches_exact accepting physical Ctrl alongside its Command alias. Replaced that matcher with explicit Command+Shift/no-Control/no-Alt fields, preserving the failing regression. Shifted physical Digit2 routing unchanged. Own adversarial delta review RAN; no workflow/DB/credential changes. Native rerun required before merge.
## Nix Darwin Swift launcher typecheck
Diagnosed exact main255f9c4 job139071898914: packaging_macos test failed because
xcrun cannot find swiftc in the Nix sandbox. Current main61ceed7 still lacked
the compiler. Declare Darwin-only Swift check input and explicit SOLMU_SWIFTC,
keep ordinary Xcode fallback and strict compile success requirement. No skip,
workflow, DB, credentials or runtime app change. Pinned nixpkgs20b1ddd source
confirms swift attribute and propagated SDK. Own adversarial review RAN: traced
check env, platform guard, subprocess args and ordinary non-Nix fallback.
Portable declaration guard added. Native Nix/Darwin build not run locally,
requires explicit native CI validation; default PR CI may only build Linux Nix.
Version26.11.16 reserved for this PR; serial Solmu merges may require rebasing and a fresh version before merge.

Rebased after merged46735804e5, conflict resolution retains both work logs, version26.11.16. No implementation delta from reviewed97a8ffb. Darwin Nix validation remains unperformed.
## Larger background-free given reactions (2026-11-24)

Owner approved 36px emoji, unchanged counts, wrapping rows and no backgrounds.
Use 36px reaction emoji with 13px counts. Remove pill fills, shadows and outlines;
our chosen reaction has only a thin accent underline. Preserve per-source message
React targets and native wrapped footer layout. Added size/count and narrow-wrap
regressions plus a synthetic given-reactions-large scene. Pre-push adversarial
pass traced row-width consumers, footer wrapping, own toggle, album member IDs and
color-emoji line height. Full native checks and actual feature capture await CI;
local formatting/diff checks alone are not visual proof. No workflow edit/release.

## Six-rule action-grid intent and tolerance,26November

Owner21:04 approved all six rules. Add150ms pointer intent,250ms exit grace,
12point padding enlarged24points facing target and direction-checked safe
triangle from last in-bubble pointer. Keyboard opening remains immediate,
Escape/click-away/scroll immediate close and target highlight preserved.
Same single snapshot/action target, no invisible widgets, no settings or
workflow change. Local exact hover_actions source15tests pass; integration
fixtures use explicit time for the new open delay instead of assuming instant
hover. Fresh full native suites and light/dark gallery required. Merge held
for owner word. Checked main1e7d371 and495 before branching;495 is thread-only,
this is separate hover interaction work and will need integration afterward.
## Thread view without connector lines,26November

Owner requested no lines anywhere in the thread, including non-root replies.
Removed permanent thread routes and obsolete12point per-message/album-row
connector slots. Normal chat chain glyphs, stubs and hover routes are unchanged.
One shared painter guard prevents thread routes; no no-op thread painter call.
Test pairs no thread lines/curves with a positive normal-hover route under the
same500x400input. Thread-only quote metadata was only consumed by route
collection and painted-bounds union; the body already supplies those bounds.
Parent graph, order, send target and scroll behavior stay unchanged.36selector/
workflow tests and formatting pass; fresh native CI and demo before/after
light/dark captures required. No merge approval inferred from review comments.

Native follow-up: the new painter fixture initially set Frame.active but did
not insert the scoped current-thread Key used by active(ctx). Native Linux/
Mac therefore correctly exposed it as a normal-chat fixture. Insert/remove
the actual scoped Key around both unchanged shape assertions; explicitly
assert active/inactive state. All other default tests passed. Fresh CI owed.

Own review follow-up: motion-only safe-triangle protection now starts the
250ms exit grace if the pointer stops outside the normal reach regions.
Layout-only movement still cannot start an exit. Added a regression that
fails with the old motion-only exit update, plus re-entry coverage. Transit
starts at the latest in-bubble pointer rather than the frozen placement anchor.

Native CI exposed the full-app hover-picker fixture's implicit frame timing:
it clicked before150ms elapsed. The fixture now advances explicit input time,
asserts no immediate opening then opening after200ms, and retains all picker,
message-binding, no-context-menu and no-reply assertions. Other2791default
Linux tests passed. New full native runs are required after this fixture fix.

## Composer-left drafts and overlay shelf,26November

Implements the owner's Nov25 18:22 marker/count placement and18:52 overlay
choice plus Go. Checked main79b5b94, all remote branches, open PRs (none), and
recent merged draft work before editing: existing shelf is inline with preview
rows and icon at Send, so this is the remaining distinct layout request.
Move icon/count to left composer border; zero is dim. Shelf overlays the thread,
with shade, Escape/outside close, capped scrolling, saved-time rather than text
preview, and resume closes/focuses without replacing working text. Older ids
without encoded save time display a dash rather than an invented timestamp.
Delete remains revision-aware and offers Undo after its write confirms; no DB
schema, dependency, workflow or capture-cadence change. Recovery stays above
shelf when open, otherwise above composer.18local state tests pass, including
identity-specific delete/ack/undo; native full-frame geometry, no-preview,
no-overwrite, Escape, cap and resume coverage added. Formatting/diff pass. Full
native tests and light/dark captures still pending. Separate PR, no merge.

Pre-merge review: bound the shade to the message viewport so it does not dim
chat header controls, and make Undo own its retained identity so a blocked
undo attempt cannot discard the retry copy.18state tests still pass, including
blocked undo retaining the identity. Native CI remains the integration check.

First native run: quality passed; both default suites exposed Escape consumed
by the generic chat handler before the overlay. Added shelf dismissal ahead of
that handler, after higher-overlay/menu priority. Resume test now checks the
actual editor id, not its geometry-record id. Composer inset test retains the
send inset and Attach/Emoji spacing checks, replacing obsolete Attach-leftmost
expectation with drafts-inside/left-border/before-Attach checks. No test waiver.

Own review traced send completion through draft acknowledgements: invalidate
the deleted-item Undo on successful send, before sent_removals is eventually
cleared, so Undo cannot resurrect a sent draft. Added that exact transition;
19local state tests pass. Fresh CI remains required after this change.

## Preferences P1-P4 grid,29November

Implements the approved sketches:720point column, shared label/control rows,
32point controls,12point row padding, shared type/spacing rules, compact Accounts
table with technical identity on hover and per-account backgrounds in Appearance.
Local AI and Voice notes use concise controls without their long introductions.
Translation strings use gettext calls; no generated catalogs. No network-policy,
model install, account key or settings serialization changes. Existing profile
draft logic retained. Media tool errors remain available on hover.

Own pre-push review traced each moved account setting through SettingsChanged,
stable account widget IDs, section search and theme picker tests; translation
request remains click-only and local engine availability gating is retained.
No new dependencies. Main c91bf60, all open498-501 and recent merged PRs checked
for overlap; this shares widgets but does not touch code-copy/link routes.
Lib check/clippy,fmt/diff,23selector and13workflow tests pass. Isolated native
egui harness runs both shared-grid tests; it caught/fixed test texture cleanup.
Actual shared-row pixels inspected with synthetic labels/controls. That is
not a full-app demo capture:Accounts and narrow-window interactions plus full
app tests/screenshots remain owed through native CI. No merge or DMG.
## Bubble URL labels and preview settings,29November

Bridge bare-hostname links now paint their explicit HTTP/HTTPS destination on
one visible label. The source and copy/export paths retain the address;
unrelated targets, paths and explicit scheme differences are not hidden.
Local preview cards offer their Privacy shortcut once per message rather
than once per URL. No preview consent/network policy or stored content changes.
Traced markup parse/display/links, click-target layout, bridge mapping and
preview fetch consumers. Added scheme/target regression and two-card rendered
label-count test. Main c91bf60 and open498/499 plus recently closed PRs checked
for overlap. Local lib clippy, fmt/diff and23selector tests pass; full native
test checking exceeds local bounded compilation without diagnostics. Runtime
tests and before/after demo captures still owed via native CI. No merge.
## Hover routes in tight reply stacks,29November

A fixed eight-pixel approach above the chain can overlap an adjacent bubble's
seven-pixel clearance even when the chain endpoint itself is clear. Reproduce
with preceding bubble13pixels above the chain: test fails on main, passes
with a fallback to the exact chain endpoint. The ordinary route is tried
first. Existing obstacle inflation, viewport limits and source identity remain;
thread view still paints no routes. Added refusal when chain endpoint is
covered. All7 standalone router tests pass; fmt/diff pass. Own review traced
quote_chip -> reply_threads::row -> finish -> route_to_chain, current-pass
metadata, offscreen and hidden target skips. This fixes a demonstrated geometry
case, not a proven sole cause of the user's screenshot. Native UI capture
and full CI remain owed. Separate from URL/preview and preferences PRs; main
c91bf60/open498-500/recent495 inspected. No merge or release.

Actual dark app review at e9bf767 (full native green) caught Accounts identity
and header truncation at1024with sidebar, not visible in standalone harness.
Keep minimum700px table content under horizontal scrolling,180px wrapping
identity cell and nontruncated headers, narrow geometry regression. Local AI
Try it is now a separate searchable card matching P2, with privacy helper.
Added actual dark Voice page to gallery to finish P4 comparison. Library demo
check passes, fmt/diff clean; local test codegen/check-tests exceed execution
window without compiler error, native tests remain gate. No new pixel claim
until next exact-head native gallery. No merge permission.

Final real Voice capture exposed remaining P4 mismatch: engine picker was still
a dropdown. Replace with compact inline Off/On this computer/My server segments,
same runtime-availability gate and SettingsChanged semantics. Added direct-click
server selection + same-row geometry regression. Preferences fixture chooses
installed Local state to make engine actions visible for P4 screenshot only;
no runtime download or production setting change. Demo library check passes.

## 2026-11-29 Thread quick look (sketch T3)

Opening a reply thread in a wide window shows a read-only quick-look overlay:
previous/next icons step between loaded threads (oldest first, no wrap), a
position counter, close, and an "Open thread to reply" icon that switches the
same thread to the full thread view where the composer replies into it.
Left/Right step threads when no text field has the keys; Esc closes to the same
chat position as before. Ordering and stepping live in `reply_graph` with unit
tests. Not touched: preferences, #499-#502, compose bar. Native capture and CI
remain owed.

Gallery: ten `refined-thread,quick-look-{first,mid,last,reply,narrow},{dark,light}`
scenes (two extra synthetic threads around the refined-thread fixture; narrow
uses `--demo-size 800x677`). The refined-thread hover coordinate now applies
only to the two original refined-thread scenes.

## 2026-11-29 Compose bar C5 (draft PR)

Approved design C5: frequent actions first. The bar is paperclip (Attach menu:
files, document, location, poll), emoji picker, the field, a More actions
button and Send or record. Send options (send later) became an arrow against
Send, drawn only when there is text to send. React and Quick reply moved into
More (keys and per-message routes unchanged), with Save draft and Scheduled
messages. The drafts icon and count show only while a draft is saved or
recoverable; the scheduled mark shows its count only while something is
pending; View once, reply/edit strips and the linked destination are
unchanged and contextual. New tab stop `More`. The shortcut hint line under the message box is gone (his call, 2026-11-29: no text label where an icon or tooltip will do); the Shortcuts dialog and Ctrl+/ still list every key, and the start-screen hint keeps its setting. The keys text moved to the message field's hover tooltip; Send options' tooltip already names the schedule key. Send options appear without a reserved gap: when the first character toggles them mid-frame the composer asks for a second layout pass, like its height change. Own review: traced
`send_later::button`, `width`, field-width arithmetic, draft shelf anchor and
tab-order tests. Files: ui/conversation.rs, ui/send_later.rs, ui/focus.rs,
demo.rs tests. Separate from preferences/albums work. No merge.
## 2026-11-29 Hover-grid modifier shortcuts

Separate fix/grid-digit-composer branch. Existing plain-digit dispatch was
unreachable with composer focus: a deliberate guard dismissed the grid and
left the digit for the editor. Owner then requested modified shortcuts and
Cmd-R rather than a second Reply binding. Chord is physical Command+Control
plus 1-7 or 9 on macOS; 8 is unbound and Reply shows Cmd-R (targeting fix #509).
Control alone remains available to Spaces. Existing Command/Option digits and
Linux/Windows Control-digit favourites remain untouched. Only exact grid
chords bypass the editor/native-command guards; ordinary digits still type.
One shared registry updates the cell hints. Checked current main, open
#502/#506/#509 and recent merges for overlap. #509 touches the same module
but owns Cmd-R target selection, not digit dispatch. Extracted production
selector failed first on the new chord, then passed. All16 production
hover_actions tests pass standalone; added composer-focus regression while
preserving the original plain-typing test. Physical key delivery on a user's
macOS desktop is not verified here; native CI/captures remain required. No
workflow, version bump, DMG or merge.
## 2026-11-29 Cmd-R respects the highlighted message

Separate fix/reply-highlighted branch. Ordinary keyboard and macOS menu replies
now prefer the focused transcript cursor (including outgoing messages). The
retained hover outline takes priority before the action grid discards modified
keys; the macOS menu route shares that target and linked-source reply routing.
Live account, chat, source identity, content and send permission are rechecked.
Unreplyable highlights do not silently select another message. No highlight
keeps the existing latest-incoming fallback. Existing linked search fallback
is unchanged. Main eba2652, open #502/#506 and recent merged PRs inspected;
no overlapping fix found. Failing-first extracted production selector reproduced
latest instead of highlighted, then passed after the fix. Full shortcut/menu
and hover route regression tests added. Local native test/check compilation
exceeded the command window, so exact-head CI remains required. No UI styling,
version bump, DMG or merge in this change.

## 2026-11-29 Linked background API search (approved option A)

Separate feat/linked-api-search, main b405ed6. Existing linked-clock bug #528
is separate PR #529. Approved source-handle #522 is separate. Main/open PRs
checked, no duplicate all-member search. Dedicated single latest-job worker
keeps API search off send/update control processing. Each exact member has
an independent cursor cache, endpoint/account checked before its first
query; query generations cancel replaced/stopped jobs, membership and lock
changes hide results immediately. Merged identity includes account/chat/id.
One HTTP request at a time with 500ms pauses; at most 5 pages per source,
1000 matches or 120s before next request. Stop cannot abort a blocking HTTP
read already in flight (30s client timeout), but ignores its result and
starts no further request. Any API error, including 429, pauses without
retry and retains partial results. Explicit Retry restarts, no auto-loop.
This is not a provider rate-limit guarantee. No duplicate message archive,
no media download, no third-party service; uses configured Beeper endpoint.
Sidebar dates retained; linked header magnifier opens the API pane instead
of local-only filter. Exact hit jump unchanged. Existing nonlinked search
retained; saved transcripts are not merged into this first linked API mode.
Added real HTTP worker paging/source/cancel/stale tests, app dispatch,
stale-event/lock guard test, dark/light synthetic native scene. Production
cargo check passes; scene selector23tests pass. Full local test-check exceeds
execution window; native tests/captures are the gate, not claimed passed.
Own review traced account switching, source lock changes, closure, empty
query, replaced query, cursor collisions and global/single-chat consumers.
No merge/version/release. Native capture evidence follows CI.

## 2026-11-30 Linked search label reduction

Owner feedback after screenshots: too much labeling. Removed entire scope /
backend line, page count and sentence-style progress, explanatory partial /
index paragraph, and per-hit network prefixes. Pending UI is a small spinner,
plain completed/total count and Stop. Retry is just Retry. Stop status is
Stopped. Timestamps, snippets, exact hit jump and actual error/retry route
remain. No explanatory replacement/tooltips added. Production demo cargo check
and fmt/diff check pass. Fresh native dark/light captures required. Previous
ready head no longer applies, no merge without new exact-head approval.

## 2026-11-29 Source-message downward reply handle

Approved mirrored A: a quiet downward stem and chain at the source message's
right edge, opposite the incoming reply marker. Existing upward reply glyph
and exact-quote navigation remain. Reuse loaded-history exact chat/message
reply index and thread-opening route; do not infer counts or fetch history.
Ordinary source markers follow footer/reactions; albums reserve bottom slots
per tile row. Both directions remain on a message that is also a reply.
No markers inside thread view or while selecting. Checked main b405ed6,
open #511-#521 and recent merges, no duplicate source-handle change; #514
may need adjacent album conflict resolution when integrated. Review traced
reply frame collection/routing, albums, footer/reaction flow and stale temp
geometry. Production cargo check passes; 9 production reply-tail tests pass
in isolation. Full native test compile exceeded local execution limits, not
claimed passed. Native CI/captures remain required. Separate from compact
footer proposal and version bump. No merge or release.

## 2026-11-30 Linux Send Later installer (#535)

Owner screenshot: scheduler unreachable at localhost23376/v1/scheduled.
This is the companion scheduler connection, before Discord/network delivery.
Recorded server moved from Studio to Linux Cubi Nov28; live service/tunnel
state not accessible or verified. Launcher intentionally offers auto-install
only on Darwin. Found reproducible Linux installer defect: source unit path
solmu-scheduler.service does not exist; shipped file is zapfast-scheduler.service.
Real installer in isolated fake HOME with prebuilt fixture and stub systemctl
fails before daemon enable, then passes after source-path correction.
Installed service name remains solmu-scheduler. Token kept and mode0600,
no token argv/logs. No live accounts, hosts, queues, tunnels or services touched.
No claim this deploys or fully recovers owner setup: companion needs install /
health verification on the actual Server host and client forward/token path.
Own review checked binary/unit names and runtime loopback/token configuration.
No runtime/UI/version change. No merge without exact-head yes.

## 2026-11-29 Linked explicit Load older advances the earliest source (#528)

Separate fix/linked-load-older, main b405ed6, no overlap with source-handle
#522 or background-search proposal. Issue #528 first. CatchUp had treated
oldest <= target as finished before any request, so the oldest-loaded chat
never advanced. Now each eligible source gets one request per explicit
operation, then follows the existing fixed alignment target. In-flight and
empty-page/no-progress states are checked before reached; exhausted and
unavailable sources still stop. No background loop, new control, remote
search, provider change or version bump. Failing-first exact production
planner test asked only newer before fix, both afterward. Six production
planner tests pass in isolation without model stand-ins. Production cargo
check passes. Full native CI still required. Own review traced the header
click, UI driver, per-member cooldown/exhaustion and stop notes; no body,
read state, sending or stored message change. No merge.
## 2026-11-29 Issue assessment credential preflight (#532)

Issue first: #532, example run 46307615573, failed assess job 141486466970.
Actual log: no Copilot authentication, no evidence read and no submitted
assessment; copilot-token and fallback API-key inputs were empty. Caller
already inherits secrets, upstream already maps COPILOT_GITHUB_TOKEN.
Credential-name listing was forbidden, so missing versus unavailable is
unresolved. No token is copied, created, exposed or re-scoped here.

Preflight reports unavailable and skips expensive repeated auth-failure
attempts, with an explicit warning and job summary. It does NOT restore
assessment. Actual recovery requires configuring an owner-approved Copilot
credential with Copilot access; not replaced with Actions GITHUB_TOKEN or
a paid provider. Nonempty but invalid token still fails in real triage.
Trusted default-branch checkout only, even for pull_request_target, read-only
permissions in the preflight job, no persisted checkout credential.
Three offline contract tests fail first, pass after implementation, including
no-secret-output and absent/present cases. bash -n and diff check pass.
Own review checked event gate, reusable-job needs/output expression, token
scope and no automatic paid fallback. No live triage invoked. No merge.

## 2026-11-30 Owner declines Copilot assessment (#532)

Current direction: no Copilot, no token and no paid provider. Preflight now
always emits configured=false with explicit disabled warning/summary. It no
longer reads the Copilot secret and cannot enable assessment if a credential
is later added. Rebased onto main8e3b24c, only WORKLOG conflict both kept.
Three guard tests including supplied-token-still-disabled and13 existing
workflow tests pass. Workflow change needs exacthead yes before merge.
Manual backlog workflow is not dispatched or changed by this PR.
## Cmd+K Option row picking

Current main b405ed6/open PRs checked. Approved sketch kept: network icons,
outlined Enter row1 and Option2-9 position pills, no hint line. Consume physical
Option chord and generated text before the focused query edit, reuse existing
chat opening route. Cmd digit tab/favorite shortcuts unchanged. Actual egui
frame regression includes Finnish @ Text and exact second-chat action.
Native dark/light capture scenes added. Local cargo check passes, native suite
and actual pixel review pending. No physical Mac layout verification, no
merge/version bump. Cmd+P515 is separate, no copied command-palette changes.
## 2026-11-29 Bridge paragraph source-whitespace gaps

Branch `fix/discord-paragraph-gaps`, current main/open/recent PRs and branches
checked before building. User reported oversized Discord paragraph gaps. The
production HTML mapper reproduced three newlines instead of two for paragraph
tags separated by source newlines: tag boundaries add a paragraph separator,
then source indentation adds another blank row. Ignore only whitespace runs
between an already-emitted paragraph separator and the next paragraph/div tag.
Real in-paragraph hard breaks, raw text, and preformatted code stay untouched.
Not yet confirmed against the user's actual bridge payload, so this is a
reproduced mapping defect, not a claim of live Discord reproduction.

Own adversarial review traced body_of, attachment captions, mentions, search and
copy: normalization occurs once at the HTML boundary, so all consumers agree.
The native synthetic scene uses that exact production mapper before rendering,
not hand-normalized text. Existing list-source whitespace behavior is unchanged;
no blanket newline collapsing, send/edit, provider, version or workflow change.
A failing-first extracted exact production mapper test reproduced the added row;
eight focused mapping/style tests pass after, and cargo check with demo passes.
Full native CI, actual Mac pixels and the user's live message remain pending.
## 2026-11-29 Native menu / keymap dispatch contract tests

Separate test/menu-keymap-contract, main b405ed6. Requested all-repo keymap
consistency coverage. Main/open/recent PRs inspected, no overlapping test.
Tests enumerate registry-backed native menu entries and require Action or
real edit-event routing; all MENU_COMMANDS ids must become the same exact
Action::MenuCommand, with no duplicates. A synthetic unhandled menu id
proves contract rejection. Paste branch is checked without reading the
clipboard. No bug found: undo/redo/cut/copy/paste/select-all intentionally
bypass Action through native text responder and egui input events, not an
unhandled-command defect. Source inventory red check initially rejected
those valid paths, corrected the test's domain rather than production.
Extracted actual action/MENU_COMMANDS tests pass with explicit minimal enum
stand-ins, and source inventory checks 27 registry menu bindings. macOS-native
CI must run the actual full contract; no local Mac test claim. Test-only,
no version, runtime or UI change. Own review traced menu event pump and both
edit/action paths. No merge.
## Latest deleted-text auto-draft

- One replaceable nonblank full-deletion slot per chat/account, stored in the existing local encrypted shelf; pin promotes it to a retained draft. Next whole deletion replaces only the auto slot.
- No toast or banner. Unseen auto text lights the Drafts icon with a moving ring (static for reduced motion). Shelf has preview, pin, delete and empty-composer-only resume.
- Partial deletion, send-clear, chat switches and internal resets do not replace the slot. No expiry or 30-character gate. Existing arrays remain readable through defaulted fields, no storage-key migration.
- Checked current main and open PRs; reuses existing composer/shelf and revision-aware archive transaction, no new network access, dependencies or version change. #506 composer-controls integration must be retained.
- Own review covers every shelf consumer, initial-load merging, stale acknowledgements, send-removal identity, pin-versus-replacement and undo after a later auto capture. Undo preserves a newer auto slot by restoring the older auto as retained.
- Local production-state extraction (serde derives removed only) passed 24 tests; app cargo check --features demo passed before final rebase. Full native tests, serde persistence tests and running UI captures remain pending CI. No claim of completed app interaction validation.

## 2026-11-30 Undo cancels deleted-text recovery

Stacked on512 without changing its head. Cmd-Z event is observed before
TextEdit and only applied after TextEdit reports the actual restored text.
Exact empty-to-recovery restoration clears recovery/countdown bookkeeping
and removes matching unpinned auto draft. Explicit pinned drafts stay.
Late archive ack cannot resurrect the removed automatic copy. No global
Undo interception, normal editor undo untouched. Two tests fail with a no-op
implementation, all28 actual production draft-state tests pass in an isolated
Cargo harness (only clock util stubbed). Initial direct rustc harness hit
mismatched serde artifacts, not a code failure; Cargo harness resolves deps.
Production demo cargo check passes. Native interaction still CI/unverified.
No visual UI change, no version bump. Own review traced save revision/late
ack and pin paths. No merge; stacked base512 remains separately unapproved.
## Thread-view composer

- Checked current main and open PRs before starting. #506 changes controls inside the composer; this change reuses that composer rather than creating another send path. #509/#510 concern message action shortcuts.
- Wide thread reply mode now keeps its inset panel and puts the existing composer at its bottom. Quick look stays read-only; its Reply icon activates that same thread. Narrow thread layout is retained.
- A visible target summary follows the existing send-time default (latest loaded exact thread member) or the explicit Reply target. Editing and scheduled-send semantics remain unchanged.
- No backend, persistence, dependencies, network access or version change.
- Local verification: cargo fmt; cargo check --features demo passed. Added a regression test for quick look versus embedded-composer mode. Full local test compilation did not finish within the available execution window. Native tests and actual dark/light captures are pending CI, not claimed as passed.
- Own review traced modal callers, composer panel IDs, keyboard focus, default send targets, explicit cross-chat quotes, narrow layout, thread close and loading/source guards. A follow-up visual check is required before treating this UI as ready.

## 2026-11-30 Short Load older note (#540)

Owner requested KISS on the labels. Empty-page note now uses one plain sentence, No older messages returned, while retaining the source/network prefix and not claiming exhaustion. No paging/state behaviour change. Checked current main2128e03, open/recent merged PRs and existing note consumers for overlap. No duplicate note fix. Native Rust and captures not run locally, toolchain unavailable; CI remains required.

Owner declined pixel waiver: added linked-older-empty dark/light native gallery scenes. Fixture drives actual CatchUp no-progress planner into real linked-view state, with a painted-text regression through show().23selector tests pass locally, native CI required for compilation and real captures.
## 2026-11-30 macOS scheduler binary name (#537, related #535)

Issue first537. Code-proven fresh-install defect: launcher's atomic copy
writes bin/zapfast-scheduler, launchd ProgramArguments starts bin/solmu-scheduler.
New executed copy regression extracts actual launchd path and finds no binary
before fix; after aligning copy destination, all10 executed setup/health/
service tests pass. Failed-copy test now protects the actual launchd binary,
not the obsolete filename. Token/queue/service names unchanged. Own review
traced copy, service and health paths. No live host or account touched, no
native macOS execution claim (shell path executed with stubs in fake HOME).
No merge or version change. Does not prove owner recovery without deployment.
## Stable dynamic galleries after reactions/replies

Current main b405ed6 and live open/recent PRs checked for overlap. Dynamic image
burst grouping incorrectly excluded any member with reactions or a quote.
Those per-message decorations no longer change grouping. Account/chat/sender,
local day, five-second gap, delivery, forwarded/edited and protocol-album
boundaries stay as before. Existing album renderer already keeps reactions and
thread links bound to individual message IDs. Added membership regression and
synthetic reacted/replied real-app capture scenes. Cargo check passes; full
native regression and pixel review pending. No live WhatsApp or physical Mac
interaction claimed. No version bump or merge.
## Chat-list leading blockquote preview

Task branch starts from current main b405ed6; live open/recent PRs inspected.
Chat-row-only LastMessage selector uses first commentary line after a leading
blockquote. Quote-only text strips quote markers as a nonempty fallback;
ordinary, labelled media and reaction previews retain their prior path.
Tooltip remains the complete original message. Search, transcript, stored
content and reply quotes are unchanged. Synthetic real-app dark/light capture
scene and selector regression added. Local cargo check passes; isolated exact
production selector test passes. Native suites/captures pending, no Mac physical
interaction or live send tested. No merge/version bump.

## Cmd+P Option row picking

Current main b405ed6 and open/recent PRs inspected. Cmd+P now lists filters and
actions only; chat jumping remains Cmd+K. Placeholder uses gettext. Option2-9
consumes the physical chord before the focused search edit and drops its text
event in that frame; matching row executes, absent row consumes without action.
First row shows Enter, rows2-9 show small outlined Option pills left of existing
entry shortcut labels. Cmd digits unchanged. Added actual egui-frame regression
with focused field plus Finnish @ text. Native Mac captures and full suites
pending; cargo check passes. No physical Mac keyboard-layout verification or
merge/version bump. Existing command execution paths reused.

## CI smoke step time budget

macOS window smoke test step on main had grown from 771s to 892s against a
900s cap (runs 1df0b2d to f1555b8), and #515 timed out at the cap while still
writing its last captures. Raised timeout-minutes from 15 to 25 on that step in
both places (portable leg and mac-test job). Other job timeouts unchanged. No
scene, test or version change; owner approved this workflow edit for this PR only.

## Thread modal side padding

Issue #543. Current main inspected (0f57b77) and open/recent PRs: none touch the thread modal list. The inset thread modal now gives its bubble list 14 px of space on the left and right, so incoming and outgoing bubbles no longer sit against the accent border. Only the modal changes; the full-bleed thread view keeps its edge-to-edge list. Added an egui-frame regression asserting every drawn bubble keeps that space. No cargo available locally: compile, tests and before/after captures come from CI. Before capture is main f1555b8 quick-look scenes. No version bump.

## Native About panel

Owner asked for About in the main menu of every Mac GUI app and chose the native panel (13:19, "obviosuly native panel, yes"). Checked main and open/recent PRs first: only the in-app egui About dialog existed, reached from the app menu item; no open PR touches it. The app menu's "About Solmu" is now muda's predefined About item with metadata (name, the full package identity from version::display() including the manual build suffix, and the upstream ZapFast credit), so macOS shows its standard About panel. The egui dialog and Settings > About page stay as they are and keep their smoke scenes. The now unused "about" menu action arm is removed. No cargo locally, so compile comes from CI; the native panel is an AppKit window the demo screenshot cannot capture, so no pixel evidence from CI.

## Smoke gallery in parallel

The owner's 15:50 reaction approved one launch capturing several scenes; this PR is the ci.yml-only parallel alternative, whose approval is still to be confirmed from the owner's own message; it also depends on the pixel diff against main passing. The scene gallery loop in the macOS smoke step (portable leg and mac-test job) now runs two launches at a time through xargs -P2 instead of back to back, since each launch is mostly a fixed 8 s wait. Same flags, same scene list, same delay, same output paths; a failed scene still fails the step (xargs exit 123). No Rust change, no scene change, the double test run untouched. Pixel check: captures compared against main's artifact at the base commit; result in the PR.

## Source reply handle, option C (#534)

Owner picked sketch C (WhatsApp 23:55, relayed by the coordinator): a dotted stem into a round accent badge holding the chain, with a small chevron pointing at the next message. Checked main d97c426 and open PRs (only draft #521, a version bump) first: nothing else touches the source handle. Fixes the light-theme stem, which was pale green on cream and almost invisible. Paint only, in reply_tail::paint_source: the 30 px hit target, loaded-reply semantics, tooltip, accessibility label and the 48 px slot are unchanged. Badge colour is the palette accent kept at 3:1 on the window; chain in on_accent. New geometry test keeps badge and chevron inside the target and slot. No cargo locally, so compile, tests and native captures come from CI. No version bump.

## 2026-12-01: scheduler control responsiveness (#548)

Regression-first CI on b80de73 reproduced an idle scheduler HTTP timeout on macOS after its first delivery tick (run 46589644117, test scheduler_http). Keep the delivery deadline separate from a 50ms listener poll. Authentication, serialization, queue durability and send cadence remain unchanged. Blocking upstream API calls and slow clients still serialize; no live service or queue changed. Fresh CI required after this fix.
## 2026-12-01: delivered scheduled mark (#552)

Owner approved a clock beside the timestamp for sent scheduled messages. Match queue Sent state, acknowledged message ID, chat and local account; never infer from text/time. Thread/ordinary views share the marker. Reserve a metadata slot and preserve ticks. Identity-negative regression and demo fixture added. No DB/schema change, no queue writes. Missing queue history or pending/final ID mismatch means no mark; no heuristic backfill. Own adversarial source review before push; native/format/compile pending CI.
## 2026-12-01: Send Later layout (#550)

Owner approved compact scheduling form, one-line snippet, empty-composer queue badge and queue hierarchy sketches. Keep calendar behind Choose date, align date/time, make the primary action distinct, group queue by local date with time/status and recipient/snippet columns, and enlarge/wrap actions. A draft uses the same clock position for scheduling; empty composer uses it for the pending queue, eliminating duplicate clocks. No queue or send semantics changed. Added snippet, render-without-send, and queue-mode tests plus demo fixtures for pending badge and queue. Own adversarial source review ran before push; native pixels and Rust execution await CI, no local toolchain. Toast and delivered marker are separate.

## 2026-12-02: startup snapshot paint (#585, part 2 of #583)

Owner approved the snapshot design (#583), option A banner, an active message box with queued sends, the same encrypted drafts.db, and a merge without before/after screenshots (owner's word in chat, to be stated in the PR). Store and rules landed in #584. This PR: the Beeper worker offers the stored view at startup (Event::Snapshot), the app paints it marked by a banner, saves it at most once a minute and when the window closes, and removes it on unlink, account removal and start-over. While the saved view shows: no delivery or read state on own messages, no read receipts or unread clearing, nothing painted or saved with the app lock on. First live page of a chat replaces its saved copy. Tests were seen failing in CI before each implementation commit. Not verified: delivery of a message sent from the saved view past the worker's connect step (only that the command is queued), saving at the moment the window closes, and the banner's look (no screenshots). No schema change beyond #584's table.

## 2026-12-02: solmu-scheduler --version (#586)

Small piece of the scheduler-update plan (host-side updater, attested releases; the workflow change is a separate PR that needs the owner's explicit yes). `solmu-scheduler --version` / `-V` prints `solmu-scheduler <crate version>` and exits 0 before reading the environment, binding the port or touching the queue, so an updater can smoke-test a downloaded binary. Test fails in CI on ubuntu before the fix (tests/scheduler_version.rs:22). Finding while checking the Cube's deployment: the repo's contrib/send-later/zapfast-scheduler.service still sets ZAPFAST_QUEUE_PATH and ZAPFAST_CONTROL_TOKEN_FILE, which the current binary ignores (it reads SOLMU_*); it works there only because the defaults point at the same files. Not fixed here.

## 2026-12-03: Reconcile stale thread docs (docs only)

docs/reply-threads.md: a thread draws no routes, chain button, connector or slot
(src/ui/conversation.rs in_thread early return; test
thread_has_no_routes_even_for_non_root_replies_and_hover in src/ui/reply_threads.rs);
fixed the run-together "reserve48points". docs/refined-reply-tail.md: plain click
opens the thread, Cmd/Ctrl-click jumps to the original (conversation.rs
`open_for_message` vs the source_jump branch), and the tail has a resting stub
(`paint_resting_stub`). Left as questions: see the PR. Not verified: no build or
run; read from code only.

## 2026-12-03: Flaky call-entry test waits for its titles (T4a)

demo::tests::a_call_entry_centres_its_glyph_with_an_external_clock painted a
fixed four frames and then asserted every call's title. It failed once on ubuntu
CI ("solmu-call-bubble-5's title is painted"). It now paints up to 60 frames
with 10 ms sleeps until every call's title is painted, then runs the same
assertions, and fails with the ids that were still unpainted. No assertion was
removed or loosened. Not verified: a build, and the 20-run loop (no build possible
here), and the failure itself was never reproduced.

## 2026-12-03: Untrack Python bytecode

Two committed .pyc files under scripts/__pycache__ were removed from the index
and `__pycache__/` and `*.pyc` added to .gitignore. No script reads them
(grep found no references). Housekeeping, no test. Not verified: CI beyond
the policy checks.

## 2026-12-03: Scheduler unit sets only variables the binary reads

contrib/send-later/zapfast-scheduler.service set ZAPFAST_CONTROL_TOKEN_FILE and
ZAPFAST_QUEUE_PATH, which solmu-scheduler ignores (it reads SOLMU_*). They now
use the SOLMU_ names with the binary's default paths. New tests/send_later_unit.rs
checks every app variable in the unit appears as a string in the binary's source.
Not verified: the unit on a real host, and the test locally (no build possible
here), so CI is the check. Installers and README were searched; they do not
use the old names.

## 2026-12-03: Flaky markup layout test: font generation per test thread (T4b)

markup::tests::a_balanced_layout_is_prepared_once_per_input_set failed once on
macOS CI at src/markup.rs:3205 ("the font generation kept changing under the
test"). The prepared-layout cache key includes crate::theme::font_generation(),
a process-wide counter that every theme::install bumps, and tests run in
parallel. First commit adds a theme test that fails today: a reinstall on
another thread must not change this thread's generation. Not verified: local
runs (no build possible here); the failure was never reproduced.

## 2026-12-03: Call-entry test waits until each title is inside its bubble

#595 waited until every call's title was painted somewhere. The test still failed
on ubuntu (PR #599, "solmu-call-bubble-5's title is painted", the later find
inside the bubble rect), so the wait checked the wrong condition. It now waits
until each call's title centre lies inside that call's bubble rect for two frames
running, and fails naming the bubble rect and where titles were painted. No
assertion was removed. Not verified: no build here; the failure was never
reproduced, so this is a better-aimed wait, not a proven cause.

## 2026-12-03: Upload file part carries the type of its extension (#604)

Since #574 every upload without an explicit mime sent its file part as
application/octet-stream, which a friend's WhatsApp showed as an unopenable
image. First commit adds tests for the part header of .png, .jpg and unknown
names. Not verified: a real send through Beeper to WhatsApp (the server's use of
the part type is unconfirmed), and local runs (no build possible here).

## 2026-12-03: Flaky transcript retry test clicks like a hand

demo::tests::the_transcript_states_render_and_retry_requeues failed on macOS
twice (PR #589 all-features run, PR #597) with "the stub was told about
transcribe ada-voice: []" after the 5 s poll. The stub worker's recorder is a
plain channel thread, and an empty list after 5 s means no Transcribe command
ever arrived, i.e. the Retry click did not land, not that the thread was slow.
The test sent pointer move, press and release in one frame; egui hit-tests
against the previous frame's widgets. The click now takes three frames (move,
press, release). This is a hypothesis from reading the code: the failure was not
reproduced, no red-first test is possible, and nothing was run locally. The 5 s
poll is unchanged.

## 2026-12-03: safe_to_swap.py, a read-only check before swapping the scheduler (T3)

contrib/send-later/safe_to_swap.py QUEUE.json [--within-minutes N]: exit 0 only
when no item is Sending and no Scheduled item is due within N minutes (default
10) or overdue; exit 1 with one line naming the reason and item id; exit 2 for a
missing or unreadable queue. Never prints message text; an unknown state or due
time fails closed. State names and the unit of due_at (Unix seconds, i64) were
read from src/scheduler.rs. Tests: .github/scripts/test-safe-to-swap.py, red on
the skeleton first. NOT wired into CI: that needs an edit to .github/workflows/ci.yml
(owner's word). Not verified: on a real host or with a real queue file.

## 2026-12-03: safe_to_swap tests run in CI (T3, owner's yes for this PR)

Adds one line, `python3 .github/scripts/test-safe-to-swap.py`, to the existing
"Selection regression tests" step in .github/workflows/ci.yml. Nothing else in
the workflow changes. No red-first run: this wires an existing passing test, and
a red run would only prove the line is missing. Verified locally: the test, and
the existing workflow and scope tests, pass. Not verified: the step on CI.

## 2026-12-03: Stored startup view is cleared when nothing is left to store (#602)

Test commit first: removing the last stored chat, an empty live list replacing the
saved view, and startup before the saved view or histories load (must not clear).
Not verified: no build here, so CI is the check; the tests have not been seen red
yet when this entry was written.

## 2026-12-02: attested solmu-scheduler in tag releases (#587)

Owner confirmed in chat: tagged releases (`v*`) publish an attested, versioned `solmu-scheduler` Linux binary (x86_64 and aarch64, built in the existing Debian 12 container); no rolling `edge` release on every push to main. The Package step copies the binary to `dist/solmu-scheduler-<tag>-<target>`, requires `--version` (from #586) to print the tag's version, and the existing attest and upload steps take the new path. Test in test-ci-workflows.py failed on ubuntu in CI before the change. Not verified: whether the shared attest action records a GitHub attestation for a bare binary (I could not read crmne/native-packages from this session), and the release job end to end, which only a real tag run exercises (suggest an -rc tag first). Depends on #586.

## 2026-12-03: Wipe-path audit for the stored startup view (T7b rest)

Audited every place `src/app.rs` removes or resets account data: `LinkStatus::LoggedOut`, `Action::Unlink`, `Action::StartOverArchive`, `remove_account`, `Action::UnlinkLockedApp`, and the chat-level `DeleteChat`/`ClearChat`. All account-level paths already send `Command::ClearSnapshot`. `UnlinkLockedApp` relies on the confirmed `LoggedOut` event to clear it; that path had no test, so this adds one (`unlinking_from_the_lock_screen_removes_the_stored_snapshot_once_logged_out`). It is a characterization test and passes on current main, so there was no red phase; removing the `ClearSnapshot` send from the `LoggedOut` handler makes it fail on its own assertion (mutation check run locally). `DeleteChat` and `ClearChat` need no clear: the snapshot is rebuilt from current state on the next save. Not verified: a real unlink on a device, and a crash between `Unlink` and the logout event.

## 2026-12-03: Release workflow accepts -rc.N trial tags

`release.yml` required the tag to equal `v<Cargo version>`, and the scheduler check compared `--version` with the tag, so an `-rc` tag stopped before the Package step that #587 needs exercised. The Cargo check now accepts `v<version>` and `v<version>-rc.N` only; the scheduler check strips `-rc.N` before comparing. Test first (CI log: only the new test failed, on its own assertion, both checks). The fix commit also changes how the test extracts the scheduler snippet (it now spans three lines); a loosened `case` arm makes the test fail. Not verified: whether `native-packages` builds Windows and macOS packages from a `-rc` version, and the release job end to end; only a real `-rc` tag shows it. Workflow change: needs the owner's yes before merge.

## 2026-12-03: Chat context menu in three groups (#607, #608)

Test commit first: the menu paints the section list first, Select for archive in the second group and Clear/Delete chat last; red on ubuntu and macOS (run 47172497060) on its own assertion. Fix: the menu is regrouped (section list, read/unread, Deal with later, Favorite, Archive, Move to / Mute, Hide and mute, sound, voice, labels, lock, Rename, Info, Select for archive / Leave, Clear, Delete); no item added or removed. Not verified: no local build, CI is the check; the real look in the app, Mac, and Beeper accounts.

## 2026-12-03: Open chat pinned in the list pane (S3, #607, #608)

Test commit first (1b75f5c): with the open chat archived, its title is painted once in the list pane (a positive control checks a listed open chat is painted once, not twice); red on ubuntu (job 144538883361) and macOS (job 144538883596), run 47185974067, on its own assertion at src/ui/chats.rs:5287. Fix: row() records the pass in which the open chat's row was visible; body() draws a compact pinned row (title and section chip) over the top of the list when it was not, except in the search, starred, saved and locked views. The chip opens the shared section picker (assign_menu_labeled in src/ui/flat_groups.rs). The overlay does not move the rows below. Not verified: no local build, CI is the check (it may not even compile until CI says so); the real look and click behaviour in the app, Mac, Beeper accounts; the sketch's "open" subtitle and avatar are not drawn, and clicking the title does not scroll to the real row.

## 2026-12-03 Header More menu merged with the row menu groups (S4, #608)

The header More menu now carries Assign groups, Mute or Unmute and Labels (Labels only for non-Beeper chats), in the order of sketch S4: Info, Select messages | Assign groups, favorites, Archive | Mute, Labels, Copy number, Close chat | Leave, Clear chat. The row-menu builders are reused (`mute_menu` is now pub(crate)). Menu width list updated. Test `header_menu_merges_with_the_context_menu_groups` failed on ubuntu CI on its own assertion ("Assign groups missing") before this change. Not verified: cargo check and cargo test cannot run in this session (libpipewire missing), so CI only; the look of the menu on macOS; the width with long translated labels; keyboard navigation through the new submenus.

## 2026-12-04 Section control in the chat header and the Info panel (S2, S5, #607)

A slim sub-row under the chat title shows `Section: <group or Other>` and opens the same quick list as the context menu's Assign groups (pick a group, Other, Choose in a window). The Info panel has the same control on its own row under the action buttons, for chats that exist. The label comes from one function, `flat_groups::section_chip_label`, which follows the linked-person alias like the menu does. Two tests failed on ubuntu CI on their own assertions before the change (the label was empty; no Section control was painted). Not verified: how the sub-row looks and sizes on macOS, whether the taller header breaks an existing header layout test (CI is the only check, cargo cannot run here), the narrow-window layout (no icon-only fallback built), keyboard navigation to the control, and the Info panel row in a narrow window.

## 2026-12-04: Reaction chip inset from the bubble's right border (#613)

Branch `reaction-inset-613`. Olli asked for reactions slightly offset from the
bubble's right border, overlapping the bottom edge like WhatsApp. The reaction row
now ends `GIVEN_REACTION_INSET` (8 px) inside the bubble's right edge instead of
flush with it; the 12 px bottom tuck, the bubble padding and the footer sharing
logic are unchanged. The existing tuck test's right-edge assertion became the red
test (the chip must sit 4 to 12 px inside the border, both directions).
Assumption: "offset" means inset inwards, not pushed outside the border.
Not verified: the look on a Mac, a narrow window with wrapped chips, a tail
overlap on a received bubble at other text sizes.

## 2026-12-04: One word for sidebar groupings, section (#615)

First audit favoured "group" (about 13 labels against 4), but Olli chose "Section is fine" and "keep group where it means a WhatsApp group chat". Renamed the English sources: Assign section, New section, Delete section, Section name (the new-section field only; the WhatsApp Group name field is unchanged), Collapse/Expand all sections, Show all/unread in {section}, Create a section first, the Delete and Assign dialog sentences, shortcut texts. The chip and the Group by section switch already said section. Placeholders {group} became {section}. Left alone: Groups (the WhatsApp groups filter), New group and Group name (WhatsApp), ghost groups, identifiers. Translation catalogs untouched per AGENTS.md, so other languages show English for the changed strings until the catalog update. Not verified: the look on a Mac.

## 2026-12-04: Network badges smaller, translucent disc

Owner picked "A + B" from test renders (synthetic demo content): the network mark on an avatar is `0.30 * avatar width`, clamped to 12-15 px (was `0.38`, 14-18 px), and its disc is the surface colour at about 60 percent alpha (was opaque). Tests first (CI log: ubuntu and macOS fail only the two new tests, on their own assertions), then the fix. The overflow plus mark shares the geometry and fill. The disappearing-messages badge keeps its own size on purpose (separate function, not part of the request). Not verified: contrast of the mark over a busy avatar (judged by eye, not measured), light theme before/after, other platforms' rendering.

## 2026-12-04 Long collapsed messages lay out a bounded prefix (#609)

A pasted 180 KB message made the chat lag because the collapse decided after laying out and hashing the whole text every frame. A body over 16,000 bytes now lays out only its first 60 lines (or 8,000 bytes, cut at a line or character boundary) while it is collapsed. The label count adds the lines left out. Show more lays out the full text. The expansion key of such a body samples the text (length plus three 4 KB windows) instead of hashing all of it, so an edit that keeps the length and the sampled windows would keep the body expanded. Ordinary bodies are unchanged. Three tests failed on ubuntu CI on their own assertions before the change (PR #612). Not verified: real frame time on a Mac with a 180 KB paste, macOS CI, Show more on a real long message, and that a drag-selection or multi-message copy of a collapsed long message copies only the laid-out part until it is expanded (the transcript row is registered from the laid-out text). cargo check and cargo test cannot run in this session, so CI only.

## 2026-12-04: Section rename (#615): assign-dialog test fixed

The assign-dialog test (`the_assign_dialog_calls_the_groupings_sections`) kept only the last of three paint passes and dropped the earlier outputs with their texture deltas unapplied, which panics in egui; and its last assertion checked that "Assign section" was absent right after requiring it. Each pass now clears its deltas, and the old-label check looks for "Assign group". Not verified: how the new wording looks on a Mac.
## 2026-12-04: macOS screenshot gallery runs four launches at a time

The gallery has 97 scenes and every launch waits 8 s (`--demo-shot-delay 8000`), so two at a time is about 390 s of waiting in the macOS smoke test. Both loops in `ci.yml` now use `xargs -n1 -P4`. Test first (CI log of the test-only head: only the new test failed, on its own assertion). Not verified: stability of four parallel launches on the macOS runner (a flaky scene would show as a failed capture) and the time actually saved. Workflow change: needs the owner's yes before merge.

## 2026-12-04: CI no longer cancels a push run before it saves the build cache

`cancel-in-progress` was `true` for every event, so each merge to main cancelled the previous main run before its post-step saved the mbx cache. Evidence from logs: two main runs at 09:25 were cancelled, the first successful save was about 11:07, and a PR job that then restored it ran `Tests (default features)` in 333 s instead of about 1200 s. Now only non-push events cancel (`github.event_name != 'push'`). Test first (CI log of the test-only head: only the new test failed, on its own assertion). Not verified: that main runs then finish and save more often (needs a few merges), and how GitHub queues consecutive pushes (one running, one pending). Workflow change: needs the owner's yes before merge.

## 2026-12-04 Devin review removed from the merge gate (AGENTS.md)
The owner no longer has access to Devin and asked for the gate to go. `AGENTS.md` now says a PR merges when the required CI checks are green on the current head and the owner has said so for that PR. Old mentions in `CHECKPOINT.md` and this log are history and stay. One code comment (`src/markup.rs`, "Devin finding on db154ed") is also history and was not touched. Not done: other repositories (this session may only touch ollisulopuisto/solmu), and no branch protection or workflow referenced Devin in this repo (grep found none).

## 2026-12-04 macOS gallery moved off the PR gate (nightly and beside the DMG build)
The 97-scene macOS gallery and the About check now live in `.github/scripts/macos-gallery.sh`. The PR gate (`mac-test`) keeps default and all-features tests, the demo build and one startup launch. Tags, merge queues and manual full runs still run the whole gallery in the test matrix. New `mac-gallery` job in `ci.yml` runs it nightly (schedule), and a `macos-gallery` job in `release.yml` runs it beside every manual DMG build without delaying it (the `macos` job does not need it). Test `test_gallery_runs_nightly_and_beside_the_dmg_build_not_on_every_pull_request` failed in CI on its own assertion (script missing) before this change; three older tests that counted the inline gallery now read the script, with the same strictness. `ci-scope.py`'s registry contract now checks the shared script, and the script is a full-coverage trigger. Not verified: a real nightly run, a real DMG dispatch, the cache hit of `mac-test-v1` in the new jobs, the macOS runner time without the gallery, and `bash` on the runner's default macOS bash (3.2) for `set -euo pipefail` and the `hover=()` array (the loop's inner `bash -c` is unchanged from before; the script itself was only syntax-checked with `bash -n` on Linux).

## 2026-12-04 The pinned open-chat row no longer covers the first list row (#624, #625)
The pin (#607) is drawn as a 44 px overlay at the top of the list pane and set aside no space, so when the open chat was not listed (archived, or filtered out by the list mode) it hid the first heading or row for good. Now `body` reserves the pin's height first when the pin applies and `App::open_chat_is_listed` is false. A listed chat that only scrolled away keeps the overlay, so rows do not jump. Test `the_pinned_open_chat_does_not_cover_the_first_listed_row` failed in CI (macOS leg) on its own assertion ("first row top 16, pin bottom 44") before the fix, with a passing positive control; full lib tests pass locally (2952). Not verified: how it looks on macOS (no demo scene for the archived-open-chat state, so no before/after render), the flat list (same overlay, covered by the same reservation but not separately tested), a folded section with the open chat in it (overlay kept on purpose).

## 2026-12-04 Resting reply stubs (part of #555, #626)
Owner's decision from the case sketches: at rest every reply link is a stub, a short solid line that turns into fading dots; the chain ring and the source chip appear only on hover or focus (their click targets and tooltips are unchanged). A reply's stub rises from its top edge in the chain column; a source's leaves its right edge level with its first line. Both take the quoted sender's colour. New `Stub`, `reply_stub`, `source_stub` in `src/ui/reply_tail.rs`; the old `resting_stub` and its test are gone, and `reply_tail_links_take_the_quoted_senders_colour` became `reply_stubs_take_the_quoted_senders_colour` (checks the stub's solid segment instead of the ring). The two new tests failed in CI (macOS leg) on their own assertions (left `[0 0]`, right `[95 100]`; left 0, right 120) before the fix; the Ubuntu quality job failed separately on `dead_code` for the empty placeholders, which the wiring removes. Local: fmt, clippy (both feature sets) and the reply tests pass. Not verified: the hover look on macOS (the hover icon is the plain link icon in the old place, a cursor-following icon is a later PR), the stub in dark/light galleries beyond one demo render, stubs next to albums and tucked runs (cases 3-5 hover lines are not part of this PR).

## 2026-12-04 Hovering a source's stub draws its reply lines (#555, #627)
Owner's report on DMG manual.106: no line appeared when the mouse was over the right-pointing stubs. Cause: a source's stub had no target of its own (the only source target was the old chip below the bubble, which `row` did not listen to), and `finish` drew a source's line to the first reply only. Now `source_stub_target` gives the stub a hover and click target (hover draws the lines, click opens the thread, same tooltip), `marker_hovered` decides hover from the pointer or focus over any of a message's targets, and a source's hover draws a line to every loaded reply while a reply's hover still draws only its own line to its parent (`Frame::hover_source` tells them apart for a message that is both). The three new tests failed in CI on both legs on their own assertions before the fix. One of them (`a_source_hover_draws_a_line_to_every_loaded_reply_and_a_reply_hover_only_its_own`) needed its fixture spacing widened (90 to 160 px): its second reply's approach to the chain ran through the first reply's padding, so the router rightly refused it; the assertion is unchanged. Local: fmt, clippy (both feature sets) and the whole lib test run pass. Not verified: a real native hover on macOS (no capture), the chip still appears on hover of its old target below the bubble, and the line still ends at the reply's chain target. The line leaving the parent's right side (owner's request, case 6) is a separate PR.

## 2026-12-05 Chat header chrome: Section and Archive out, star beside the name (#654, #659)
Owner's sketch A. The Section sub-row left the chat header (it is an info-sidebar matter; linked chats never showed it). The favourite star now sits beside the name; Archive left the title bar for the More menu; the header's framed buttons are search and the info sidebar, grouped with the linked clock where it applies. Tests first: the section control is asserted in the Info panel and not in the header (`the_section_control_lives_in_the_info_panel_and_not_in_the_chat_header`), and the header's framed buttons are counted (`the_chat_header_has_no_archive_or_star_button`, 4 before Needs me removed two more). Not verified on macOS. Linked-chat header sharing the same chrome (#643, #651) is still open.

## 2026-12-05 Message menu reorganised (#660) and Needs me as the one message-level mark (#661, #662, #664)
Owner's sketch B: Reply, Forward, Quick Replies | Needs me, Star | React… | Select, Copy text, Translate locally… | More… (Message info, Reload earlier messages, Copy message ID, Hide in Solmu). The emoji row and the Reactions entry are gone (the reaction chord stays). Reply later, Read later and Save for later are one mark, Needs me, and it belongs to a message: a chat holding a saved message counts as Needs me (no data migration, the saved list already holds per-message marks); the message menu entry is "Needs me" / "Clear Needs me"; the header's Read later and Reply later buttons, the Ctrl+U / Ctrl+I shortcuts (and their native Chat menu items) and the chat row's "Deal with later" item are removed. A chat that already carries an older chat-level mark still offers "Clear deal with later". Every PR went tests first with the red run confirmed on CI. #660 needed five existing menu tests, two context-dock tests and the what's-new tour updated. The new label "Needs me" (and "Clear Needs me") await catalog extraction. Not verified on macOS: the native menu change in macos.rs (two lines removed) and how the new menu looks.

## 2026-12-05 Reaction grid: backdrop and Option+digit (#655, #657)
The 3x3 grid now sits on a panel (about 85 percent opaque) so it reads over another bubble; its chords moved from Ctrl/Cmd+digit to Option/Alt+digit because the grid opens by hover and one hand is on the pointer (the old chord also closed the menu when the composer took the modifier). Tests: backdrop alpha and coverage, and `grid_keys_are_option_plus_digit_and_nothing_else`. #655's test left the textures delta uncleared and panicked on that first; fixed with `textures_delta.clear()`. Not verified on macOS: typing Option+digit symbols into the composer while the grid is open (#646).

## 2026-12-05 Send Later queue order (#658) and Drafts icon spacing (#656)
Send Later: upcoming items first, missed and failed in their own "Needs a decision" group, sent history not listed. The dialog's fixed height and viewport shape (#647) are still open. Drafts icon: inset from the pill edge and no dead space before the attach icon when there is no count; the old send-button inset test bound was relaxed from 6 to 10 points and the second assertion rewritten glyph-to-glyph (both disclosed in the PR).

## 2026-12-05 The reaction target's outline follows the bubble's tail (#652, #663)
The outline round a bubble targeted by the reaction grid was a plain rounded rectangle; it is now a closed path built from the bubble's silhouette (`widgets::bubble_outline_points`), tail included, for incoming, outgoing, tailless and avatar-aligned tails. The tail side and tip are kept in the hover snapshot. The red CI run showed the leftmost outline point at the bubble edge (no tail) on the test's own assertion. A unit test for the avatar-aligned tail was added with the fix, not before it. Not verified on macOS; before/after demo screenshots are still owed.

## 2026-12-05 Two-tier composer
The composer is two rows in one rounded field: the text field takes the whole width on top; every control sits in a row beneath it (Drafts, Attach, emoji on the left; More, schedule count, Send options, Send or record on the right), as tall as a one-line field, so the tools keep their place as the draft grows. Layout only: no shortcut, menu or behaviour changed. Controls reused as they were: `draft_button` (icon with count), `schedule_button` (clock with count, opens the Send Later queue), `send_later::button` (the clock that opens the presets). The sketch's Send split button with a caret menu is NOT built: the existing Send options clock and its presets menu stand in for it, and view-once stays its own toggle. Edit mode shows only Save edit (Esc still cancels; no Cancel button was added). Tests first: the red CI run failed only on the three new layout tests. Existing tests updated deliberately because they asserted the one-row geometry: `the_composers_text_follows_the_emoji_button_closely` (replaced by the field-above-tools test), `composer_controls_share_the_fields_vertical_centre` (replaced by the tool-row tests), `the_composers_text_centres_on_its_controls_at_every_scale` (the ink now centres in the field row), the send-inset test (top inset check dropped; the tool row owns the top) and the view-once caption test (the caption is above the toggle, not beside it). `COMPOSER_TEXT_GAP` is removed. Not verified on macOS.

## 2026-12-05 No stubs in the thread view; no stubs at the ends of a drawn line (#670)
Resting reply and source stubs now wait in the reply frame and are painted by `reply_threads::finish`, once it knows which pairs a hover line joins. The thread view (full-bleed and the modal's list underneath) paints none, and the stubs at both ends of a drawn line (the parent's source stub and the reply's stub, solid piece and dots) are left out in the same frame the line appears. An earlier attempt that hid them from the previous frame's state used `request_discard`; egui delivers input events only in a frame's first pass, so the discarded pass lost Cmd+Enter in `refined_tail_clicks_and_keyboard_jump_to_each_exact_original`. Not done here: the parent-end chain icon and the "Load original message" case. Not verified on macOS by hand, no before/after screenshots yet (hover state is not reachable from `--demo-shot`).

## 2026-12-05 Option alone no longer closes the reaction grid (#671)
Owner report (macOS): the 3x3 reaction grid could not be used, because pressing Option dismissed it (#646). egui-winit reports a lone modifier press as a key event (`AltLeft`, `SuperLeft`, ...) next to `ModifiersChanged`; with the composer focused, `hover_grid_keyboard` ended the grid on any pressed key that was not a grid chord, and the command branch did the same for a lone Cmd or Ctrl press. Lone modifier keys (`hover_actions::is_modifier_key`) no longer count as the key that ends the grid; the digit still ends it and still reacts. Test-first: two tests (left and right Option) were red on the CI run. Not verified on macOS.

## 2026-12-05 Parent-end chain icon; load an unloaded original from the reply chain (#673)
Owner decisions after #670. (1) While a hover line is drawn, the parent end carries the same chain icon as the reply end (same glyph, size and ink), level with the source stub, with a short solid piece to the bubble edge; the line now starts beyond the icon (`reply_tail::PARENT_ICON_REACH`). The icon sits inside the existing source-stub target, so it keeps that target's tooltip ("Open thread · known loaded replies only") and its click opens the thread. (2) A reply with no loaded parent (`reply_threads::Original`: `Unloaded`, `Loading`, `Unavailable`, derived from the conversation's `complete` and `loading_older`, or from the original being hidden or revoked) now draws, on hover, a straight line up from its chain icon to the viewport edge, solid then fading out over the last 120 pt (`fade_up`); the same line is drawn when the parent is loaded but off screen. The reply's stub gives way to it. The chain icon's tooltip and accessible label read "Load original message" (Unloaded, Loading) or "Original message not available" (Unavailable). A plain click on an Unloaded one sends the new `Action::LoadOriginal`, which marks the conversation as loading and sends `Command::LoadUntil` (the same backend paging `OpenMessage` and `ScrollTo` use), without jumping or changing the view; a click while loading, or when unavailable, asks nothing. Cmd/Ctrl-click still jumps as before. Limits: only a quote in the reply's own chat is handled (cross-chat quotes keep the old behaviour); when loading ends without the original, the state is read from `complete`, so a failed request that leaves `complete` false offers the load again. Tests first, in `src/demo.rs` (4 tests); the fixture for the unloaded cases was corrected in the fix commit (short window so the transcript is not at its top, which otherwise auto-loads older pages and sets `Loading`; candidate chosen after the original is removed). Not verified by eye: no before/after screenshots, because the hover line is not reachable from `--demo-shot`; not verified on macOS.

## 2026-12-05 Composer: Send split button with a caret menu (#672)
Follow-up to the two-tier composer (#669), owner-approved sketch v2. The Send options clock beside Send is now a caret (chevron) on the Send button; its menu offers Send now, Send later (clock icon, "Send later - N scheduled" when something is queued), the existing 1-4 presets and Save as draft. Menu rows for Send now and Save as draft are reached by pointer or Tab; the 1-4 keys, arrows and Cmd/Ctrl+Shift+Enter keep their old meaning. Right-click or long-press on Send still schedules, and the clock with the scheduled count stays beside Send (the owner confirmed the duplicate is fine); it now shows while there is text too, not only when the field is empty. Removed: `send_later::queue_mode` (nothing used it any more) and the standalone clock-with-presets button (the caret replaces it). Kept: the view-once toggle, because the menu is hidden while media is pending, so the menu does not replace it. Editing a sent message now shows Cancel beside Save (Esc still cancels; new Stop::CancelEdit between SendLater and Send). Drafts already is a quiet icon with a small count and no text chip, so it is unchanged. Tests first: four new tests in demo.rs were red on their own assertions on the CI run. Existing test changed: `empty_composer_uses_queue_but_drafts_keep_scheduling` became `empty_composer_offers_no_send_options_but_drafts_keep_scheduling` (queue_mode is gone). Two send_later unit tests only had their `button(...)` call updated for the new signature. Not verified on macOS.

## 2026-12-05 Contact info on one grid, far less text (#675)
Owner-approved sketch v3. One 8 px unit: 16 px gutters (panel margin 14 to 16), 8 px between tiles and rows, 16 px between sections, rows 40 px. Hero: 104 px picture with a pencil badge (label "Customize avatar") instead of the pill; the name is edited in place with a pencil ("Edit name"; Enter or leaving the field saves, Esc cancels, the chat menu's Rename... still opens it ready to type) and the Display name field and its sentence are gone, the local-name-only note is the tooltip; a small "N linked chats" sub line. Message, Mute, Favorite, Archive are four equal tiles, Favorite lit when on; a group (no Message) splits the row three ways; Rename/Add to contacts and Copy number, offered to phone contacts, follow as 40 px rows. Section is a label over a row that opens the same picker. Linked chats: label with an info icon whose tooltip holds the explanations; the row shows network icons (default for new messages ringed) and an "N chats" expander; expanded it lists the chats, the default picker, Add chats and Unlink (two equal buttons) and the picker. Nothing was removed functionally. The media row is 40 px. Tests first in `demo::info_grid_tests`: the first push filtered out the panel's own nodes (red for the wrong reason), the second fixed that and failed on the layout itself; the old section-control test now expects the "Section" label and no "Section: name" chip. Not verified: macOS rendering, narrow overlay mode and other locales (longer tile labels truncate), keyboard Tab order across the new tiles (stops kept in order, the new pencils and info icon have none), screen-reader wording. The translation template is untouched; new strings: Customize avatar, Edit name, Section, Linked chats, About linked chats, N chat(s), Add chats, Link person..., default for new messages, tile labels. The two explanation tooltips are still plain literals as before.
## 2026-12-06 Connector tests no longer depend on the wall clock
`a_drawn_connector_leaves_no_dots_at_either_end` and `a_drawn_connector_shows_a_chain_icon_at_the_parent_end_too` started failing on main after 00:00 UTC (green at 23:45, red at 00:37 on the same code). Cause: the sample group's messages are timestamped relative to now (last line 25 min ago, 7 min apart), so within roughly the first 45 minutes after local midnight they straddle two days and a day separator sits mid-list. The list then needs a fourth frame to settle (first message top 135, 95, 49, then 92 px) while a single leading separator settles at once, and the tests read bubble rects after three frames, so the expected stub positions were 43 px (one separator) above where the stubs were painted. Both tests now run on a fixed clock (14:00 UTC, 6 Dec 2026, `connector_clock`, built on `util::fixed_clock`). Evidence, same code, clock pinned: 14:00 UTC pass, 23:30 UTC pass, 00:39 UTC fail with `left: 0 right: 8`. No product change. Not touched: the multi-frame settling itself when a separator sits mid-list.

## 2026-12-06 The open chat as an honest row above the list (#629)
Owner's decision (mockup option C), following #607 S3 and #625: when the open chat's row is not on screen in the chat list (scrolled away, archived or filtered out, or inside a folded section), it appears as a real 44 px row above the list that reserves its height, instead of a floating overlay. The list below is shorter by that height, so the pin never covers a listed row. Clicking the row scrolls the list to the chat (`scroll_chat_into_view`, which also unfolds a folded section); with the chat not listed at all there is nothing to scroll to and the click does nothing. The section menu on the row is the existing `assign_menu_labeled`, unchanged.
Decision rule (`open_row_pinned`, hysteresis): pinned when the row was not painted last frame or is wholly outside the full pane; once pinned, released only when the row lies wholly inside the pane shortened by the pin's height. `body` keeps a `PinState` (open chat, pinned, where its row was painted, scroll offset) between frames. When the pin comes or goes the list's scroll offset shifts by its height (`pin_scroll_delta`) so rows stay where they are on screen (not when the list rests at its top). The decision waits (holds last frame's state) while the list is still moving (a wheel or glide changed its offset since last frame) and while a control in the pane has keyboard focus: without that, Tab onto a row at the bottom edge made the pin appear in the same frame, the pane changed size before the reveal, and the focused row left the drawn range and lost focus (`demo::tests::tab_scrolls_the_focused_control_into_view` failed until then). An open chat that is not listed pins at once. The first frame cannot know where the row is and shows no pin for a listed chat; the next frame decides.
Tests (src/ui/chats.rs): `open_row_pinned` and `pin_scroll_delta` unit tests (hysteresis band, both directions), `pinning_does_not_move_the_rows_on_screen`, `the_open_row_does_not_flicker_while_scrolling_across_the_pin_band` (400 wheel frames, exactly one switch), `clicking_the_pinned_row_scrolls_the_list_to_the_chat`, `an_unlisted_open_chat_is_pinned_and_its_row_does_nothing_to_scroll` (also checks the reserved height); two earlier tests got a warm-up frame. `demo::long_chat_tests::a_scroll_stays_with_the_pane_it_began_over` now waits one more settle before reading the list offset, because the pin's offset shift lands when the glide ends. All of `cargo test --locked --lib` passes locally (3000), fmt and clippy (default and all features) clean. Not verified: macOS look and feel, the section menu opened from the row, a real wheel/trackpad gesture across the band (only synthetic wheel events), the all-features test and doc runs (CI). The first push of this change failed CI (ubuntu and macOS) on `demo::tests::new_message_many_files_keeps_send_control_inside_view_and_locked_names_hidden`: the pinned row showed the locked open chat's name ("Ada Lovelace") behind the New message dialog. It had failed intermittently in my own full-lib runs and I wrongly took it for a flake. `pin_applies` now excludes a locked open chat (test `a_locked_open_chat_is_never_pinned_with_its_name`). See it: `cargo run --features demo -- --demo`, then scroll the chat list until the open chat's row leaves the view.

## 2026-12-06 Reply lines never cross other bubbles; the parent's stub draws its line (#677)
Three owner reports. (1) A hovered reply whose parent was not drawn (unloaded, off screen, or its route failed) got `fade_up`, a straight line up from the chain icon that ignored every bubble, so it struck through names and text. It is now `reply_router::route_to_edge` + `reply_threads::fade_path`: straight up when clear, otherwise a step sideways and up the nearest free column (the gutter beside the bubbles, kept 6 pt clear), otherwise it climbs only to the first bubble in its way; it fades over its last 120 pt along the whole path and starts solid. (2) Hovering the stub of an own (right-aligned) parent drew nothing: the router needs a corridor 8 pt right of the parent-end icon, which in the right-hand column is beyond the pane edge (26 pt margin, icon reach 22), so `route_to_chain` returned `None` and `finish` skipped the pair. The first corridor is now clamped inside the viewport and the parent's obstacle box shortened to match. It worked for an incoming parent and an own reply because that side has room. (3) A line arriving from the parent's side stopped at the chain icon's top with no icon and no piece down to the bubble (the bubble painted those only while the pointer was on the icon). The bubble now keeps those pieces (`connector-end`), and `finish` paints them and the icon at the reply end of every drawn line unless the pointer is on that icon. Tests first (`src/demo.rs`: `a_connector_to_a_separated_source_crosses_no_other_bubble`, `hovering_a_sources_stub_draws_the_connector_to_its_reply` over incoming/own parents and replies at widths 1180 and 700, `a_line_to_an_unloaded_original_crosses_no_bubble`; four router unit tests); `an_unloaded_original_fades_the_line_out_at_the_viewport_edge` now reads the whole line instead of assuming a straight one. The own-parent/incoming-reply case is not in the demo data, so the test flips the source's side. Not verified: hover cannot be captured by `--demo-shot`, so no screenshots; macOS by eye; the avatar column is not an obstacle for the gutter route.

## 2026-12-06 Clicking the pinned open-chat row shows the chat in the list (#678)
Owner's decision after #629: the pinned row's click did nothing when the chat was not in the list on screen (the owner's case: Needs me tab, open chat not in it). It now sends `Action::ShowOpenChatInList`: when the list as filtered does not hold the chat, the list switches to Recent (the unfiltered tab: `list_mode` Recent, filters and category cleared, `show_archived` off) - or to the Archived view when the chat is archived - and then the chat's row is scrolled into view (a folded section unfolds, as before) and lit for 1.4 s (`ChatFlash` on the account, painted by `chats::paint_flash` over the row, fading out; the clock starts at the row's first painted frame). A chat no tab lists has no row to show and nothing is requested. The pin decision, hysteresis, locked-chat rule and reserved height are untouched; the section chip's menu is unchanged. The row is a focusable button, so Enter and Space (egui's click-by-key) trigger it; its accessible name is now "Show <chat> in the list" instead of the bare title. New string: "Show {} in the list" (catalog untouched). Tests first (`ui::chats::context_menu_key_tests`, red on their own assertions on CI before the fix): switch from Needs me, Enter on the focused row, the highlight, the accessible name. `clicking_the_pinned_row_scrolls_the_list_to_the_chat` now applies queued actions; `an_unlisted_open_chat_is_pinned_and_its_row_does_nothing_to_scroll` became `..._its_row_opens_the_archived_view` because the archived case now has something to show. Not verified: how the highlight and the row look on macOS or in a real session (tests read painted fills); Space was not tested separately from Enter; the MapPin "Show the open chat in the list" button in the grouped list's header still only scrolls (it does not switch tabs). See it: `cargo run --features demo -- --demo`, choose the Needs me tab (or archive the open chat), scroll the list so the open chat's row leaves the view or pick a tab that lacks it, then click the pinned row.

## 2026-12-07 Reply lines follow the owner's sketch: a visible column, landing on the tail tip
Owner report with a screenshot (own parent, incoming reply) and a sketch (A above-left with its tail on the left, B below-right with its tail on the right): the drawn line left the own parent's icon, ran down a column about 8 pt from the window edge (nearly invisible) and then left to the reply's stub. The sketch: out of A, down one column just outside B's tail, onto the tip of that tail. Cause: `route_to_chain` let the cheapest route use any column, and for an own source the only free one was the viewport edge (`viewport.r - 2`); the end was the chain icon's top, not the tail.
Now `reply_router::route_to_tip` (replaces `route_to_chain`): the column is at the tail tip's x (`reply_tail::tail_tip`: one tail width outside the bubble, level with its top), held at least `EDGE_INSET` (24 pt) inside the viewport; when held back, a short last piece along the tail's top edge reaches the tip. No vertical run is allowed within 24 pt of either side (`route_ports` takes the inset). The chain icon, its solid piece and its tooltip at the reply end are unchanged; they join the same tail top edge, so the icon hangs off the line at the tip. Rules kept: never across another bubble (#677), solid with no dots (#670), icon at both ends and a click on either opens the thread (owner: openable from both ends).
Decision I made, not in the sketch: a source's stub, parent-end icon and line leave the edge AWAY from its own tail (`reply_tail::source_dir`): right for an incoming bubble (as before), left for an own one. An own bubble's right margin (26 pt) cannot hold an icon (22 pt) and a column 24 pt from the edge, so the old place made the screenshot case unsolvable. `source_stub`, `source_stub_target`, `parent_icon_centre`, `paint_parent_icon`, `paint_source_stub` take `own`.
Tests first (red CI run on the test-only commit, assertion failures): `the_vertical_part_of_a_hover_line_stays_clear_of_the_window_edge`, `a_hover_line_runs_down_a_column_and_lands_on_the_replys_tail_tip`, `the_sketch_layout_is_out_down_and_in_with_one_column`, `an_own_source_leaves_its_left_edge`, `the_thread_opens_from_the_icon_at_either_end_of_a_drawn_line`. Changed on purpose: the old router tests that asserted the end at the chain's top (replaced by tip tests); `hovering_a_sources_stub_draws_the_connector_to_its_reply` now asks for the landing on the tail instead of at the chain top; stub tests pass the source's side. Not changed: the stub's height (22 pt below the top; the sketch leaves at about where A's tail starts), the 1.8 pt stroke, hover semantics (#556: a body draws up to the parent and down to every loaded reply). Not verified: hover cannot be captured by `--demo-shot`, so no screenshots; macOS by eye; tailless or avatar-aligned tails (the tip is the top-corner tip, as the chain piece already assumed). See it: `cargo run --features demo -- --demo`, hover a quote chain icon or a bubble that has replies.

## 2026-12-07 Album rows fill the same width (flush edges)
Owner report with a screenshot (own bubble, masonry album): the first row, one wide picture, was narrower than the two pictures below it. Measured before the fix (tests `demo::album_flush_tests`, 1800 pt window, album width 540): `[1.8, 1.35, 1.35]` gave rows of 409 and 472 pt, a panorama above a square 455 and 219, two tall pictures 263 on a 540 album. Cause: `album_layout` picks each row's height and `album_content` then sized the row as `sum(aspect * height) + gaps`. Two things lower that height under the justified one, so the row ends short: the 260 pt cap `ALBUM_ROW_MAX` (a lone wide picture justifies to 300 pt and is cut to 260) and the budget scale (the window's `0.6 * height - 64` shrinks every row evenly: the example went 260 to 227 and 199 to 174). The floors (`ALBUM_MIN_SIDE`) only ever raise a row, so they are not the cause here. In an own bubble the rows lay out from the right, so the ragged edge shows on the left.
Owner's decision: flush edges. `album_tile_widths` now shares the width (less the gaps) among a row's tiles in proportion to their aspects, so every row is exactly the album's width; the row height is unchanged (cap, budget, floors, aspect clamp as before). `album_tile` already draws cover-fit (centred, crops the overflow, never stretches), so a short row crops the picture's top and bottom; a tighter budget shrinks the height and grows the crop. Reply chains, selection, hit areas, `source_reply_chip` and the returned tile rects are as before (the rects are now wider). The split chooser (`album_layout`) is untouched, so the approved sketch heights are the same; it still scores splits by uncropped area, so two same-shaped pictures can now stack as two full-width rows (cropped) rather than sit side by side when the heights tie; not changed here.
Tests first (red CI run on the test-only commit, on the tests' own assertions): six tests in `demo::album_flush_tests` (wide-then-pair incoming and own, panorama over a square, two tall pictures, four to six mixed pictures incoming and own, tight budget). No existing test asserted the narrow rows, none changed. New unit test `album_tiles_share_the_whole_width_in_proportion_to_their_aspects`. Not verified: macOS look, a real album with real pictures.

## 2026-12-07 Linked chat header: plain, translated copy (#685)
Owner-approved, following the AGENTS.md UI rules. The linked-chat header's subtitle was `format!("{} linked chats · local only")`: untranslated and leaking where the link is stored. Now `ngettext` with the same msgids as Contact info's sub line ("{} linked chat" / "{} linked chats"). The link's scope is one sentence appended to Contact info's "About linked chats" tooltip, as its own gettext entry ("These chats are linked on this computer only."); the existing tooltip text is unchanged but now goes through gettext. Header buttons: Load older is labelled "Load older messages" (was "Load older messages from each linked chat"), its extra tooltip is only "{n} messages loaded" (ngettext; was "Load older from each chat. {n} loaded messages · Each member pages independently; this is not the full remote history."); search is "Search messages", the plain chat header's translated entry (was "Search all linked sources through Beeper"). Only src/ui/merged.rs changed. Tests first in `ui::merged::linked_header_copy_tests` (5 tests: rendered subtitle for 2-4 chats, ngettext source check with the singular form, German search label from the catalog, Load older tooltip by hover, Contact info tooltip by hover), red on CI on their own assertions before the fix. New msgids await catalog extraction: "Load older messages", "{} message loaded"/"{} messages loaded", "These chats are linked on this computer only.", and the existing Contact info explanation. Not touched: the routing and older-note warnings under the header, the "Local link only..." tooltip for an unlinked chat, and the other header-adjacent literals (search field hint, "All sources", "Clear search"). Not verified on macOS; the 1-chat singular is never shown in the header (it needs two valid members), so it is covered by the source check only.

## 2026-12-08 Ubuntu-only demo test failures: demo rows straddle UTC midnight (#707)
`a_narrow_window_lays_the_search_pane_over_the_chat_and_folds_it_on_a_pick` (#700, #703) and `a_picker_from_the_thread_keeps_only_the_thread_menu_open` (#704) failed only when the test ran between 00:00:10 and about 00:02:00 UTC. Every CI failure ran in that window and every pass ran outside it. `populate` built the first chat's newest rows at `now - 150 .. now - 10` s (`base = now - 180`, `ada-photo` .. `ada-share`), so in those minutes they straddled midnight and gained a day separator. Reproduced: `TZ=UTC faketime "2026-12-08 00:00:30" <lib test binary> a_narrow_window_lays a_picker_from_the_thread` fails both, and 00:02 and later pass. The earlier libfaketime checks used whole hours, which miss the window. "Ubuntu only" was a coincidence of timing.
Fix: `populate` counts back from `sample_now()`. That is now, or the last second before local midnight during a day's first 30 minutes (`SAMPLE_SPAN`: the first chat's rows reach 24 minutes back). No row is in the future. Test first: `demo::tests::the_first_chats_rows_share_one_day_just_after_midnight` fixes the clock at 2026-12-08T00:00:30Z with `util::fixed_clock`, so it is red at any time of day without the fix (red on CI: job 147122703047, test (ubuntu-latest), test-only commit afcb8e9, only that test failed, on its own assertion). The earlier local idea of pinning test threads to midday was dropped: the explicit-midnight test cannot prove it.
AGENTS.md: the failure note now gives this cause; the cause of `linked_messages_style_uses_one_clock_per_run` is still unknown.
Open, not fixed here: `the_send_caret_menu_sends_now_and_saves_a_draft` failed once locally at `--test-threads=4`, during the day. Lead: the `SHOT_*` statics in `src/demo.rs` are process-wide, set by `apply_flags` and never reset. Other fixtures that use `crate::util::now()` directly (for example `mentions_sample` at `now - 60`) can still straddle midnight.

## 2026-12-11 Chat history loads beside the Beeper control worker (#725)
Owner report: opening chats, linked chats most of all, was slow. Every Beeper request ran one at a time on the control worker, so a chat's first page waited behind read marks, quoted-original lookups, sends and the timed polls (messages 3 s, inventory 15 s, receipts 30 s), each at least one round trip through the owner's SSH tunnel; a linked person's other chats were asked for only when the linked view drew, after the read marks, and then loaded one after another.
Now (`src/backend/beeper/history.rs`, owner-approved): once connected, a router thread (`Pool::split`) takes `LoadChat`, `LoadRestoredChat`, `LoadUntil`, `FetchOlder` and `ResolveQuotes` off the app's command queue before the control worker reads it, and four history threads run them with the same Events and waker. The control worker still receives every `LoadChat` (a restored chat's as a plain `LoadChat`), and only sets `open_chat` from it, so polling follows the opened chat as before. Ordering: one chat's requests run one at a time in the order asked (a "lane" per chat), so an older page starts from the cursor the first page left and is applied after it; different chats run side by side; quoted originals have no lane and run after pages. The chat cursors moved into the pool's state; whoever holds a chat's lane owns its entry. The control worker takes the lane (`Pool::lane`) for the message poll, the send echo, push-feed events and the receipt refresh, and skips the chat while a history request for it is queued or running: no live message lands ahead of the first page, and the poll resumes from the cursor that page leaves. A `LoadChat` for a page already queued or running is not asked again (a queued one takes over restore tokens; a running one answers a plain repeat). 404 chats reach `dead_chats` through `Pool::take_dead`. App: `open_chat` of a linked person asks for every valid member's history (`ensure_linked_members_loaded` → `ensure_person_loaded`) right after the opened chat and before the read marks. The retain block in `open_chat` is untouched.
Why 4 threads: a linked person usually has two to four chats, so they load in one round trip; more would add load on Beeper Desktop and its tunnel. The gallery, shared-media, linked-search and scheduler workers keep their own threads.
Tests first (`backend::beeper::tests::history_lane`, stand-in Beeper Desktop with a thread per connection that holds chosen requests; red on the test-only commit 76f9a95): a held read mark does not delay a first page or a quoted original; two chats' first pages are asked for at once; a repeated `LoadChat` while its page is on the way asks once; guard (green before and after): an older page waits for the first page and pages from its oldest cursor. App: `opening_a_linked_person_asks_for_every_members_history_before_marking_read`. Not verified: a real Beeper Desktop through a tunnel; timing gains are not measured. Behaviour change to know: while a chat's page loads, its push events and the send echo wait for the next poll (up to 3 s after the page).

## 2026-12-11 Beeper attachments carry the caption's mentions (#727)
Sending files, a pasted picture or other attachments in a Beeper chat with a caption that mentions someone was refused ("Beeper attachments cannot carry view-once or selected mentions; files kept."). The messages endpoint that takes `mentions` for text sends also takes the attachment, so `send_attachment_tracked` now posts the same `mentions` list of user ids. Mentions ride only on the message that carries the caption: `pending_media::Job` gains `mentions`, set on the job that gets the caption; the `SendFiles`/`SendImage` upload batch carries them to the first (captioned) file only. No caption means no `@` text, so no mentions (`encode_composer_mentions` keeps only ids whose `@Name` is in the sent text). `mentions` joins the 400-hint field allowlist. View-once is still refused; its copy is now "Not sent: view-once is not available in this chat." (gettext), and the backend's kept-files message says the same. README and `docs/implementation/pending-media.md` updated.
Tests first (red on the test-only commit b8ef641): app `pending_media_carries_the_captions_selected_mention_on_the_captioned_file`, the view-once refusal copy and the extractable-literal list; backend `a_captioned_file_batch_posts_its_mentions_with_the_caption_only` (worker against `start_stub`, which now answers asset uploads), `a_pasted_image_with_mentions_passes_the_unsupported_gate`, `attachment_send_error_names_rejected_mentions`, `view_once_files_are_kept_with_a_plain_reason`. Not verified: a real Beeper server accepting `mentions` with an attachment.

## 2026-12-12 Plain-text pipe tables render as a grid (#731)
Owner's choice (T1 from a sketch): bot replies with `a | b | c` lines, usually without a `|---|` row, were wrapped as prose and their columns fell apart. They now draw as a grid inside the bubble, in the code-block panel (same fill and radius), with a thin rule between rows and the first row bold as the header. Only tables are recognised; the rest of Markdown is not (it would clash with WhatsApp `*bold*`).
Detection (`src/markup/table.rs`, `detect`): consecutive lines outside fenced code with the same number of `|` cells; edge pipes optional; a `|` inside inline `code` does not split; `>` quotes never count. With a separator row right after the header: at least two rows of two cells (`---:` right-aligns its column). Without one: at least three rows and three columns, so shell pipelines, two-line signatures and `Mon | Wed | Fri` pairs stay prose. Same rule for incoming and own messages. Columns whose body cells are all amounts (digits, currency, %, ~, a lone dash) align right.
Layout: the source lines stay in the body galley, character for character. Hidden line breaks (the balancer's `inserted` mechanism, now also fed by `Built::table_breaks`) put every cell line and every run of pipes on its own galley row; `table::place` (called at the end of `spaced_code_galley`) moves the rows into the grid, collapses the pipe rows to nothing (zero size, degenerate mesh, so selection cannot recolour them visible), and shifts the rows below. Balancer breaks inside table lines are dropped. Columns keep their natural width when the table fits; otherwise the widest columns wrap (one common cap, binary search) down to a floor of max(widest word, 5 body sizes); only when the floors do not fit does the table scroll sideways (wheel or trackpad, Shift+wheel, or dragging the bar under it), and the body clips the cells to its width.
Selection: an empty galley row (a hidden break) before each table line, placed far left with the grid row's height, is the first row egui hit-tests at that height, so a drag anywhere in a grid row lands on the start of that source line: selection covers whole table lines and copy gives their original pipe text. The highlight paints on the cells' own glyphs. Links: `Text::char_at_pos` finds the cell under the pointer (egui's `cursor_from_pos` would return the line start), used for the link hover cursor and click. Emoji in cells are ordinary galley glyphs, painted once. Folding: `Text::line_count`/`lines_height` count a table as one line per grid row and cut between rows; a body ending in a table puts the time below it (`last_line_width`).
Tests first (`src/markup/table_tests.rs`, commit 97a52e9, red on CI on their own assertions): detection cases, bold header, columns aligned across rows, a long cell wraps inside its column, a slightly wide table wraps instead of scrolling, a table that cannot shrink scrolls, link and emoji in their column, copy and accessible text keep the pipe text, RTL lays out, greedy layout too. Added with the implementation: line counting and cuts, pointer hit on a cell link, drag landing on whole lines, `table::tests` (guard, pieces spell the line, column fitting), conversation `a_table_counts_one_line_per_row_towards_the_fold` and `a_link_in_a_table_cell_opens_on_click`. Demo: `--demo-page bot-table`.
Not verified: macOS by eye; a real drag selection by hand (only egui's hit-testing is tested); right-to-left tables beyond not panicking (cells keep left-to-right column order); a table inside a list item.

## 2026-12-12 Pipe tables: review fixes (#731)
Seven findings from the request-changes review of c60bdc7, tests first (c2ba82f, red on CI on their own assertions). Size: `detect` caps a table at 200 grid rows and 20 columns (`MAX_ROWS`, `MAX_COLUMNS`); a bigger run stays prose, and the scan skips a failed run instead of rescanning it from every line. `Collector::add` finds cells through a map, `finish` measures in one pass per cell and pairs pipe runs with lines in one walk, `row_kinds` and `insert_breaks` binary-search the table lines and pieces, and `place` (run on every draw) indexes cell heights by row and column; a 200x20 table lays out in about 0.4 s in a debug build, cached relayouts about 8 ms. Named links: `display_spans` treats each table cell as a line of its own, so `Title (url)` links its cell, not the whole row. Planning: `natural_body_width` lays a body with a table out like a fenced one, so the bubble plans the grid's width, capped. Hit areas: web and phone link rects of a scrolling table are clipped to the body; `table::scroll` takes no input while the body is off screen. Width: `spaced_code_galley` measures the flow width without table rows, so an unbreakable cell wider than the bubble scrolls instead of widening the body. Ragged rows: rows shorter than the header get empty cells (a one-cell row needs a separator and an edge pipe), longer rows end the table; `\|` is a pipe inside a cell (shown with its backslash). False positives: without a separator, a run with a `$ ` prompt or a row whose later cells all start with a filter command (`grep`, `head`, `sort`, ...) stays prose; only a matched pair of backtick runs hides pipes, a lone or escaped backtick does not.
Not verified: the escaped `\|` keeps its backslash on screen (Markdown would hide it); the pipeline guard is a word list.

## 2026-12-14 A bridged bare fence copies without a blank first line (#750)
Follow-up to #749, owner-approved. The WhatsApp bridge turns a sender's fenced block into `<pre><code>%s</code></pre>` with `%s` exactly the text between the backticks, so "```\necho hello\n```" arrives as `<pre><code>\necho hello\n</code></pre>`. `plain_rich_text` (`src/backend/beeper.rs`) kept the first line break as a content line, giving "```\n\necho hello\n```": Copy code and click to copy (`markup::code_block_details`) started with an empty line, and the bubble painted a blank row above the code panel (one line taller; the panel itself was unchanged). Now, for the bridge's shape only (`<pre><code>` without a language, the flag #749 added), when #749's language move does not apply and the content starts with a line break, that one break is dropped. A blank line the sender typed after the fence line stays (only one break goes), blank lines inside the code stay, `<pre>` without `<code>` and a fence typed in Solmu are untouched. The symmetric break before the closing fence already left no trailing empty line: the existing `trim_end_matches('\n')` drops it, and the new tests assert the exact copied text. The language case ("```zsh\n\necho") is left alone: there the break after the token is the fence line's, and the next one is a real blank line.
Tests first (`markup::fence_language_regression`): `a_bridged_bare_fence_copies_without_a_blank_first_or_last_line`, guard `a_typed_fence_keeps_its_leading_blank_line`; #749's `a_bridged_first_word_without_a_fence_label_stays_code` now compares exactly instead of trimming leading breaks. #749's backend test expectation for `<pre><code>\nzsh...` changed to "```\nzsh\necho hello\n```" in the fix commit, not the test-only one: the portable adapter job runs the backend tests (not markup's), and a red portable job skips the native legs. Screenshots (not committed; a local, uncommitted change of the `discord-paragraphs` demo source to a bridged code block, 2x, dark and light) show the bubble one row shorter. Not verified: a real bridged message from a phone; macOS by eye.

## 2026-12-16 Composer tooltips open above the composer (#753)

Owner's report "tooltip is obstructing composer": hovering the reply line opened its tooltip ("Replying to {name}: {message}", the whole quote) with egui's default placement, under the line and over the text field, four lines tall for a long quote. The composer's buttons did the same: egui flipped their tooltips above them, onto the field. Now `conversation::composer_tooltip` places every composer control's tooltip (reply and edit line, the line's cancel cross, Attach, Emoji, More, Send options, the microphone, Send, Drafts, View once, the schedule mark, the unsent voice message's discard cross) through the transcript's shared placement (#741/#748: `TipPlace::Beside`, `reply_tail::tooltip_beside` / `clear_spot`, `show_tooltip`): kept off the whole composer (its rect from the last frame, kept under `composer-last-rect` since `composer_rect_id` is cleared as a frame starts), inside the area above it, off the bubbles where it can be, wrapped at egui's tooltip width. When every spot above covers the newest bubble, the least covered wins. `theme::icon_button_named` / `circle_button_named` keep the accessible name and leave the hover text to the caller. `reply_threads::begin` now keeps a tooltip deferred earlier in the same pass: the composer runs before `messages`, whose second `begin` dropped it. The draft shelf's rows (an overlay above the composer) keep egui's tooltips; the Send options menu itself was not changed.
Tests first (`src/demo/composer_tips_tests.rs`, new demo page `reply-long`): the reply line's (long and short quote, dark and light) and the edit line's tooltips open above the line, off the field and the buttons, inside the transcript, at most the tooltip width; a sweep over the button row and the cross asserts every tooltip opens above the composer. Screenshots (2x, dark and light, pointer on the reply line) in the lead's scratchpad. Not verified: macOS by eye, the merged-person view, a narrow window, the in-thread composer.

## 2026-12-16 Search keeps Finnish ä, ö and å as letters (#754)
Owner: "as a Finn, I want a search that recognizes ö ä å but that doesn't discriminate between, let's say, è and é". This reverses #734's claim that Finnish ä/ö/å fold to a/o "with or without accents": `util::search_key` and `util::search_needle` now keep ä, ö and å (Ä, Ö, Å lowercased) as letters of their own. "pää" no longer finds "paa", "säätö" no longer finds "saato", "Åbo" no longer finds "abo"; "PÄIVÄÄ" still finds "päivää". Every other accent still folds (è/é/ê/ë to e, ü to u, ñ to n, ç to c), and the ß/ı/İ/ς rules are unchanged. After NFD, an a or o whose following marks include U+0308 (or an a with U+030A) becomes ä/ö/å, so decomposed input in the text or the query matches the precomposed letter; a diaeresis or ring on any other letter still folds away. A lone accent still matches nothing. New `util::is_accent_mark`; `ui::pane::find_ignoring_case` folds each letter together with its following marks, so a decomposed ä highlights as one letter. `harness/src/util.rs` (portable adapter copy) carries the same code. The rule applies to every language: in German settings search "tone" no longer finds "Töne" (test changed to "TÖNE").
Tests first: bee56ad (tests only; red only on the portable adapter job, which skips the native legs, so it does not count), then cefae33 gated the four changed portable-run tests (mentions, merged, model, saved) to the demo feature: red on test (ubuntu-latest) job 153359609361 and test (macos-latest) job 153359609353, 10 tests each on their own assertions. The fix commit removes the gate. Changed tests: util (three new: Finnish letters kept, decomposed input, every other accent folds), chat names (app and `chat_search_names`; "HAIRIOTILA" now finds nothing, so "HAIRIOTILANNE" is kept as a separate other name), archive, merged loaded search, model preview, saved, mentions, link-picker `name_score`, mention candidates, pane highlight, settings. The `chat-names-search` demo page now types "häiriötila".
Still unfolded: message search in a conversation and across chats goes to Beeper with the query as typed (`src/backend/beeper.rs` `run_message_search_cached`, `chat_search_params`), so neither rule applies there. The archive's folding SQL function is still used only in tests: production never writes message history to the archive. Not verified: input from a real keyboard producing decomposed letters.
