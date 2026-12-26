---
title: How it connects
description: How Solmu reaches your Beeper account and what it stores on this computer.
nav_order: 1
---

## Through a Beeper endpoint

Solmu uses the API of a Beeper Server or Beeper Desktop. Beeper keeps the
connections to the networks and the message history; Solmu reads chats and
messages from it and hands it what you send.

The Mac app reaches the Server through an SSH tunnel that it opens and closes
itself. It reads the API token from the Server host over SSH each time and hands
it to the client over a pipe. The token is not saved and is not in the client's
environment.

Solmu can also connect directly to an endpoint given by its address: HTTP on
this computer, or HTTPS elsewhere. It does not follow redirects with the token.

A second launch brings the running window forward instead of starting another
copy.

## What stays on this computer

Settings, encrypted drafts and favorites, a short saved view of your last chats,
and a cache of media and pictures. [Settings & Files](/settings-and-files/) lists
the paths. Messages are not archived here.

## What else it contacts

- GIPHY, when you search for GIFs.
- `api.github.com`, once a day, to see if there is a newer release. You can turn
  this off in Settings. Downloading an update fetches it from GitHub.
- The websites of links in messages, if you turn on **Fetch link previews** or
  fetch one yourself.
- An address you give for local translation or transcription.

Solmu has no telemetry.
