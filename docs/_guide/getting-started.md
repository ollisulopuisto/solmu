---
title: Getting Started
description: Install Solmu and connect it to your Beeper Server.
nav_order: 2
---

## Before you start

Solmu needs a Beeper Server or Beeper Desktop that already runs and has your
networks connected. It does not install Beeper or link networks.

## On a Mac

1. Install the app from the [Download page](/download/).
2. Open it. In the Connect window, enter the host name or address of the
   computer that runs Beeper Server, and your user name there.
3. Choose whether to enable sending, typing and marking chats read. Without it
   Solmu only reads.

The app opens an SSH tunnel to that computer. It needs a working SSH key and a
host key you already trust, and never asks for an SSH password. The computer must
stay awake and reachable while you use Solmu. The
[README](https://github.com/ollisulopuisto/solmu/blob/main/README.md#first-connection)
lists what the host must have.

## From source

The build needs a C/C++ toolchain, CMake and Perl; `rust-toolchain.toml` pins the
Rust version. On Debian 13, Ubuntu 24.04 or newer:

```sh
sudo apt install build-essential cmake perl clang libclang-dev libasound2-dev libpipewire-0.3-dev libxkbcommon-dev libwayland-dev libgl1-mesa-dev
```

On Arch Linux:

```sh
sudo pacman -S --needed alsa-lib pipewire clang libxkbcommon wayland cmake perl
```

With Nix, `nix develop` provides everything. Then:

```sh
git clone https://github.com/ollisulopuisto/solmu.git
cd solmu
cargo build --locked --release --bin solmu
```

A client built this way is connected with environment variables. The README shows
how to try it [against a mock server](https://github.com/ollisulopuisto/solmu/blob/main/README.md#build-from-source)
with made-up chats.

On Linux, `packaging/install-user.sh` installs a release build with its icon and
desktop file under `~/.local`, or under `$PREFIX`.

## First look

Solmu follows your system's appearance; choose another theme in **Settings >
Appearance**. Chats and messages come from Beeper, where you also add accounts, and older messages load as you
scroll up. Read [the guide](/using-solmu/) next.
