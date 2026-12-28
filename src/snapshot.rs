//! The startup snapshot: a small, bounded copy of what the last session
//! showed, so the next launch can paint at once while Beeper answers.
//!
//! It is not message history. It keeps the most recently opened chats and the
//! newest messages of each, drops what must not be copied (chats with
//! disappearing messages, deleted and view-once messages, picture
//! thumbnails), and expires after a week. This module is pure: building,
//! filtering and expiry. The encrypted table that stores it is in
//! `archive/snapshot.rs`.

use serde::{Deserialize, Serialize};

use crate::model::{ChatId, Content, Message};

/// The layout of the stored payload. A snapshot of another version is dropped.
pub const VERSION: u32 = 2;
/// Chats kept: the most recently opened ones.
pub const MAX_CHATS: usize = 5;
/// Newest messages kept per chat, about two screens.
pub const MAX_MESSAGES: usize = 60;
/// Seconds after which a snapshot is not shown.
pub const MAX_AGE_SECS: i64 = 7 * 24 * 60 * 60;

/// The connected account a chat belongs to. Without it the window takes a
/// saved chat for one of the old backend's and offers what does nothing.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Source {
    pub account: Option<String>,
    pub origin: Option<String>,
    /// The network as the chat list names it.
    pub network: Option<String>,
    pub network_name: Option<String>,
}

/// One kept chat and its newest messages, oldest first.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ChatSnapshot {
    pub id: ChatId,
    pub name: String,
    pub group: bool,
    pub source: Source,
    pub last_activity: i64,
    pub messages: Vec<Message>,
}

/// What the last session showed.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Snapshot {
    pub version: u32,
    pub saved_at: i64,
    /// The chat that was open, only when it is among `chats`.
    pub open_chat: Option<ChatId>,
    /// The message the open chat was scrolled to.
    pub scroll_anchor: Option<String>,
    pub chats: Vec<ChatSnapshot>,
}

/// A chat the session had open, with what the app held for it.
#[derive(Clone, Debug)]
pub struct Candidate {
    pub id: ChatId,
    pub name: String,
    pub group: bool,
    pub source: Source,
    pub last_activity: i64,
    pub disappearing: bool,
    pub messages: Vec<Message>,
}

/// Whether a message may be copied into the snapshot.
pub fn keeps(message: &Message) -> bool {
    !matches!(
        message.content,
        Content::Revoked
            | Content::PhoneOnly {
                view_once: true,
                ..
            }
    )
}

/// Builds the snapshot from the chats the session had open, most recent first.
pub fn build(
    now: i64,
    open_chat: Option<&str>,
    scroll_anchor: Option<&str>,
    candidates: Vec<Candidate>,
) -> Snapshot {
    let chats: Vec<ChatSnapshot> = candidates
        .into_iter()
        .filter(|chat| !chat.disappearing)
        .take(MAX_CHATS)
        .map(|chat| {
            let mut messages: Vec<Message> = chat
                .messages
                .into_iter()
                .filter(keeps)
                .map(|mut message| {
                    message.thumbnail = None;
                    message
                })
                .collect();
            messages.sort_by_key(|message| (message.timestamp, message.history_order));
            let surplus = messages.len().saturating_sub(MAX_MESSAGES);
            messages.drain(..surplus);
            ChatSnapshot {
                id: chat.id,
                name: chat.name,
                group: chat.group,
                source: chat.source,
                last_activity: chat.last_activity,
                messages,
            }
        })
        .collect();
    let open_chat = open_chat.filter(|id| chats.iter().any(|chat| chat.id == *id));
    Snapshot {
        version: VERSION,
        saved_at: now,
        open_chat: open_chat.map(str::to_owned),
        scroll_anchor: open_chat.and(scroll_anchor).map(str::to_owned),
        chats,
    }
}

/// Whether a stored snapshot may be painted now.
pub fn usable(snapshot: &Snapshot, now: i64, app_locked: bool) -> bool {
    !app_locked
        && snapshot.version == VERSION
        && snapshot.saved_at <= now
        && now - snapshot.saved_at <= MAX_AGE_SECS
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Content, Delivery};

    const NOW: i64 = 1_800_000_000;

    fn message(chat: &str, id: &str, timestamp: i64) -> Message {
        Message {
            id: id.into(),
            chat: chat.into(),
            sender: "ada".into(),
            sender_name: Some("Ada".into()),
            from_me: false,
            timestamp,
            history_order: None,
            content: Content::Text {
                text: format!("text of {id}"),
                preview: None,
            },
            status: Delivery::None,
            delivered_at: None,
            read_at: None,
            quoted: None,
            reactions: Vec::new(),
            edited: false,
            mentions: Vec::new(),
            forwarded: false,
            thumbnail: None,
            refused: false,
        }
    }

    fn candidate(id: &str, messages: Vec<Message>) -> Candidate {
        Candidate {
            id: id.into(),
            name: format!("Chat {id}"),
            group: false,
            source: Source::default(),
            last_activity: NOW,
            disappearing: false,
            messages,
        }
    }

    fn view_once(chat: &str, id: &str, timestamp: i64) -> Message {
        let mut m = message(chat, id, timestamp);
        m.content = serde_json::from_str(r#"{"kind":"phoneonly","view_once":true}"#)
            .expect("a view-once placeholder");
        m
    }

    /// Photos saved by earlier versions carry a `motion` key, set or empty.
    #[test]
    fn a_photo_saved_with_a_motion_clip_still_loads() {
        for motion in ["null", r#"{"path":"/clip.mp4"}"#] {
            let saved = format!(
                r#"{{"kind":"image","caption":"Sea","media":{{"mime":"image/jpeg","size":1}},"motion":{motion}}}"#
            );
            let content: Content = serde_json::from_str(&saved).expect(motion);
            assert!(
                matches!(content, Content::Image { caption: Some(caption), .. } if caption == "Sea")
            );
        }
    }

    #[test]
    fn only_the_five_most_recent_eligible_chats_are_kept_in_order() {
        let mut candidates: Vec<_> = (1..=8)
            .map(|n| candidate(&format!("c{n}"), vec![message(&format!("c{n}"), "m", 1)]))
            .collect();
        candidates[2].disappearing = true;
        let snapshot = build(NOW, None, None, candidates);
        let ids: Vec<_> = snapshot.chats.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, ["c1", "c2", "c4", "c5", "c6"]);
        assert_eq!(snapshot.version, VERSION);
        assert_eq!(snapshot.saved_at, NOW);
    }

    #[test]
    fn each_chat_keeps_its_newest_sixty_eligible_messages_oldest_first() {
        let mut messages: Vec<_> = (0..100)
            .map(|n| message("a", &format!("m{n}"), n))
            .collect();
        messages.push(view_once("a", "once", 1000));
        let mut deleted = message("a", "gone", 1001);
        deleted.content = Content::Revoked;
        messages.push(deleted);
        let snapshot = build(NOW, None, None, vec![candidate("a", messages)]);
        let kept = &snapshot.chats[0].messages;
        assert_eq!(kept.len(), MAX_MESSAGES);
        assert_eq!(kept.first().unwrap().id, "m40");
        assert_eq!(kept.last().unwrap().id, "m99");
        assert!(kept.iter().all(|m| m.id != "once" && m.id != "gone"));
        assert!(kept.windows(2).all(|w| w[0].timestamp <= w[1].timestamp));
    }

    #[test]
    fn picture_thumbnails_are_not_copied() {
        let mut with_thumbnail = message("a", "m1", 1);
        with_thumbnail.thumbnail = Some(vec![1, 2, 3]);
        let snapshot = build(NOW, None, None, vec![candidate("a", vec![with_thumbnail])]);
        assert_eq!(snapshot.chats.len(), 1, "the chat itself is kept");
        assert!(snapshot.chats[0].messages[0].thumbnail.is_none());
        assert!(!keeps(&view_once("a", "once", 1)));
        assert!(keeps(&message("a", "m", 1)));
    }

    #[test]
    fn the_open_chat_and_anchor_survive_only_when_the_chat_is_kept() {
        let mut vanishing = candidate("secret", vec![message("secret", "m", 1)]);
        vanishing.disappearing = true;
        let kept = build(
            NOW,
            Some("a"),
            Some("m7"),
            vec![
                candidate("a", vec![message("a", "m7", 1)]),
                vanishing.clone(),
            ],
        );
        assert_eq!(kept.open_chat.as_deref(), Some("a"));
        assert_eq!(kept.scroll_anchor.as_deref(), Some("m7"));
        let dropped = build(NOW, Some("secret"), Some("m"), vec![vanishing]);
        assert!(dropped.open_chat.is_none() && dropped.scroll_anchor.is_none());
    }

    #[test]
    fn a_snapshot_is_usable_only_when_fresh_current_and_the_app_is_unlocked() {
        let fresh = build(
            NOW,
            None,
            None,
            vec![candidate("a", vec![message("a", "m", 1)])],
        );
        assert!(usable(&fresh, NOW + 60, false));
        assert!(
            !usable(&fresh, NOW + 60, true),
            "hidden while the app is locked"
        );
        assert!(
            usable(&fresh, NOW + MAX_AGE_SECS, false),
            "exactly a week is still fine"
        );
        assert!(
            !usable(&fresh, NOW + MAX_AGE_SECS + 1, false),
            "older than a week"
        );
        let mut other = fresh.clone();
        other.version = VERSION + 1;
        assert!(!usable(&other, NOW, false), "another layout is never shown");
        assert!(!usable(&fresh, NOW - 3600, false), "saved in the future");
    }
}
