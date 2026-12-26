---
layout: home
title: Solmu
description: A native desktop client for your Beeper chats.
permalink: /
hero:
  name: Solmu
  text: Your Beeper chats, native
  tagline: One window for the networks connected to your Beeper Server, without a browser engine.
  actions:
    - theme: brand
      text: Download
      link: /download/
    - theme: alt
      text: What is Solmu?
      link: /what-is-solmu/
    - theme: alt
      text: GitHub
      link: https://github.com/ollisulopuisto/solmu
  image:
    dark: /screenshot.png
    light: /screenshot-light.png
    alt: "Solmu showing a conversation with an attachment, voice messages, reactions, a quoted reply, and a link preview"
    width: 1800
    height: 1360

features:
  - icon: 💬
    title: One list for every network
    details: Recent, Unread and Needs me tabs, sections of your own, and filters for network and account.
  - icon: 🔗
    title: Linked people
    details: Join one person's chats on several networks into one conversation.
  - icon: 🦀
    title: Native, in Rust
    details: "Built with [egui](https://www.egui.rs) and [fastframe](https://fastframe.dev). No browser engine inside."
  - icon: 🎤
    title: Voice messages
    details: Play, seek, and record voice messages in the chat.
  - icon: 🖼️
    title: Attachments
    details: Photos, videos, GIFs, stickers and documents appear in the chat. Add captions before sending files.
  - icon: 🔔
    title: Background mode
    details: Closing the window keeps Solmu running in the tray. Muted chats stay quiet.
  - icon: 🎨
    title: Themes
    details: Light, dark, or the system's appearance, custom colour themes, and on Omarchy your desktop theme.
    link: /themes/
    link_text: Make a theme
  - icon: ⌨️
    title: Keyboard shortcuts
    details: Search, switch chats, reply, and react from the keyboard.
    link: /using-solmu/
    link_text: Read the guide
  - icon: 🔓
    title: Open source
    details: MIT-licensed Rust, building on ZapFast by Carmine Paolino.
    link: https://github.com/crmne/zapfast
    link_text: See ZapFast
---

<p class="sibling"><strong>Want Spotify just as fast and native?</strong> <a href="https://spotifast.rocks">Spotifast</a> is Solmu's sibling: the same native interface, for Spotify. Both are built on <a href="https://fastframe.dev">fastframe</a>, the shared foundation for native Rust apps built with <a href="https://www.egui.rs">egui</a>.</p>

<video class="hero-film image-src" controls muted loop playsinline preload="metadata" poster="{{ '/assets/images/launch-film-poster.jpg' | relative_url }}" aria-label="Solmu in under a minute: a film of the app, made with its built-in demo content" hidden>
  <source src="{{ '/assets/videos/launch-film.mp4' | relative_url }}" type="video/mp4">
</video>

<script>
  // The theme's hero takes a picture; the film takes its place where
  // scripts run, and the screenshot stays where they do not.
  (function () {
    var film = document.querySelector(".hero-film");
    var slot = document.querySelector(".VPHero .image-container");
    if (!film || !slot) return;
    slot.replaceChildren(film);
    film.hidden = false;
    if (!window.matchMedia("(prefers-reduced-motion: reduce)").matches) {
      film.play().catch(function () {});
    }
  })();
</script>

<style>
  .hero-film {
    display: block;
    background: #0b141a;
  }
  .sibling {
    max-width: 1152px;
    margin: 48px auto 0;
    padding: 0 24px;
    text-align: center;
    color: var(--vp-c-text-2);
  }
  /* Override the square hero slot to fit the screenshot. */
  .VPHero .image-container {
    width: 100% !important;
    height: auto !important;
    transform: none !important;
  }
  .VPHero .image-src {
    position: relative !important;
    top: auto !important;
    left: auto !important;
    transform: none !important;
    width: 100% !important;
    height: auto !important;
    max-width: 100% !important;
    max-height: none !important;
    padding: 0 !important;
    border-radius: 12px;
    box-shadow: 0 12px 48px rgba(0, 0, 0, 0.45);
  }
  @media (max-width: 959px) {
    .VPHero .image {
      margin: 0 0 24px !important;
    }
  }
</style>
