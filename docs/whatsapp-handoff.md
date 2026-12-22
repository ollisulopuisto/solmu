# WhatsApp link handoff on macOS

The app bundle registers `whatsapp:` as an optional URL handler. macOS decides which installed app handles it. Solmu asks to change that only when the user clicks for it in Settings (below), never at launch or on its own. Browser `wa.me` links are web links, not a universal-link association with Solmu. The client can also take a WhatsApp link as its explicit launch argument.

Incoming text is an unsent composer template. It never sends automatically or replaces a text/attachment draft, edit, recording or armed reply. An unchanged template is not stored as a user draft. App-lock requests wait for unlock.

Routing uses an exact phone handle in a loaded direct WhatsApp chat with a real Beeper origin/account/chat identity. It does not turn a phone number into a synthetic Beeper chat ID. Multiple matches, including another locked match, are ambiguous and do not open a destination. Missing chats wait up to 30 seconds for inventory then stop. Solmu does not create a remote chat, search other local profiles or pick an account from list order. Linked-person composition explicitly selects the resolved WhatsApp source only after accepting the text.

The Beeper bundle launcher receives cold/running-app URL opens and forwards one argument to the existing client, without a shell. The native client registers a separate Apple-event handler before its first event pump so delegate/window changes do not replace it. Incoming requests are bounded, never logged, and contain no credentials.

## Choosing the app in Settings

On macOS 12 and later, Settings, General has a row **WhatsApp links** (`src/link_handler.rs`). It reads and names the current app each time Settings opens. Its button asks macOS to open `whatsapp:` links in the running copy of Solmu; macOS shows its own question, and keeping the old app is an ordinary answer: the row stays as it was and a notice says where the links open. Before asking, Solmu stores the app that had the links (`whatsapp_links_before`: bundle identifier and name). While Solmu has them, the button gives them back to that app. If that app is no longer installed, the row says so and has no button: macOS has no setting of its own for this. The stored app is forgotten once the links open anywhere else.

The row does not appear off macOS, on macOS 11 or in a copy outside an app bundle. Browser `https://wa.me` links are not affected.

## Links clicked in Solmu

A send link clicked in a message, on any system, takes the same route: `wa.me/<number>`, `api.whatsapp.com/send?phone=`, `web.whatsapp.com/send?phone=` and `whatsapp://send?phone=`, with or without `text=`. It never goes to the browser or WhatsApp.app. The chat the link was clicked in keeps its draft, and a draft in the target chat wins over the link's text. With no loaded matching chat, the reader stays where they are; after the 30-second inventory wait Solmu says the chat is unavailable. A `whatsapp://send` link in message text is underlined only when it names a number. A `wa.me` link without one, such as a business `wa.me/message/…` link, opens in the browser as before.

## Mac acceptance checks still needed

- Build/package both native and Beeper bundles; check Swift launcher compilation.
- In Settings, General, choose "Open in Solmu" for WhatsApp links. Decline once: the row and the stored setting stay as before. Accept: the row names Solmu. Give the links back, and check both in Finder with a `whatsapp://send` link.
- With Solmu as the handler, open a WhatsApp send link with encoded Unicode, ampersand, newline and a URL. Verify the exact real WhatsApp account/chat and unsent text.
- Repeat cold, running, hidden and app-locked. Unlock before checking the destination.
- Existing text and attachment drafts, edits, recordings and armed replies must remain intact.
- Same number on two WhatsApp accounts must not choose either. An iMessage chat with that number must never match.
- In a linked timeline, verify the send destination is WhatsApp, including after a refused prefill.

These are incoming URL links, not a native share extension. No iMessage deep-link support is added.

## Finnish domestic numbers

A domestic `040 123 4567` becomes `+358401234567`, including inside a send link. Bare `40 123 4567` does too. Explicit `+46…`, `0046…` and `358…` keep their country code. Nonzero digit-only WhatsApp URL targets retain their international meaning. For compatibility, bare digit-only numbers longer than ten digits also retain the existing international interpretation; use the Finnish leading zero for an unambiguous domestic number. This normalization does not broaden exact chat matching or create missing chats.
