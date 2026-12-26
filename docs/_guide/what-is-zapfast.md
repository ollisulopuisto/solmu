---
title: What is Solmu?
description: What Solmu does, what it needs, and its current limits.
redirect_from:
  - /what-is-fastsapp/
  - /what-is-solmu/
nav_order: 0
---

Solmu is a native desktop client for a Beeper account, written in Rust with
[egui](https://www.egui.rs) and [fastframe](https://fastframe.dev). It shows the
chats of the networks you have connected to Beeper, in one window and without a
browser engine. It talks to the API of a Beeper Server or Beeper Desktop that
you already run.

<img class="VPImage dark" src="{{ '/screenshot.png' | relative_url }}" alt="Solmu showing a conversation with an attachment, voice messages, reactions, a quoted reply, and a link preview" width="1800" height="1360">
<img class="VPImage light" src="{{ '/screenshot-light.png' | relative_url }}" alt="Solmu showing a conversation with an attachment, voice messages, reactions, a quoted reply, and a link preview" width="1800" height="1360">

## What it does

- **One list for every network.** Recent, Unread and Needs me tabs, sections of
  your own, and filters for network and account.
- **Linked people.** Join one person's chats on several networks into one
  conversation. Each message keeps showing where it came from.
- **Reading and replying.** Formatted text, replies, reply threads, edits,
  reactions and forwards, where the network supports them.
- **Attachments.** Send files, photos, GIFs and voice messages. Photos, videos
  and voice messages open in the app.
- **Search.** Search all chats through Beeper, or one chat, also by day.
- **Private on this computer.** Drafts are encrypted with a key in the system's
  keyring, and an app lock can hide the window behind a password.
- **Works from the keyboard.** A command palette and shortcuts for nearly
  everything. See [the guide](/using-solmu/).

## What it does not do

- It is not a Beeper Server and does not link networks. Do that in Beeper.
- It cannot make calls, create groups, start chats with new numbers, or send
  polls, locations or view-once photos.
- Videos other than H.264 in MP4 open in your system's player.
- Message history stays in Beeper. Without a connection you see only what is
  already on the screen, or the short saved view of your last chats.

What a chat can do also depends on its network and on the Beeper endpoint.

When reporting [an issue](https://github.com/ollisulopuisto/solmu/issues),
include what happened, what you expected, and when it happened. Never include
real conversations, names, tokens or unredacted logs.

## Prior art

Solmu builds on [ZapFast](https://github.com/crmne/zapfast), a native WhatsApp
client by Carmine Paolino, and keeps its licence and credits. ZapFast connects
through [whatsapp-rust](https://github.com/oxidezap/whatsapp-rust), which grew out
of the [whatsmeow](https://github.com/tulir/whatsmeow) lineage, and is a sibling of
[Spotifast](https://spotifast.rocks). Solmu is an
independent project, not affiliated with or endorsed by Beeper or the networks
it shows.
