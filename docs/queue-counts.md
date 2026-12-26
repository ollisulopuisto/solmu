# Optional queue counts

## Approved wireframe

    Chats    [All] [Unread 3]
    Filters

The All icon has no count badge. The Unread icon keeps a small upper-right badge,
not a text label replacing the icon. No added row, cell width or height.

Settings > Chats > Show queue counts is On by default. Off restores the
current icon-only control. This setting is independent of unread-message
counts. Zero has no badge; large values show 99+, with the exact count in
the tooltip and accessibility label.

## Meaning

The maintainer confirmed chat counts for now, rather than individual messages.
Each badge says how many local chat-list items that queue would show with the
current query and scope. Network/account, category, favorites, inbox,
and archive rules are the list's existing rules. Linked people count once.
This is not a remote total over unloaded message pages. Merely showing counts
does not change the selected queue, mark anything read, or send any request.

The shared filtering pass avoids the list's sorting and linked preview/history
work. Off skips counting entirely. The control is searchable in offline mode.

Reproduce with the synthetic queue-counts demo page. Roll back by reverting
the queue-count preference PR; no data migration or external effects.
