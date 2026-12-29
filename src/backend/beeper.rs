//! Beeper backend: an adapter that speaks the window's existing
//! [`Command`]/[`Event`] protocol, but serves chats from a Beeper Client API
//! endpoint - a headless Beeper Server or a running Beeper Desktop - instead
//! of talking the WhatsApp protocol directly.
//!
//! This is the "swap the backend from WhatsApp to Beeper/Matrix" demo: the
//! whole egui UI (chat list, conversation pane, composer, settings) is
//! unchanged Solmu code; only the source of chats, messages and sends is
//! different. Selected at startup with `SOLMU_BACKEND=beeper`; see
//! README-BEEPER.md.
//!
//! Multi-account Client API adapter. Current coverage and validation gaps are
//! recorded in PARITY.md. Transport contract tests use local generic fixtures;
//! they do not prove real-network or macOS compatibility.

use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::io::{Read, Write};
use std::str::FromStr;
use std::time::{Duration, Instant};

use serde::Deserialize;
use tokio::sync::mpsc::UnboundedReceiver;

use super::{
    Command, DownloadError, DownloadLimit, Event, Failure, LinkStatus, LiveTrouble,
    QuickReplyFailure, Waker,
};
use crate::model::{Chat, ChatId, ChatKind, Content, Delivery, LastMessage, Message};
use crate::paths::AccountDirs;

mod downloads;
mod gallery;
#[cfg(test)]
pub(crate) use gallery::album_of_page;
mod history;
pub(crate) mod linked_search;
mod polls;
mod send_later;
pub use send_later::{ALREADY_SENT, SENT_UNCLEAR};
mod shared;
mod ws;

/// Beside a file or a forward that was handed over before Beeper answered.
const NOT_CONNECTED: &str = "Solmu is not connected yet";
const CHAT_PAGE_LIMIT: u32 = 100;
/// How often the chat list (ordering, previews, unread counts) is refreshed.
/// Chats that are not open or watched show new messages only at this pace.
const CHAT_REFRESH: Duration = Duration::from_secs(15);
/// Receipt refresh for the open chat. The forward-only live poll never
/// re-returns already loaded messages, so their delivery/read receipt
/// fields would stall without an occasional full-page refetch.
const RECEIPT_REFRESH: Duration = Duration::from_secs(30);
/// How often the open conversation is polled for new messages.
const MSG_POLL: Duration = Duration::from_secs(3);
/// The cap on remembered already-notified message ids per chat. The app's
/// 60-second notification eligibility window is the real duplicate guard;
/// this set only covers the seconds where the push feed and the forward
/// poll deliver the same new message, so clearing a full set is harmless.
const FEED_APPLIED_CAP: usize = 128;
/// The push feed may wake a chat-list refresh at most this often, so a burst
/// of events costs one refresh.
const WS_REFRESH_MIN: Duration = Duration::from_secs(2);
/// Command-handling latency budget; the loop sleeps this long between drains.
const LOOP_TICK: Duration = Duration::from_millis(200);

/// How long a start keeps saying "connecting" while Beeper does not answer.
/// The tunnel or Beeper itself is often still waking up then.
const START_PATIENCE: Duration = Duration::from_secs(10);

/// Whether waiting cannot help: the reader has to change something.
fn needs_the_reader(status: &LinkStatus) -> bool {
    use super::ConnectionCause;
    matches!(
        status.cause(),
        Some(
            ConnectionCause::NotSignedIn
                | ConnectionCause::SignInRejected
                | ConnectionCause::AddressSetting
        )
    )
}

#[derive(Clone)]
pub struct BeeperConfig {
    pub base_url: String,
    pub token: String,
}

static SESSION: std::sync::Mutex<Option<BeeperConfig>> = std::sync::Mutex::new(None);

/// A sign-in that follows after the start. On a Mac the launcher opens Solmu
/// before it has reached the computer that runs Beeper.
enum LateToken {
    NotExpected,
    Awaited,
    Arrived(String),
}

static LATE_TOKEN: std::sync::Mutex<LateToken> = std::sync::Mutex::new(LateToken::NotExpected);

/// The answers to a reminder; the window translates them.
/// What the window says when a reaction did not go through; it translates them.
pub const REACTION_NOT_ADDED: &str =
    "Could not add the reaction. Check the message before you try again.";
/// The same for an edit.
pub const REACTION_GONE: &str = "Nobody has that reaction on the message any more.";
pub const REACTION_NOT_REMOVED: &str =
    "Could not remove the reaction. Check the message before you try again.";
pub const REACTION_NOT_YOURS: &str = "Could not find your reaction, so nothing was removed.";
pub const REMINDER_SET: &str = "Reminder set.";
pub const REMINDER_SET_UNLESS_REPLY: &str = "Reminder set. It goes away if someone writes first.";
pub const REMINDER_CLEARED: &str = "Reminder cleared.";
pub const REMINDER_FAILED: &str = "Could not change the reminder. Try again.";

/// The offline reason until the late token arrives.
/// [`LinkStatus::cause`] knows it.
pub const AWAITING_SERVER: &str = "No answer yet from the computer that runs Beeper";

impl BeeperConfig {
    /// Retain the explicitly selected, ready Server connection for this process.
    pub fn set_session(cfg: &Self) {
        *SESSION.lock().unwrap_or_else(|p| p.into_inner()) = Some(cfg.clone());
    }

    /// The explicit in-app session wins. Otherwise preserve the launch configuration.
    pub fn from_env() -> Option<Self> {
        if let Some(cfg) = SESSION.lock().unwrap_or_else(|p| p.into_inner()).as_ref() {
            return Some(cfg.clone());
        }
        let base_url = std::env::var("BEEPER_DESKTOP_BASE_URL")
            .unwrap_or_else(|_| "http://127.0.0.1:23373".to_string());
        let token = std::env::var("BEEPER_ACCESS_TOKEN")
            .ok()
            .filter(|token| !token.is_empty())
            .or_else(Self::late_token)
            .unwrap_or_default();
        Some(Self { base_url, token })
    }

    /// Expects the token as one line of `input`, and reads it on its own
    /// thread. Until then the backend is offline and asks Beeper for nothing.
    pub fn expect_token(input: impl std::io::Read + Send + 'static) {
        *LATE_TOKEN.lock().unwrap_or_else(|p| p.into_inner()) = LateToken::Awaited;
        let read = std::thread::Builder::new()
            .name("late-token".into())
            .spawn(move || {
                use std::io::BufRead;
                let mut line = String::new();
                let limit = 16 * 1024 + 2;
                let read = std::io::BufReader::new(input.take(limit)).read_line(&mut line);
                let token = line.trim();
                if read.is_ok() && line.ends_with('\n') && !token.is_empty() {
                    *LATE_TOKEN.lock().unwrap_or_else(|p| p.into_inner()) =
                        LateToken::Arrived(token.to_owned());
                } else {
                    log::warn!("no sign-in arrived from the launcher");
                }
            });
        if let Err(error) = read {
            log::error!("could not wait for the sign-in: {error}");
        }
    }

    /// Whether the token is still to come.
    pub fn awaits_token() -> bool {
        matches!(
            *LATE_TOKEN.lock().unwrap_or_else(|p| p.into_inner()),
            LateToken::Awaited
        )
    }

    fn late_token() -> Option<String> {
        match &*LATE_TOKEN.lock().unwrap_or_else(|p| p.into_inner()) {
            LateToken::Arrived(token) => Some(token.clone()),
            _ => None,
        }
    }
}

// ---------- Beeper Client API wire types ----------
// Shapes follow the official TypeScript SDK (beeper/desktop-api-js, `next`),
// which is generated from Beeper's OpenAPI spec.

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
// serde's derive would otherwise add a bogus `T: Default` bound for the
// `#[serde(default)]` fields (serde issue #1541).
#[serde(bound(deserialize = "T: Deserialize<'de>"))]
struct Page<T> {
    // Missing items is a malformed response, not an empty final page.
    // Keep the last good chats/history/search state on transport/schema errors.
    items: Vec<T>,
    #[serde(default)]
    has_more: bool,
    #[serde(default)]
    oldest_cursor: Option<String>,
    #[serde(default)]
    newest_cursor: Option<String>,
}

fn mutation_identity_matches(
    expected: Option<&crate::merged::Member>,
    state: &BeeperChat,
    origin: &str,
) -> bool {
    expected.is_none_or(|identity| {
        identity.origin == origin
            && identity.account == state.account_id
            && identity.chat == state.id
    })
}

#[cfg(test)]
mod mutation_identity_tests {
    use super::*;
    #[test]
    fn batch_mutation_requires_the_reviewed_endpoint_account_and_chat() {
        let state: BeeperChat =
            serde_json::from_value(serde_json::json!({"id":"chat", "accountID":"bridge"})).unwrap();
        let expected = crate::merged::Member {
            origin: "http://original".into(),
            account: "bridge".into(),
            chat: "chat".into(),
        };
        assert!(mutation_identity_matches(
            Some(&expected),
            &state,
            "http://original"
        ));
        assert!(!mutation_identity_matches(
            Some(&expected),
            &state,
            "http://replacement"
        ));
        let mut other = expected.clone();
        other.account = "other-bridge".into();
        assert!(!mutation_identity_matches(
            Some(&other),
            &state,
            "http://original"
        ));
        other = expected.clone();
        other.chat = "other-chat".into();
        assert!(!mutation_identity_matches(
            Some(&other),
            &state,
            "http://original"
        ));
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BeeperChat {
    id: String,
    #[serde(default)]
    #[serde(rename = "accountID")]
    account_id: String,
    #[serde(default)]
    network: String,
    #[serde(default)]
    title: String,
    #[serde(rename = "imgURL", default)]
    image_url: Option<String>,
    #[serde(rename = "type", default)]
    chat_type: String,
    #[serde(default)]
    unread_count: i64,
    #[serde(default)]
    unread_mentions_count: i64,
    #[serde(default)]
    is_marked_unread: bool,
    #[serde(default)]
    last_activity: Option<String>,
    #[serde(default)]
    is_archived: bool,
    #[serde(default)]
    is_muted: bool,
    #[serde(default)]
    is_pinned: bool,
    #[serde(default)]
    is_read_only: bool,
    #[serde(default)]
    participants: Option<BeeperParticipants>,
    #[serde(default)]
    preview: Option<BeeperMessage>,
    #[serde(default)]
    capabilities: Option<BeeperCapabilities>,
}

/// The chat capabilities the Server reports. Only `poll` is read today:
/// polls are the one advertised capability the API gives no endpoint for.
#[derive(Debug, Deserialize)]
struct BeeperCapabilities {
    #[serde(flatten)]
    mutations: crate::model::MutationCapabilities,
    /// Network poll support: -2 rejected, -1 dropped, 0 unsupported,
    /// 1 partial, 2 full (per the Desktop API reference).
    #[serde(default)]
    poll: Option<i8>,
}

#[derive(Debug, Deserialize)]
struct BeeperParticipants {
    #[serde(default)]
    items: Vec<BeeperUser>,
    /// How many there are: `items` holds at most 20 unless all are asked for.
    #[serde(default)]
    total: usize,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BeeperUser {
    id: String,
    #[serde(rename = "imgURL", default)]
    image_url: Option<String>,
    #[serde(default)]
    full_name: Option<String>,
    #[serde(default)]
    username: Option<String>,
    #[serde(default)]
    phone_number: Option<String>,
    #[serde(default)]
    is_self: Option<bool>,
}

type PreviewFallbacks =
    std::sync::Arc<std::sync::Mutex<HashMap<(String, String), Option<BeeperMessage>>>>;

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BeeperMessage {
    id: String,
    #[serde(rename = "chatID", default)]
    chat_id: String,
    #[serde(rename = "accountID", default)]
    account_id: String,
    #[serde(rename = "senderID", default)]
    sender_id: String,
    #[serde(default)]
    sender_name: Option<String>,
    #[serde(default)]
    #[allow(dead_code)]
    sort_key: String,
    #[serde(default)]
    timestamp: String,
    #[serde(default)]
    text: Option<String>,
    #[serde(rename = "type", default)]
    message_type: Option<String>,
    #[serde(default)]
    is_sender: Option<bool>,
    #[serde(default)]
    is_hidden: bool,
    #[serde(default)]
    is_deleted: bool,
    #[serde(default)]
    edited_timestamp: Option<String>,
    #[serde(default)]
    attachments: Vec<BeeperAttachment>,
    #[serde(default)]
    send_status: Option<BeeperSendStatus>,
    #[serde(default)]
    seen: Option<serde_json::Value>,
    #[serde(rename = "linkedMessageID", default)]
    linked_message_id: Option<String>,
    /// The ids of the people mentioned, and "@room" for everyone.
    #[serde(default)]
    mentions: Option<serde_json::Value>,
    #[serde(default)]
    reactions: Vec<BeeperReaction>,
    #[serde(default)]
    links: Vec<BeeperLinkPreview>,
}

/// What Beeper supplies about a link. Its picture is fetched from Beeper alone,
/// never from the website: see [`link_picture_source`].
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BeeperLinkPreview {
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    url: String,
    #[serde(rename = "originalURL", default)]
    original_url: Option<String>,
    #[serde(default)]
    summary: Option<String>,
    #[serde(default)]
    img: Option<String>,
    /// Kept raw: a card with a strange size is still a card.
    #[serde(default)]
    img_size: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Deserialize)]
struct BeeperReaction {
    #[serde(rename = "participantID")]
    participant_id: String,
    #[serde(rename = "reactionKey")]
    reaction_key: String,
    #[serde(default)]
    emoji: bool,
}
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BeeperSendStatus {
    status: String,
    #[serde(default)]
    delivered_to_users: Vec<String>,
}
#[derive(Debug, Deserialize)]
struct SendAccepted {
    #[serde(rename = "pendingMessageID")]
    pending_id: String,
    #[serde(rename = "chatID", default)]
    chat: String,
}

fn received_file_name<'de, D: serde::Deserializer<'de>>(
    name: D,
) -> Result<Option<String>, D::Error> {
    let name = Option::<String>::deserialize(name)?;
    Ok(name.map(|name| crate::safety::visible_file_name(&name)))
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BeeperAttachment {
    #[serde(rename = "type", default)]
    kind: Option<String>,
    #[serde(default, deserialize_with = "received_file_name")]
    file_name: Option<String>,
    #[serde(default)]
    mime_type: Option<String>,
    #[serde(default)]
    id: Option<String>,
    #[serde(rename = "srcURL", default)]
    src_url: Option<String>,
    #[serde(default)]
    file_size: u64,
    #[serde(default)]
    size: Option<AttachmentSize>,
    #[serde(default)]
    duration: Option<f64>,
    #[serde(default)]
    is_gif: bool,
    #[serde(default)]
    is_sticker: bool,
    #[serde(default)]
    is_voice_note: bool,
}
#[derive(Debug, Clone, Deserialize)]
struct AttachmentSize {
    width: u32,
    height: u32,
}

/// Canonical navigation identity only. Account IDs, origins and send targets
/// are never changed. Unknown network names remain intact.
fn canonical_network(network: &str) -> String {
    match network.trim().to_ascii_lowercase().as_str() {
        "facebook" | "facebook/messenger" | "facebook messenger" | "messenger" | "facebookgo" => {
            "Facebook/Messenger".into()
        }
        "signal" | "signalgo" => "Signal".into(),
        "matrix" | "beeper" => "Beeper".into(),
        "linkedin" => "LinkedIn".into(),
        "whatsapp" => "WhatsApp".into(),
        "slack" | "slackgo" => "Slack".into(),
        "discord" | "discordgo" => "Discord".into(),
        "telegram" => "Telegram".into(),
        "instagram" => "Instagram".into(),
        "googlemessages" | "google messages" | "sms" => "Google Messages".into(),
        "imessage" => "iMessage".into(),
        _ => network.to_owned(),
    }
}

#[derive(Clone, Debug, Deserialize)]
struct BeeperBridge {
    #[serde(rename = "type", default)]
    bridge_type: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BeeperAccount {
    #[serde(default)]
    bridge: Option<BeeperBridge>,
    #[serde(rename = "accountID")]
    account_id: String,
    #[serde(default)]
    user: Option<BeeperUser>,
    #[serde(default)]
    network: Option<String>,
    #[serde(default)]
    status: Option<String>,
}

impl BeeperAccount {
    fn navigation_network(&self) -> String {
        if let Some(network) = self.network.as_deref().filter(|n| !n.trim().is_empty()) {
            return canonical_network(network);
        }
        // Fall back only to a known protocol type supplied by this API, never
        // infer a network from an account ID or invent a connected account.
        self.bridge
            .as_ref()
            .map(|b| match b.bridge_type.as_str() {
                "facebook" | "facebookgo" | "messenger" | "signal" | "signalgo" | "matrix"
                | "linkedin" | "whatsapp" | "slack" | "slackgo" | "discord" | "discordgo"
                | "telegram" | "instagram" | "googlemessages" | "imessage" => {
                    canonical_network(&b.bridge_type)
                }
                _ => String::new(),
            })
            .unwrap_or_default()
    }
}

fn account_inventory(accounts: &[BeeperAccount]) -> Vec<super::BeeperAccountInfo> {
    accounts
        .iter()
        .map(|a| super::BeeperAccountInfo {
            id: a.account_id.clone(),
            name: a
                .user
                .as_ref()
                .and_then(|u| u.full_name.clone().or(u.username.clone()))
                .unwrap_or_else(|| a.account_id.clone()),
            network: a.navigation_network(),
            status: a.status.clone().unwrap_or_else(|| "Not supplied".into()),
            own_user_id: a.user.as_ref().map(|u| u.id.clone()),
        })
        .collect()
}

// ---------- HTTP ----------

type ChatSelfIds = std::sync::Arc<std::sync::Mutex<HashMap<(String, String), Vec<String>>>>;

#[derive(Clone)]
struct Api {
    base_url: String,
    /// Sends the token with every request. Replaced when a token arrives late,
    /// for every copy of this `Api` at once.
    http: std::sync::Arc<std::sync::RwLock<reqwest::blocking::Client>>,
    loopback: bool,
    read_only: bool,
    /// What the transfers on their way need of the media cache.
    cache: std::sync::Arc<downloads::Cache>,
    own_ids: std::sync::Arc<std::sync::Mutex<HashMap<String, String>>>,
    chat_self_ids: ChatSelfIds,
    /// Real last message for chats whose Beeper preview carries no content
    /// (a reaction event, say), keyed by chat and the placeholder preview id.
    preview_fallbacks: PreviewFallbacks,
    avatar_sources: std::sync::Arc<std::sync::Mutex<HashMap<String, String>>>,
    /// Chat ids whose avatar source is a participant's picture borrowed for a
    /// direct chat, not the chat's own. Only these may be dropped when the
    /// participant's picture goes away.
    borrowed_avatar_chats: std::sync::Arc<std::sync::Mutex<HashSet<String>>>,
    missed_avatars: std::sync::Arc<std::sync::Mutex<MissedAvatars>>,
    /// How many requests that change something have been answered, on any
    /// thread, and how often the push feed told of new messages.
    changes: std::sync::Arc<std::sync::atomic::AtomicU64>,
}

/// A request that changes something. Counts as answered when dropped.
struct Changing<'a>(&'a Api);

impl Drop for Changing<'_> {
    fn drop(&mut self) {
        self.0.something_changed();
    }
}

/// Account-scoped exact self identities only, never names/phone suffix matching.
fn reaction_source_matches(wire: &BeeperMessage, chat: &BeeperChat, expected: &str) -> bool {
    (wire.chat_id.is_empty() || wire.chat_id == expected)
        && chat.id == expected
        && (wire.account_id.is_empty() || wire.account_id == chat.account_id)
}

impl BeeperReaction {
    /// The emoji, or `:name:` for a picture of the network's own. `None` when
    /// the network gives no name, only an address.
    fn shown(&self) -> Option<String> {
        let key = self.reaction_key.as_str();
        // Some answers leave out that the key is an emoji.
        let plain = !key.is_ascii() && !key.chars().any(char::is_alphabetic);
        if self.emoji || plain {
            return Some(key.to_owned());
        }
        let name = key.trim_matches(':');
        // Discord writes the picture's number after its name.
        let name = match name.rsplit_once(':') {
            Some((name, id)) if id.bytes().all(|byte| byte.is_ascii_digit()) => name,
            _ => name,
        };
        let named = !name.is_empty()
            && !name.contains(|c: char| c.is_whitespace() || c.is_control() || ":/".contains(c));
        named.then(|| format!(":{name}:"))
    }
}

/// Our reaction `emoji`, if the message still has it.
fn current_own_reaction_key(
    wire: &BeeperMessage,
    chat: &BeeperChat,
    account_own: Option<&str>,
    emoji: &str,
) -> Option<String> {
    let self_ids: Vec<_> = chat
        .participants
        .as_ref()
        .into_iter()
        .flat_map(|p| &p.items)
        .filter(|p| p.is_self == Some(true))
        .map(|p| p.id.as_str())
        .collect();
    let mismatch = account_own.is_some_and(|own| !self_ids.is_empty() && !self_ids.contains(&own));
    // Do not log message content, participant ids, phone numbers or access tokens.
    log::debug!(
        "reaction removal identity: account_self_present={}, chat_self_count={}, account_chat_self_mismatch={}, reaction_count={}",
        account_own.is_some(),
        self_ids.len(),
        mismatch,
        wire.reactions.len()
    );
    wire.reactions
        .iter()
        .filter(|r| {
            account_own == Some(r.participant_id.as_str())
                || self_ids.contains(&r.participant_id.as_str())
        })
        .find(|r| r.shown().as_deref() == Some(emoji))
        .map(|r| r.reaction_key.clone())
}

fn encode_segment(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Whether a Beeper API error is the Server reporting it has no such
/// resource (HTTP 404): permanent for this id, not worth retrying.
fn not_found(error: &str) -> bool {
    error.contains("returned 404") || error.contains("refused: 404")
}

/// Why the poll failed. A chat the Server does not list 404s forever, so
/// [`LiveTrouble::ChatGone`] stops the poll until the chat list has the chat.
fn live_trouble(error: String) -> LiveTrouble {
    if not_found(&error) {
        LiveTrouble::ChatGone
    } else {
        LiveTrouble::Failed(error)
    }
}

/// What to tell of a page that did not load: a 404 means the chat id is not
/// a Server chat at all (a local placeholder, say), not a temporary failure.
fn history_failure(error: &str, older: bool) -> Failure {
    if not_found(error) {
        Failure::ChatGone
    } else if older {
        Failure::OlderNotLoaded
    } else {
        Failure::ChatNotLoaded
    }
}

/// Why a send did not go out, from what the sending code said: the reader
/// has to look for a message in the chat only when it may have arrived.
fn refusal_of(error: &str) -> super::Refusal {
    use super::Refusal;
    let refused = error
        .split_once("returned 4")
        .is_some_and(|(_, code)| !code.starts_with("08"));
    if error == TOO_LARGE {
        Refusal::TooLarge
    } else if error.contains("not submitted") || error.contains("nothing submitted") {
        Refusal::NotUploaded
    } else if not_found(error) {
        Refusal::ChatGone
    } else if refused || error.contains("read-only") {
        Refusal::NotAccepted
    } else {
        Refusal::Unclear
    }
}

/// Why a file is not in its chat, in words for the reader. `None` while
/// nothing is wrong with it.
pub(crate) fn media_refusal(state: &crate::pending_media::State) -> Option<super::Refusal> {
    use super::Refusal;
    use crate::pending_media::State;
    match state {
        State::NotSubmitted(error) if error == NOT_CONNECTED => Some(Refusal::Offline),
        State::NotSubmitted(error) => Some(match refusal_of(error) {
            Refusal::Unclear => Refusal::NotUploaded,
            known => known,
        }),
        State::Unknown(_) => Some(Refusal::Unclear),
        State::Sending | State::Accepted { .. } | State::Confirmed => None,
    }
}

/// Only our disposable files are eligible. Never follow links or recurse into
/// user folders, and never inspect account databases or saved downloads.
fn cache_files(
    dirs: &AccountDirs,
) -> std::io::Result<Vec<(std::time::SystemTime, std::path::PathBuf, u64)>> {
    let mut files = Vec::new();
    if std::fs::symlink_metadata(dirs.media_cache_dir()).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err(std::io::Error::other(
            "Cache directory must not be a symlink",
        ));
    }
    let entries = match std::fs::read_dir(dirs.media_cache_dir()) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(files),
        Err(e) => return Err(e),
    };
    for entry in entries {
        let entry = entry?;
        if !entry.file_name().to_string_lossy().starts_with("beeper-")
            || !entry.file_type()?.is_file()
        {
            continue;
        }
        let meta = entry.metadata()?;
        files.push((
            meta.modified().unwrap_or(std::time::UNIX_EPOCH),
            entry.path(),
            meta.len(),
        ));
    }
    files.sort_by_key(|(time, _, _)| *time);
    Ok(files)
}

/// File extension for one ISO base media `ftyp` brand, if it is known.
fn iso_brand_extension(brand: &[u8]) -> Option<&'static str> {
    Some(match brand {
        b"qt  " => "mov",
        b"M4A " | b"M4B " => "m4a",
        b"heic" | b"heix" | b"hevc" | b"hevx" | b"heim" | b"heis" | b"mif1" | b"msf1" => "heic",
        b"avif" | b"avis" => "avif",
        [b'3', b'g', ..] => "3gp",
        b"isom" | b"iso2" | b"iso3" | b"iso4" | b"iso5" | b"iso6" | b"iso7" | b"iso8" | b"iso9"
        | b"mp41" | b"mp42" | b"avc1" | b"dash" | b"M4V " | b"M4VH" | b"M4VP" | b"f4v " => "mp4",
        _ => return None,
    })
}

/// File extension for a downloaded attachment: the message type first, then
/// the original file name, then the server's content type, then the bytes.
/// A generic text/plain type defers to a recognized document filename. Never
/// copy an arbitrary suffix from the bridge into a locally launchable filename.
fn media_extension(
    mime: Option<&str>,
    file_name: Option<&str>,
    content_type: Option<&str>,
    head: &[u8],
) -> &'static str {
    fn from_mime(mime: &str) -> Option<&'static str> {
        let base = mime
            .split(';')
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        Some(match base.as_str() {
            "image/png" => "png",
            "image/jpeg" => "jpg",
            "image/webp" => "webp",
            "image/gif" => "gif",
            "video/mp4" => "mp4",
            "video/webm" => "webm",
            "video/quicktime" => "mov",
            "audio/ogg" => "ogg",
            "audio/mpeg" => "mp3",
            "audio/mp4" | "audio/x-m4a" => "m4a",
            "application/pdf" => "pdf",
            "text/csv" | "application/csv" => "csv",
            "text/plain" => "txt",
            "application/rtf" | "text/rtf" => "rtf",
            "application/vnd.openxmlformats-officedocument.wordprocessingml.document" => "docx",
            "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet" => "xlsx",
            "application/vnd.openxmlformats-officedocument.presentationml.presentation" => "pptx",
            "application/vnd.oasis.opendocument.text" => "odt",
            "application/vnd.oasis.opendocument.spreadsheet" => "ods",
            "application/vnd.oasis.opendocument.presentation" => "odp",
            _ => return None,
        })
    }
    let typed = mime.and_then(from_mime);
    if let Some(ext) = typed.filter(|ext| *ext != "txt") {
        return ext;
    }
    if let Some(ext) = file_name
        .and_then(|name| name.rsplit_once('.'))
        .map(|(_, ext)| ext.to_ascii_lowercase())
        .and_then(|ext| match ext.as_str() {
            "png" => Some("png"),
            "jpg" | "jpeg" => Some("jpg"),
            "webp" => Some("webp"),
            "gif" => Some("gif"),
            "mp4" | "m4v" => Some("mp4"),
            "mov" => Some("mov"),
            "webm" => Some("webm"),
            "ogg" => Some("ogg"),
            "mp3" => Some("mp3"),
            "m4a" => Some("m4a"),
            "pdf" => Some("pdf"),
            "txt" => Some("txt"),
            "log" => Some("log"),
            "csv" => Some("csv"),
            "docx" => Some("docx"),
            "xlsx" => Some("xlsx"),
            "pptx" => Some("pptx"),
            "odt" => Some("odt"),
            "ods" => Some("ods"),
            "odp" => Some("odp"),
            "rtf" => Some("rtf"),
            _ => None,
        })
    {
        return ext;
    }
    if let Some(ext) = typed.or_else(|| content_type.and_then(from_mime)) {
        return ext;
    }
    if head.len() >= 12 && &head[4..8] == b"ftyp" {
        // The major brand says what the ISO media file is; ftyp alone also
        // covers audio, HEIC and AVIF. When the major brand is unknown (for
        // example iso8), the compatible brands that follow it decide.
        let size = u32::from_be_bytes([head[0], head[1], head[2], head[3]]) as usize;
        let end = if size >= 16 {
            size.min(head.len())
        } else {
            head.len()
        };
        let compatible = (16..end).step_by(4).filter_map(|at| head.get(at..at + 4));
        return std::iter::once(&head[8..12])
            .chain(compatible)
            .find_map(iso_brand_extension)
            .unwrap_or("bin");
    }
    if head.starts_with(&[0x1A, 0x45, 0xDF, 0xA3]) {
        // EBML is Matroska and WebM alike; the DocType sits in the header.
        let window = &head[..head.len().min(64)];
        let has = |needle: &[u8]| window.windows(needle.len()).any(|w| w == needle);
        return if has(b"webm") {
            "webm"
        } else if has(b"matroska") {
            "mkv"
        } else {
            "bin"
        };
    }
    if head.starts_with(b"\x89PNG") {
        return "png";
    }
    if head.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return "jpg";
    }
    if head.starts_with(b"GIF8") {
        return "gif";
    }
    if head.len() >= 12 && &head[..4] == b"RIFF" && &head[8..12] == b"WEBP" {
        return "webp";
    }
    if head.starts_with(b"OggS") {
        return "ogg";
    }
    if head.starts_with(b"%PDF") {
        return "pdf";
    }
    "bin"
}

pub fn cache_budget(dirs: &AccountDirs) -> u64 {
    std::fs::read_to_string(dirs.state.join("beeper-cache-limit-mib"))
        .ok()
        .and_then(|s| s.trim().parse::<u64>().ok())
        .unwrap_or(256)
        .clamp(16, 4096)
        * 1024
        * 1024
}

pub fn set_cache_budget(dirs: &AccountDirs, mib: u64) -> std::io::Result<()> {
    std::fs::create_dir_all(&dirs.state)?;
    std::fs::write(
        dirs.state.join("beeper-cache-limit-mib"),
        mib.clamp(16, 4096).to_string(),
    )
}

/// The limit an attachment meets first: Solmu's own, or the cache's.
fn download_limit(manual: bool, budget: u64) -> DownloadLimit {
    let own = if manual {
        DownloadLimit::Click(500 * 1024 * 1024)
    } else {
        DownloadLimit::Automatic(crate::model::ATTACHMENT_DOWNLOAD_LIMIT)
    };
    if budget < own.bytes() {
        DownloadLimit::Cache(budget)
    } else {
        own
    }
}

/// The file a transfer left in the cache, if it is within the limit. `stem` is
/// its path up to the extension. Without a usable type in the message the
/// extension came with the download, so any will do.
fn cached_media(
    stem: &std::path::Path,
    extension: &str,
    limit: u64,
) -> Result<Option<std::path::PathBuf>, DownloadError> {
    let mut paths = vec![stem.with_extension(extension)];
    if extension == "bin"
        && let Some(entries) = stem.parent().and_then(|dir| std::fs::read_dir(dir).ok())
    {
        paths.extend(entries.flatten().map(|entry| entry.path()).filter(|path| {
            path.file_stem() == stem.file_name() && path.extension().is_none_or(|e| e != "part")
        }));
    }
    for path in paths {
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            return Err("Cache entry must not be a symlink".into());
        }
        if meta.is_file() && meta.len() <= limit {
            return Ok(Some(path));
        }
    }
    Ok(None)
}

fn measure_cache(dirs: &AccountDirs) -> std::io::Result<crate::model::StorageStats> {
    let mut stats = crate::model::StorageStats::default();
    for (_, path, bytes) in cache_files(dirs)? {
        stats.add(&path, bytes);
    }
    Ok(stats)
}

/// What the window hears of the favorites when it starts. `stored` is `None`
/// when nothing is stored yet.
fn favorites_at_start<E: std::fmt::Display>(
    stored: Option<Result<Vec<crate::model::ChatId>, E>>,
) -> Event {
    match stored {
        None => Event::Favorites(Vec::new()),
        Some(Ok(favorites)) => Event::Favorites(favorites),
        Some(Err(error)) => {
            log::warn!("could not read the favorites: {error}");
            Event::Failed(Failure::FavoritesUnread)
        }
    }
}

fn draft_keyring_warning(shown: &mut bool, emit: &dyn Fn(Event)) {
    if !*shown {
        *shown = true;
        emit(Event::Failed(Failure::DraftNotSaved));
    }
}

fn save_local_draft(
    store: &mut Option<crate::archive::Archive>,
    path: &std::path::Path,
    origin: &str,
    chat: &str,
    text: &str,
    emit: &dyn Fn(Event),
    warning_shown: &mut bool,
) {
    if store.is_none() && !text.trim().is_empty() {
        match crate::archive::Archive::open_drafts(path) {
            Ok(archive) => *store = Some(archive),
            Err(_) => {
                draft_keyring_warning(warning_shown, emit);
                return;
            }
        }
    }
    if let Some(store) = store
        && store
            .set_draft(
                &draft_namespace(origin, chat),
                text,
                jiff::Timestamp::now().as_second(),
            )
            .is_err()
    {
        emit(Event::Failed(Failure::DraftNotSaved));
    }
}

#[allow(clippy::too_many_arguments)] // Existing command context plus once-per-worker warning state.
pub(crate) fn local_draft_command(
    command: Command,
    loaded: bool,
    store: &mut Option<crate::archive::Archive>,
    path: &std::path::Path,
    origin: &str,
    emit: &dyn Fn(Event),
    warning_shown: &mut bool,
) -> bool {
    match command {
        Command::SaveDraft { chat, text } => {
            save_local_draft(store, path, origin, &chat, &text, emit, warning_shown);
        }
        Command::WriteDraftState {
            chat,
            revision,
            text,
            shelf,
        } => {
            let ok = write_local_draft_state(loaded, store, path, origin, &chat, &text, &shelf);
            emit(Event::DraftWritten { chat, revision, ok });
        }
        _ => return false,
    }
    true
}

pub(crate) fn write_local_draft_state(
    loaded: bool,
    store: &mut Option<crate::archive::Archive>,
    path: &std::path::Path,
    origin: &str,
    chat: &str,
    text: &str,
    shelf: &[crate::draft_state::Parked],
) -> bool {
    if !crate::draft_state::can_write_shelf(loaded, store.is_some() || !path.exists()) {
        return false;
    }
    if store.is_none() {
        *store = crate::archive::Archive::open_drafts(path).ok();
    }
    store.as_ref().is_some_and(|store| {
        let key = serde_json::to_string(&(origin, chat, "parked-v1")).expect("strings serialize");
        let Ok(shelf) = serde_json::to_string(shelf) else {
            return false;
        };
        store
            .write_draft_state(
                &draft_namespace(origin, chat),
                text,
                &key,
                &shelf,
                jiff::Timestamp::now().as_second(),
            )
            .is_ok()
    })
}

pub(crate) fn draft_namespace(origin: &str, chat: &str) -> String {
    serde_json::to_string(&(origin, chat)).expect("string pair serializes")
}

pub(crate) fn stored_drafts(
    archive: &crate::archive::Archive,
    origin: &str,
) -> Result<Vec<(String, String)>, String> {
    archive
        .drafts()
        .map_err(|_| "Could not load encrypted Beeper drafts".to_owned())
        .map(|drafts| {
            drafts
                .into_iter()
                .filter_map(|(key, text)| {
                    let (stored_origin, chat): (String, String) =
                        serde_json::from_str(&key).ok()?;
                    (stored_origin == origin).then_some((chat, text))
                })
                .collect()
        })
}

fn transport_error(error: &reqwest::Error) -> &'static str {
    if error.is_timeout() {
        "connection timed out. Check the existing API endpoint; no backend was started"
    } else if error.is_connect() {
        "could not connect to the API. For Desktop, keep Beeper running and check Settings > Integrations; for an existing Server, check its actual address/running state. No backend was started"
    } else {
        "transport failed before an HTTP response. Check the existing API endpoint and local network/TLS settings"
    }
}

fn refuse_unsupported_payload(command: Command) -> Result<Command, Box<Event>> {
    use super::{Refusal, Unsent};
    let (chat, quoting, unsent) = match command {
        // A pasted image takes the upload pipeline like a picked file.
        // What that pipeline cannot carry - view-once - is refused here,
        // exactly as picked files are. A quote and mentions ride along.
        Command::SendImage {
            chat,
            width,
            height,
            rgba,
            view_once,
            caption,
            quoting,
            ..
        } if view_once => (
            chat,
            quoting,
            Unsent::Image {
                width,
                height,
                rgba,
                view_once,
                caption,
            },
        ),
        Command::SendLocation {
            chat,
            latitude,
            longitude,
            quoting,
        } => (
            chat,
            quoting,
            Unsent::Location {
                latitude,
                longitude,
            },
        ),
        other => return Ok(other),
    };
    Err(Box::new(Event::SendRefused {
        chat,
        quoting,
        unsent,
        reason: Refusal::UnsupportedBackend,
    }))
}

/// How an uploaded file is sent: the type Beeper picks, a plain document, or
/// a voice note of this many seconds.
#[derive(Clone, Copy)]
enum Attachment {
    Auto,
    Document,
    Voice(u32),
    Gif,
    Sticker,
}

struct StopUploads(std::sync::Arc<std::sync::atomic::AtomicBool>);
impl Drop for StopUploads {
    fn drop(&mut self) {
        self.0.store(true, std::sync::atomic::Ordering::SeqCst);
    }
}
/// A pasted image's send encoding: lossless PNG, so the clipboard's
/// detail and alpha survive the send. Kept local so the portable adapter
/// check, which stages this module without the native worker, covers the
/// same bytes.
fn encode_png(image: &image::DynamicImage) -> Result<Vec<u8>, String> {
    let mut bytes = std::io::Cursor::new(Vec::new());
    image
        .write_to(&mut bytes, image::ImageFormat::Png)
        .map_err(|error| error.to_string())?;
    Ok(bytes.into_inner())
}

/// Temporary files this process created for the upload pipeline, so a kept
/// file that the composer sends again is still recognised as ours: a
/// successful retry deletes it instead of leaking it.
static TEMP_UPLOADS: std::sync::Mutex<Option<std::collections::HashSet<std::path::PathBuf>>> =
    std::sync::Mutex::new(None);

pub(crate) fn register_temp_upload(path: &std::path::Path) {
    TEMP_UPLOADS
        .lock()
        .unwrap()
        .get_or_insert_with(std::collections::HashSet::new)
        .insert(path.to_path_buf());
}

// A single deletion worker keeps filesystem stalls off the UI thread.
enum TempCleanup {
    Remove(std::path::PathBuf),
    Flush(std::sync::mpsc::Sender<()>),
}
fn temp_cleanup() -> &'static std::sync::mpsc::Sender<TempCleanup> {
    static WORKER: std::sync::OnceLock<std::sync::mpsc::Sender<TempCleanup>> =
        std::sync::OnceLock::new();
    WORKER.get_or_init(|| {
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::Builder::new()
            .name("solmu-media-cleanup".into())
            .spawn(move || {
                for job in receiver {
                    match job {
                        TempCleanup::Remove(path) => {
                            let _ = std::fs::remove_file(path);
                        }
                        TempCleanup::Flush(done) => {
                            let _ = done.send(());
                        }
                    }
                }
            })
            .expect("media cleanup worker");
        sender
    })
}

/// Only looks, unlike `take_temp_upload`: the file stays claimed. Cache
/// trimming uses it to leave files a staged draft or an in-flight send
/// still references.
fn keeps_temp_upload(path: &std::path::Path) -> bool {
    TEMP_UPLOADS
        .lock()
        .unwrap()
        .as_ref()
        .is_some_and(|set| set.contains(path))
}

/// Claims a temporary file at most once; never deletes user originals.
/// Only the worker touches the filesystem.
pub(crate) fn discard_temp_upload(path: &std::path::Path) {
    if take_temp_upload(path) {
        let _ = temp_cleanup().send(TempCleanup::Remove(path.to_path_buf()));
    }
}

/// Used at process shutdown, after producers stop, and by deterministic tests.
pub(crate) fn flush_temp_cleanup() {
    let (done, finished) = std::sync::mpsc::channel();
    if temp_cleanup().send(TempCleanup::Flush(done)).is_ok() {
        let _ = finished.recv();
    }
}

fn take_temp_upload(path: &std::path::Path) -> bool {
    TEMP_UPLOADS
        .lock()
        .unwrap()
        .as_mut()
        .is_some_and(|set| set.remove(path))
}

/// Encodes pasted pixels into a temporary PNG for the upload pipeline.
pub(crate) fn encode_pasted_image(
    width: u32,
    height: u32,
    rgba: &[u8],
) -> Result<std::path::PathBuf, String> {
    let image = image::RgbaImage::from_raw(width, height, rgba.to_vec())
        .ok_or("Clipboard image data is invalid")?;
    let bytes = encode_png(&image::DynamicImage::ImageRgba8(image))?;
    let path = crate::private_files::write_temporary(
        &format!("pasted-image-{}-", crate::util::now()),
        ".png",
        &bytes,
    )
    .map_err(|error| error.to_string())?;
    register_temp_upload(&path);
    Ok(path)
}

/// Removes an app-created temporary file - a voice recording or a pasted
/// image - once its message was accepted. Other attachments are the user's
/// own files and are never deleted.
/// Caption and reply quote ride on a batch's first file only. Once any file
/// was accepted they are already sent, so the unsent suffix a failed upload
/// returns must not repeat them; an untouched batch gets both back.
fn first_unsent<T: Clone>(value: &Option<T>, index: usize) -> Option<T> {
    if index == 0 { value.clone() } else { None }
}

fn discard_sent_recording(temporary: bool, path: &std::path::Path) {
    if temporary {
        let _ = std::fs::remove_file(path);
    }
}

fn upload_stopped(cancel: Option<&std::sync::atomic::AtomicBool>) -> bool {
    cancel.is_some_and(|flag| flag.load(std::sync::atomic::Ordering::SeqCst))
}

/// A multipart/form-data body for `POST /v1/assets/upload`: the optional
/// `fileName` and `mimeType` fields, then the file's raw bytes. Returns the
/// boundary with the body. The boundary is chosen so it does not occur in the
/// file.
fn multipart_upload_body(bytes: &[u8], filename: &str, mime: Option<&str>) -> (String, Vec<u8>) {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos() as u64);
    let mut boundary;
    loop {
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        boundary = format!("solmu-{seed:016x}-{n:08x}-{}", std::process::id());
        if !bytes
            .windows(boundary.len())
            .any(|window| window == boundary.as_bytes())
        {
            break;
        }
    }
    // The file name sits in a quoted header value: no quotes, backslashes or
    // line breaks. The server reads the exact name from the `fileName` field.
    let header_name: String = filename
        .chars()
        .map(|c| {
            if matches!(c, '"' | '\\' | '\r' | '\n') {
                '_'
            } else {
                c
            }
        })
        .collect();
    let mut body = Vec::with_capacity(bytes.len() + 512);
    let mut field = |name: &str, value: &str| {
        body.extend_from_slice(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n"
            )
            .as_bytes(),
        );
    };
    field("fileName", &filename.replace(['\r', '\n'], " "));
    if let Some(mime) = mime {
        field("mimeType", mime);
    }
    // With no explicit type the extension names it, so the server does not
    // treat an image as an opaque document.
    let part_type = mime.unwrap_or_else(|| upload_type_of_extension(filename));
    body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{header_name}\"\r\nContent-Type: {part_type}\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(bytes);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    (boundary, body)
}

/// The media type an upload's file part declares when the caller names none,
/// from the file name's extension. A small local table: the adapter harness
/// builds this file without the app's dependencies.
fn upload_type_of_extension(filename: &str) -> &'static str {
    let extension = std::path::Path::new(filename)
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);
    match extension.as_deref() {
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("bmp") => "image/bmp",
        Some("heic") => "image/heic",
        Some("tif" | "tiff") => "image/tiff",
        Some("mp4") => "video/mp4",
        Some("mov") => "video/quicktime",
        Some("webm") => "video/webm",
        Some("mp3") => "audio/mpeg",
        Some("m4a") => "audio/mp4",
        Some("ogg") => "audio/ogg",
        Some("pdf") => "application/pdf",
        Some("txt") => "text/plain",
        _ => "application/octet-stream",
    }
}

/// The largest file Solmu sends; the reader is told so in `Refusal::text`.
const LARGEST_UPLOAD: u64 = 32 * 1024 * 1024;
const TOO_LARGE: &str = "Attachment is larger than the size limit; message was not submitted";

fn read_attachment_bounded(path: &std::path::Path, limit: u64) -> Result<Vec<u8>, String> {
    let file = std::fs::File::open(path)
        .map_err(|_| "Attachment could not be opened; message was not submitted")?;
    let metadata = file
        .metadata()
        .map_err(|_| "Attachment could not be inspected; message was not submitted")?;
    if !metadata.is_file() {
        return Err("Attachment is not a file; message was not submitted".into());
    }
    if metadata.len() > limit {
        return Err(TOO_LARGE.into());
    }
    let mut bytes = Vec::new();
    file.take(limit.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|_| "Attachment could not be read; message was not submitted")?;
    if bytes.len() as u64 > limit {
        return Err(TOO_LARGE.into());
    }
    Ok(bytes)
}

fn bounded_json_body(response: reqwest::blocking::Response) -> Result<String, String> {
    const MAX: u64 = 16 * 1024 * 1024;
    if response.content_length().is_some_and(|n| n > MAX) {
        return Err("Beeper JSON response exceeds 16 MB".into());
    }
    let mut bytes = Vec::new();
    response
        .take(MAX + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "Beeper response read failed")?;
    if bytes.len() as u64 > MAX {
        return Err("Beeper JSON response exceeds 16 MB".into());
    }
    String::from_utf8(bytes).map_err(|_| "Beeper JSON response was not UTF-8".into())
}

fn safe_send_error(response: reqwest::blocking::Response) -> String {
    let status = response.status();
    let body = bounded_json_body(response)
        .ok()
        .and_then(|body| serde_json::from_str::<serde_json::Value>(&body).ok());
    let mut hints = Vec::new();
    fn visit(value: &serde_json::Value, hints: &mut Vec<String>, depth: usize) {
        if depth > 6 || hints.len() >= 8 {
            return;
        }
        match value {
            serde_json::Value::Object(map) => {
                if let Some(path) = map.get("path").and_then(|v| v.as_array()) {
                    let fields: Vec<_> = path
                        .iter()
                        .filter_map(|v| v.as_str())
                        .filter(|s| {
                            matches!(
                                *s,
                                "text"
                                    | "replyToMessageID"
                                    | "attachment"
                                    | "uploadID"
                                    | "chatID"
                                    | "mentions"
                            )
                        })
                        .collect();
                    if !fields.is_empty() {
                        hints.push(format!("invalid field {}", fields.join(".")));
                    }
                }
                for (key, value) in map {
                    if key != "message" && key != "input" && key != "received" {
                        visit(value, hints, depth + 1);
                    }
                }
            }
            serde_json::Value::Array(values) => {
                for value in values.iter().take(16) {
                    visit(value, hints, depth + 1);
                }
            }
            _ => {}
        }
    }
    if let Some(body) = body {
        visit(&body, &mut hints, 0);
    }
    hints.sort();
    hints.dedup();
    format!(
        "Beeper send returned {status}{}. Server response values are withheld for privacy",
        if hints.is_empty() {
            String::new()
        } else {
            format!(" ({})", hints.join(", "))
        }
    )
}

fn check_chat_inventory_bounds(rows: usize, pages: usize) -> Result<(), String> {
    if rows > 100_000 {
        return Err("Beeper chat inventory exceeds 100000 rows".into());
    }
    if pages > 1000 {
        return Err("Beeper chat inventory exceeds 1000 pages".into());
    }
    Ok(())
}

impl Api {
    fn new(cfg: &BeeperConfig) -> Result<Self, String> {
        if cfg.token.is_empty() {
            return Err("BEEPER_ACCESS_TOKEN is empty".to_string());
        }
        Self::with_optional_token(cfg)
    }

    /// As `new`, but without a token its requests carry none. Only for the
    /// start, until [`Self::use_token`]; nothing is asked of Beeper before.
    fn with_optional_token(cfg: &BeeperConfig) -> Result<Self, String> {
        let endpoint =
            reqwest::Url::parse(&cfg.base_url).map_err(|_| "Invalid Beeper endpoint URL")?;
        if !endpoint.username().is_empty() || endpoint.password().is_some() {
            return Err("Do not put credentials in the endpoint URL".into());
        }
        if endpoint.host_str().is_none()
            || endpoint.query().is_some()
            || endpoint.fragment().is_some()
            || !matches!(endpoint.path(), "" | "/")
        {
            return Err("Use the Beeper API root URL without a path, query or fragment".into());
        }
        let loopback = matches!(
            endpoint.host_str(),
            Some("localhost" | "127.0.0.1" | "[::1]" | "::1")
        );
        if endpoint.scheme() != "https" && !(endpoint.scheme() == "http" && loopback) {
            return Err("Beeper endpoint must use HTTPS, except loopback HTTP".into());
        }
        let http = Self::client(&cfg.token, loopback)?;
        Ok(Self {
            loopback,
            base_url: endpoint.as_str().trim_end_matches('/').to_string(),
            http: std::sync::Arc::new(std::sync::RwLock::new(http)),
            cache: Default::default(),
            own_ids: Default::default(),
            chat_self_ids: Default::default(),
            preview_fallbacks: Default::default(),
            avatar_sources: Default::default(),
            borrowed_avatar_chats: Default::default(),
            missed_avatars: Default::default(),
            changes: Default::default(),
            read_only: std::env::var("BEEPER_READONLY")
                .is_ok_and(|v| matches!(v.as_str(), "1" | "true" | "yes")),
        })
    }

    fn client(token: &str, loopback: bool) -> Result<reqwest::blocking::Client, String> {
        let mut headers = reqwest::header::HeaderMap::new();
        if !token.is_empty() {
            let mut auth = reqwest::header::HeaderValue::from_str(&format!("Bearer {token}"))
                .map_err(|e| format!("invalid token characters: {e}"))?;
            auth.set_sensitive(true);
            headers.insert(reqwest::header::AUTHORIZATION, auth);
        }
        let builder = reqwest::blocking::Client::builder();
        // Keep local API traffic and tokens off configured system proxies.
        let builder = if loopback {
            builder.no_proxy()
        } else {
            builder
        };
        builder
            .default_headers(headers)
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(30))
            .build()
            .map_err(|e| e.to_string())
    }

    fn http(&self) -> reqwest::blocking::Client {
        self.http.read().unwrap_or_else(|p| p.into_inner()).clone()
    }

    /// Uses `token` from the next request on, in every copy of this `Api`.
    fn use_token(&self, token: &str) -> Result<(), String> {
        let http = Self::client(token, self.loopback)?;
        *self.http.write().unwrap_or_else(|p| p.into_inner()) = http;
        Ok(())
    }

    /// What is being read now may be from before a change.
    fn something_changed(&self) {
        self.changes
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }

    /// Reads with `read`, again up to `retries` times while a change was
    /// answered meanwhile: what was read may be from before it.
    fn settled<T>(&self, retries: usize, read: impl Fn() -> T) -> T {
        let count = || self.changes.load(std::sync::atomic::Ordering::SeqCst);
        for _ in 0..retries {
            let before = count();
            let result = read();
            if count() == before {
                return result;
            }
        }
        read()
    }

    fn get_text(&self, path: &str, query: &[(&str, String)]) -> Result<String, String> {
        let resp = self
            .http()
            .get(format!("{}{path}", self.base_url))
            .query(query)
            .send()
            .map_err(|e| format!("Beeper read failed: {}", transport_error(&e)))?;
        let status = resp.status();
        if !status.is_success() {
            return Err(format!("Beeper API GET returned {status}"));
        }
        bounded_json_body(resp)
    }

    fn get<T: for<'de> Deserialize<'de>>(
        &self,
        path: &str,
        query: &[(&str, String)],
    ) -> Result<T, String> {
        let body = self.get_text(path, query)?;
        serde_json::from_str(&body).map_err(|_| {
            "Beeper API response had an unexpected format; no private payload was printed".into()
        })
    }

    fn post(&self, path: &str, body: serde_json::Value) -> Result<(), String> {
        let _changing = (!self.read_only).then(|| Changing(self));
        self.signal(path, body)
    }

    /// Posts something that changes no list or message, such as typing.
    fn signal(&self, path: &str, body: serde_json::Value) -> Result<(), String> {
        if self.read_only {
            return Err("Beeper read-only mode: no changes were sent".into());
        }
        let resp = self
            .http()
            .post(format!("{}{path}", self.base_url))
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .body(body.to_string())
            .send()
            .map_err(|e| {
                format!(
                    "Beeper change could not be confirmed: {}. Check current state before retrying",
                    transport_error(&e)
                )
            })?;
        let status = resp.status();
        if !status.is_success() {
            return Err(format!("Beeper API POST returned {status}"));
        }
        Ok(())
    }

    fn mutate(
        &self,
        method: reqwest::Method,
        path: &str,
        body: Option<serde_json::Value>,
    ) -> Result<(), String> {
        if self.read_only {
            return Err("Beeper read-only mode: no changes were sent".into());
        }
        let _changing = Changing(self);
        let mut request = self
            .http()
            .request(method, format!("{}{path}", self.base_url));
        if let Some(body) = body {
            request = request
                .header(reqwest::header::CONTENT_TYPE, "application/json")
                .body(body.to_string());
        }
        let response = request
            .send()
            .map_err(|_| "Beeper change could not be confirmed; refresh before retrying")?;
        if !response.status().is_success() {
            return Err(format!("Beeper change refused: {}", response.status()));
        }
        Ok(())
    }

    /// Patches one boolean chat field. A successful PATCH answers with the
    /// chat itself, and the echoed field is the proof the change held: it
    /// tells a slow or refusing bridge apart from a confirmed change.
    /// `Ok(None)` means the answer carried no proof either way.
    fn change_chat(&self, chat: &str, field: &str, value: bool) -> Result<Option<bool>, String> {
        if self.read_only {
            return Err("Beeper read-only mode: no changes were sent".into());
        }
        let _changing = Changing(self);
        let response = self
            .http()
            .request(
                reqwest::Method::PATCH,
                format!("{}/v1/chats/{}", self.base_url, encode_segment(chat)),
            )
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .body(serde_json::json!({field: value}).to_string())
            .send()
            .map_err(|_| "Beeper change could not be confirmed; refresh before retrying")?;
        if !response.status().is_success() {
            return Err(format!("Beeper change refused: {}", response.status()));
        }
        let body = response.text().unwrap_or_default();
        if body.trim().is_empty() {
            return Ok(None);
        }
        #[derive(Deserialize)]
        struct Echo {
            #[serde(rename = "isMuted")]
            is_muted: Option<bool>,
            #[serde(rename = "isArchived")]
            is_archived: Option<bool>,
            #[serde(rename = "isPinned")]
            is_pinned: Option<bool>,
        }
        let echo: Echo = serde_json::from_str(&body).map_err(|_| {
            "Beeper's answer to the change was unreadable; refresh before retrying".to_string()
        })?;
        Ok(match field {
            "isMuted" => echo.is_muted,
            "isArchived" => echo.is_archived,
            "isPinned" => echo.is_pinned,
            _ => None,
        })
    }

    /// The change may still be applying, or the bridge may not support it:
    /// say what is known and where the user's intent still holds.
    fn unconfirmed_change(change: &str, held_locally: bool) -> String {
        if held_locally {
            format!(
                "Beeper hasn't confirmed the {change} on its side; it still holds in Solmu, but other apps may not follow"
            )
        } else {
            format!(
                "Beeper hasn't confirmed the {change} on its side; check the chat before relying on it"
            )
        }
    }

    /// One chat's own record: the decisive check after a change the server
    /// did not echo. Listing absence is never treated as proof either way -
    /// pagination and filters make it unknowable.
    fn get_chat(&self, chat: &str) -> Result<BeeperChat, String> {
        self.get(&format!("/v1/chats/{}", encode_segment(chat)), &[])
    }

    /// Everyone in a group, remembering their pictures too.
    fn group_members(&self, chat: &str) -> Result<Chat, String> {
        let path = format!("/v1/chats/{}", encode_segment(chat));
        let mut wire: BeeperChat = self.get(&path, &[("maxParticipantCount", "-1".into())])?;
        // Only the members are wanted, not another look at the last message.
        wire.preview = None;
        Ok(self.map_chat(&wire, &|_| String::new()))
    }

    /// One honest report when the server's own chat state contradicts the
    /// change just sent; None when they agree.
    fn unconfirmed_state(field: &str, expected: bool, shown: bool, held: bool) -> Option<String> {
        if shown == expected {
            return None;
        }
        let label = match (field, expected) {
            ("isMuted", true) => "mute",
            ("isMuted", false) => "unmute",
            ("isArchived", true) => "archive",
            ("isArchived", false) => "unarchive",
            ("isPinned", true) => "pin",
            _ => "unpin",
        };
        Some(Self::unconfirmed_change(label, held))
    }

    fn refresh_chat(&self, chat: &str, accounts: &[BeeperAccount], emit: &dyn Fn(Event)) {
        let _ = chat;
        if let Ok(page) = self.list_chats() {
            let label = network_labeller(&page.items, accounts);
            emit(Event::Chats(
                page.items
                    .iter()
                    .map(|c| self.map_chat(c, &label))
                    .collect(),
            ));
        } else {
            emit(Event::Info(
                "Could not refresh chat state after change; list may be stale".into(),
            ));
        }
    }

    fn refresh_message(&self, chat: &str, id: &str, emit: &dyn Fn(Event)) {
        if let Ok(wire) = self.get_message(chat, id) {
            let mut parts = self.map_messages(&wire, chat);
            if parts.len() == 1 {
                emit(Event::MessageUpdated(Box::new(
                    parts.pop().expect("one mapped part"),
                )));
            } else {
                // A multi-attachment message's update replaces every part;
                // the merge path keeps each part's download state.
                emit(Event::Messages {
                    chat: chat.into(),
                    messages: parts,
                    older: false,
                    complete: false,
                });
            }
        } else {
            emit(Event::Failed(Failure::ChangeNotShown));
        }
    }

    fn accounts(&self) -> Result<Vec<BeeperAccount>, String> {
        let accounts: Vec<BeeperAccount> = self.get("/v1/accounts", &[])?;
        *self
            .own_ids
            .lock()
            .map_err(|_| "Account identity lock unavailable")? = accounts
            .iter()
            .filter_map(|a| {
                a.user
                    .as_ref()
                    .map(|u| (a.account_id.clone(), u.id.clone()))
            })
            .collect();
        if let Ok(mut sources) = self.avatar_sources.lock() {
            for account in &accounts {
                if let Some(user) = &account.user
                    && let Some(url) = &user.image_url
                {
                    remember_avatar(&mut sources, &user.id, url);
                }
            }
        }
        Ok(accounts)
    }

    fn map_chat(&self, wire: &BeeperChat, label: &dyn Fn(&BeeperChat) -> String) -> Chat {
        if let Some(participants) = &wire.participants
            && let Ok(mut cache) = self.chat_self_ids.lock()
        {
            cache.insert(
                (wire.account_id.clone(), wire.id.clone()),
                participants
                    .items
                    .iter()
                    .filter(|p| p.is_self == Some(true))
                    .map(|p| p.id.clone())
                    .collect(),
            );
        }

        if let Ok(mut sources) = self.avatar_sources.lock() {
            if let Some(url) = &wire.image_url {
                remember_avatar(&mut sources, &wire.id, url);
                // The chat now owns its picture; it is no longer borrowed.
                if let Ok(mut borrowed) = self.borrowed_avatar_chats.lock() {
                    borrowed.remove(&wire.id);
                }
            }
            if let Some(participants) = &wire.participants {
                for user in &participants.items {
                    if let Some(url) = &user.image_url {
                        remember_avatar(&mut sources, &user.id, url);
                    }
                }
            }
        }
        let own = self
            .own_ids
            .lock()
            .ok()
            .and_then(|ids| ids.get(&wire.account_id).cloned());
        // A direct chat often carries no avatar of its own; the other person's
        // picture is on their participant record, keyed by their user id, which
        // the chat id never reaches.
        if let (Ok(mut sources), Ok(mut borrowed)) = (
            self.avatar_sources.lock(),
            self.borrowed_avatar_chats.lock(),
        ) {
            match direct_chat_avatar(wire, own.as_deref()) {
                Some(url) => {
                    remember_avatar(&mut sources, &wire.id, url);
                    borrowed.insert(wire.id.clone());
                }
                // The contact's photo is gone and the chat has none of its
                // own: forget the borrowed source so it stops resolving. A
                // chat-owned source and participant-id sources stay.
                // An inventory that leaves `participants` out says nothing about
                // the contact's photo, so only a present list can retire it.
                None if wire.participants.is_some() && borrowed.remove(&wire.id) => {
                    sources.remove(&wire.id);
                }
                None => {}
            }
        }
        self.fetch_missed_avatars();
        let mut chat = map_chat_for(wire, label, own.as_deref());
        chat.backend_origin = Some(self.base_url.clone());
        if chat.last.is_none()
            && let Some(preview) = wire.preview.as_ref().filter(|p| is_empty_preview(p))
            && let Some(real) = self.real_last_message(&wire.id, &preview.id)
        {
            let (body, labelled) = list_line(&real);
            chat.last = Some(Chat::last_preview(&real, body, labelled, own.as_deref()));
        }
        chat
    }

    /// Beeper's chat preview can be a content-free event (a reaction shows
    /// up this way). Show the newest message that has content instead, found
    /// once per placeholder and remembered so refreshes stay cheap.
    fn real_last_message(&self, chat: &str, preview_id: &str) -> Option<BeeperMessage> {
        let key = (chat.to_string(), preview_id.to_string());
        if let Ok(cache) = self.preview_fallbacks.lock()
            && let Some(known) = cache.get(&key)
        {
            return known.clone();
        }
        let page = self.list_messages(chat, None, None).ok()?;
        let found = newest_content_message(page.items);
        if let Ok(mut cache) = self.preview_fallbacks.lock() {
            if cache.len() > 512 {
                cache.clear();
            }
            cache.insert(key, found.clone());
        }
        found
    }

    fn preview_of(&self, chat: &ChatId, items: &[BeeperMessage]) -> Option<Event> {
        let own = items
            .first()
            .and_then(|m| self.own_ids.lock().ok()?.get(&m.account_id).cloned());
        chat_preview_of(chat, items, own.as_deref())
    }

    /// Whether a participant is us: the account's own id, or one that the chat
    /// marks as ours.
    fn is_us(&self, account: &str, chat: &str, participant: &str) -> bool {
        self.own_ids
            .lock()
            .ok()
            .and_then(|ids| ids.get(account).cloned())
            .is_some_and(|own| own == participant)
            || self
                .chat_self_ids
                .lock()
                .ok()
                .and_then(|ids| ids.get(&(account.to_owned(), chat.to_owned())).cloned())
                .is_some_and(|ids| ids.iter().any(|id| id == participant))
    }
    /// `message` for a notification, telling whether it is for us: a mention
    /// under any id we go by in the chat, or of everyone, and a reply to a
    /// message of ours name our account's own id. The conversation keeps its
    /// own copy, as the network sent it.
    fn addressed(&self, chat: &str, mut message: Message, items: &[BeeperMessage]) -> Message {
        let id = crate::model::attachment_part(&message.id).0;
        let Some(wire) = items.iter().find(|wire| wire.id == id) else {
            return message;
        };
        let named = wire.mentions.as_ref().and_then(|ids| ids.as_array());
        let named: Vec<&str> = named
            .into_iter()
            .flatten()
            .filter_map(|id| id.as_str())
            .collect();
        let everyone = named.contains(&"@room");
        let own = self.own_ids.lock().ok();
        let own = own.and_then(|ids| ids.get(&wire.account_id).cloned());
        let us = own.filter(|own| !own.is_empty());
        let mentioned = us.clone().filter(|_| {
            let marked_up = message.mentions.iter().map(|mention| mention.id.as_str());
            named
                .iter()
                .copied()
                .chain(marked_up)
                .any(|id| self.is_us(&wire.account_id, chat, id))
        });
        if everyone {
            message.mentions.push(crate::mentions::everyone_ref());
        }
        message
            .mentions
            .extend(mentioned.map(|id| crate::model::MentionRef {
                user: id.clone(),
                id,
            }));
        if let (Some(quoted), Some(us)) = (&mut message.quoted, us) {
            let known = items.iter().find(|item| item.id == quoted.id);
            let ours = match known {
                Some(original) => original.is_sender,
                // Asked for once: only a message that just came gets here.
                None => self
                    .get_message(chat, &quoted.id)
                    .ok()
                    .and_then(|original| original.is_sender),
            };
            if ours == Some(true) {
                quoted.sender = us;
            }
        }
        message
    }

    fn map_message(&self, wire: &BeeperMessage, chat: &str) -> Message {
        let mut message = map_message(wire, chat);
        for reaction in &mut message.reactions {
            reaction.from_me = self.is_us(&wire.account_id, &message.chat, &reaction.sender);
        }
        message
    }
    fn map_messages(&self, wire: &BeeperMessage, chat: &str) -> Vec<Message> {
        map_messages(wire, chat)
            .into_iter()
            .map(|mut message| {
                for reaction in &mut message.reactions {
                    reaction.from_me =
                        self.is_us(&wire.account_id, &message.chat, &reaction.sender);
                }
                message
            })
            .collect()
    }

    fn list_chats(&self) -> Result<Page<BeeperChat>, String> {
        let mut items = Vec::new();
        let mut cursor: Option<String> = None;
        let mut seen = HashSet::new();
        let mut pages = 0;
        loop {
            pages += 1;
            check_chat_inventory_bounds(items.len(), pages)?;
            let mut query = vec![("limit", CHAT_PAGE_LIMIT.to_string())];
            if let Some(c) = &cursor {
                query.push(("cursor", c.clone()));
                query.push(("direction", "before".into()));
            }
            let page: Page<BeeperChat> = self.get("/v1/chats", &query)?;
            let more = page.has_more;
            let next = page.oldest_cursor.clone();
            check_chat_inventory_bounds(items.len().saturating_add(page.items.len()), pages)?;
            items.extend(page.items);
            if !more {
                break;
            }
            let next = next.ok_or("chat pagination: server omitted oldestCursor")?;
            if !seen.insert(next.clone()) {
                return Err("chat pagination: repeated cursor".into());
            }
            cursor = Some(next);
        }
        let mut ids = HashSet::new();
        items.retain(|c| ids.insert(c.id.clone()));
        Ok(Page {
            items,
            has_more: false,
            oldest_cursor: None,
            newest_cursor: None,
        })
    }

    fn list_messages(
        &self,
        chat: &str,
        cursor: Option<&str>,
        direction: Option<&str>,
    ) -> Result<Page<BeeperMessage>, String> {
        let mut q: Vec<(&str, String)> = Vec::new();
        if let Some(c) = cursor {
            q.push(("cursor", c.to_string()));
        }
        if let Some(d) = direction {
            q.push(("direction", d.to_string()));
        }
        let page: Page<BeeperMessage> =
            self.get(&format!("/v1/chats/{}/messages", encode_segment(chat)), &q)?;
        if page
            .items
            .iter()
            .any(|message| !message.chat_id.is_empty() && message.chat_id != chat)
        {
            return Err(
                "History response did not match the requested conversation; no page was applied"
                    .into(),
            );
        }
        Ok(page)
    }

    fn get_message(&self, chat: &str, id: &str) -> Result<BeeperMessage, String> {
        // A split multi-attachment message's parts share the bridge id.
        let (id, _) = crate::model::attachment_part(id);
        let message: BeeperMessage = self.get(
            &format!(
                "/v1/chats/{}/messages/{}",
                encode_segment(chat),
                encode_segment(id)
            ),
            &[],
        )?;
        if !message.chat_id.is_empty() && message.chat_id != chat {
            return Err("Message response did not match the requested conversation".into());
        }
        Ok(message)
    }

    fn knows_avatar(&self, id: &str) -> bool {
        self.avatar_sources
            .lock()
            .is_ok_and(|sources| sources.contains_key(id))
    }

    /// Remembers that `id` has no picture Beeper named, to fetch it once it is.
    fn avatar_missed(&self, id: &str, full: bool) {
        if let Ok(mut waiting) = self.missed_avatars.lock()
            && waiting.missed.len() < MOST_MISSED_AVATARS
        {
            waiting.missed.insert((id.to_owned(), full));
        }
        // It may have been named since it was looked for.
        if self.knows_avatar(id) {
            self.fetch_missed_avatars();
        }
    }

    /// Fetches the pictures missed earlier that Beeper has named by now.
    fn fetch_missed_avatars(&self) {
        let mut waiting = self
            .missed_avatars
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        if waiting.missed.is_empty() {
            return;
        }
        let found: Vec<(String, bool)> = {
            let Ok(sources) = self.avatar_sources.lock() else {
                return;
            };
            waiting
                .missed
                .iter()
                .filter(|(id, _)| sources.contains_key(id))
                .cloned()
                .collect()
        };
        for wanted in found {
            waiting.missed.remove(&wanted);
            if let Some(queue) = &waiting.queue {
                let _ = queue.send(wanted);
            }
        }
    }

    fn download_avatar(&self, id: &str, dirs: &AccountDirs) -> Result<std::path::PathBuf, String> {
        let source = self
            .avatar_sources
            .lock()
            .map_err(|_| "Avatar identity lock unavailable")?
            .get(id)
            .cloned()
            .ok_or("No avatar supplied")?;
        let source = avatar_source(&source)?;
        let budget = cache_budget(dirs);
        let limit = (2 * 1024 * 1024u64).min(budget);
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        (&self.base_url, id, &source).hash(&mut hasher);
        let directory = dirs.media_cache_dir();
        std::fs::create_dir_all(&directory).map_err(|_| "Avatar cache unavailable")?;
        let path = directory.join(format!("beeper-avatar-{:016x}.png", hasher.finish()));
        if std::fs::symlink_metadata(&path).is_ok_and(|m| !m.file_type().is_file()) {
            return Err("Avatar cache must be a regular file".into());
        }
        if path.is_file() {
            return Ok(path);
        }
        let mut response = self
            .http()
            .get(format!("{}/v1/assets/serve", self.base_url))
            .query(&[("url", source)])
            .send()
            .map_err(|_| "Avatar request failed")?;
        if !response.status().is_success() {
            return Err("Avatar unavailable from Beeper asset service".into());
        }
        if response.content_length().is_some_and(|n| n > limit) {
            return Err("Avatar exceeds 2 MiB limit".into());
        }
        let mut bytes = Vec::new();
        (&mut response)
            .take(limit + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| "Avatar transfer failed")?;
        if bytes.len() as u64 > limit {
            return Err("Avatar exceeds cache/transfer limit".into());
        }
        let reader = image::ImageReader::new(std::io::Cursor::new(&bytes))
            .with_guessed_format()
            .map_err(|_| "Avatar format unavailable")?;
        let format = reader.format().ok_or("Unknown avatar format")?;
        if !matches!(
            format,
            image::ImageFormat::Png | image::ImageFormat::Jpeg | image::ImageFormat::WebP
        ) {
            return Err("Avatar must be PNG, JPEG or WebP".into());
        }
        let (width, height) = reader
            .into_dimensions()
            .map_err(|_| "Avatar dimensions unavailable")?;
        if width == 0 || height == 0 || u64::from(width) * u64::from(height) > 4_000_000 {
            return Err("Avatar exceeds 4 megapixel limit".into());
        }
        let decoded =
            crate::decode_guard::guarded(|| image::load_from_memory_with_format(&bytes, format))
                .and_then(Result::ok)
                .ok_or("Avatar decode failed")?
                .thumbnail(512, 512);
        let mut normalized = std::io::Cursor::new(Vec::new());
        decoded
            .write_to(&mut normalized, image::ImageFormat::Png)
            .map_err(|_| "Avatar conversion failed")?;
        let bytes = normalized.into_inner();
        if bytes.len() as u64 > limit {
            return Err("Converted avatar exceeds cache limit".into());
        }
        self.cache
            .trim(dirs, budget.saturating_sub(bytes.len() as u64))
            .map_err(|_| "Avatar cache budget unavailable")?;
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut output = options
            .open(&path)
            .map_err(|_| "Avatar cache write refused")?;
        if output.write_all(&bytes).is_err() {
            let _ = std::fs::remove_file(&path);
            return Err("Avatar cache write failed".into());
        }
        Ok(path)
    }

    #[cfg(test)]
    fn download_media(
        &self,
        chat: &str,
        message: &str,
        dirs: &AccountDirs,
        manual: bool,
    ) -> Result<std::path::PathBuf, String> {
        self.download_media_at(chat, message, 0, dirs, manual, u64::MAX)
            .map_err(|error| match error {
                DownloadError::Other(error) => error,
                error => error.text(crate::i18n::Locale::English),
            })
    }

    /// Fetches one attachment into the media cache, or finds it there. Refuses
    /// a file larger than `most` as it does one over the user's limits.
    fn download_media_at(
        &self,
        chat: &str,
        message: &str,
        index: usize,
        dirs: &AccountDirs,
        manual: bool,
        most: u64,
    ) -> Result<std::path::PathBuf, DownloadError> {
        let budget = cache_budget(dirs);
        let over = download_limit(manual, budget);
        let m: BeeperMessage = self.get_message(chat, message)?;
        let of_link = index == crate::model::LINK_PICTURE;
        let link_picture = of_link
            .then(|| supplied_link_card(&m, &body_of(&m).0))
            .flatten()
            .and_then(|(_, link)| link_attachment(link));
        let attachment = if of_link {
            link_picture.as_ref()
        } else {
            m.attachments.get(index)
        };
        let attachment = attachment.ok_or(DownloadError::Gone)?;
        if attachment
            .size
            .as_ref()
            .is_some_and(|size| u64::from(size.width) * u64::from(size.height) > 16_000_000)
        {
            return Err(DownloadError::TooManyPixels);
        }
        let source = attachment
            .id
            .as_deref()
            .or(attachment.src_url.as_deref())
            .ok_or("Attachment has no media URL")?;
        if !["mxc://", "localmxc://", "file://"]
            .iter()
            .any(|prefix| source.starts_with(prefix))
        {
            return Err(
                "Unsupported media source scheme; only Beeper media URLs are served".into(),
            );
        }
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        (chat, message, source).hash(&mut hasher);
        let directory = dirs.media_cache_dir();
        let stem = directory.join(format!("beeper-{:016x}", hasher.finish()));
        let extension = media_extension(
            attachment.mime_type.as_deref(),
            attachment.file_name.as_deref(),
            None,
            &[],
        );
        let cached = || cached_media(&stem, extension, over.bytes());
        if let Some(path) = cached()? {
            return Ok(path);
        }
        let mut limit = over.bytes().min(most);
        if of_link {
            limit = limit.min(LINK_PICTURE_BYTES);
        }
        let too_large = |size| DownloadError::TooLarge { size, limit: over };
        if attachment.file_size > limit {
            return Err(too_large(Some(attachment.file_size)));
        }
        let temporary = stem.with_extension("part");
        let claim = self.cache.claim(&temporary);
        // The same file may have been on its way until now.
        if let Some(path) = cached()? {
            return Ok(path);
        }
        // Always fetch through the authenticated API. Never send its token to an attachment host.
        let fetch = || {
            let response = self
                .http()
                .get(format!("{}/v1/assets/serve", self.base_url))
                .query(&[("url", source)])
                .send()
                .map_err(|_| "Media request failed")?;
            if !response.status().is_success() {
                return Err(format!("Media server returned {}", response.status()).into());
            }
            match response.content_length() {
                Some(size) if size > limit => Err(too_large(Some(size))),
                _ => Ok(response),
            }
        };
        let not_saved = |error: std::io::Error| {
            log::warn!("a download was not saved: {error}");
            DownloadError::NotSaved
        };
        let mut response = fetch()?;
        // Room for the whole file, when its size is told. An answer that was
        // left waiting for room may have timed out.
        while let Some(size) = response.content_length()
            && claim.reserve(dirs, budget, size).map_err(not_saved)?
        {
            response = fetch()?;
        }
        let mut head = Vec::with_capacity(64);
        let mut extension = extension;
        if extension == "bin" {
            // Telegram often sends no usable type. Read the content type and the
            // first bytes before choosing the name so the file opens normally.
            let header = response
                .headers()
                .get(reqwest::header::CONTENT_TYPE)
                .and_then(|value| value.to_str().ok())
                .map(str::to_owned);
            (&mut response)
                .take(64)
                .read_to_end(&mut head)
                .map_err(|_| "Media transfer failed")?;
            extension = media_extension(
                attachment.mime_type.as_deref(),
                attachment.file_name.as_deref(),
                header.as_deref(),
                &head,
            );
        }
        if of_link && !["png", "jpg", "webp"].contains(&extension) {
            return Err("The picture of a link is not a photo".into());
        }
        std::fs::create_dir_all(&directory).map_err(not_saved)?;
        let path = stem.with_extension(extension);
        if std::fs::symlink_metadata(&temporary).is_ok_and(|m| m.file_type().is_symlink()) {
            return Err("Temporary cache entry must not be a symlink".into());
        }
        let result = (|| {
            let mut options = std::fs::OpenOptions::new();
            // A stale partial is disposable; remove it rather than following
            // an attacker-controlled existing file or symlink.
            if temporary.exists() {
                std::fs::remove_file(&temporary).map_err(not_saved)?;
            }
            options.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(0o600);
            }
            let mut output = options.open(&temporary).map_err(not_saved)?;
            let mut copied = 0u64;
            let mut chunk = [0u8; 64 * 1024];
            let mut pending = head;
            loop {
                if pending.is_empty() {
                    let count = response
                        .read(&mut chunk)
                        .map_err(|_| "Media transfer failed")?;
                    if count == 0 {
                        break;
                    }
                    pending.extend_from_slice(&chunk[..count]);
                }
                copied += pending.len() as u64;
                if copied > limit {
                    return Err(too_large(None));
                }
                // Already there, unless nobody told the size: then only the
                // next bytes are reserved, not the most the file may have.
                claim.reserve(dirs, budget, copied).map_err(not_saved)?;
                output.write_all(&pending).map_err(not_saved)?;
                pending.clear();
            }
            output.flush().map_err(not_saved)?;
            crate::safety::mark_written(&temporary);
            claim.finish(&path).map_err(not_saved)?;
            Ok(path)
        })();
        if result.is_err() {
            let _ = std::fs::remove_file(&temporary);
        }
        result
    }

    fn plan_forwards(
        &self,
        items: Vec<crate::composed_forward::Item>,
    ) -> Vec<crate::composed_forward::Item> {
        use crate::composed_forward::State;
        let mut expanded = Vec::new();
        for mut item in items {
            if item.origin != self.base_url {
                item.state = State::FailedBeforeSend(
                    "Source belongs to another server; nothing submitted".into(),
                );
                expanded.push(item);
                continue;
            }
            if item.planned {
                expanded.push(item);
                continue;
            }
            // A split multi-attachment message's parts share the bridge id:
            // identity validates against it, while the chosen part's index
            // selects its own attachment rather than the whole set.
            let (wire, named_part) = crate::model::attachment_part(&item.source_message);
            item.source_message = wire.to_owned();
            let selected = item
                .attachment
                .or_else(|| (named_part > 0).then_some(named_part));
            // Record the chosen part before any fallible step: a failed plan
            // is retryable, and a retry must never widen one selected
            // attachment into the message's whole set.
            if item.attachment.is_none() {
                item.attachment = selected;
            }
            match self.get_message(&item.source_chat, &item.source_message) {
                Ok(message) if !message.attachments.is_empty() => {
                    if let Some(selected) = selected {
                        if selected >= message.attachments.len() {
                            item.state = State::FailedBeforeSend(
                                "The selected attachment is no longer available".into(),
                            );
                            expanded.push(item);
                            continue;
                        }
                        item.attachment = Some(selected);
                        item.planned = true;
                        expanded.push(item);
                        continue;
                    }
                    for attachment in 0..message.attachments.len() {
                        let mut copy = item.clone();
                        copy.attachment = Some(attachment);
                        copy.planned = true;
                        if attachment > 0 {
                            copy.text = item.text.lines().next().unwrap_or("").to_owned();
                        }
                        expanded.push(copy);
                    }
                }
                Ok(message) => {
                    if !forwardable_text(&message) {
                        item.state = State::FailedBeforeSend(
                            "This source type has no supported text or attachment to forward"
                                .into(),
                        );
                    }
                    item.planned = true;
                    expanded.push(item);
                }
                Err(error) => {
                    let mut copy = item;
                    copy.state = State::FailedBeforeSend(error);
                    expanded.push(copy);
                }
            }
        }
        expanded
    }

    /// Only failures before the message POST are safely retryable. Once that
    /// POST begins, even a malformed response must not invite a duplicate send.
    fn send_forward(
        &self,
        item: &crate::composed_forward::Item,
        dirs: &AccountDirs,
        cancel: &std::sync::atomic::AtomicBool,
    ) -> Result<SendAccepted, crate::composed_forward::State> {
        use crate::composed_forward::State;
        let prepare = || -> Result<serde_json::Value, String> {
            if item.origin != self.base_url {
                return Err("Source belongs to another server; nothing submitted".into());
            }
            if self.read_only || upload_stopped(Some(cancel)) {
                return Err("Forward was not submitted: read-only or session closed".into());
            }
            let source = self.get_chat(&item.source_chat)?;
            let destination = self.get_chat(&item.destination)?;
            if source.account_id != item.source_account
                || destination.account_id != item.destination_account
                || destination.id != item.destination
                || source.id != item.source_chat
                || destination.is_read_only
            {
                return Err(
                    "Source or destination identity changed; forward was not submitted".into(),
                );
            }
            let message = self.get_message(&item.source_chat, &item.source_message)?;
            if message.is_hidden
                || message.is_deleted
                || message.id != item.source_message
                || message.chat_id != item.source_chat
                || message.account_id != item.source_account
            {
                return Err("Source message is no longer available; nothing submitted".into());
            }
            if item.attachment.is_none()
                && (!forwardable_text(&message) || item.text.lines().count() < 2)
            {
                return Err("This message has no supported text or attachment to forward".into());
            }
            let mut payload = serde_json::json!({"text": item.text});
            if let Some(index) = item.attachment {
                let path = self
                    .download_media_at(
                        &item.source_chat,
                        &item.source_message,
                        index,
                        dirs,
                        true,
                        u64::MAX,
                    )
                    .map_err(|error| error.text(crate::i18n::Locale::English))?;
                let bytes = read_attachment_bounded(&path, LARGEST_UPLOAD)?;
                let filename = message
                    .attachments
                    .get(index)
                    .and_then(|a| a.file_name.as_deref())
                    .filter(|name| !name.is_empty())
                    .unwrap_or("attachment");
                let response = self
                    .upload_asset(bytes, filename, None)
                    .map_err(|_| "Asset upload failed; message was not submitted")?;
                if !response.status().is_success() {
                    return Err(format!(
                        "Asset upload returned {}; message was not submitted",
                        response.status()
                    ));
                }
                let uploaded: serde_json::Value =
                    serde_json::from_str(&bounded_json_body(response)?)
                        .map_err(|_| "Asset upload response invalid; message was not submitted")?;
                if uploaded
                    .get("error")
                    .and_then(|error| error.as_str())
                    .is_some_and(|error| !error.is_empty())
                {
                    return Err("Asset upload was rejected; message was not submitted".into());
                }
                let id = uploaded
                    .get("uploadID")
                    .and_then(|id| id.as_str())
                    .ok_or("Asset upload ID missing; message was not submitted")?;
                payload["attachment"] = serde_json::json!({"uploadID": id, "fileName": filename});
            }
            if upload_stopped(Some(cancel)) {
                return Err("Session closed; message was not submitted".into());
            }
            Ok(payload)
        };
        let payload = prepare().map_err(State::FailedBeforeSend)?;
        let _changing = Changing(self);
        let response = self
            .http()
            .post(format!(
                "{}/v1/chats/{}/messages",
                self.base_url,
                encode_segment(&item.destination)
            ))
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .body(payload.to_string())
            .send()
            .map_err(|_| {
                State::Uncertain(
                    "Send outcome unknown; check destination history before retrying".into(),
                )
            })?;
        if !response.status().is_success() {
            return Err(State::Uncertain(safe_send_error(response)));
        }
        let body = bounded_json_body(response).map_err(State::Uncertain)?;
        let accepted: SendAccepted = serde_json::from_str(&body).map_err(|_| {
            State::Uncertain(
                "Send response unreadable; check destination history before retrying".into(),
            )
        })?;
        if accepted.pending_id.is_empty() || accepted.chat != item.destination {
            return Err(State::Uncertain(
                "Unexpected send identity; check destination history before retrying".into(),
            ));
        }
        Ok(accepted)
    }

    fn send_text(
        &self,
        chat: &str,
        text: &str,
        reply: Option<&str>,
        mentions: &[crate::model::MentionRef],
    ) -> Result<SendAccepted, String> {
        if self.read_only {
            return Err("Beeper read-only mode: no changes were sent".into());
        }
        let text = crate::mentions::with_links(text, mentions);
        let mut payload = serde_json::json!({"text":text});
        if let Some(reply) = reply {
            payload["replyToMessageID"] = crate::model::attachment_part(reply).0.into();
        }
        let _changing = Changing(self);
        let response = self
            .http()
            .post(format!(
                "{}/v1/chats/{}/messages",
                self.base_url,
                encode_segment(chat)
            ))
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .body(payload.to_string())
            .send()
            .map_err(|_| "Send request outcome unknown; check history before retrying")?;
        if !response.status().is_success() {
            return Err(safe_send_error(response));
        }
        let body = bounded_json_body(response)
            .map_err(|e| format!("{e}; send outcome unknown, check history before retrying"))?;
        serde_json::from_str(&body).map_err(|_| {
            "Send accepted but response could not be read; check history before retrying".into()
        })
    }

    #[cfg(test)]
    fn send_file(
        &self,
        chat: &str,
        path: &std::path::Path,
        documents: bool,
        caption: Option<&str>,
    ) -> Result<SendAccepted, String> {
        let kind = if documents {
            Attachment::Document
        } else {
            Attachment::Auto
        };
        self.send_attachment(chat, path, kind, caption, None, None)
    }

    #[cfg(test)]
    fn send_file_cancellable(
        &self,
        chat: &str,
        path: &std::path::Path,
        documents: bool,
        caption: Option<&str>,
        cancel: Option<&std::sync::atomic::AtomicBool>,
    ) -> Result<SendAccepted, String> {
        let kind = if documents {
            Attachment::Document
        } else {
            Attachment::Auto
        };
        self.send_attachment(chat, path, kind, caption, None, cancel)
    }

    fn send_attachment(
        &self,
        chat: &str,
        path: &std::path::Path,
        kind: Attachment,
        caption: Option<&str>,
        reply: Option<&str>,
        cancel: Option<&std::sync::atomic::AtomicBool>,
    ) -> Result<SendAccepted, String> {
        self.send_attachment_tracked(chat, path, kind, caption, reply, &[], cancel, None, None)
    }

    /// Uploads a file and returns the server's response.
    ///
    /// The file goes up as multipart form data with its raw bytes. The base64
    /// JSON endpoint inflates a file by a third and Beeper Server answers 413
    /// above roughly 10 MB of JSON, while multipart takes files up to 500 MB.
    /// A server too old to have the multipart endpoint answers 404 or 405;
    /// only then is the base64 JSON endpoint tried.
    fn upload_asset(
        &self,
        bytes: Vec<u8>,
        filename: &str,
        mime: Option<&str>,
    ) -> Result<reqwest::blocking::Response, reqwest::Error> {
        let (boundary, body) = multipart_upload_body(&bytes, filename, mime);
        let response = self
            .http()
            .post(format!("{}/v1/assets/upload", self.base_url))
            .header(
                reqwest::header::CONTENT_TYPE,
                format!("multipart/form-data; boundary={boundary}"),
            )
            .body(body)
            .send()?;
        if !matches!(response.status().as_u16(), 404 | 405) {
            return Ok(response);
        }
        use base64::Engine;
        let mut json = serde_json::json!({
            "content": base64::engine::general_purpose::STANDARD.encode(bytes),
            "fileName": filename,
        });
        if let Some(mime) = mime {
            json["mimeType"] = mime.into();
        }
        self.http()
            .post(format!("{}/v1/assets/upload/base64", self.base_url))
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .body(json.to_string())
            .send()
    }

    #[allow(clippy::too_many_arguments)]
    fn send_attachment_tracked(
        &self,
        chat: &str,
        path: &std::path::Path,
        kind: Attachment,
        caption: Option<&str>,
        reply: Option<&str>,
        mentions: &[crate::model::MentionRef],
        cancel: Option<&std::sync::atomic::AtomicBool>,
        post_started: Option<&std::sync::atomic::AtomicBool>,
        expected: Option<&crate::merged::Member>,
    ) -> Result<SendAccepted, String> {
        if upload_stopped(cancel) {
            return Err("Upload worker stopped; message was not submitted".into());
        }
        if self.read_only {
            return Err("Beeper read-only mode: no changes were sent".into());
        }
        // Read the opened file through a bound, including if it grows during
        // reading. Checking its earlier path metadata does not bound allocation.
        let bytes = read_attachment_bounded(path, LARGEST_UPLOAD)?;
        let filename = upload_name(path, &kind);
        let filename = filename.as_str();
        // Our recorded clips are known Ogg/Opus, not arbitrary Ogg audio.
        // WhatsApp voice capabilities distinguish this from generic audio/ogg.
        let mime = matches!(kind, Attachment::Voice(_)).then_some("audio/ogg; codecs=opus");
        if upload_stopped(cancel) {
            return Err("Upload worker stopped; message was not submitted".into());
        }
        let response = self
            .upload_asset(bytes, filename, mime)
            .map_err(|_| "Attachment upload failed; message was not submitted")?;
        if !response.status().is_success() {
            return Err(format!(
                "Attachment upload returned {}; message was not submitted",
                response.status()
            ));
        }
        let upload: serde_json::Value = serde_json::from_str(
            &bounded_json_body(response)
                .map_err(|e| format!("{e}; attachment message was not submitted"))?,
        )
        .map_err(|_| "Upload response invalid; attachment message was not submitted")?;
        if upload
            .get("error")
            .and_then(|e| e.as_str())
            .is_some_and(|e| !e.is_empty())
        {
            return Err("Asset upload rejected; message was not submitted".into());
        }
        let id = upload
            .get("uploadID")
            .and_then(|s| s.as_str())
            .ok_or("Upload did not return an ID; message was not submitted")?;
        if upload_stopped(cancel) {
            return Err(
                "Upload worker stopped after asset upload; message was not submitted".into(),
            );
        }
        let mut attachment = serde_json::json!({"uploadID": id, "fileName": filename});
        match kind {
            Attachment::Auto => {}
            Attachment::Document => attachment["type"] = "file".into(),
            Attachment::Gif => attachment["type"] = "gif".into(),
            Attachment::Sticker => attachment["type"] = "sticker".into(),
            Attachment::Voice(seconds) => {
                attachment["type"] = "voice-note".into();
                attachment["mimeType"] = "audio/ogg; codecs=opus".into();
                attachment["duration"] = seconds.into();
            }
        }
        // The contract's text is an optional string: with no caption the
        // field goes away. An explicit null is not a string, and Beeper
        // answers the message send with 400 Bad Request.
        let mut message = serde_json::json!({ "attachment": attachment });
        if let Some(caption) = caption {
            message["text"] = crate::mentions::with_links(caption, mentions).into();
        }
        if let Some(reply) = reply {
            message["replyToMessageID"] = crate::model::attachment_part(reply).0.into();
        }
        if let Some(expected) = expected {
            let current = self.get_chat(chat)?;
            if current.id != expected.chat
                || current.account_id != expected.account
                || current.is_read_only
            {
                return Err("Destination changed before submission; nothing submitted".into());
            }
            if upload_stopped(cancel) {
                return Err("Session closed; nothing submitted".into());
            }
        }
        if let Some(started) = post_started {
            started.store(true, std::sync::atomic::Ordering::Release);
        }
        let _changing = Changing(self);
        let response = self
            .http()
            .post(format!(
                "{}/v1/chats/{}/messages",
                self.base_url,
                encode_segment(chat)
            ))
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .body(message.to_string())
            .send()
            .map_err(|_| "Attachment send outcome unknown; check history before retrying")?;
        if !response.status().is_success() {
            // Same whitelisted-hint error as text sends: a validation 400
            // names the rejected field without echoing message content.
            return Err(safe_send_error(response));
        }
        serde_json::from_str(&bounded_json_body(response).map_err(|e| {
            format!("{e}; attachment send outcome unknown, check history before retrying")
        })?)
        .map_err(|_| "Attachment confirmation invalid; check history before retrying".into())
    }

    fn send_pending_media(
        &self,
        job: &crate::pending_media::Job,
        cancel: &std::sync::atomic::AtomicBool,
    ) -> Result<SendAccepted, crate::pending_media::State> {
        use crate::pending_media::{Payload, State};
        let prepare = || -> Result<(), String> {
            if job.member.origin != self.base_url || self.read_only || upload_stopped(Some(cancel))
            {
                return Err("Destination unavailable or session closed; nothing submitted".into());
            }
            let chat = self.get_chat(&job.member.chat)?;
            if chat.id != job.member.chat
                || chat.account_id != job.member.account
                || chat.is_read_only
            {
                return Err(
                    "Destination identity changed or is read-only; nothing submitted".into(),
                );
            }
            if job
                .quoting
                .as_ref()
                .is_some_and(|q| q.source_chat(&job.member.chat) != job.member.chat)
            {
                return Err("Cross-chat quote unsupported; nothing submitted".into());
            }
            Ok(())
        };
        prepare().map_err(State::NotSubmitted)?;
        if let Payload::Text(text) = &job.payload {
            if upload_stopped(Some(cancel)) {
                return Err(State::NotSubmitted(
                    "Session closed; nothing submitted".into(),
                ));
            }
            let mut accepted = self
                .send_text(&job.member.chat, text, None, &[])
                .map_err(State::Unknown)?;
            if (accepted.chat.is_empty() || accepted.chat == job.member.chat)
                && !accepted.pending_id.is_empty()
            {
                accepted.chat = job.member.chat.clone();
                return Ok(accepted);
            }
            return Err(State::Unknown(
                "Unexpected acceptance identity; check chat history".into(),
            ));
        }
        let temporary;
        let (path, kind) = match &job.payload {
            Payload::Text(_) => unreachable!("handled before media upload"),
            Payload::File { path, document } => (
                path.as_path(),
                if *document {
                    Attachment::Document
                } else {
                    Attachment::Auto
                },
            ),
            Payload::Picture {
                width,
                height,
                rgba,
            } => {
                temporary =
                    encode_pasted_image(*width, *height, rgba).map_err(State::NotSubmitted)?;
                (temporary.as_path(), Attachment::Auto)
            }
        };
        let started = std::sync::atomic::AtomicBool::new(false);
        let result = self.send_attachment_tracked(
            &job.member.chat,
            path,
            kind,
            job.caption.as_deref(),
            job.quoting.as_ref().map(|q| q.id.as_str()),
            &job.mentions,
            Some(cancel),
            Some(&started),
            Some(&job.member),
        );
        // The job retains pasted pixels for safe retry; never remove user files.
        if matches!(job.payload, Payload::Picture { .. }) {
            discard_temp_upload(path);
        }
        match result {
            Ok(mut accepted)
                if (accepted.chat.is_empty() || accepted.chat == job.member.chat)
                    && !accepted.pending_id.is_empty() =>
            {
                accepted.chat = job.member.chat.clone();
                Ok(accepted)
            }
            Ok(_) => Err(State::Unknown(
                "Unexpected acceptance identity; check chat history".into(),
            )),
            Err(error) if started.load(std::sync::atomic::Ordering::Acquire) => {
                Err(State::Unknown(error))
            }
            Err(error) => Err(State::NotSubmitted(error)),
        }
    }

    fn mark_read(&self, chat: &str) -> Result<(), String> {
        self.post(
            &format!("/v1/chats/{}/read", encode_segment(chat)),
            serde_json::json!({}),
        )
    }

    fn mark_unread(&self, chat: &str) -> Result<(), String> {
        self.post(
            &format!("/v1/chats/{}/unread", encode_segment(chat)),
            serde_json::json!({}),
        )
    }

    fn typing(&self, chat: &str, composing: bool) -> Result<(), String> {
        self.signal(
            &format!("/v1/chats/{}/typing", encode_segment(chat)),
            serde_json::json!({ "state": if composing { "typing" } else { "paused" } }),
        )
    }
}

// ---------- Mapping: Beeper -> solmu model ----------

fn unix(ts: &Option<String>) -> i64 {
    ts.as_deref()
        .and_then(|s| jiff::Timestamp::from_str(s).ok())
        .map(|t| t.as_second())
        .unwrap_or(0)
}

/// The picture a direct chat should show when the chat has none of its own:
/// the other participant's. Groups never borrow a member's picture, and a
/// direct chat with several other candidates is left alone.
fn direct_chat_avatar<'a>(wire: &'a BeeperChat, own: Option<&str>) -> Option<&'a str> {
    if wire.chat_type != "single" || wire.image_url.as_deref().is_some_and(|u| !u.is_empty()) {
        return None;
    }
    let mut others = wire
        .participants
        .as_ref()?
        .items
        .iter()
        .filter(|user| Some(user.id.as_str()) != own && user.is_self != Some(true));
    let other = others.next()?;
    if others.next().is_some() {
        return None;
    }
    other.image_url.as_deref().filter(|url| !url.is_empty())
}

/// The most pictures waited for.
const MOST_MISSED_AVATARS: usize = 4096;

/// Pictures the window asked for before Beeper had named one: a chat shown at
/// start is drawn before the list that says who is in it. They are fetched as
/// soon as it does, not at the window's next look a quarter of an hour later.
#[derive(Default)]
struct MissedAvatars {
    /// The worker that fetches pictures, while it runs.
    queue: Option<std::sync::mpsc::Sender<(String, bool)>>,
    missed: HashSet<(String, bool)>,
}

/// Lets the picture worker end with the session: it waits for as long as
/// anything can still send it work.
struct AvatarsUntilDropped(std::sync::Arc<std::sync::Mutex<MissedAvatars>>);

impl Drop for AvatarsUntilDropped {
    fn drop(&mut self) {
        let mut waiting = self.0.lock().unwrap_or_else(|p| p.into_inner());
        waiting.queue = None;
        waiting.missed.clear();
    }
}

// Source hints are disposable, not an unlimited participant directory.
fn remember_avatar(sources: &mut HashMap<String, String>, id: &str, url: &str) {
    if id.len() > 4096 || url.len() > 16384 {
        return;
    }
    if sources.len() >= 4096
        && !sources.contains_key(id)
        && let Some(key) = sources.keys().next().cloned()
    {
        sources.remove(&key);
    }
    sources.insert(id.to_owned(), url.to_owned());
}
fn avatar_source(raw: &str) -> Result<String, String> {
    if ["mxc://", "localmxc://", "file://"]
        .iter()
        .any(|p| raw.starts_with(p))
    {
        return Ok(raw.to_owned());
    }
    if std::path::Path::new(raw).is_absolute() {
        return reqwest::Url::from_file_path(raw)
            .map(|u| u.to_string())
            .map_err(|_| "Invalid local avatar path".into());
    }
    // Never forward a Beeper bearer token to an avatar host, fetch an arbitrary
    // HTTP URL, interpret data/SVG markup, or read server paths on this client.
    Err("Avatar source not supported by Beeper asset service".into())
}

fn opaque_identity(value: &str) -> bool {
    let value = value.trim();
    value.starts_with('@') && value.contains(':')
}

fn readable_name(value: &Option<String>) -> Option<String> {
    value
        .as_ref()
        .filter(|v| !v.trim().is_empty() && !opaque_identity(v))
        .cloned()
}

/// Mention links in a rich body, as (id, label) pairs the mapper records:
/// the bridge marks a mention up as a matrix.to anchor whose text is the
/// person's name. Labels carry the same basic entity decoding the text gets.
fn rich_text_mentions(raw: &str) -> Vec<crate::model::MentionRef> {
    const MARK: &str = "https://matrix.to/#/@";
    let mut mentions = Vec::new();
    let mut rest = raw;
    while let Some(start) = rest.find(MARK) {
        let after = &rest[start + MARK.len()..];
        let Some(id_end) = after.find(['"', '\'']) else {
            break;
        };
        let id = format!("@{}", &after[..id_end]);
        let Some(label_start) = after[id_end..]
            .find('>')
            .map(|i| start + MARK.len() + id_end + i + 1)
        else {
            break;
        };
        let Some(label_end) = rest[label_start..].find("</a>").map(|i| label_start + i) else {
            break;
        };
        let label = decode_entities(plain_rich_text(&rest[label_start..label_end]).trim());
        if !label.is_empty()
            && !mentions
                .iter()
                .any(|m: &crate::model::MentionRef| m.id == id)
        {
            mentions.push(crate::model::MentionRef { user: label, id });
        }
        rest = &rest[label_end + 4..];
    }
    mentions
}

/// Conservative rich-text fallback. Never executes markup, loads assets or
/// interprets CSS. Only an explicitly HTML-looking body is converted; ordinary
/// angle-bracket text is left alone. Unknown entities remain literal.
fn html_attribute<'a>(tag: &'a str, wanted: &str) -> Option<&'a str> {
    let mut attrs = tag
        .split_once(char::is_whitespace)
        .map(|(_, attrs)| attrs)
        .unwrap_or("")
        .trim();
    while !attrs.is_empty() {
        let key_end = attrs
            .find(|c: char| c.is_whitespace() || c == '=')
            .unwrap_or(attrs.len());
        let key = &attrs[..key_end];
        attrs = attrs[key_end..].trim_start();
        if !attrs.starts_with('=') {
            if key.eq_ignore_ascii_case(wanted) {
                return Some("");
            }
            if key_end == 0 {
                attrs = &attrs[1..];
            }
            continue;
        }
        attrs = attrs[1..].trim_start();
        let (value, remaining) =
            if let Some(q) = attrs.chars().next().filter(|ch| *ch == '\'' || *ch == '"') {
                let tail = &attrs[q.len_utf8()..];
                let end = tail.find(q)?;
                (&tail[..end], &tail[end + q.len_utf8()..])
            } else {
                let end = attrs.find(char::is_whitespace).unwrap_or(attrs.len());
                (&attrs[..end], &attrs[end..])
            };
        attrs = remaining.trim_start();
        if key.eq_ignore_ascii_case(wanted) {
            return Some(value);
        }
    }
    None
}

fn safe_html_href(tag: &str) -> Option<String> {
    let value = html_attribute(tag, "href")?.replace("&amp;", "&");
    let url = reqwest::Url::parse(&value).ok()?;
    (matches!(url.scheme(), "https" | "http" | "mailto")
        && url.username().is_empty()
        && url.password().is_none())
    .then_some(value)
}

fn html_list_number(tag: &str, attribute: &str) -> Option<i64> {
    decode_entities(html_attribute(tag, attribute)?)
        .trim()
        .parse()
        .ok()
}

/// The HTML entity decoding both halves of mention handling share, so the
/// body's @token and the mention's label always agree, HTML-looking or not.
fn decode_entities(text: &str) -> String {
    let mut decoded = String::new();
    let mut rest = text;
    while let Some(start) = rest.find('&') {
        decoded.push_str(&rest[..start]);
        rest = &rest[start..];
        if let Some(end) = rest.find(';').filter(|n| *n <= 16) {
            let entity = &rest[1..end];
            let replacement = match entity {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" | "#39" => Some('\''),
                "nbsp" => Some(' '),
                _ => entity
                    .strip_prefix("#x")
                    .or_else(|| entity.strip_prefix("#X"))
                    .and_then(|n| u32::from_str_radix(n, 16).ok())
                    .or_else(|| entity.strip_prefix('#').and_then(|n| n.parse().ok()))
                    .and_then(char::from_u32),
            };
            if let Some(ch) = replacement {
                decoded.push(ch);
                rest = &rest[end + 1..];
                continue;
            }
        }
        decoded.push('&');
        rest = &rest[1..];
    }
    decoded.push_str(rest);
    decoded
}

// Preserve only explicit language metadata. A first code line named zsh
// is still code, not evidence of a language label.
fn html_code_language(tag: &str) -> Option<String> {
    let language = html_attribute(tag, "data-language").or_else(|| {
        html_attribute(tag, "class")?
            .split_whitespace()
            .find_map(|class| class.strip_prefix("language-"))
    })?;
    let language = decode_entities(language);
    (!language.is_empty()
        && language
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '+' | '#' | '.')))
    .then_some(language)
}

pub(crate) fn plain_rich_text(raw: &str) -> String {
    let lower = raw.to_ascii_lowercase();
    let known = [
        "p",
        "div",
        "br",
        "html",
        "span",
        "a",
        "strong",
        "b",
        "ul",
        "ol",
        "li",
        "blockquote",
        "script",
        "style",
        "iframe",
        "object",
        "em",
        "i",
        "img",
        "h1",
        "h2",
        "h3",
        "tr",
        "table",
        "thead",
        "tbody",
        "tfoot",
        "th",
        "td",
        "h4",
        "h5",
        "h6",
        "del",
        "s",
        "strike",
        "code",
        "pre",
    ];
    let looks_html = lower.match_indices('<').any(|(start, _)| {
        let tail = lower[start + 1..].trim_start_matches('/');
        known.iter().any(|name| {
            tail.strip_prefix(name).is_some_and(|rest| {
                rest.starts_with('>')
                    || rest.starts_with('/')
                    || rest.starts_with(char::is_whitespace)
            })
        })
    });
    if !looks_html {
        // The API's contract for this field is rich text, not raw user
        // input: developers.beeper.com documents `text` as the "Rich-text
        // message body", and sending converts plain text and Markdown into
        // the same normalized form. The 2026-11-03 live probe (#136) showed
        // the escaping on the wire: the reported Dropbox link's separator
        // arrived as hex 26 61 6d 70 3b ("&amp;"), with zero bare ampersands
        // in the whole text; the reported WhatsApp quotes arrived as &quot;.
        // So entities are the transport encoding of this field and decode
        // one level: text the sender typed literally arrived double-escaped
        // ("&amp;quot;") and survives one level as the literal. A bridge
        // violating the contract with raw, unescaped text containing
        // entity-looking literals would misdecode - the accepted residual
        // risk #136 documented, now for the whole field.
        return decode_entities(raw);
    }
    let mut out = String::new();
    let mut rest = raw;
    let mut blocked: Option<String> = None;
    let mut link: Option<String> = None;
    let mut link_label: Option<usize> = None;
    // Semantic styles survive as the WhatsApp-style markup the renderer
    // already parses: markers are emitted where the tags sit, so properly
    // nested HTML styles correctly, and overlapping tags style by their
    // spans. Raw HTML is never emitted.
    let mut in_pre = false;
    let mut quote_depth: usize = 0;
    let mut lists: Vec<(bool, i64, bool)> = Vec::new();
    let mut table_cell = false;
    // Styles covering the current text position, oldest first. Markers
    // materialize lazily, at the first text char they cover, and close at
    // line ends because the renderer parses styles per line. A line or
    // pair without styled text never sees a marker at all.
    let mut styles: Vec<char> = Vec::new();
    // The prefix of `styles` whose markers are emitted on this line.
    let mut emitted: Vec<char> = Vec::new();
    // Inside inline code, backticks and backslashes are escaped so code
    // content cannot close its own span.
    let mut in_code = false;
    // Fenced content buffers so a content line that would collide with
    // the fence gets the backslash escape the renderer resolves.
    let mut pre_content = String::new();
    // Whether the open block came from `<pre><code>` with no explicit
    // language: the WhatsApp bridge's shape, which keeps the text between
    // the sender's backticks, opening fence line included.
    let mut pre_bare_code = false;
    // Set when a style marker just closed: a zero-width space before a
    // following alphanumeric keeps the marker a closer at the renderer's
    // word-boundary rules without a visible character. The hint fires
    // only while the closed marker is still the last emitted char, so
    // neutral tags in between break nothing.
    let mut pending_boundary: Option<char> = None;
    while !rest.is_empty() {
        if rest.starts_with('<') {
            // A quoted > is an attribute value, not the end of a tag.
            let mut quote = None;
            let end = rest.char_indices().skip(1).find_map(|(index, ch)| {
                if let Some(q) = quote {
                    if ch == q {
                        quote = None;
                    }
                } else if ch == '\'' || ch == '"' {
                    quote = Some(ch);
                } else if ch == '>' {
                    return Some(index);
                }
                None
            });
            if let Some(end) = end {
                let tag = rest[1..end].trim();
                let name = tag
                    .trim_start_matches('/')
                    .split(|c: char| c.is_whitespace() || c == '/')
                    .next()
                    .unwrap_or("")
                    .to_ascii_lowercase();
                let closing = tag.starts_with('/');
                if !known.contains(&name.as_str()) && blocked.is_none() {
                    out.push('<');
                    rest = &rest[1..];
                    continue;
                }
                if matches!(name.as_str(), "script" | "style" | "iframe" | "object") {
                    if closing {
                        if blocked.as_deref() == Some(&name) {
                            blocked = None;
                        }
                    } else {
                        blocked = Some(name);
                    }
                } else if blocked.is_none() {
                    if !in_pre {
                        let marker = match name.as_str() {
                            "strong" | "b" => Some('*'),
                            "em" | "i" => Some('_'),
                            "del" | "s" | "strike" => Some('~'),
                            "code" => Some('`'),
                            _ => None,
                        };
                        if let Some(marker) = marker {
                            if closing {
                                match styles.iter().rposition(|open| *open == marker) {
                                    // The style never covered text: no
                                    // marker pair is emitted at all.
                                    Some(at) if at >= emitted.len() => {
                                        styles.remove(at);
                                    }
                                    Some(at) => {
                                        styles.remove(at);
                                        emitted.remove(at);
                                        out.push(marker);
                                        pending_boundary = Some(marker);
                                    }
                                    // A close for a marker that never
                                    // opened stays a literal character.
                                    None => out.push(marker),
                                }
                                if marker == '`' {
                                    in_code = false;
                                }
                            } else {
                                styles.push(marker);
                                if marker == '`' {
                                    in_code = true;
                                }
                            }
                        }
                    }
                    if name == "code"
                        && !closing
                        && in_pre
                        && pre_content.is_empty()
                        && out.ends_with("```\n")
                    {
                        match html_code_language(tag) {
                            Some(language) => {
                                out.pop();
                                out.push_str(&language);
                                out.push('\n');
                            }
                            None => pre_bare_code = true,
                        }
                    }
                    if name == "pre" {
                        if closing {
                            if in_pre {
                                in_pre = false;
                                // "```zsh\n...\n```" arrives as
                                // "zsh\n...\n": a lone language token right
                                // after the opening backticks, with the
                                // closing fence on a line of its own. The
                                // token goes back onto the fence line, so
                                // it labels the block instead of being code.
                                // A bare fence's content starts with a
                                // line break, so its first word stays code.
                                let bare_code = std::mem::take(&mut pre_bare_code);
                                if bare_code
                                    && pre_content.ends_with('\n')
                                    && out.ends_with("```\n")
                                    && let Some((first, code)) = pre_content.split_once('\n')
                                    && crate::literal_hints::opens_fence(&format!("```{first}"))
                                    && first
                                        .chars()
                                        .next()
                                        .is_some_and(|c| c.is_ascii_alphabetic())
                                    && !code.trim().is_empty()
                                {
                                    out.pop();
                                    out.push_str(first);
                                    out.push('\n');
                                    pre_content = code.to_owned();
                                } else if bare_code && pre_content.starts_with('\n') {
                                    // "```\necho hello\n```" arrives as
                                    // "\necho hello\n": that first line break
                                    // ended the sender's fence line, which the
                                    // fence above already stands for. Only
                                    // that one goes; a blank line the sender
                                    // typed after it stays. The closing line's
                                    // break is trimmed below with the rest.
                                    pre_content.remove(0);
                                }
                                // Escape a content line that would collide
                                // with the fence: the backslash goes right
                                // before the backticks, so the renderer
                                // resolves it and any indentation survives.
                                let trimmed = pre_content.trim_end_matches('\n');
                                for (n, line) in trimmed.split('\n').enumerate() {
                                    if n > 0 {
                                        out.push('\n');
                                    }
                                    if line.trim() == "```" {
                                        let at = line.find("```").unwrap_or(0);
                                        out.push_str(&line[..at]);
                                        out.push('\\');
                                        out.push_str(&line[at..]);
                                    } else {
                                        out.push_str(line);
                                    }
                                }
                                pre_content.clear();
                                if !out.ends_with('\n') {
                                    out.push('\n');
                                }
                                out.push_str("```\n");
                                // Styles suspended for the block re-emit
                                // lazily at the next text char.
                            }
                        } else if !in_pre {
                            in_pre = true;
                            pre_content.clear();
                            pre_bare_code = false;
                            // Styles emitted on this line close before the
                            // fence line; they re-emit lazily after it.
                            for marker in emitted.iter().rev() {
                                out.push(*marker);
                            }
                            emitted.clear();
                            if !out.ends_with('\n') {
                                out.push('\n');
                            }
                            out.push_str("```");
                            if let Some(language) = html_code_language(tag) {
                                out.push_str(&language);
                            }
                            out.push('\n');
                        }
                    }
                    if name == "blockquote" && !in_pre {
                        if closing {
                            quote_depth = quote_depth.saturating_sub(1);
                            // An empty trailing quote line adds nothing.
                            if out.ends_with("> ") {
                                out.truncate(out.len() - 2);
                            }
                            let broke = !out.ends_with('\n');
                            if broke {
                                for marker in emitted.iter().rev() {
                                    out.push(*marker);
                                }
                                emitted.clear();
                                out.push('\n');
                            }
                            // Text after a nested quote still belongs to
                            // the outer one: its bar stays.
                            if quote_depth > 0 && !out.ends_with("> ") {
                                out.push_str("> ");
                            }
                        } else {
                            let broke = !out.ends_with('\n') && !out.ends_with("> ");
                            if broke {
                                for marker in emitted.iter().rev() {
                                    out.push(*marker);
                                }
                                emitted.clear();
                                out.push('\n');
                            }
                            quote_depth += 1;
                            out.push_str("> ");
                        }
                    }
                    if name == "a" {
                        if closing {
                            let label_start = link_label.take();
                            if let Some(url) = link.take() {
                                // A matrix.to mention link already carries the
                                // person's name as its text; the raw URL is noise.
                                if !url.starts_with("https://matrix.to/#/@") {
                                    // Entities in the attribute decode here,
                                    // where the URL is emitted.
                                    let url = decode_entities(&url);
                                    // A link whose text already is the address -
                                    // a pasted URL the bridge marked up - keeps
                                    // just the text; repeating the address in
                                    // parentheses would show such links twice.
                                    let shows_address = label_start.is_some_and(|start| {
                                        let label = crate::literal_hints::without_literal_hints(
                                            out[start..].trim(),
                                        );
                                        // The word the label sits in: the renderer
                                        // judges `run_widths.rs` as a whole.
                                        let word_start = out[..start]
                                            .char_indices()
                                            .rev()
                                            .find(|(_, c)| c.is_whitespace())
                                            .map_or(0, |(at, c)| at + c.len_utf8());
                                        let word = crate::literal_hints::without_literal_hints(
                                            &out[word_start..],
                                        );
                                        let bare = url
                                            .strip_prefix("https://")
                                            .or_else(|| url.strip_prefix("http://"))
                                            .unwrap_or(&url);
                                        // A bridge auto-link of a bare name
                                        // (`<a href="http://widths.rs">widths.rs</a>`
                                        // inside `run_widths.rs`) shows its address
                                        // too: keep the text and let the renderer
                                        // decide whether it is a link.
                                        // The renderer links a bare name as
                                        // https://, so an `http://` address
                                        // stays visible unless the label will
                                        // not be linked at all.
                                        let same_as_bare = label.trim_end_matches('/')
                                            == bare.trim_end_matches('/')
                                            && (!url.starts_with("http://")
                                                || crate::markup::links(&word).is_empty());
                                        label == url
                                            || label.trim_end_matches('/')
                                                == url.trim_end_matches('/')
                                            || same_as_bare
                                    });
                                    if !shows_address {
                                        out.push_str(" (");
                                        out.push_str(&url);
                                        out.push(')');
                                    }
                                }
                            }
                        } else {
                            link = safe_html_href(tag);
                            // Mention links render as their @name token, as
                            // WhatsApp's do, so markup can chip them.
                            if link
                                .as_deref()
                                .is_some_and(|url| url.starts_with("https://matrix.to/#/@"))
                            {
                                out.push('@');
                            }
                            link_label = link.as_ref().map(|_| out.len());
                        }
                    }
                    if !in_pre && matches!(name.as_str(), "ol" | "ul") {
                        if closing {
                            if lists
                                .last()
                                .is_some_and(|(ordered, _, _)| *ordered == (name == "ol"))
                            {
                                lists.pop();
                            }
                        } else {
                            let reversed =
                                name == "ol" && html_attribute(tag, "reversed").is_some();
                            let start = html_list_number(tag, "start").unwrap_or_else(|| {
                                if reversed {
                                    // HTML's default is the number of this list's direct
                                    // items, not its nested descendants.
                                    let fragment = scraper::Html::parse_fragment(rest);
                                    let selector =
                                        scraper::Selector::parse("ol").expect("static selector");
                                    fragment.select(&selector).next().map_or(1, |list| {
                                        list.children()
                                            .filter_map(scraper::ElementRef::wrap)
                                            .filter(|child| child.value().name() == "li")
                                            .count()
                                            .min(i64::MAX as usize)
                                            as i64
                                    })
                                } else {
                                    1
                                }
                            });
                            lists.push((name == "ol", start, reversed));
                        }
                    }
                    if name == "br" && in_pre && !closing {
                        pre_content.push('\n');
                    }
                    if name == "tr" {
                        table_cell = false;
                    }
                    if matches!(name.as_str(), "td" | "th") && !closing {
                        if table_cell {
                            out.push_str(" | ");
                        }
                        table_cell = true;
                    }
                    if matches!(name.as_str(), "p" | "div")
                        && !in_pre
                        && lists.is_empty()
                        && quote_depth == 0
                        && !out.trim().is_empty()
                    {
                        while !out.ends_with("\n\n") {
                            out.push('\n');
                        }
                    }
                    if matches!(
                        name.as_str(),
                        "br" | "p" | "div" | "li" | "tr" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6"
                    ) {
                        let broke = !out.ends_with('\n') && !out.ends_with("> ");
                        if broke {
                            for marker in emitted.iter().rev() {
                                out.push(*marker);
                            }
                            emitted.clear();
                            out.push('\n');
                        }
                        if quote_depth > 0 && !in_pre && !out.ends_with("> ") {
                            out.push_str("> ");
                        }
                        if name == "li" && !closing && !in_pre {
                            out.push_str(&"  ".repeat(lists.len().saturating_sub(1).min(32)));
                            if let Some((true, next, reversed)) = lists.last_mut() {
                                let number = html_list_number(tag, "value").unwrap_or(*next);
                                out.push_str(&format!("{number}. "));
                                *next = if *reversed {
                                    number.saturating_sub(1)
                                } else {
                                    number.saturating_add(1)
                                };
                            } else {
                                out.push_str("• ");
                            }
                        }
                        if !closing
                            && matches!(name.as_str(), "h1" | "h2" | "h3" | "h4" | "h5" | "h6")
                        {
                            out.push_str(&"#".repeat((name.as_bytes()[1] - b'0') as usize));
                            out.push(' ');
                        }
                    }
                }
                rest = &rest[end + 1..];
                continue;
            }
        }
        // A text run up to the next tag. Entities decode here, before
        // the code escaping sees the text, so an entity-encoded backtick
        // or fence line cannot slip past the escaping.
        let end = rest.find('<').unwrap_or(rest.len());
        let (taken, run) = if end == 0 {
            // A '<' that opens no known tag is literal text.
            let ch = rest.chars().next().unwrap();
            (ch.len_utf8(), ch.to_string())
        } else {
            (end, decode_entities(&rest[..end]))
        };
        rest = &rest[taken..];
        let list_source_indent = !in_pre
            && !lists.is_empty()
            && run.trim().is_empty()
            && (out.is_empty()
                || out.ends_with('\n')
                || out.ends_with("• ")
                || ["<li", "</li", "<ul", "</ul", "<ol", "</ol"]
                    .iter()
                    .any(|tag| rest.to_ascii_lowercase().starts_with(tag)));
        // Block tags already contributed the paragraph separator. Pretty-printed
        // bridge HTML may put source newlines/indentation between those tags;
        // rendering that whitespace as content adds a second set of blank rows.
        // Do not normalize actual text, hard breaks, or preformatted code.
        let paragraph_source_indent = !in_pre
            && run.trim().is_empty()
            && out.ends_with("\n\n")
            && ["<p", "<div", "<blockquote"].iter().any(|name| {
                rest.get(..name.len())
                    .is_some_and(|prefix| prefix.eq_ignore_ascii_case(name))
                    && rest[name.len()..].starts_with(|c: char| c == '>' || c.is_ascii_whitespace())
            });
        // The same source breaks between a quote's tags, where a new quote
        // line has begun: as content they would add empty quote lines.
        let quote_source_indent = !in_pre
            && quote_depth > 0
            && run.trim().is_empty()
            && out.ends_with("> ")
            && rest.starts_with('<');
        if blocked.is_some() || list_source_indent || paragraph_source_indent || quote_source_indent
        {
            continue;
        }
        let chars: Vec<_> = run.chars().collect();
        for (index, &ch) in chars.iter().enumerate() {
            if in_pre {
                pre_content.push(ch);
                continue;
            }
            if ch == '\n' {
                // A break closes the styles emitted on this line; they
                // re-emit lazily at the next text char.
                pending_boundary = None;
                for marker in emitted.iter().rev() {
                    out.push(*marker);
                }
                emitted.clear();
                out.push('\n');
                if quote_depth > 0 {
                    out.push_str("> ");
                }
                continue;
            }
            // Spaces that open a quote line are not content.
            if quote_depth > 0 && matches!(ch, ' ' | '\t') && (out == "> " || out.ends_with("\n> "))
            {
                continue;
            }
            // Markers covering this char materialize now: after a break,
            // after a neutral tag, wherever the text actually is. A
            // style that opens mid-word gets the zero-width boundary
            // hint so the renderer accepts the marker.
            while emitted.len() < styles.len() {
                let marker = styles[emitted.len()];
                if out.ends_with(char::is_alphanumeric) {
                    out.push('\u{200B}');
                }
                out.push(marker);
                emitted.push(marker);
            }
            if let Some(closed) = pending_boundary.take()
                && ch.is_alphanumeric()
                && out.ends_with(closed)
            {
                out.push('\u{200B}');
            }
            if in_code && matches!(ch, '`' | '\\') {
                out.push('\\');
            }
            out.push(ch);
            // Literal HTML text is not another layer of WhatsApp markup.
            // A nonprinting hint after literal markers lets the renderer
            // distinguish them from the semantic markers emitted above.
            // Native backslashes are untouched, including the shrug.
            let shrug_underscore = ch == '_'
                && (index
                    .checked_sub(1)
                    .is_some_and(|i| matches!(chars[i], '\\' | '/'))
                    || chars
                        .get(index + 1)
                        .is_some_and(|c| matches!(c, '\\' | '/')));
            if !in_code && !shrug_underscore && matches!(ch, '*' | '_' | '~' | '`') {
                out.push('\u{2063}');
            }
        }
    }
    // Text runs and URLs decode at emission, so `out` is already decoded:
    // a second pass would misdecode literal entity-looking text. Empty
    // paragraphs and text breaks inside a quote leave blank quote lines;
    // tidying drops them.
    crate::literal_hints::tidy_quotes(out.trim())
        .trim()
        .to_owned()
}

/// A message with nothing to show: no text, no attachment, and a type that
/// carries no content of its own. Reactions reach the chat list this way.
/// A message's emoji reactions as one run, each distinct emoji once in the
/// order first seen, with a count when several people used it: "🤝 👍2".
/// Reactions that are not emoji (custom stickers) are left out.
fn reaction_run(reactions: &[BeeperReaction]) -> String {
    let mut counts: Vec<(&str, usize)> = Vec::new();
    for reaction in reactions.iter().filter(|r| r.emoji) {
        let key = reaction.reaction_key.as_str();
        match counts.iter_mut().find(|entry| entry.0 == key) {
            Some(entry) => entry.1 += 1,
            None => counts.push((key, 1)),
        }
    }
    counts
        .into_iter()
        .map(|(key, count)| {
            if count > 1 {
                format!("{key}{count}")
            } else {
                key.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Whether the message has something to show: not hidden or deleted, not a
/// content-free event, and not a system notice.
fn has_content(m: &BeeperMessage) -> bool {
    m.is_sender.is_some()
        && !m.is_hidden
        && !m.is_deleted
        && !is_empty_preview(m)
        && !matches!(
            m.message_type.as_deref(),
            Some("SYSTEM" | "NOTICE" | "EVENT")
        )
}

fn is_empty_preview(m: &BeeperMessage) -> bool {
    m.text.as_deref().is_none_or(str::is_empty)
        && m.attachments.is_empty()
        && matches!(
            m.message_type.as_deref(),
            None | Some("" | "REACTION" | "TEXT")
        )
}

/// The newest message that has something to show.
fn newest_content_message(items: Vec<BeeperMessage>) -> Option<BeeperMessage> {
    items
        .into_iter()
        .filter(has_content)
        .max_by_key(|m| unix(&Some(m.timestamp.clone())))
}

/// The chat row's preview event for a page of messages: the newest one the
/// inventory would also show. None when the page has nothing previewable.
fn chat_preview_of(chat: &ChatId, items: &[BeeperMessage], own: Option<&str>) -> Option<Event> {
    newest_content_message(items.to_vec()).map(|p| {
        let (body, labelled) = list_line(&p);
        Event::ChatPreview {
            chat: chat.clone(),
            activity: unix(&Some(p.timestamp.clone())),
            last: Chat::last_preview(&p, body, labelled, own),
        }
    })
}

fn forwardable_text(message: &BeeperMessage) -> bool {
    matches!(message.message_type.as_deref(), None | Some("TEXT"))
        && message
            .text
            .as_ref()
            .is_some_and(|text| !text.trim().is_empty())
}

fn editable_markdown(
    wire: &BeeperMessage,
    chat: &str,
    id: &str,
    account: &str,
) -> Result<String, crate::rich_edit::Error> {
    if wire.id != id
        || wire.chat_id != chat
        || wire.account_id != account
        || wire.is_sender != Some(true)
        || wire.is_deleted
        || wire.is_hidden
        || !wire.attachments.is_empty()
    {
        return Err("The current message cannot be safely prepared for editing".into());
    }
    if !rich_text_mentions(wire.text.as_deref().unwrap_or("")).is_empty() {
        return Err(crate::rich_edit::Error::Mention);
    }
    crate::rich_edit::markdown(wire.text.as_deref().ok_or("Message has no editable text")?)
}

fn body_of(m: &BeeperMessage) -> (String, bool) {
    if let Some(t) = &m.text
        && !t.is_empty()
    {
        return (plain_rich_text(t), false);
    }
    let kind = m.message_type.as_deref().unwrap_or("");
    let attachment = m
        .attachments
        .first()
        .and_then(|a| a.file_name.clone())
        .map(|f| format!(": {f}"))
        .unwrap_or_default();
    let label = match kind {
        "IMAGE" => format!("[image{attachment}]"),
        "VIDEO" => format!("[video{attachment}]"),
        "VOICE" => "[voice message]".to_string(),
        "AUDIO" => format!("[audio{attachment}]"),
        "FILE" => format!("[file{attachment}]"),
        "STICKER" => "[sticker]".to_string(),
        "LOCATION" => "[location]".to_string(),
        "REACTION" => "[reaction]".to_string(),
        // The bridge may type a poll without any text; the API carries no
        // options or votes, so the row stays an honest non-interactive note.
        "POLL" => "[poll]".to_string(),
        other => format!("[{}]", if other.is_empty() { "message" } else { other }),
    };
    (label, true)
}

/// What the chat list says of a message, and whether that is a label of ours:
/// its words, or what it holds, as a quote names it. Only a document is known
/// by its file name.
fn list_line(m: &BeeperMessage) -> (String, bool) {
    let (body, labelled) = body_of(m);
    if !labelled {
        return (body, false);
    }
    if let Some(content) = attachment_content(m) {
        return (content.summary(), true);
    }
    let gif = m.attachments.first().is_some_and(|file| file.is_gif);
    let label = match m.message_type.as_deref().unwrap_or("") {
        "IMAGE" => "Photo",
        "VIDEO" if gif => "GIF",
        "VIDEO" => "Video",
        "VOICE" => "Voice message",
        "AUDIO" => "Audio",
        "FILE" => "Document",
        "STICKER" => "Sticker",
        "LOCATION" => "Location",
        "POLL" => "Poll",
        _ => return (body, true),
    };
    (label.to_owned(), true)
}

/// The name an upload goes out under. A file Solmu made for the message has
/// a working name nobody else should read.
fn upload_name(path: &std::path::Path, kind: &Attachment) -> String {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("attachment");
    // Such a file is told by the name it is made with.
    let made_here = ["solmu-media-", "pasted-image-", "beeper-edited-"]
        .iter()
        .any(|prefix| name.starts_with(prefix));
    if !made_here {
        return name.to_owned();
    }
    let extension = path
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or_default();
    let stem = match kind {
        Attachment::Gif => "GIF",
        Attachment::Sticker => "Sticker",
        Attachment::Voice(_) => "Voice message",
        Attachment::Auto | Attachment::Document => match extension {
            "png" | "jpg" | "jpeg" | "webp" | "gif" => "Photo",
            _ => return name.to_owned(),
        },
    };
    if extension.is_empty() {
        stem.to_owned()
    } else {
        format!("{stem}.{extension}")
    }
}

fn attachment_content(m: &BeeperMessage) -> Option<Content> {
    let caption = m
        .text
        .as_ref()
        .map(|text| plain_rich_text(text))
        .filter(|t| !t.is_empty());
    attachment_content_at(m, 0, caption)
}

fn attachment_content_at(
    m: &BeeperMessage,
    index: usize,
    caption: Option<String>,
) -> Option<Content> {
    let a = m.attachments.get(index)?;
    // Older payloads lacking a usable source stay honest text placeholders.
    if a.id.is_none() && a.src_url.is_none() {
        return None;
    }
    let media = crate::model::Media {
        mime: a.mime_type.clone().unwrap_or_default(),
        size: a.file_size,
        width: a.size.as_ref().map(|s| s.width),
        height: a.size.as_ref().map(|s| s.height),
        album: None,
        path: None,
        state: Default::default(),
    };
    let seconds = a.duration.map(|d| d.max(0.0).min(u32::MAX as f64) as u32);
    Some(match a.kind.as_deref().unwrap_or("") {
        "img" if a.is_sticker => Content::Sticker {
            media,
            animated: false,
        },
        "img" => Content::Image { caption, media },
        "video" => Content::Video {
            caption,
            media,
            seconds,
            gif: a.is_gif,
            note: false,
        },
        "audio" => Content::Audio {
            media,
            seconds,
            voice_note: a.is_voice_note,
            waveform: Vec::new(),
        },
        _ => Content::Document {
            media,
            file_name: a.file_name.clone().unwrap_or_else(|| "Attachment".into()),
            caption,
            pages: None,
        },
    })
}

/// What a `seen` receipt establishes. `true` or a read timestamp is the
/// bridge's per-message read claim. A per-participant map only lists some
/// participants and carries no member count, so another reader there is
/// "read by some", never all. The sender's own entry never counts. `false`,
/// an empty string and an empty map say nothing.
fn read_state(value: &serde_json::Value, own: &str) -> Option<Delivery> {
    match value {
        serde_json::Value::Bool(true) => Some(Delivery::Read),
        serde_json::Value::String(time) if !time.is_empty() => Some(Delivery::Read),
        serde_json::Value::Object(by) => by
            .iter()
            .any(|(who, v)| who != own && read_state(v, own).is_some())
            .then_some(Delivery::ReadBySome),
        _ => None,
    }
}

/// The read time a `seen` receipt carries, when it names one. A timestamp
/// string is the bridge's per-message read claim. A per-participant map
/// counts only when a single other reader's entry holds a timestamp: with
/// several readers the one `read_at` field cannot say whose time it would
/// show, so a broader map stays time-unknown rather than misattributed. The
/// sender's own entry never counts, as in `read_state`.
fn read_time(value: &serde_json::Value, own: &str) -> Option<i64> {
    match value {
        serde_json::Value::String(time) if !time.is_empty() => jiff::Timestamp::from_str(time)
            .ok()
            .map(|stamp| stamp.as_second()),
        serde_json::Value::Object(by) => {
            let mut times = by
                .iter()
                .filter(|(who, _)| who.as_str() != own)
                .filter_map(|(_, entry)| read_time(entry, own));
            let first = times.next()?;
            if times.next().is_none() {
                Some(first)
            } else {
                None
            }
        }
        _ => None,
    }
}

/// Everyone a message of ours names as having read or received it. A time
/// nobody told is zero, as `known_time` in the Message info window reads it.
fn recipients_of(m: &BeeperMessage) -> Vec<crate::model::Recipient> {
    let own = m.sender_id.as_str();
    let mut people: Vec<_> = match m.seen.as_ref() {
        Some(serde_json::Value::Object(by)) => by
            .iter()
            .filter(|(who, seen)| who.as_str() != own && read_state(seen, own).is_some())
            .map(|(who, seen)| crate::model::Recipient {
                id: who.clone(),
                delivered_at: None,
                read_at: Some(read_time(seen, own).unwrap_or(0)),
            })
            .collect(),
        _ => Vec::new(),
    };
    for who in m.send_status.iter().flat_map(|s| &s.delivered_to_users) {
        if who != own && !people.iter().any(|person| person.id == *who) {
            people.push(crate::model::Recipient {
                id: who.clone(),
                delivered_at: Some(0),
                read_at: None,
            });
        }
    }
    people
}

fn delivery_of(m: &BeeperMessage) -> Delivery {
    if !m.is_sender.unwrap_or(false) {
        return Delivery::None;
    }
    if let Some(read) = m.seen.as_ref().and_then(|v| read_state(v, &m.sender_id)) {
        return read;
    }
    match m.send_status.as_ref() {
        Some(s) if s.status.starts_with("FAIL_") => Delivery::Failed,
        Some(s) if s.status == "PENDING" => Delivery::Pending,
        Some(s) if !s.delivered_to_users.is_empty() => Delivery::Delivered,
        Some(s) if s.status == "SUCCESS" => Delivery::Sent,
        // Absent or unrecognized send status is not evidence of "sent":
        // show a neutral unknown state instead of a false definitive tick.
        _ => Delivery::Unknown,
    }
}

/// Synthetic wire fixture exercises the real mapper for offline review captures.
#[cfg(any(test, feature = "demo"))]
pub(crate) fn supplied_preview_demo(chat: &str) -> Message {
    let wire: BeeperMessage = serde_json::from_value(serde_json::json!({
        "id":"ada-link", "chatID": chat,
        "senderID": chat,
        "text":"Summer plans (https://example.com/trips?utm_source=chat#july)",
        "links":[{"title":"Summer plans", "summary":"A few ideas for the long summer evenings.", "url":"https://example.com/trips", "originalURL":"https://example.com/trips?utm_source=chat#july", "img":"https://example.com/not-fetched.jpg"}]
    })).expect("synthetic preview wire fixture");
    map_message(&wire, chat)
}

/// Synthetic wire fixture with several attachments in one bridge message,
/// exercised through the real mapper for offline review captures.
#[cfg(any(test, feature = "demo"))]
pub(crate) fn multi_attachment_demo(chat: &str) -> Vec<Message> {
    let wire: BeeperMessage = serde_json::from_value(serde_json::json!({
        "id": "ada-album",
        "chatID": chat,
        "senderID": chat,
        "senderName": "Alex",
        "timestamp": "2026-11-19T10:00:00Z",
        "type": "IMAGE",
        "text": "Weekend references, all in one place",
        "attachments": [
            {"id": "mxc://example/one", "type": "img", "mimeType": "image/jpeg", "fileName": "first.jpg", "fileSize": 180000, "size": {"width": 900, "height": 700}},
            {"id": "mxc://example/two", "type": "img", "mimeType": "image/jpeg", "fileName": "second.jpg", "fileSize": 190000, "size": {"width": 900, "height": 700}},
            {"id": "mxc://example/three", "type": "video", "mimeType": "video/mp4", "fileName": "clip.mp4", "fileSize": 2400000, "size": {"width": 900, "height": 700}, "duration": 12.0}
        ]
    }))
    .expect("synthetic multi-attachment wire fixture");
    map_messages(&wire, chat)
}

#[cfg(test)]
thread_local! {
    static SUPPLIED_PREVIEW_BODY_PARSES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// The largest picture of a link card that is kept.
const LINK_PICTURE_BYTES: u64 = 5 * 1024 * 1024;

/// Where Beeper keeps the picture of a link's card. The website's own address
/// is none: asking it would tell the website who reads the message.
fn link_picture_source(link: &BeeperLinkPreview) -> Option<String> {
    avatar_source(link.img.as_deref()?).ok()
}

/// The picture of a link's card as an attachment, which it downloads like.
fn link_attachment(link: &BeeperLinkPreview) -> Option<BeeperAttachment> {
    let side = |name: &str| {
        let pixels = link.img_size.as_ref()?.get(name)?.as_f64()?;
        (1.0..=65_535.0).contains(&pixels).then_some(pixels as u32)
    };
    Some(BeeperAttachment {
        id: Some(link_picture_source(link)?),
        size: side("width")
            .zip(side("height"))
            .map(|(width, height)| AttachmentSize { width, height }),
        ..BeeperAttachment::default()
    })
}

/// The supplied metadata of a link that is in the body, and that link.
fn supplied_link<'a>(
    message: &'a BeeperMessage,
    body: &str,
) -> impl Iterator<Item = (String, &'a BeeperLinkPreview)> {
    crate::markup::links(body)
        .into_iter()
        .filter_map(|original| {
            let valid = crate::safety::preview_url(&original)?;
            let link = message.links.iter().take(16).find(|link| {
                let source = link.original_url.as_deref().unwrap_or(&link.url);
                crate::safety::preview_url(source).as_ref() == Some(&valid)
            })?;
            Some((original, link))
        })
}

/// Associate supplied metadata only with a link actually present in the body.
/// Keep that original destination for opening/copying: a resolved or canonical
/// metadata URL is not permission to change where the message sends the user.
fn supplied_link_preview(message: &BeeperMessage, body: &str) -> Option<crate::model::LinkPreview> {
    supplied_link_card(message, body).map(|(card, _)| card)
}

/// The card a message shows, and the metadata it was made of.
fn supplied_link_card<'a>(
    message: &'a BeeperMessage,
    body: &str,
) -> Option<(crate::model::LinkPreview, &'a BeeperLinkPreview)> {
    if message.links.is_empty() {
        return None;
    }
    fn label(value: Option<&str>, max: usize) -> Option<String> {
        let text: String = value?
            .chars()
            .filter(|ch| !ch.is_control() || ch.is_whitespace())
            .take(max)
            .collect();
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        (!text.is_empty()).then_some(text)
    }
    #[cfg(test)]
    SUPPLIED_PREVIEW_BODY_PARSES.with(|count| count.set(count.get() + 1));
    supplied_link(message, body).find_map(|(url, link)| {
        let title = label(link.title.as_deref(), 240);
        let description = label(link.summary.as_deref(), 600);
        (title.is_some() || description.is_some()).then(|| {
            let picture = link_attachment(link).map(|picture| crate::model::Media {
                mime: String::new(),
                size: 0,
                width: picture.size.as_ref().map(|size| size.width),
                height: picture.size.as_ref().map(|size| size.height),
                album: None,
                path: None,
                state: Default::default(),
            });
            let card = crate::model::LinkPreview {
                url,
                title,
                description,
                picture,
            };
            (card, link)
        })
    })
}

fn map_message(m: &BeeperMessage, fallback_chat: &str) -> Message {
    let (body, _labelled) = body_of(m);
    let status = delivery_of(m);
    // The read timestamp is the one receipt time the API carries, inside
    // `seen`; a delivery time has no field and stays unrecorded rather than
    // guessed. Message info shows "Time not recorded" for that.
    let read_at = if matches!(status, Delivery::Read | Delivery::ReadBySome) {
        m.seen
            .as_ref()
            .and_then(|seen| read_time(seen, &m.sender_id))
    } else {
        None
    };
    Message {
        id: m.id.clone(),
        chat: if m.chat_id.is_empty() {
            fallback_chat.to_string()
        } else {
            m.chat_id.clone()
        },
        sender: m.sender_id.clone(),
        sender_name: readable_name(&m.sender_name)
            .or_else(|| opaque_identity(&m.sender_id).then(|| crate::model::NO_NAME.into())),
        from_me: m.is_sender.unwrap_or(false),
        timestamp: unix(&Some(m.timestamp.clone())),
        history_order: None,
        content: attachment_content(m).unwrap_or_else(|| Content::Text {
            preview: supplied_link_preview(m, &body),
            text: body,
        }),
        status,
        delivered_at: None,
        read_at,
        quoted: m.linked_message_id.as_ref().map(|id| crate::model::Quoted {
            chat: None,
            id: id.clone(),
            sender: String::new(),
            sender_name: None,
            summary: "Reply to earlier message".into(),
            labelled: Some(false),
            mentions: Vec::new(),
        }),
        reactions: m
            .reactions
            .iter()
            .filter_map(|r| {
                Some(crate::model::Reaction {
                    sender: r.participant_id.clone(),
                    from_me: false,
                    emoji: r.shown()?,
                })
            })
            .collect(),
        edited: m.edited_timestamp.is_some(),
        mentions: m
            .text
            .as_deref()
            .map(rich_text_mentions)
            .unwrap_or_default(),
        forwarded: false,
        thumbnail: None,
        refused: status == Delivery::Failed
            && m.send_status
                .as_ref()
                .is_some_and(|s| s.status == "FAIL_PERMANENT"),
    }
}

/// Whether a bridge message never became final on the network: still
/// sending, or failed. The API takes no delete for it (pending IDs are
/// refused), and there is nothing on the network to delete.
fn never_final(message: &BeeperMessage) -> bool {
    message.send_status.as_ref().is_some_and(|s| {
        let status = s.status.to_ascii_uppercase();
        matches!(status.as_str(), "PENDING" | "SENDING" | "FAILED") || status.starts_with("FAIL_")
    })
}

/// The wire indices of the attachments that have a usable source.
fn usable_attachments(m: &BeeperMessage) -> Vec<usize> {
    m.attachments
        .iter()
        .enumerate()
        .filter(|(_, a)| a.id.is_some() || a.src_url.is_some())
        .map(|(index, _)| index)
        .collect()
}

/// Every row a wire message shows as. The bridge delivers a message with
/// several attachments as one event; the conversation list and the album UI
/// show one message per attachment, so such an event splits into parts that
/// share the bridge id as their album. The first usable part keeps the
/// message's identity: the bridge id itself, caption, quote, reactions,
/// mentions and edit mark, so replies and deletions naming the bridge id
/// land on it. Later parts get a derived id that still resolves back to the
/// bridge message and their own attachment index (see
/// `model::attachment_part`), no caption and no reactions of their own.
/// Attachments without a usable source are skipped rather than shown as
/// empty rows; a message with no usable attachment keeps the legacy
/// single-message mapping, text placeholder included.
fn map_messages(m: &BeeperMessage, fallback_chat: &str) -> Vec<Message> {
    let usable = usable_attachments(m);
    if usable.len() <= 1 {
        return vec![map_message(m, fallback_chat)];
    }
    let caption = m
        .text
        .as_ref()
        .map(|text| plain_rich_text(text))
        .filter(|t| !t.is_empty());
    let base = map_message(m, fallback_chat);
    usable
        .iter()
        .enumerate()
        .filter_map(|(part, &index)| {
            let mut message = base.clone();
            message.id = crate::model::attachment_part_id(&m.id, index);
            message.content =
                attachment_content_at(m, index, if part == 0 { caption.clone() } else { None })?;
            if part > 0 {
                message.quoted = None;
                message.reactions = Vec::new();
                message.mentions = Vec::new();
                message.edited = false;
            }
            // The album row groups pictures and ordinary videos; audio and
            // documents show as their own rows right after.
            if matches!(
                message.content,
                Content::Image { .. } | Content::Video { note: false, .. }
            ) && let Some(media) = message.content.media_mut()
            {
                media.album = Some(m.id.clone());
            }
            Some(message)
        })
        .collect()
}

/// One notification per bridge message: the first displayed row of a split
/// multi-attachment message carries the alert, the rest of the album would
/// only repeat it. The first usable part is not always attachment 0, so no
/// id suffix picks the row; the mapping order does.
fn notification_rows(messages: &[Message]) -> Vec<Message> {
    let mut seen = HashSet::new();
    messages
        .iter()
        .filter(|m| !m.from_me && seen.insert(crate::model::attachment_part(&m.id).0.to_owned()))
        .cloned()
        .collect()
}

#[cfg(test)]
fn map_chat(c: &BeeperChat, network_label: &dyn Fn(&BeeperChat) -> String) -> Chat {
    map_chat_for(c, network_label, None)
}

/// `own` is the account's own user id when known: that participant's handles
/// are never the other person's, even if the server leaves `isSelf` out.
fn map_chat_for(
    c: &BeeperChat,
    network_label: &dyn Fn(&BeeperChat) -> String,
    own: Option<&str>,
) -> Chat {
    let title = if c.title.trim().is_empty() || opaque_identity(&c.title) {
        c.participants
            .as_ref()
            .and_then(|p| {
                p.items.iter().find(|u| u.id == c.title).and_then(|u| {
                    readable_name(&u.full_name).or_else(|| readable_name(&u.username))
                })
            })
            .unwrap_or_else(|| {
                format!(
                    "{} conversation (name unavailable)",
                    if c.network.is_empty() {
                        "Beeper"
                    } else {
                        &c.network
                    }
                )
            })
    } else {
        c.title.clone()
    };
    let mut chat = Chat::new(c.id.clone(), title);
    chat.kind = if c.chat_type == "group" {
        ChatKind::Group
    } else {
        ChatKind::Direct
    };
    chat.group_subject_known = true;
    chat.last_activity = unix(&c.last_activity);
    chat.unread = c.unread_count.clamp(0, u32::MAX as i64) as u32;
    chat.marked_unread = c.is_marked_unread;
    // In a direct chat every message is for us.
    if chat.kind == ChatKind::Group {
        chat.unread_mention = u32::try_from(c.unread_mentions_count)
            .ok()
            .and_then(std::num::NonZeroU32::new);
    }
    chat.archived = c.is_archived;
    chat.pinned = c.is_pinned;
    chat.muted_until = if c.is_muted { Some(0) } else { None };
    chat.read_only = c.is_read_only;
    chat.poll_capability = c.capabilities.as_ref().and_then(|caps| caps.poll);
    chat.mutation_capabilities = c
        .capabilities
        .as_ref()
        .map(|caps| caps.mutations.clone())
        .unwrap_or_default();
    if let Some(participants) = &c.participants {
        chat.participants = participants.items.iter().map(|u| u.id.clone()).collect();
        chat.member_count =
            (participants.total > participants.items.len()).then_some(participants.total);
        // Members who never sent a loaded message have no other name
        // source; without these the mention picker lists them as "Unknown".
        chat.participant_names = participants
            .items
            .iter()
            .filter_map(|u| {
                readable_name(&u.full_name)
                    .or_else(|| readable_name(&u.username))
                    .map(|name| (u.id.clone(), name))
            })
            .collect();
    }
    if chat.kind == ChatKind::Direct
        && let Some(participants) = &c.participants
    {
        // Only the other person's handles: ours would be in every chat. A
        // participant id counts only when it is a phone number; opaque ids
        // such as "contact42" never identify anyone across networks.
        let mut handles: Vec<String> = participants
            .items
            .iter()
            .filter(|u| u.is_self != Some(true) && own != Some(u.id.as_str()))
            .flat_map(|u| {
                [
                    u.phone_number
                        .as_deref()
                        .and_then(crate::suggest::normalized_phone),
                    crate::suggest::normalized_phone(&u.id),
                    u.username
                        .as_deref()
                        .and_then(crate::suggest::normalized_username),
                ]
            })
            .flatten()
            .collect();
        handles.sort();
        handles.dedup();
        chat.handles = handles;
    }
    chat.network = Some(network_label(c));
    chat.backend_account = Some(c.account_id.clone());
    chat.backend_network = Some(canonical_network(&c.network));
    chat.last = c
        .preview
        .as_ref()
        .filter(|p| {
            p.is_sender.is_some()
                && !p.is_hidden
                && !p.is_deleted
                && !is_empty_preview(p)
                && !matches!(
                    p.message_type.as_deref(),
                    Some("SYSTEM" | "NOTICE" | "EVENT")
                )
        })
        .map(|p| {
            let (body, labelled) = list_line(p);
            Chat::last_preview(p, body, labelled, own)
        });
    chat
}

/// The tick beside a chat's last message. A bridge that reports more than
/// "sent" (pending, delivered, read, failed) is shown as it said; one that
/// reports nothing keeps the plain sent tick the list has always drawn.
fn preview_status(p: &BeeperMessage) -> Delivery {
    match delivery_of(p) {
        Delivery::Unknown => Delivery::Sent,
        status => status,
    }
}

impl Chat {
    fn last_preview(
        p: &BeeperMessage,
        body: String,
        labelled: bool,
        own: Option<&str>,
    ) -> LastMessage {
        let emojis = reaction_run(&p.reactions);
        let own = own.or_else(|| {
            p.is_sender
                .filter(|value| *value)
                .map(|_| p.sender_id.as_str())
        });
        let actors: std::collections::HashSet<bool> = p
            .reactions
            .iter()
            .filter(|r| r.emoji)
            .filter_map(|r| own.map(|id| r.participant_id == id))
            .collect();
        let actor = if actors.len() == 1 {
            actors.iter().next().copied()
        } else {
            None
        };
        let reaction = (!emojis.is_empty()).then_some(crate::model::ReactionPreview {
            emojis,
            from_me: actor,
        });
        let summary = body.lines().next().unwrap_or("").to_owned();
        let full = body;
        LastMessage {
            id: p.id.clone(),
            reaction,
            from_me: p.is_sender.unwrap_or(false),
            sender: p.sender_id.clone(),
            sender_name: readable_name(&p.sender_name),
            summary,
            full,
            labelled,
            status: preview_status(p),
        }
    }
}

/// Per-chat network label. When several connected accounts share one network
/// (two WhatsApp numbers, say), the account's own name is appended so the
/// rows stay distinguishable: "WhatsApp · Alice".
fn network_labeller(
    chats: &[BeeperChat],
    accounts: &[BeeperAccount],
) -> impl Fn(&BeeperChat) -> String {
    let mut seen: HashMap<String, HashSet<&str>> = HashMap::new();
    for c in chats {
        seen.entry(canonical_network(&c.network))
            .or_default()
            .insert(c.account_id.as_str());
    }
    for account in accounts {
        let network = account.navigation_network();
        if !network.is_empty() {
            seen.entry(network).or_default().insert(&account.account_id);
        }
    }
    let duplicated: HashSet<String> = seen
        .iter()
        .filter(|(_, ids)| ids.len() > 1)
        .map(|(n, _)| n.to_string())
        .collect();
    let user_by_account: HashMap<String, String> = accounts
        .iter()
        .map(|a| {
            let label = a
                .user
                .as_ref()
                .and_then(|u| u.full_name.clone().or(u.username.clone()))
                .unwrap_or_else(|| a.account_id.clone());
            (a.account_id.clone(), label)
        })
        .collect();
    move |c: &BeeperChat| {
        let network = if c.network.is_empty() {
            "chat".to_owned()
        } else {
            canonical_network(&c.network)
        };
        if duplicated.contains(&network) {
            let who = user_by_account
                .get(&c.account_id)
                .cloned()
                .unwrap_or_else(|| c.account_id.clone());
            let duplicate_name = user_by_account
                .values()
                .filter(|name| *name == &who)
                .count()
                > 1;
            if duplicate_name {
                format!("{network} · {who} [{}]", c.account_id)
            } else {
                format!("{network} · {who}")
            }
        } else {
            network.to_string()
        }
    }
}

// ---------- Worker ----------

struct ChatCursors {
    oldest: Option<String>,
    newest: Option<String>,
    has_more_older: bool,
}

/// Search/quote jumps must not silently fall through the Beeper command match.
/// Most history pages one search jump walks before it stops and asks for a
/// second click, which continues from the stop ([`JumpStop`]). A page is a few dozen messages, so a message months back in
/// a busy chat lies well past the first 50 pages.
const SEARCH_JUMP_MAX_PAGES: usize = 400;
/// Pages gathered before one `Messages` event reaches the UI. Each event makes
/// the UI merge into the whole loaded chat, so a deep jump sends a few large
/// batches instead of one event per page.
const SEARCH_JUMP_FLUSH_PAGES: usize = 25;

/// Where a search jump stopped at [`SEARCH_JUMP_MAX_PAGES`]. Opening the
/// result again reloads the chat's newest page, which resets its
/// older-history cursor; the next jump puts this cursor back, but only when
/// the app's oldest loaded message is one of `page`: then the app still
/// holds every page down to the stop. A trimmed or replaced transcript
/// starts again from the newest page instead, so no page is skipped.
struct JumpStop {
    /// The cursor of the page before the last one walked.
    cursor: String,
    /// The ids of the last walked page's messages, as the app keys them.
    page: HashSet<String>,
}

impl JumpStop {
    /// Puts the stopped jump's cursor back for a jump sent while the app's
    /// oldest loaded message was `oldest`.
    fn resume(self, cursors: &mut HashMap<ChatId, ChatCursors>, chat: &str, oldest: &str) {
        if self.page.contains(oldest)
            && let Some(state) = cursors.get_mut(chat)
        {
            state.oldest = Some(self.cursor);
            state.has_more_older = true;
        }
    }
}

fn flush_jump_pages(emit: &dyn Fn(Event), chat: &str, pending: &mut Vec<Message>, complete: bool) {
    if pending.is_empty() {
        return;
    }
    let mut messages = std::mem::take(pending);
    messages.sort_by_key(|m| m.timestamp);
    emit(Event::Messages {
        chat: chat.into(),
        messages,
        older: true,
        complete,
    });
}

/// A message deleted while Solmu was closed is in the history marked as
/// deleted. What the app still keeps of it has to go.
fn emit_deleted(chat: &str, items: &[BeeperMessage], emit: &dyn Fn(Event)) {
    for message in items.iter().filter(|message| message.is_deleted) {
        emit(Event::MessageDeleted {
            chat: chat.into(),
            id: message.id.clone(),
        });
    }
}

/// Walk the actual older-history cursors, retaining good pages on failure.
/// Returns where the walk stopped when the page limit, not Beeper, ended it.
fn load_until_message(
    api: &Api,
    cursors: &mut HashMap<ChatId, ChatCursors>,
    chat: &str,
    target: &str,
    emit: &dyn Fn(Event),
) -> Option<JumpStop> {
    let mut seen = HashSet::new();
    let mut pending: Vec<Message> = Vec::new();
    let mut complete = false;
    let exhausted = "Search result not reached: Beeper reported no older messages. The result may no longer be available in this chat's returned history.";
    // Only exhausting the loop budget means the local safety cap was reached.
    // Every other exit path sets its more specific terminal cause here.
    let mut stop_error: Option<String> = None;
    // The message ids of the last page walked, for a later resume.
    let mut last_page = HashSet::new();
    // The jump target may be one part of a split multi-attachment message;
    // history pages carry the bridge id every part shares.
    let target_wire = crate::model::attachment_part(target).0;
    for page_no in 0..SEARCH_JUMP_MAX_PAGES {
        let state = cursors.get(chat);
        if state.is_some_and(|state| !state.has_more_older) {
            stop_error = Some(exhausted.into());
            break;
        }
        let cursor = state.and_then(|state| state.oldest.clone());
        let Some(cursor) = cursor else {
            stop_error = Some("Cannot reach the search result: older-history cursor unavailable. Retry after history recovers.".into());
            break;
        };
        if !seen.insert(cursor.clone()) {
            stop_error = Some("Search result not reached: an older-history cursor repeated. Retry after history recovers.".into());
            break;
        }
        match api.list_messages(chat, Some(&cursor), Some("before")) {
            Ok(page) => {
                let found = page
                    .items
                    .iter()
                    .any(|m| m.id == target_wire && !m.is_hidden && !m.is_deleted);
                let next =
                    history_cursor(page.oldest_cursor.as_deref(), Some(&cursor), page.has_more);
                // Check the returned cursor on this page, including the last
                // budgeted page. Waiting for the next iteration mislabels a
                // cycle at the limit as a resumable safety-cap stop. A target
                // found on this page still succeeds.
                let error = next.as_ref().err().cloned().or_else(|| {
                    (!found && page.has_more && next.as_ref().ok().and_then(|c| c.as_ref()).is_some_and(|c| seen.contains(c)))
                        .then(|| "Search result not reached: an older-history cursor repeated. Retry after history recovers.".into())
                });
                if let Some(state) = cursors.get_mut(chat) {
                    if let Ok(next) = next {
                        state.oldest = next;
                    }
                    state.has_more_older = page.has_more;
                }
                emit_deleted(chat, &page.items, emit);
                let mapped: Vec<Message> = page
                    .items
                    .iter()
                    .filter(|m| !m.is_hidden && !m.is_deleted)
                    .flat_map(|m| api.map_messages(m, chat))
                    .collect();
                last_page = mapped.iter().map(|m| m.id.clone()).collect();
                pending.extend(mapped);
                complete = !page.has_more;
                if found
                    || error.is_some()
                    || !page.has_more
                    || (page_no + 1) % SEARCH_JUMP_FLUSH_PAGES == 0
                {
                    flush_jump_pages(emit, chat, &mut pending, complete);
                }
                if found {
                    emit(Event::BeeperHistoryState {
                        chat: chat.into(),
                        error,
                    });
                    emit(Event::OlderFetched {
                        chat: chat.into(),
                        more: page.has_more,
                        silent: false,
                    });
                    return None;
                }
                if let Some(error) = error {
                    stop_error = Some(error);
                    break;
                }
                if !page.has_more {
                    stop_error = Some(exhausted.into());
                    break;
                }
                emit(Event::BeeperHistoryState {
                    chat: chat.into(),
                    error: None,
                });
            }
            Err(error) => {
                stop_error = Some(format!("Search result history unavailable: {error}"));
                break;
            }
        }
    }
    flush_jump_pages(emit, chat, &mut pending, complete);
    let capped = stop_error.is_none();
    let stop_error = stop_error.unwrap_or_else(|| {
        format!(
            "Search result not reached: Solmu stopped at its {SEARCH_JUMP_MAX_PAGES}-page safety limit."
        )
    });
    emit(Event::BeeperHistoryState {
        chat: chat.into(),
        error: Some(stop_error),
    });
    emit(Event::OlderFetched {
        chat: chat.into(),
        more: cursors.get(chat).is_none_or(|state| state.has_more_older),
        silent: false,
    });
    // Only the local limit can be continued: Beeper's own failures and
    // cycles say to retry after history recovers.
    let state = cursors
        .get(chat)
        .filter(|state| capped && state.has_more_older)?;
    Some(JumpStop {
        cursor: state.oldest.clone()?,
        page: last_page,
    })
}

fn history_cursor(
    next: Option<&str>,
    previous: Option<&str>,
    more: bool,
) -> Result<Option<String>, String> {
    let next = next.filter(|cursor| !cursor.is_empty());
    if more && (next.is_none() || next == previous) {
        return Err("Older history cursor did not advance; some history may be missing. Retry history after the service recovers.".into());
    }
    Ok(next.or(previous).map(str::to_owned))
}

/// Received cache entries must not be relabeled as saved favorites.
pub fn run(
    cfg: BeeperConfig,
    dirs: AccountDirs,
    events: std::sync::mpsc::Sender<Event>,
    commands: UnboundedReceiver<Command>,
    waker: Waker,
) {
    run_timed(cfg, dirs, events, commands, waker, None);
}

/// [`run`], with `queued` stamped by the sender for each command, so
/// `SOLMU_PERF` can report how long commands waited in the queue.
/// The stickers this computer has, for the picker.
fn sticker_shelves(dirs: &crate::paths::AccountDirs) -> Event {
    Event::Stickers {
        favorites: super::sticker_store::files(&dirs.saved_sticker_dir()),
        recent: super::sticker_store::files(&dirs.recent_sticker_dir()),
        received: super::sticker_store::files(&dirs.sticker_cache_dir()),
        emojis: Default::default(),
    }
}

pub fn run_timed(
    mut cfg: BeeperConfig,
    dirs: AccountDirs,
    events: std::sync::mpsc::Sender<Event>,
    mut commands: UnboundedReceiver<Command>,
    waker: Waker,
    queued: Option<std::sync::Arc<crate::perf::QueueClock>>,
) {
    let emit = |ev: Event| {
        let _ = events.send(ev);
        waker.wake();
    };

    emit(Event::Link(LinkStatus::Connecting));

    let mut awaits_token = cfg.token.is_empty() && BeeperConfig::awaits_token();
    if cfg.token.is_empty() && !awaits_token {
        match crate::beeper_signin::stored(&cfg.base_url) {
            Ok(token) => cfg.token = token.to_string(),
            Err(error) => emit(Event::Info(error)),
        }
    }
    let api = if awaits_token {
        Api::with_optional_token(&cfg)
    } else {
        Api::new(&cfg)
    };
    let api = match api {
        Ok(api) => api,
        Err(e) => {
            emit(Event::Link(LinkStatus::Failed(e)));
            // Stay alive only to honour Shutdown and to answer update
            // commands, which come from GitHub and work without Beeper.
            while let Some(cmd) = commands.blocking_recv() {
                crate::perf::started(queued.as_deref(), &cmd);
                if matches!(cmd, Command::Shutdown) {
                    return;
                }
                super::update_commands::spawn(cmd, &events, &waker);
            }
            return;
        }
    };

    if let Err(e) = api.cache.trim(&dirs, cache_budget(&dirs)) {
        log::warn!("could not trim the media cache: {e}");
    }

    let linked_search = linked_search::Worker::new(api.clone(), events.clone(), waker.clone());
    let gallery_tx = gallery::worker(api.clone(), events.clone(), waker.clone());
    let shared_tx = shared::worker(api.clone(), events.clone(), waker.clone());
    let scheduler = send_later::Worker::new(events.clone(), waker.clone());
    let history = history::Pool::new(api.clone(), events.clone(), waker.clone());

    // A slow transfer must not block typing, read state, history or send
    // confirmations on the control worker, nor the other downloads.
    let media = downloads::Pool::new(&api, &dirs, &events, &waker);

    // The window asks for each picture once, so the queue is no longer than
    // two for each chat and person.
    let (avatar_tx, avatar_rx) = std::sync::mpsc::channel::<(String, bool)>();
    if let Ok(mut waiting) = api.missed_avatars.lock() {
        waiting.queue = Some(avatar_tx.clone());
    }
    let _avatars = AvatarsUntilDropped(api.missed_avatars.clone());
    let avatar_api = api.clone();
    let avatar_dirs = dirs.clone();
    let avatar_events = events.clone();
    let avatar_waker = waker.clone();
    std::thread::Builder::new()
        .name("beeper-avatar".into())
        .spawn(move || {
            while let Ok((id, full)) = avatar_rx.recv() {
                let named = avatar_api.knows_avatar(&id);
                let path = avatar_api.download_avatar(&id, &avatar_dirs).ok();
                let missed = (!named).then(|| id.clone());
                let pixels = path
                    .as_deref()
                    .and_then(|path| image::image_dimensions(path).ok())
                    .map_or(0, |(width, height)| u64::from(width) * u64::from(height));
                if avatar_events
                    .send(Event::Avatar {
                        id,
                        full,
                        path,
                        pixels,
                    })
                    .is_err()
                {
                    break;
                }
                avatar_waker.wake();
                // After the answer, so that the picture comes later than it.
                if let Some(id) = missed {
                    avatar_api.avatar_missed(&id, full);
                }
            }
        })
        .expect("Beeper avatar worker");

    let upload_cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    // Drop on every control-worker exit, before queued batches can drain.
    let _stop_uploads = StopUploads(upload_cancel.clone());
    type UploadBatch = (
        ChatId,
        Vec<std::path::PathBuf>,
        bool,
        Option<String>,
        Option<(u32, Option<crate::model::ReplyTarget>, Vec<f32>)>,
        // A picked-file or pasted-image batch's reply quote. Sent on the
        // first file only; a voice note carries its own inside its tuple.
        Option<crate::model::ReplyTarget>,
        // App-created temporary file (voice recording, pasted image):
        // deleted once its message is accepted, never the user's own files.
        bool,
        // The people the caption mentions; sent with the caption only.
        Vec<crate::model::MentionRef>,
    );
    let (upload_tx, upload_rx) = std::sync::mpsc::sync_channel::<UploadBatch>(2);
    let (accepted_tx, accepted_rx) = std::sync::mpsc::channel::<(ChatId, String)>();
    let (pending_media_tx, pending_media_rx) =
        std::sync::mpsc::channel::<crate::pending_media::Job>();
    let (pending_media_accepted_tx, pending_media_accepted_rx) = std::sync::mpsc::channel();
    let pending_api = api.clone();
    let pending_events = events.clone();
    let pending_waker = waker.clone();
    let pending_cancel = upload_cancel.clone();
    std::thread::Builder::new()
        .name("beeper-pending-media".into())
        .spawn(move || {
            while let Ok(job) = pending_media_rx.recv() {
                let result = pending_api.send_pending_media(&job, &pending_cancel);
                let accepted = result.as_ref().ok().map(|value| value.pending_id.clone());
                let state = match result {
                    Ok(value) => crate::pending_media::State::Accepted {
                        pending: value.pending_id,
                    },
                    Err(state) => {
                        if let Some((error, _)) = state.failure() {
                            log::warn!("file not sent: {error}");
                        }
                        state
                    }
                };
                let _ = pending_events.send(Event::BeeperMediaProgress {
                    local: job.local.clone(),
                    member: job.member.clone(),
                    state,
                });
                // Publish acceptance before the control worker can resolve it.
                if let Some(pending) = accepted {
                    let _ = pending_media_accepted_tx.send((job.local, job.member, pending));
                }
                pending_waker.wake();
            }
        })
        .expect("pending media worker");
    let (forward_tx, forward_rx) = std::sync::mpsc::sync_channel::<(
        u64,
        bool,
        usize,
        Vec<(usize, crate::composed_forward::Item)>,
    )>(1);
    let (forward_accepted_tx, forward_accepted_rx) =
        std::sync::mpsc::channel::<(String, String, String)>();
    let forward_api = api.clone();
    let forward_dirs = dirs.clone();
    let forward_events = events.clone();
    let forward_waker = waker.clone();
    let forward_cancel = upload_cancel.clone();
    std::thread::Builder::new()
        .name("beeper-forward".into())
        .spawn(move || {
            use crate::composed_forward::State;
            while let Ok((generation, prepared, append_at, mut items)) = forward_rx.recv() {
                if !prepared {
                    let expanded = forward_api
                        .plan_forwards(items.into_iter().map(|(_, item)| item).collect());
                    let _ = forward_events.send(Event::BeeperForwardPrepared {
                        generation,
                        items: expanded.clone(),
                    });
                    forward_waker.wake();
                    items = expanded.into_iter().enumerate().collect();
                } else {
                    items = crate::forward_results::expand_retry(items, append_at, |item| {
                        forward_api.plan_forwards(vec![item])
                    });
                    let _ = forward_events.send(Event::BeeperForwardRetryPrepared {
                        generation,
                        items: items.clone(),
                    });
                    forward_waker.wake();
                }
                for (index, item) in items {
                    if !matches!(item.state, State::Waiting) {
                        continue;
                    }
                    if upload_stopped(Some(&forward_cancel)) {
                        return;
                    }
                    let send_state = |state| {
                        let _ = forward_events.send(Event::BeeperForwardProgress {
                            generation,
                            index,
                            state,
                        });
                        forward_waker.wake();
                    };
                    send_state(State::Sending);
                    match forward_api.send_forward(&item, &forward_dirs, &forward_cancel) {
                        Ok(accepted) => {
                            let _ = forward_events.send(Event::BeeperForwardMarked {
                                origin: forward_api.base_url.clone(),
                                account: item.destination_account.clone(),
                                chat: item.destination.clone(),
                                message: accepted.pending_id.clone(),
                            });
                            // Progress must enter the UI event queue before the
                            // pending identity can resolve on the worker loop.
                            send_state(State::Accepted {
                                pending_id: accepted.pending_id.clone(),
                            });
                            let _ = forward_accepted_tx.send((
                                item.destination.clone(),
                                accepted.pending_id,
                                item.destination_account.clone(),
                            ));
                        }
                        Err(state) => send_state(state),
                    }
                }
            }
        })
        .expect("Beeper forward worker");
    let typed_accepted_tx = accepted_tx.clone();
    let upload_api = api.clone();
    let upload_events = events.clone();
    let upload_waker = waker.clone();
    std::thread::Builder::new()
        .name("beeper-upload".into())
        .spawn(move || {
            while let Ok((chat, paths, documents, caption, voice, quoting, temporary, mentions)) =
                upload_rx.recv()
            {
                for (index, path) in paths.iter().enumerate() {
                    if upload_stopped(Some(&upload_cancel)) {
                        return;
                    }
                    let kind = match (&voice, documents) {
                        (Some((seconds, ..)), _) => Attachment::Voice(*seconds),
                        (None, true) => Attachment::Document,
                        (None, false) => Attachment::Auto,
                    };
                    let reply = if index == 0 {
                        voice
                            .as_ref()
                            .and_then(|(_, quoting, _)| quoting.as_ref())
                            .or(quoting.as_ref())
                            .map(|quoting| quoting.id.as_str())
                    } else {
                        None
                    };
                    let first = index == 0;
                    match upload_api.send_attachment_tracked(
                        &chat,
                        path,
                        kind,
                        if first { caption.as_deref() } else { None },
                        reply,
                        if first { &mentions } else { &[] },
                        Some(&upload_cancel),
                        None,
                        None,
                    ) {
                        Ok(accepted) => {
                            // A sent recording is no longer needed; a failed upload
                            // returns its raw samples to the composer instead.
                            discard_sent_recording(
                                voice.is_some() || temporary || take_temp_upload(path),
                                path,
                            );
                            let target = if accepted.chat.is_empty() {
                                chat.clone()
                            } else {
                                accepted.chat
                            };
                            if accepted_tx.send((target, accepted.pending_id)).is_err() {
                                return;
                            }
                            upload_waker.wake();
                        }
                        Err(error) => {
                            if let Some((_, quoting, samples)) = voice {
                                // The raw recording and its quote go back to the
                                // composer; the encoded copy is no longer needed.
                                // No automatic resend: the outcome may be unknown.
                                discard_sent_recording(true, path);
                                let _ = upload_events.send(Event::BeeperVoiceUncertain {
                                    chat: chat.clone(),
                                    quoting,
                                    samples,
                                    reason: refusal_of(&error),
                                });
                                upload_waker.wake();
                                break;
                            }
                            let _ = upload_events.send(Event::BeeperFilesUncertain {
                                chat: chat.clone(),
                                paths: paths[index..].to_vec(),
                                documents,
                                caption: first_unsent(&caption, index),
                                quoting: first_unsent(&quoting, index),
                                reason: refusal_of(&error),
                            });
                            upload_waker.wake();
                            break;
                        }
                    }
                }
            }
        })
        .expect("Beeper upload worker");

    // Typed media uses a bounded upload worker too. No public GIF request uses
    // the authenticated Beeper client, and accepted media retains its type.
    let (typed_tx, typed_rx) = std::sync::mpsc::sync_channel::<(
        ChatId,
        std::path::PathBuf,
        super::MediaKind,
        Option<String>,
        Option<crate::model::ReplyTarget>,
    )>(2);
    let typed_api = api.clone();
    let recent_stickers = dirs.recent_sticker_dir();
    let typed_events = events.clone();
    let typed_waker = waker.clone();
    let typed_cancel = _stop_uploads.0.clone();
    std::thread::Builder::new()
        .name("beeper-typed-upload".into())
        .spawn(move || {
            while let Ok((chat, path, kind, caption, quoting)) = typed_rx.recv() {
                if upload_stopped(Some(&typed_cancel)) {
                    return;
                }
                let attachment = match kind {
                    super::MediaKind::Gif => Attachment::Gif,
                    super::MediaKind::Sticker => Attachment::Sticker,
                };
                let foreign_quote = quoting
                    .as_ref()
                    .is_some_and(|q| q.source_chat(&chat) != chat);
                let result = if foreign_quote {
                    Err("the reply belongs to another chat".into())
                } else {
                    typed_api.send_attachment(
                        &chat,
                        &path,
                        attachment,
                        caption.as_deref(),
                        quoting.as_ref().map(|q| q.id.as_str()),
                        Some(&typed_cancel),
                    )
                };
                match result {
                    Ok(accepted) => {
                        if matches!(kind, super::MediaKind::Sticker)
                            && let Err(error) =
                                super::sticker_store::remember(&recent_stickers, &path)
                        {
                            log::warn!("could not keep a sent sticker under Recent: {error}");
                        }
                        discard_sent_recording(take_temp_upload(&path), &path);
                        let target = if accepted.chat.is_empty() {
                            chat
                        } else {
                            accepted.chat
                        };
                        if typed_accepted_tx
                            .send((target, accepted.pending_id))
                            .is_err()
                        {
                            return;
                        }
                    }
                    Err(error) => {
                        log::warn!("picture not sent: {error}");
                        let reason = if foreign_quote {
                            super::Refusal::QuoteUnavailable
                        } else {
                            refusal_of(&error)
                        };
                        if let Err(error) = typed_events.send(Event::TypedMediaUncertain {
                            chat,
                            path,
                            kind,
                            caption,
                            quoting,
                            reason,
                        }) {
                            error.0.discard_owned_media();
                        }
                    }
                }
                typed_waker.wake();
            }
        })
        .expect("Beeper typed upload worker");

    // Separate encrypted draft archive. It holds no message history, with one
    // bounded exception: the startup view (see crate::snapshot), a few recent
    // chats and their latest messages, which expires and is removed on logout.
    // OS keyring failure is explicit; never fall back to plaintext.
    let draft_path = dirs.state.join("beeper-drafts").join("drafts.db");
    let mut draft_warning_shown = false;
    let mut draft_store = if draft_path.exists() {
        match crate::archive::Archive::open_drafts(&draft_path) {
            Ok(store) => Some(store),
            Err(_) => {
                emit(Event::Failed(Failure::DraftsLocked));
                None
            }
        }
    } else {
        None
    };
    if let Some(store) = &draft_store {
        match stored_drafts(store, &api.base_url) {
            Ok(drafts) => emit(Event::Drafts(drafts)),
            Err(e) => emit(Event::Info(e)),
        }
    } else {
        emit(Event::Drafts(Vec::new()));
    }
    if let Some(store) = &draft_store
        && let Some(event) = store.startup_snapshot_event(&api.base_url, crate::util::now())
    {
        emit(event);
    }

    let shelves: Result<Vec<(String, Vec<crate::draft_state::Parked>)>, ()> = (|| {
        let rows = if let Some(store) = &draft_store {
            store.drafts().map_err(|_| ())?
        } else if draft_path.exists() {
            return Err(());
        } else {
            Vec::new()
        };
        let mut shelves = Vec::new();
        for (key, value) in rows {
            let Ok((origin, chat, kind)) = serde_json::from_str::<(String, String, String)>(&key)
            else {
                continue;
            };
            if origin == api.base_url && kind == "parked-v1" {
                let shelf = serde_json::from_str(&value).map_err(|_| ())?;
                shelves.push((chat, shelf));
            }
        }
        Ok(shelves)
    })();
    let shelves_loaded = shelves.is_ok();
    match shelves {
        Ok(shelves) => emit(Event::DraftShelf(shelves)),
        Err(()) => emit(Event::DraftShelfUnavailable),
    }

    // A sticker opened from a chat says whether it is a favorite, whether or
    // not the picker has been open.
    emit(sticker_shelves(&dirs));

    let mut asked_since = Instant::now();
    let accounts = loop {
        if awaits_token && let Some(token) = BeeperConfig::late_token() {
            awaits_token = false;
            asked_since = Instant::now();
            emit(Event::Link(LinkStatus::Connecting));
            if let Err(e) = api.use_token(&token) {
                log::error!("the sign-in cannot be used: {e}");
            }
            cfg.token = token;
        }
        let found = if awaits_token {
            Err(AWAITING_SERVER.to_owned())
        } else {
            api.accounts()
                .map_err(|e| format!("Beeper accounts unavailable: {e}"))
        };
        match found {
            Ok(a) => break a,
            Err(reason) => {
                let status = LinkStatus::Disconnected { reason };
                let patient = asked_since.elapsed() < START_PATIENCE && !needs_the_reader(&status);
                if !patient {
                    emit(Event::Link(status));
                }
                // Once a second at first, then every five seconds.
                for _ in 0..if patient { 5 } else { 25 } {
                    if awaits_token && !BeeperConfig::awaits_token() {
                        break;
                    }
                    let received = commands.try_recv();
                    if let Ok(command) = &received {
                        crate::perf::started(queued.as_deref(), command);
                    }
                    match received {
                        Ok(command)
                            if matches!(
                                command,
                                Command::SaveDraft { .. } | Command::WriteDraftState { .. }
                            ) =>
                        {
                            let _ = local_draft_command(
                                command,
                                shelves_loaded,
                                &mut draft_store,
                                &draft_path,
                                &api.base_url,
                                &emit,
                                &mut draft_warning_shown,
                            );
                        }
                        Ok(Command::Shutdown) => return,
                        // Only what this computer keeps goes: no connection needed.
                        Ok(Command::RemoveAccount) => emit(Event::AccountRemoved),
                        Ok(Command::RecentStickers) => emit(sticker_shelves(&dirs)),
                        // Nobody can be named yet. The app asks again once the
                        // chats are in.
                        Ok(Command::WatchReceipts(Some((chat, message)))) => {
                            emit(Event::Receipts(crate::model::MessageReceipts {
                                chat,
                                message,
                                recipients: Vec::new(),
                            }));
                        }
                        // The app asks again when the panel opens the next time.
                        Ok(
                            Command::WatchReceipts(None)
                            | Command::LoadMembers(_)
                            | Command::PreviewBeneath { .. },
                        ) => {}
                        // The panel says so, and asks again once the chats are in.
                        Ok(Command::ListChatShared { request, .. }) => emit(Event::ChatShared {
                            request,
                            result: Err("Beeper is not connected yet".into()),
                        }),
                        // The pane says so, and offers to search again.
                        Ok(
                            Command::SearchChatMessages {
                                chat,
                                query,
                                from,
                                until,
                            }
                            | Command::SearchChatMessagesMore {
                                chat,
                                query,
                                from,
                                until,
                            },
                        ) => emit(Event::BeeperChatSearchError {
                            chat,
                            query,
                            from,
                            until,
                            error: crate::backend::SearchStop::Failed,
                        }),
                        Ok(Command::SearchLinkedMessages {
                            request, members, ..
                        }) => emit(Event::LinkedSearch {
                            request,
                            total: members.len(),
                            members,
                            messages: Vec::new(),
                            completed: 0,
                            pages: 0,
                            running: false,
                            partial: true,
                            error: Some("Message search is not available right now.".into()),
                        }),
                        // Every search in a chat sends this first.
                        Ok(Command::StopLinkedSearch) => {}
                        // Updates come from GitHub, not Beeper.
                        Ok(
                            command @ (Command::CheckForUpdates { .. }
                            | Command::InspectUpdate
                            | Command::DownloadUpdate { .. }
                            | Command::InstallUpdate { .. }),
                        ) => {
                            super::update_commands::spawn(command, &events, &waker);
                        }
                        Ok(Command::SendQuickReply { text, .. }) => {
                            emit(Event::Failed(Failure::QuickReply {
                                text,
                                why: QuickReplyFailure::NotConnected,
                            }))
                        }
                        Ok(Command::SendText {
                            chat,
                            text,
                            quoting,
                            mentions,
                            ..
                        }) => emit(Event::BeeperSendUncertain {
                            chat,
                            text,
                            quoting,
                            mentions,
                            reason: super::Refusal::Offline,
                        }),
                        Ok(Command::PrepareEdit {
                            chat, id, request, ..
                        }) => emit(Event::BeeperEditPrepared {
                            chat,
                            id,
                            request,
                            result: Err(crate::rich_edit::Error::Unavailable),
                        }),
                        Ok(Command::EditText { chat, id, text, .. }) => {
                            emit(Event::BeeperEditUncertain { chat, id, text })
                        }
                        Ok(Command::SendFiles {
                            chat,
                            paths,
                            documents,
                            caption,
                            quoting,
                            ..
                        }) => emit(Event::BeeperFilesUncertain {
                            chat,
                            paths,
                            documents,
                            caption,
                            quoting,
                            reason: super::Refusal::Offline,
                        }),
                        Ok(Command::SendTypedMedia {
                            chat,
                            path,
                            kind,
                            caption,
                            quoting,
                        }) => emit(Event::TypedMediaUncertain {
                            chat,
                            path,
                            kind,
                            caption,
                            quoting,
                            reason: super::Refusal::Offline,
                        }),
                        Ok(Command::SendVoice {
                            chat,
                            samples,
                            quoting,
                        }) => emit(Event::SendRefused {
                            chat,
                            quoting,
                            unsent: crate::backend::Unsent::Voice(samples),
                            reason: crate::backend::Refusal::Offline,
                        }),
                        Ok(Command::SendImage {
                            chat,
                            width,
                            height,
                            rgba,
                            view_once,
                            caption,
                            quoting,
                            ..
                        }) => emit(Event::SendRefused {
                            chat,
                            quoting,
                            unsent: crate::backend::Unsent::Image {
                                width,
                                height,
                                rgba,
                                view_once,
                                caption,
                            },
                            reason: crate::backend::Refusal::Offline,
                        }),
                        Ok(Command::LoadLatest(chat)) => emit(Event::BeeperHistoryState {
                            chat,
                            error: Some("Beeper is not connected yet".into()),
                        }),
                        Ok(Command::LoadRestoredChat { chat, token }) => {
                            emit(Event::BeeperRestoredHistory {
                                chat,
                                token,
                                success: false,
                            })
                        }
                        Ok(Command::BeeperMedia(job)) => emit(Event::BeeperMediaProgress {
                            local: job.local,
                            member: job.member,
                            state: crate::pending_media::State::NotSubmitted(NOT_CONNECTED.into()),
                        }),
                        Ok(Command::BeeperForward {
                            generation, items, ..
                        }) => {
                            for (index, _) in items {
                                emit(Event::BeeperForwardProgress {
                                    generation,
                                    index,
                                    state: crate::composed_forward::State::FailedBeforeSend(
                                        NOT_CONNECTED.into(),
                                    ),
                                });
                            }
                        }
                        // Not listed: the app asks again later (#701).
                        Ok(Command::ListScheduled { quiet: true, .. }) => {
                            emit(Event::ScheduledListFailed { quiet: true })
                        }
                        Ok(command) => match refuse_unsupported_payload(command) {
                            Err(event) => emit(*event),
                            Ok(_) => emit(Event::Failed(Failure::NotConnected)),
                        },
                        Err(tokio::sync::mpsc::error::TryRecvError::Disconnected) => return,
                        Err(tokio::sync::mpsc::error::TryRecvError::Empty) => {}
                    }
                    // A command sent by the UI wakes this thread at once (see
                    // `Backend::send`); the timeout only paces the timer checks.
                    std::thread::park_timeout(LOOP_TICK);
                }
            }
        }
    };
    emit(Event::BeeperAccounts {
        origin: api.base_url.clone(),
        accounts: account_inventory(&accounts),
    });
    let me = accounts.first().and_then(|a| a.user.clone());
    emit(Event::Link(LinkStatus::Connected));
    if api.read_only {
        emit(Event::Info(
            "Beeper read-only mode: sends, typing and read-state changes are blocked".into(),
        ));
    }
    emit(Event::Me {
        id: me.as_ref().map(|u| u.id.clone()).unwrap_or_default(),
        lid: None,
        name: me.as_ref().and_then(|u| u.full_name.clone()),
        about: None,
    });
    // Nothing is synced, archived locally, or pinned here yet.
    emit(Event::Syncing(false));
    // Do not impose WhatsApp's three-pin cap on unrelated Beeper accounts.
    // Beeper itself remains authoritative about its supported limits.
    emit(Event::PinLimit(usize::MAX));
    // The favorites bar's order persists beside the drafts: Beeper has no
    // favorites of its own, so the archive is the only copy.
    emit(favorites_at_start(draft_store.as_ref().map(|store| {
        let stored = store.favorites();
        stored.map(|all| all.into_iter().map(|favorite| favorite.chat).collect())
    })));

    emit(Event::Contacts(Vec::new()));

    let mut search_cache = std::collections::HashMap::<String, CachedSearch>::new();
    let mut chat_search_cache = (String::new(), CachedSearch::default());
    let mut read_sync = crate::read_sync::ReadSync::default();
    // Push feed: an event applies its payload at once and the next tick
    // polls too, so a changed or missing feed costs latency, never data.
    // Skipped in tests, whose fake servers do not speak WebSocket.
    let (feed_wake, feed_events) = std::sync::mpsc::channel();
    let _feed = (!cfg!(test))
        .then(|| ws::spawn(&cfg.base_url, &cfg.token, feed_wake))
        .flatten();
    let mut pending_storage: Option<(u64, bool)> = None;
    // Downloads the worker's queue had no room for wait here, not fail.
    // A viewer-album request waits for a busy gallery worker instead of failing.
    let mut gallery_backlog = GalleryBacklog::default();

    // The timed reads run beside this worker, so a slow one never holds up
    // a send (polls.rs).
    let polls = polls::Polls::new(
        api.clone(),
        accounts,
        &history,
        events.clone(),
        waker.clone(),
    );
    // From here on, history commands skip this worker's queue (history.rs).
    let mut commands = history.split(commands, std::thread::current());
    loop {
        polls.bury(history.take_dead());
        if let Some(connected) = polls.take_connected() {
            read_sync.connection_state(connected);
        }
        if let Some((chat, around, _)) = gallery_backlog.flush(&gallery_tx) {
            emit(Event::BeeperViewerMedia {
                chat,
                around,
                result: Err("Media history is busy; try the arrow again".into()),
            });
        }
        loop {
            let cmd = match commands.try_recv() {
                Ok(command) => command,
                Err(tokio::sync::mpsc::error::TryRecvError::Empty) => break,
                Err(tokio::sync::mpsc::error::TryRecvError::Disconnected) => return,
            };
            crate::perf::started(queued.as_deref(), &cmd);
            let cmd = match refuse_unsupported_payload(cmd) {
                Ok(cmd) => cmd,
                Err(event) => {
                    emit(*event);
                    continue;
                }
            };
            let _span = crate::perf::command(&cmd);
            let quick_reply = matches!(&cmd, Command::SendQuickReply { .. });
            let cmd = match cmd {
                Command::SendQuickReply {
                    chat,
                    text,
                    quoting,
                } => Command::SendText {
                    draft: None,
                    chat,
                    text,
                    quoting: Some(quoting),
                    mentions: Vec::new(),
                },
                cmd => cmd,
            };
            match cmd {
                Command::BeeperMedia(job) => {
                    // The window hands over at most 128 at a time.
                    if let Err(std::sync::mpsc::SendError(job)) = pending_media_tx.send(job) {
                        emit(Event::BeeperMediaProgress {
                            local: job.local,
                            member: job.member,
                            state: crate::pending_media::State::NotSubmitted(
                                "Upload queue unavailable; nothing submitted".into(),
                            ),
                        });
                    }
                }
                Command::Shutdown => return,
                command @ (Command::WriteDraftState { .. } | Command::SaveDraft { .. }) => {
                    let _ = local_draft_command(
                        command,
                        shelves_loaded,
                        &mut draft_store,
                        &draft_path,
                        &api.base_url,
                        &emit,
                        &mut draft_warning_shown,
                    );
                }
                Command::SetFavorite(chat, favorite) => {
                    if draft_store.is_none() {
                        match crate::archive::Archive::open_drafts(&draft_path) {
                            Ok(store) => draft_store = Some(store),
                            Err(_) => {
                                emit(Event::Failed(Failure::FavoritesNotSaved));
                                continue;
                            }
                        }
                    }
                    if let Some(store) = &draft_store {
                        match store
                            .set_favorite(&chat, favorite)
                            .map(|_| store.favorites())
                        {
                            Ok(Ok(favorites)) => emit(Event::Favorites(
                                favorites
                                    .into_iter()
                                    .map(|favorite| favorite.chat)
                                    .collect(),
                            )),
                            Ok(Err(e)) => {
                                log::warn!("favorites: {e}");
                                emit(Event::Failed(Failure::FavoritesNotSaved));
                            }
                            Err(e) => {
                                log::warn!("favorites: {e}");
                                emit(Event::Failed(Failure::FavoritesNotSaved));
                            }
                        }
                    }
                }
                Command::MoveFavorite { chat, position } => {
                    // No archive yet means no stored favorites, so a move
                    // is a no-op; the interface already shows its own.
                    if let Some(store) = &draft_store {
                        match store.reorder_favorite(&chat, position) {
                            Ok(Some(favorites)) => emit(Event::Favorites(
                                favorites
                                    .into_iter()
                                    .map(|favorite| favorite.chat)
                                    .collect(),
                            )),
                            Ok(None) => {}
                            Err(e) => {
                                log::warn!("favorites: {e}");
                                emit(Event::Failed(Failure::FavoritesNotSaved));
                            }
                        }
                    }
                }
                Command::LoadStorageStats { token } => pending_storage = Some((token, false)),
                Command::ClearMediaCache { token } => pending_storage = Some((token, true)),
                Command::WatchBeeperChats(chats) => {
                    polls.watch(chats.into_iter().take(8).collect());
                }
                command @ (Command::SaveSnapshot(_) | Command::ClearSnapshot) => {
                    if draft_store.is_none() {
                        // Without the keyring there is nothing safe to write to.
                        match crate::archive::Archive::open_drafts(&draft_path) {
                            Ok(store) => draft_store = Some(store),
                            Err(_) => continue,
                        }
                    }
                    if let Some(store) = &draft_store
                        && let Err(e) = store.apply_snapshot_command(&api.base_url, command)
                    {
                        emit(Event::Info(e));
                    }
                }
                Command::MirrorPins(pins) => {
                    if draft_store.is_none() {
                        match crate::archive::Archive::open_drafts(&draft_path) {
                            Ok(store) => draft_store = Some(store),
                            Err(_) => {
                                emit(Event::Failed(Failure::FavoritesNotSaved));
                                continue;
                            }
                        }
                    }
                    if let Some(store) = &draft_store {
                        let mut changed = false;
                        for (chat, pinned) in &pins {
                            match store.mirror_pin(chat, *pinned) {
                                Ok(did) => changed |= did,
                                Err(e) => {
                                    log::warn!("favorites: {e}");
                                    emit(Event::Failed(Failure::FavoritesNotSaved));
                                    break;
                                }
                            }
                        }
                        if changed {
                            match store.favorites() {
                                Ok(favorites) => emit(Event::Favorites(
                                    favorites
                                        .into_iter()
                                        .map(|favorite| favorite.chat)
                                        .collect(),
                                )),
                                Err(e) => {
                                    log::warn!("favorites: {e}");
                                    emit(Event::Failed(Failure::FavoritesNotSaved));
                                }
                            }
                        }
                    }
                }
                // The router already handed the page to the history threads
                // (history.rs); here it only names the chat to poll.
                Command::LoadChat { chat, .. } => polls.open(chat),
                // The router hands these to the history threads.
                Command::LoadRestoredChat { .. }
                | Command::LoadLatest(_)
                | Command::LoadUntil { .. }
                | Command::FetchOlder { .. }
                | Command::ResolveQuotes { .. } => {}
                Command::BeeperResumeForwards(marks) => {
                    for mark in crate::composed_forward::unresolved_marks(marks, &api.base_url) {
                        polls.follow(
                            mark.member.chat,
                            mark.message,
                            polls::Follow::Forward(mark.member.account),
                        );
                    }
                }
                Command::BeeperForward {
                    generation,
                    prepared,
                    append_at,
                    items,
                } => {
                    if let Err(error) =
                        forward_tx.try_send((generation, prepared, append_at, items))
                    {
                        let (generation, _, _, items) = match error {
                            std::sync::mpsc::TrySendError::Full(value)
                            | std::sync::mpsc::TrySendError::Disconnected(value) => value,
                        };
                        for (index, _) in items {
                            emit(Event::BeeperForwardProgress {
                                generation,
                                index,
                                state: crate::composed_forward::State::FailedBeforeSend(
                                    "Forward queue is busy; nothing submitted for this item".into(),
                                ),
                            });
                        }
                    }
                }
                Command::SendText {
                    draft,
                    chat,
                    text,
                    quoting,
                    mentions,
                } => {
                    if quoting
                        .as_ref()
                        .is_some_and(|q| q.source_chat(&chat) != chat)
                    {
                        if quick_reply {
                            emit(Event::Failed(Failure::QuickReply {
                                text,
                                why: QuickReplyFailure::QuoteUnavailable,
                            }));
                            continue;
                        }
                        emit(Event::SendRefused {
                            chat,
                            quoting,
                            unsent: super::Unsent::Text(text),
                            reason: super::Refusal::QuoteUnavailable,
                        });
                        continue;
                    }
                    match api.send_text(
                        &chat,
                        &text,
                        quoting.as_ref().map(|q| q.id.as_str()),
                        &mentions,
                    ) {
                        Ok(accepted) => {
                            let target = if accepted.chat.is_empty() {
                                chat.clone()
                            } else {
                                accepted.chat
                            };
                            polls.follow(target, accepted.pending_id, polls::Follow::Text(draft));
                        }
                        Err(e) => {
                            if not_found(&e) {
                                polls.bury([chat.clone()]);
                            }
                            if quick_reply {
                                log::warn!("quick reply: {e}");
                                emit(Event::Failed(Failure::QuickReply {
                                    text,
                                    why: QuickReplyFailure::Unclear,
                                }));
                            } else {
                                log::warn!("message not sent: {e}");
                                emit(Event::BeeperSendUncertain {
                                    chat: chat.clone(),
                                    text,
                                    quoting,
                                    mentions,
                                    reason: refusal_of(&e),
                                });
                            }
                        }
                    }
                    // Pull the echo (and anything else new) straight away,
                    // unless a page of this chat is still loading: the poll
                    // after it brings the echo.
                    match history.lane(&chat, |cursors| {
                        polls.with_applied(&chat, |applied| {
                            poll_newer(&api, &chat, cursors, applied, &emit)
                        })
                    }) {
                        Some(true) => polls.bury([chat]),
                        Some(false) => {}
                        // A poll of the chat may be on the way that asked
                        // before the send: the next one follows it at once.
                        None => polls.messages_due(),
                    }
                }
                // Off this worker, so a slow scheduler never holds up a chat.
                command @ (Command::ListScheduled { .. }
                | Command::ScheduledAction { .. }
                | Command::ScheduleSend { .. }) => scheduler.submit(command),
                Command::SetBeeperReminder {
                    chat,
                    at,
                    unless_reply,
                } => {
                    let done = match (&at, unless_reply) {
                        (None, _) => REMINDER_CLEARED,
                        (_, true) => REMINDER_SET_UNLESS_REPLY,
                        (_, false) => REMINDER_SET,
                    };
                    let path = format!("/v1/chats/{}/reminders", encode_segment(&chat));
                    let result = if let Some(at) = at {
                        if jiff::Timestamp::from_str(&at).is_err() {
                            emit(Event::Info(
                                "Invalid reminder timestamp; nothing sent".into(),
                            ));
                            continue;
                        }
                        api.post(&path, serde_json::json!({"reminder":{"remindAt":at,"dismissOnIncomingMessage":unless_reply}}))
                    } else {
                        api.mutate(reqwest::Method::DELETE, &path, None)
                    };
                    match result {
                        Ok(()) => emit(Event::Info(done.into())),
                        Err(e) => {
                            log::warn!("reminder change failed: {e}");
                            emit(Event::Error(REMINDER_FAILED.into()));
                        }
                    }
                }
                command @ (Command::SetArchived(..) | Command::BatchArchive { .. }) => {
                    let (chat, value, request, expected) = match command {
                        Command::SetArchived(chat, value) => (chat, value, None, None),
                        Command::BatchArchive {
                            request,
                            chat,
                            expected,
                        } => (chat, true, Some(request), Some(expected)),
                        _ => unreachable!(),
                    };
                    let result = api.get_chat(&chat).and_then(|state| {
                        if !mutation_identity_matches(expected.as_ref(), &state, &api.base_url) {
                            return Err("Chat identity changed; nothing sent".into());
                        }

                        if state.capabilities.as_ref().and_then(|caps| caps.mutations.archive) != Some(true) {
                            return Err("Archive capability unknown or unsupported; nothing sent".into());
                        }
                        api.post(&format!("/v1/chats/{}/archive", encode_segment(&chat)), serde_json::json!({"archived": value}))?;
                        let shown = api.get_chat(&chat)?;
                        if shown.is_archived != value { return Err("Archive request accepted, but state is not confirmed; check before retrying".into()); }
                        Ok(())
                    });
                    emit(Event::MutationResult {
                        request,
                        archived: Some(value),
                        chat: chat.clone(),
                        message: None,
                        everyone: false,
                        result: result.clone(),
                    });
                    if let Err(error) = &result {
                        // The mutation result carries this failure to the app,
                        // which logs it and shows it only in Debug mode.
                        log::warn!("archive request failed or uncertain for chat {chat}: {error}");
                    }
                    api.refresh_chat(&chat, &polls.accounts(), &emit);
                    polls.chats_due();
                }
                Command::SetPinned(chat, value) => {
                    if let Err(e) = api.change_chat(&chat, "isPinned", value) {
                        emit(Event::Info(e));
                    }
                    api.refresh_chat(&chat, &polls.accounts(), &emit);
                    polls.chats_due();
                }
                Command::SetMuted(chat, until) => {
                    if until.is_some_and(|v| v != 0) {
                        emit(Event::Info(
                            "Beeper supports indefinite mute only; no timed mute was sent".into(),
                        ));
                        api.refresh_chat(&chat, &polls.accounts(), &emit);
                    } else {
                        let expected = until.is_some();
                        // A forever mute is also a local promise ("Hide and
                        // mute indefinitely"): what the bridge drops still
                        // holds here.
                        let held = until == Some(0);
                        match api.change_chat(&chat, "isMuted", expected) {
                            Ok(Some(echo)) => {
                                if echo != expected {
                                    emit(Event::Info(Api::unconfirmed_change(
                                        if expected { "mute" } else { "unmute" },
                                        held,
                                    )));
                                }
                                api.refresh_chat(&chat, &polls.accounts(), &emit);
                            }
                            // No echo to check: the chat's own record answers.
                            Ok(None) => {
                                match api.get_chat(&chat) {
                                    Ok(state) => {
                                        if let Some(report) = Api::unconfirmed_state(
                                            "isMuted",
                                            expected,
                                            state.is_muted,
                                            held,
                                        ) {
                                            emit(Event::Info(report));
                                        }
                                    }
                                    Err(e) => emit(Event::Info(e)),
                                }
                                api.refresh_chat(&chat, &polls.accounts(), &emit);
                            }
                            Err(e) => {
                                emit(Event::Info(e));
                                api.refresh_chat(&chat, &polls.accounts(), &emit);
                            }
                        }
                    }
                    polls.chats_due();
                }
                Command::PrepareEdit {
                    chat,
                    id,
                    account,
                    request,
                } => {
                    let result = api
                        .get_message(&chat, &id)
                        .map_err(|_| crate::rich_edit::Error::Unavailable)
                        .and_then(|wire| editable_markdown(&wire, &chat, &id, &account));
                    emit(Event::BeeperEditPrepared {
                        chat,
                        id,
                        request,
                        result,
                    });
                }
                Command::EditText {
                    chat,
                    id,
                    text,
                    mentions,
                } => {
                    let id = crate::model::attachment_part(&id).0.to_owned();
                    let result = if !mentions.is_empty() {
                        Err("Beeper mention edits are not supported; no edit sent".into())
                    } else {
                        api.mutate(
                            reqwest::Method::PUT,
                            &format!(
                                "/v1/chats/{}/messages/{}",
                                encode_segment(&chat),
                                encode_segment(&id)
                            ),
                            Some(serde_json::json!({"text": text})),
                        )
                    };
                    match result {
                        Ok(()) => api.refresh_message(&chat, &id, &emit),
                        Err(e) => {
                            log::warn!("edit not confirmed: {e}");
                            emit(Event::BeeperEditUncertain { chat, id, text });
                        }
                    }
                }
                command @ (Command::Revoke { .. }
                | Command::DeleteLocal { .. }
                | Command::BatchDelete { .. }) => {
                    let (chat, id, everyone, request, expected) = match command {
                        Command::Revoke { chat, id } => (chat, id, true, None, None),
                        Command::DeleteLocal { chat, id } => (chat, id, false, None, None),
                        Command::BatchDelete {
                            expected,
                            request,
                            chat,
                            id,
                            everyone,
                        } => (chat, id, everyone, Some(request), Some(expected)),
                        _ => unreachable!(),
                    };
                    // A split part's delete removes the whole bridge message:
                    // the bridge knows no per-attachment delete.
                    let (wire_id, _) = crate::model::attachment_part(&id);
                    let wire_id = wire_id.to_owned();
                    let result = api.get_chat(&chat).and_then(|state| {
                        if !mutation_identity_matches(expected.as_ref(), &state, &api.base_url) {
                            return Err("Chat identity changed; nothing sent".into());
                        }

                        let caps = state
                            .capabilities
                            .as_ref()
                            .map(|caps| caps.mutations.clone())
                            .unwrap_or_default();
                        let message = api.get_message(&chat, &wire_id)?;
                        if message.id != wire_id
                            || (!message.chat_id.is_empty() && message.chat_id != chat)
                        {
                            return Err("Message identity changed; nothing sent".into());
                        }
                        if message.is_deleted {
                            // Selecting several parts of one bridge message
                            // deletes it once per part; after the first delete
                            // the rest meet its tombstone, which is the end
                            // state they asked for.
                            return Ok(());
                        }
                        if message.is_hidden || never_final(&message) {
                            return Err("Message is hidden or not final; nothing sent".into());
                        }
                        let mapped = api.map_message(&message, &chat);
                        if let Some(why) = caps.delete_refusal(
                            everyone,
                            mapped.from_me,
                            mapped.timestamp,
                            crate::util::now(),
                        ) {
                            return Err(format!("{why}; nothing sent"));
                        }
                        api.mutate(
                            reqwest::Method::DELETE,
                            &format!(
                                "/v1/chats/{}/messages/{}?forEveryone={everyone}",
                                encode_segment(&chat),
                                encode_segment(&wire_id)
                            ),
                            None,
                        )
                    });
                    emit(Event::MutationResult {
                        request,
                        archived: None,
                        chat: chat.clone(),
                        message: Some(id.clone()),
                        everyone,
                        result: result.clone(),
                    });
                    match result {
                        Ok(()) => emit(Event::MessageDeleted { chat, id: wire_id }),
                        Err(error) => {
                            // The mutation result carries this failure to the
                            // app, which logs it and shows it only in Debug mode.
                            log::warn!("delete failed or uncertain for chat {chat}: {error}");
                        }
                    }
                }
                Command::React {
                    chat,
                    message,
                    emoji,
                } => {
                    // A reaction to any part of a split message reacts to the
                    // one bridge message behind them.
                    let message = crate::model::attachment_part(&message).0.to_owned();
                    // The network knows a picture by its key, which the
                    // reaction already on the message has.
                    let key = if crate::model::is_reaction_name(&emoji) {
                        api.get_message(&chat, &message).ok().and_then(|wire| {
                            let same = |r: &&BeeperReaction| r.shown().as_ref() == Some(&emoji);
                            let found = wire.reactions.iter().find(same);
                            found.map(|r| r.reaction_key.clone())
                        })
                    } else {
                        Some(emoji)
                    };
                    let Some(key) = key else {
                        emit(Event::Info(REACTION_GONE.into()));
                        continue;
                    };
                    match api.post(
                        &format!(
                            "/v1/chats/{}/messages/{}/reactions",
                            encode_segment(&chat),
                            encode_segment(&message)
                        ),
                        serde_json::json!({"reactionKey": key}),
                    ) {
                        Ok(()) => api.refresh_message(&chat, &message, &emit),
                        Err(e) => {
                            log::warn!("reaction not added: {e}");
                            emit(Event::Info(REACTION_NOT_ADDED.into()));
                        }
                    }
                }
                Command::Unreact {
                    chat,
                    message,
                    emoji,
                } => {
                    let message = crate::model::attachment_part(&message).0.to_owned();
                    let wire = api.get_message(&chat, &message);
                    let chat_wire = api.get_chat(&chat);
                    let key = wire.ok().zip(chat_wire.ok()).and_then(|(wire, chat_wire)| {
                        if !reaction_source_matches(&wire, &chat_wire, &chat) {
                            log::warn!(
                                "reaction removal: source identity mismatch; no removal sent"
                            );
                            return None;
                        }
                        let accounts = polls.accounts();
                        let account_own = accounts
                            .iter()
                            .find(|a| a.account_id == chat_wire.account_id)
                            .and_then(|a| a.user.as_ref())
                            .map(|u| u.id.as_str());
                        current_own_reaction_key(&wire, &chat_wire, account_own, &emoji)
                    });
                    if let Some(key) = key {
                        match api.mutate(
                            reqwest::Method::DELETE,
                            &format!(
                                "/v1/chats/{}/messages/{}/reactions/{}",
                                encode_segment(&chat),
                                encode_segment(&message),
                                encode_segment(&key)
                            ),
                            None,
                        ) {
                            Ok(()) => api.refresh_message(&chat, &message, &emit),
                            Err(e) => {
                                log::warn!("reaction not removed: {e}");
                                emit(Event::Info(REACTION_NOT_REMOVED.into()));
                            }
                        }
                    } else {
                        emit(Event::Info(REACTION_NOT_YOURS.into()));
                    }
                }
                Command::MarkRead { chat, receipts } => {
                    // The API cannot separate marking read from sending a network
                    // read receipt. Respect the account's privacy switch.
                    if !receipts {
                        continue;
                    }
                    match read_sync.mark(&chat, api.read_only, || api.mark_read(&chat)) {
                        crate::read_sync::Outcome::Failed(error) => {
                            log::warn!("could not mark a chat as read: {error}");
                            emit(Event::Failed(Failure::MarkRead));
                        }
                        crate::read_sync::Outcome::Unavailable => {
                            // Do not expose source identifiers or call this a
                            // delivered receipt. Reconnect starts a fresh scope.
                            log::warn!(
                                "Beeper read synchronization unavailable for one source until reconnect"
                            );
                        }
                        crate::read_sync::Outcome::Synced | crate::read_sync::Outcome::Skipped => {}
                    }
                }
                Command::MarkUnread(chat) => {
                    if let Err(e) = api.mark_unread(&chat)
                        && !api.read_only
                    {
                        log::warn!("could not mark a chat as unread: {e}");
                        emit(Event::Failed(Failure::MarkUnread));
                    }
                }
                Command::Composing { chat, composing } => {
                    let _ = api.typing(&chat, composing);
                }
                Command::ListChatShared { chat, request } => {
                    if let Err(error) = shared_tx.try_send((chat, request)) {
                        let (std::sync::mpsc::TrySendError::Full((_, request))
                        | std::sync::mpsc::TrySendError::Disconnected((_, request))) = error;
                        emit(Event::ChatShared {
                            request,
                            result: Err("Shared-items history is busy; try again".into()),
                        });
                    }
                }
                Command::SearchLinkedMessages {
                    request,
                    members,
                    query,
                    from,
                    until,
                } => {
                    linked_search.start(request, members, query, from, until);
                }
                Command::StopLinkedSearch => linked_search.stop(),
                Command::SearchChatMessages {
                    chat,
                    query,
                    from,
                    until,
                } => {
                    chat_search_cache = (
                        format!("{chat}\0{query}\0{from:?}\0{until:?}"),
                        CachedSearch::default(),
                    );
                    run_chat_search_cached(
                        &api,
                        chat,
                        query,
                        from,
                        until,
                        &emit,
                        &mut chat_search_cache.1,
                    );
                }
                Command::SearchChatMessagesMore {
                    chat,
                    query,
                    from,
                    until,
                } => {
                    let key = format!("{chat}\0{query}\0{from:?}\0{until:?}");
                    if chat_search_cache.0 == key {
                        run_chat_search_cached(
                            &api,
                            chat,
                            query,
                            from,
                            until,
                            &emit,
                            &mut chat_search_cache.1,
                        );
                    }
                }
                Command::SearchMessages { query } => {
                    if search_cache.len() > 8 {
                        search_cache.retain(|_, cache| cache.pages > 1);
                    }
                    let cache = search_cache.entry(query.clone()).or_default();
                    *cache = CachedSearch::default();
                    run_message_search_cached(&api, query, &emit, cache);
                }
                Command::SearchMessagesMore { query } => {
                    let cache = search_cache.entry(query.clone()).or_default();
                    run_message_search_cached(&api, query, &emit, cache);
                }
                Command::Picked {
                    chat,
                    paths,
                    documents,
                } => emit(Event::Picked {
                    chat,
                    paths,
                    documents,
                }),
                Command::WatchReceipts(Some((chat, message))) => {
                    // From a side thread, so a slow answer never stalls the
                    // worker. A failure answers too: then nobody is named.
                    let api = api.clone();
                    let events = events.clone();
                    let waker = waker.clone();
                    std::thread::spawn(move || {
                        let recipients = match api.get_message(&chat, &message) {
                            Ok(wire) => recipients_of(&wire),
                            Err(error) => {
                                log::info!("could not ask who read a message: {error}");
                                Vec::new()
                            }
                        };
                        let _ = events.send(Event::Receipts(crate::model::MessageReceipts {
                            chat,
                            message,
                            recipients,
                        }));
                        waker.wake();
                    });
                }
                Command::PreviewBeneath { chat, last, hidden } => {
                    let api = api.clone();
                    let events = events.clone();
                    let waker = waker.clone();
                    std::thread::spawn(move || match api.list_messages(&chat, None, None) {
                        Ok(mut page) => {
                            page.items.retain(|item| {
                                !hidden
                                    .iter()
                                    .any(|id| crate::model::attachment_part(id).0 == item.id)
                            });
                            let shown = match api.preview_of(&chat, &page.items) {
                                Some(Event::ChatPreview { last, .. }) => Some(last),
                                _ => None,
                            };
                            let _ = events.send(Event::PreviewBeneath { chat, last, shown });
                            waker.wake();
                        }
                        Err(error) => log::info!("could not ask for an earlier message: {error}"),
                    });
                }
                Command::LoadMembers(chat) => {
                    // From a side thread, like the receipts above.
                    let api = api.clone();
                    let events = events.clone();
                    let waker = waker.clone();
                    std::thread::spawn(move || match api.group_members(&chat) {
                        Ok(group) => {
                            let _ = events.send(Event::GroupMembers {
                                chat,
                                members: group.participants,
                                names: group.participant_names,
                            });
                            waker.wake();
                        }
                        Err(error) => log::info!("could not ask who is in a group: {error}"),
                    });
                }
                Command::PickFiles { chat, documents } => {
                    // The picker is a desktop dialog, shown from a side
                    // thread so a slow answer never stalls the worker.
                    let events = events.clone();
                    let waker = waker.clone();
                    std::thread::spawn(move || {
                        let paths = rfd::FileDialog::new()
                            .set_title("Attach to chat")
                            .pick_files()
                            .unwrap_or_default();
                        let _ = events.send(Event::Picked {
                            chat,
                            paths,
                            documents,
                        });
                        waker.wake();
                    });
                }
                Command::SendFiles {
                    chat,
                    paths,
                    documents,
                    view_once,
                    caption,
                    mentions,
                    quoting,
                } => {
                    if quoting
                        .as_ref()
                        .is_some_and(|q| q.source_chat(&chat) != chat)
                    {
                        emit(Event::SendRefused {
                            chat,
                            quoting,
                            unsent: crate::backend::Unsent::Files {
                                paths,
                                documents,
                                view_once,
                                caption,
                            },
                            reason: crate::backend::Refusal::QuoteUnavailable,
                        });
                        continue;
                    }
                    // The app words the refusal; the files come back still
                    // view-once, as its own refusal leaves them.
                    if view_once {
                        emit(Event::SendRefused {
                            chat,
                            quoting,
                            unsent: crate::backend::Unsent::Files {
                                paths,
                                documents,
                                view_once,
                                caption,
                            },
                            reason: crate::backend::Refusal::UnsupportedViewOnce,
                        });
                        continue;
                    }
                    if let Err(error) = upload_tx.try_send((
                        chat, paths, documents, caption, None, quoting, false, mentions,
                    )) {
                        let (chat, paths, documents, caption, _, quoting, _, _) = match error {
                            std::sync::mpsc::TrySendError::Full(batch)
                            | std::sync::mpsc::TrySendError::Disconnected(batch) => batch,
                        };
                        emit(Event::BeeperFilesUncertain {
                            chat,
                            paths,
                            documents,
                            caption,
                            quoting,
                            reason: super::Refusal::Busy,
                        });
                    }
                }
                Command::SendImage {
                    chat,
                    width,
                    height,
                    rgba,
                    view_once,
                    caption,
                    mentions,
                    quoting,
                } => {
                    if quoting
                        .as_ref()
                        .is_some_and(|q| q.source_chat(&chat) != chat)
                    {
                        emit(Event::SendRefused {
                            chat,
                            quoting,
                            unsent: crate::backend::Unsent::Image {
                                width,
                                height,
                                rgba,
                                view_once,
                                caption,
                            },
                            reason: crate::backend::Refusal::QuoteUnavailable,
                        });
                        continue;
                    }
                    // A pasted image encodes to a temporary JPEG and takes the
                    // same upload pipeline as a picked file. The unsupported
                    // gate has already returned view-once; a quote and the
                    // caption's mentions ride along to the first (and only)
                    // file.
                    let encoded = encode_pasted_image(width, height, &rgba);
                    match encoded {
                        Ok(path) => {
                            if let Err(error) = upload_tx.try_send((
                                chat.clone(),
                                vec![path],
                                false,
                                caption.clone(),
                                None,
                                quoting.clone(),
                                true,
                                mentions,
                            )) {
                                let batch = match error {
                                    std::sync::mpsc::TrySendError::Full(batch)
                                    | std::sync::mpsc::TrySendError::Disconnected(batch) => batch,
                                };
                                emit(Event::BeeperFilesUncertain {
                                    chat: batch.0,
                                    paths: batch.1,
                                    documents: false,
                                    caption: batch.3,
                                    quoting: batch.5,
                                    reason: super::Refusal::Busy,
                                });
                            }
                        }
                        Err(_) => emit(Event::SendRefused {
                            chat,
                            quoting,
                            unsent: crate::backend::Unsent::Image {
                                width,
                                height,
                                rgba,
                                view_once,
                                caption,
                            },
                            reason: crate::backend::Refusal::UnsupportedBackend,
                        }),
                    }
                }
                Command::RecentStickers => {
                    emit(sticker_shelves(&dirs));
                }
                Command::RemoveRecentSticker { path } => {
                    if let Err(error) =
                        super::sticker_store::forget(&dirs.recent_sticker_dir(), &path)
                    {
                        log::warn!("could not take a sticker off Recent: {error}");
                    }
                    emit(sticker_shelves(&dirs));
                }
                Command::SendTypedMedia {
                    chat,
                    path,
                    kind,
                    caption,
                    quoting,
                } => {
                    if let Err(error) = typed_tx.try_send((chat, path, kind, caption, quoting)) {
                        let (chat, path, kind, caption, quoting) = match error {
                            std::sync::mpsc::TrySendError::Full(item)
                            | std::sync::mpsc::TrySendError::Disconnected(item) => item,
                        };
                        emit(Event::TypedMediaUncertain {
                            chat,
                            path,
                            kind,
                            caption,
                            quoting,
                            reason: super::Refusal::Busy,
                        });
                    }
                }
                Command::SendVoice {
                    chat,
                    samples,
                    quoting,
                } => {
                    if quoting
                        .as_ref()
                        .is_some_and(|q| q.source_chat(&chat) != chat)
                    {
                        emit(Event::SendRefused {
                            chat,
                            quoting,
                            unsent: crate::backend::Unsent::Voice(samples),
                            reason: crate::backend::Refusal::QuoteUnavailable,
                        });
                        continue;
                    }
                    let mut recording = samples.clone();
                    crate::voice::normalize(&mut recording);
                    let seconds = (recording.len() as f64 / f64::from(crate::voice::RATE))
                        .round()
                        .max(1.0) as u32;
                    let file = crate::voice::encode(&recording).and_then(|bytes| {
                        crate::private_files::write_temporary(
                            &format!("voice-note-{}-", crate::util::now()),
                            ".ogg",
                            &bytes,
                        )
                        .map_err(|error| error.to_string())
                    });
                    match file {
                        Ok(path) => {
                            let voice = Some((seconds, quoting.clone(), samples.clone()));
                            let batch = (
                                chat.clone(),
                                vec![path],
                                false,
                                None,
                                voice,
                                None,
                                true,
                                Vec::new(),
                            );
                            if upload_tx.try_send(batch).is_err() {
                                emit(Event::SendRefused {
                                    chat,
                                    quoting,
                                    unsent: crate::backend::Unsent::Voice(samples),
                                    reason: crate::backend::Refusal::Busy,
                                });
                            }
                        }
                        Err(_) => emit(Event::SendRefused {
                            chat,
                            quoting,
                            unsent: crate::backend::Unsent::Voice(samples),
                            reason: crate::backend::Refusal::UnsupportedBackend,
                        }),
                    }
                }
                Command::LoadChatMedia {
                    chat,
                    around,
                    fresh,
                } => {
                    if let Some((chat, around, _)) =
                        gallery_backlog.submit(&gallery_tx, (chat, around, fresh))
                    {
                        emit(Event::BeeperViewerMedia {
                            chat,
                            around,
                            result: Err("Media history is busy; try the arrow again".into()),
                        });
                    }
                }
                Command::Download {
                    manual,
                    card,
                    chat,
                    message,
                } => {
                    let refused = media.submit(downloads::Job {
                        manual,
                        card,
                        chat,
                        message,
                        long: false,
                    });
                    if let Some(job) = refused {
                        emit(Event::Media {
                            card: job.card,
                            chat: job.chat,
                            message: job.message,
                            result: Err(DownloadError::Busy),
                        });
                    }
                }
                Command::FetchAvatar { id, full } => {
                    if let Err(std::sync::mpsc::SendError((id, full))) = avatar_tx.send((id, full))
                    {
                        emit(Event::Avatar {
                            id,
                            full,
                            path: None,
                            pixels: 0,
                        });
                    }
                }
                Command::CreatePoll { .. }
                | Command::VotePoll { .. }
                | Command::RefreshPoll { .. } => {
                    emit(Event::Failed(Failure::NotInBeeper));
                }
                Command::RemoveAccount => emit(Event::AccountRemoved),
                Command::Resumed => {
                    log::info!("woke from sleep: refreshing chats and messages now");
                    polls.all_due();
                }
                command @ (Command::CheckForUpdates { .. }
                | Command::InspectUpdate
                | Command::DownloadUpdate { .. }
                | Command::InstallUpdate { .. }) => {
                    super::update_commands::spawn(command, &events, &waker);
                }
                // No catch-all: a command nobody answers must not compile.
                // Each view asks once, so there is no watch to end.
                Command::WatchReceipts(None) => {}
                // Refused before this match, or sent on as text.
                Command::SendLocation { .. } | Command::SendQuickReply { .. } => {}
                // `Backend::send` hands these to `gif_search` and `local_files`.
                Command::SearchGifs { .. }
                | Command::InspectPicture { .. }
                | Command::ApplyPictureEdit { .. }
                | Command::PrepareGif { .. }
                | Command::PrepareClipboardImage(_)
                | Command::SaveAttachmentAs { .. }
                | Command::SaveAttachments { .. }
                | Command::OpenLog(_)
                | Command::PickNotificationSound { .. }
                | Command::PickChatSound(_)
                | Command::PickWallpaperImage
                | Command::RemoveWallpaperImage
                | Command::SaveSticker { .. }
                | Command::ForgetSticker { .. } => {}
            }
        }

        if let Some((token, clear)) = pending_storage.take() {
            let budget = if clear { 0 } else { cache_budget(&dirs) };
            let result = api.cache.trim(&dirs, budget);
            if let Err(e) = &result {
                log::warn!("could not trim the media cache: {e}");
                if clear {
                    emit(Event::Failed(Failure::ClearDownloads));
                }
            }
            emit(Event::StorageStats {
                stats: measure_cache(&dirs).ok(),
                token,
                cleared: clear && result.is_ok(),
            });
        }

        while let Ok((local, member, pending_id)) = pending_media_accepted_rx.try_recv() {
            polls.follow(
                member.chat.clone(),
                pending_id,
                polls::Follow::Media(local, member),
            );
        }
        while let Ok((chat, pending_id, account)) = forward_accepted_rx.try_recv() {
            polls.follow(chat, pending_id, polls::Follow::Forward(account));
        }
        while let Ok((chat, pending_id)) = accepted_rx.try_recv() {
            polls.follow(chat, pending_id, polls::Follow::Text(None));
        }
        let mut feed_woken = false;
        while let Ok(event) = feed_events.try_recv() {
            feed_woken = true;
            match event {
                ws::FeedEvent::Wake => {}
                ws::FeedEvent::Upserted { chat, entries } => {
                    if polls.is_dead(&chat) {
                        continue;
                    }
                    // Hydrated entries update the chat now, without an HTTP
                    // round trip. When the payload is unusable (ids only, a
                    // partial or misrouted entry) this does nothing and the
                    // ordinary poll below picks the event up instead. So does
                    // it while a page of the chat loads (`lane` gives `None`),
                    // so the event never lands ahead of that page.
                    let live = polls.is_live(&chat);
                    history.lane(&chat, |_| {
                        polls.with_applied(&chat, |applied| {
                            apply_feed_messages(&api, &chat, entries, live, applied, &emit)
                        })
                    });
                }
                ws::FeedEvent::Deleted { chat, ids } => {
                    for id in ids {
                        emit(Event::MessageDeleted {
                            chat: chat.clone(),
                            id,
                        });
                    }
                }
            }
        }
        if feed_woken {
            polls.feed_woke();
        }

        // A command sent by the UI wakes this thread at once (see
        // `Backend::send`); the timeout only paces the timer checks.
        std::thread::park_timeout(LOOP_TICK);
    }
}

/// Re-read a bounded cumulative result window on explicit Load more. Repeating
/// earlier pages keeps cursor state scoped to the exact query/filters and avoids
/// merging a stale response into a changed search. Stop on repeated/missing cursors.
/// A single API request per explicit Load more click. Keeps earlier pages and
/// cursors on the worker, so paging neither restarts the query nor blocks normal
/// chat updates behind a growing batch of already-fetched requests.
#[derive(Default)]
struct CachedSearch {
    page: Option<Page<BeeperMessage>>,
    pages: usize,
    seen: HashSet<String>,
}

impl CachedSearch {
    fn next(
        &mut self,
        api: &Api,
        mut params: Vec<(&str, String)>,
    ) -> Result<Page<BeeperMessage>, String> {
        let mut cursor = None;
        if let Some(page) = &self.page {
            if !page.has_more || self.pages >= 50 {
                return Ok(page.clone());
            }
            let next = page
                .oldest_cursor
                .as_ref()
                .filter(|c| !c.is_empty())
                .ok_or("Search continuation cursor unavailable; earlier results are kept")?;
            if self.seen.contains(next) {
                return Err("Search continuation did not advance; earlier results are kept".into());
            }
            params.push(("cursor", next.clone()));
            cursor = Some(next.clone());
        }
        let mut page: Page<BeeperMessage> = api.get("/v1/messages/search", &params)?;
        if page.has_more
            && page
                .oldest_cursor
                .as_ref()
                .is_some_and(|next| Some(next) == cursor.as_ref() || self.seen.contains(next))
        {
            return Err("Search continuation did not advance; earlier results are kept".into());
        }
        if let Some(old) = &self.page {
            let newer = std::mem::take(&mut page.items);
            page.items = old.items.clone();
            page.items.extend(newer);
        }
        let mut ids = HashSet::new();
        page.items
            .retain(|m| ids.insert((m.chat_id.clone(), m.id.clone())));
        if let Some(cursor) = cursor {
            self.seen.insert(cursor);
        }
        self.pages += 1;
        self.page = Some(page.clone());
        Ok(page)
    }
}

fn run_message_search_cached(
    api: &Api,
    query: String,
    emit: &dyn Fn(Event),
    cache: &mut CachedSearch,
) {
    let params = vec![
        ("query", query.clone()),
        ("excludeLowPriority", "false".into()),
    ];
    let result = cache.next(api, params);
    emit_message_search(api, query, emit, result, cache.pages);
}

#[allow(clippy::too_many_arguments)]
fn run_chat_search_cached(
    api: &Api,
    chat: ChatId,
    query: String,
    from: Option<i64>,
    until: Option<i64>,
    emit: &dyn Fn(Event),
    cache: &mut CachedSearch,
) {
    let result =
        chat_search_params(&chat, &query, from, until).and_then(|params| cache.next(api, params));
    emit_chat_search(api, chat, query, from, until, emit, result, cache.pages);
}

type GalleryRequest = (ChatId, Option<String>, bool);

/// One viewer-album request waits here when the gallery worker is mid-fetch,
/// instead of failing with "Media history is busy". The newest request wins,
/// and a parked `fresh` stays set so a dropped reset is never lost.
#[derive(Default)]
struct GalleryBacklog {
    waiting: Option<GalleryRequest>,
}

impl GalleryBacklog {
    /// Sends now if the worker has room, otherwise parks. Hands the request
    /// back only when the worker is gone.
    fn submit(
        &mut self,
        tx: &std::sync::mpsc::SyncSender<GalleryRequest>,
        request: GalleryRequest,
    ) -> Option<GalleryRequest> {
        let request = match self.waiting.take() {
            Some((_, _, fresh)) => (request.0, request.1, request.2 || fresh),
            None => request,
        };
        self.send(tx, request)
    }

    fn flush(
        &mut self,
        tx: &std::sync::mpsc::SyncSender<GalleryRequest>,
    ) -> Option<GalleryRequest> {
        let request = self.waiting.take()?;
        self.send(tx, request)
    }

    fn send(
        &mut self,
        tx: &std::sync::mpsc::SyncSender<GalleryRequest>,
        request: GalleryRequest,
    ) -> Option<GalleryRequest> {
        use std::sync::mpsc::TrySendError;
        match tx.try_send(request) {
            Ok(()) => None,
            Err(TrySendError::Full(request)) => {
                self.waiting = Some(request);
                None
            }
            Err(TrySendError::Disconnected(request)) => Some(request),
        }
    }
}

#[cfg(test)]
fn run_chat_search(
    api: &Api,
    chat: ChatId,
    query: String,
    from: Option<i64>,
    until: Option<i64>,
    emit: &dyn Fn(Event),
) {
    run_chat_search_cached(
        api,
        chat,
        query,
        from,
        until,
        emit,
        &mut CachedSearch::default(),
    );
}

fn chat_search_params(
    chat: &str,
    query: &str,
    from: Option<i64>,
    until: Option<i64>,
) -> Result<Vec<(&'static str, String)>, String> {
    let mut params = vec![
        ("query", query.to_string()),
        ("chatIDs", chat.to_string()),
        ("excludeLowPriority", "false".into()),
    ];
    if let Some(from) = from {
        // API is strictly-after; UI uses an inclusive second boundary.
        let time = jiff::Timestamp::from_second(from.checked_sub(1).ok_or("Invalid search date")?)
            .map_err(|_| "Invalid search date")?;
        params.push(("dateAfter", time.to_string()));
    }
    if let Some(until) = until {
        params.push((
            "dateBefore",
            jiff::Timestamp::from_second(until)
                .map_err(|_| "Invalid search date")?
                .to_string(),
        ));
    }
    Ok(params)
}

#[allow(clippy::too_many_arguments)]
fn emit_chat_search(
    api: &Api,
    chat: ChatId,
    query: String,
    from: Option<i64>,
    until: Option<i64>,
    emit: &dyn Fn(Event),
    result: Result<Page<BeeperMessage>, String>,
    pages: usize,
) {
    match result {
        Ok(page) => {
            // Check scope locally as well, even if a server ignores filters.
            let mut messages: Vec<Message> = page
                .items
                .iter()
                .filter(|m| !m.is_hidden && !m.is_deleted && m.chat_id == chat)
                .map(|m| api.map_message(m, &chat))
                .filter(|m| {
                    from.is_none_or(|from| m.timestamp >= from)
                        && until.is_none_or(|until| m.timestamp < until)
                })
                .collect();
            messages.sort_by_key(|m| std::cmp::Reverse(m.timestamp));
            emit(Event::ChatHits {
                chat: chat.clone(),
                query: query.clone(),
                from,
                until,
                messages,
                truncated: page.has_more && pages < 50,
            });
            if pages >= 50 && page.has_more {
                emit(Event::BeeperChatSearchError {
                    chat,
                    query,
                    from,
                    until,
                    error: crate::backend::SearchStop::PageLimit,
                });
            }
        }
        Err(error) => {
            log::warn!("message search in chat {chat} failed: {error}");
            emit(Event::BeeperChatSearchError {
                chat,
                query,
                from,
                until,
                error: crate::backend::SearchStop::Failed,
            })
        }
    }
}

#[cfg(test)]
fn run_message_search(api: &Api, query: String, emit: &dyn Fn(Event)) {
    run_message_search_cached(api, query, emit, &mut CachedSearch::default());
}

fn emit_message_search(
    api: &Api,
    query: String,
    emit: &dyn Fn(Event),
    result: Result<Page<BeeperMessage>, String>,
    pages: usize,
) {
    match result {
        Ok(page) => {
            let mut messages: Vec<Message> = page
                .items
                .iter()
                .filter(|m| !m.is_hidden && !m.is_deleted)
                .map(|m| api.map_message(m, ""))
                .collect();
            messages.sort_by_key(|m| std::cmp::Reverse(m.timestamp));
            emit(Event::BeeperSearchState {
                query: query.clone(),
                error: (pages >= 50 && page.has_more)
                    .then_some(crate::backend::SearchStop::PageLimit),
                truncated: page.has_more && pages < 50,
            });
            emit(Event::SearchHits { query, messages });
        }
        Err(error) => {
            log::warn!("message search failed: {error}");
            emit(Event::BeeperSearchState {
                query,
                error: Some(crate::backend::SearchStop::Failed),
                truncated: pages > 0 && pages < 50,
            })
        }
    }
}

#[cfg(test)]
fn refresh_inventory(api: &Api, accounts: &mut Vec<BeeperAccount>, emit: &dyn Fn(Event)) -> bool {
    read_inventory(api, accounts, emit).0
}

/// Reads the accounts and the chat list. Returns whether both answered, and
/// the listed chats.
fn read_inventory(
    api: &Api,
    accounts: &mut Vec<BeeperAccount>,
    emit: &dyn Fn(Event),
) -> (bool, Vec<ListedChat>) {
    let account_error = match api.accounts() {
        Ok(updated) => {
            *accounts = updated;
            emit(Event::BeeperAccounts {
                origin: api.base_url.clone(),
                accounts: account_inventory(accounts),
            });
            None
        }
        Err(error) => Some(error),
    };
    // Building the rows can ask for preview messages, so it counts as part of
    // the read: a change answered meanwhile must not be shown undone.
    let read = || {
        let page = api.list_chats()?;
        let label = network_labeller(&page.items, accounts);
        let chats: Vec<Chat> = page.items.iter().map(|c| api.map_chat(c, &label)).collect();
        drop(label);
        let listed = page.items.into_iter().map(|chat| ListedChat {
            chat: chat.id,
            unread: chat.unread_count > 0,
            newest: chat.preview,
        });
        Ok::<_, String>((chats, listed.collect()))
    };
    match api.settled(polls::RETRIES, read) {
        Ok((chats, listed)) => {
            let connected = account_error.is_none();
            if let Some(error) = account_error {
                emit(Event::Link(LinkStatus::Disconnected {
                    reason: format!(
                        "Beeper account inventory refresh failed; account labels may be stale: {error}"
                    ),
                }));
            } else {
                emit(Event::Link(LinkStatus::Connected));
            }
            emit(Event::Chats(chats));
            (connected, listed)
        }
        Err(error) => {
            emit(Event::Link(LinkStatus::Disconnected {
                reason: format!("Beeper chat refresh failed: {error}"),
            }));
            (false, Vec::new())
        }
    }
}

/// What the chat list tells of a chat, besides its row.
struct ListedChat {
    chat: ChatId,
    /// Whether the chat has anything unread.
    unread: bool,
    newest: Option<BeeperMessage>,
}

fn poll_media_send(
    api: &Api,
    local: &str,
    member: &crate::merged::Member,
    pending_id: &str,
    elapsed: Duration,
    emit: &dyn Fn(Event),
) -> bool {
    let mut keep = true;
    if let Ok(wire) = api.get_message(&member.chat, pending_id)
        && wire.account_id == member.account
        && wire.chat_id == member.chat
        && wire.is_sender == Some(true)
    {
        let message = api.map_message(&wire, &member.chat);
        // Delivery evidence is independent of attachment metadata availability.
        let explicit_success = wire.send_status.as_ref().is_some_and(|s| {
            s.status == "SUCCESS"
                || (!s.status.starts_with("FAIL_") && !s.delivered_to_users.is_empty())
        });
        // Some bridges never attach a sendStatus. A lookup that resolved to a
        // final ID of ours in this chat with no status at all is no longer a
        // pending echo and nothing says it failed (same rule as poll_pending_send).
        let resolved_without_status =
            wire.id != pending_id && !wire.id.is_empty() && wire.send_status.is_none();
        let complete = explicit_success || resolved_without_status;
        emit(Event::BeeperMediaResolved {
            local: local.to_owned(),
            member: member.clone(),
            message: Box::new(message),
            complete,
        });
        if complete {
            keep = false;
        } else if wire
            .send_status
            .as_ref()
            .is_some_and(|s| s.status.starts_with("FAIL_"))
        {
            emit(Event::BeeperMediaProgress {
                local: local.to_owned(),
                member: member.clone(),
                state: crate::pending_media::State::Unknown(
                    "Bridge reports failure; check history before sending again".into(),
                ),
            });
            keep = false;
        }
    }
    if keep && elapsed >= Duration::from_secs(60) {
        emit(Event::BeeperMediaProgress {
            local: local.to_owned(),
            member: member.clone(),
            state: crate::pending_media::State::Unknown(
                "Confirmation timed out; check chat history".into(),
            ),
        });
        keep = false;
    }
    keep
}

fn poll_forward_mark(
    api: &Api,
    chat: &ChatId,
    pending: &str,
    account: &str,
    elapsed: Duration,
    emit: &dyn Fn(Event),
) -> bool {
    if let Ok(wire) = api.get_message(chat, pending)
        && wire.chat_id == *chat
        && wire.account_id == account
        && wire.is_sender == Some(true)
    {
        let confirmed = wire.send_status.as_ref().is_some_and(|s| {
            s.status == "SUCCESS"
                || (!s.status.starts_with("FAIL_") && !s.delivered_to_users.is_empty())
        });
        let mapped = api.map_messages(&wire, chat);
        let failed = mapped
            .iter()
            .any(|part| matches!(part.status, Delivery::Failed));
        // Some networks never report a status. A final id of ours in this
        // chat is then all there will be (same rule as poll_pending_send).
        let resolved_without_status =
            wire.id != pending && !wire.id.is_empty() && wire.send_status.is_none();
        let confirmed = confirmed || resolved_without_status;
        if confirmed {
            emit(Event::BeeperSendConfirmed {
                origin: api.base_url.clone(),
                account: account.into(),
                chat: chat.clone(),
            });
        }
        if confirmed || failed {
            emit(Event::BeeperForwardFeedback {
                origin: api.base_url.clone(),
                account: account.into(),
                chat: chat.clone(),
                pending: pending.into(),
                state: if confirmed {
                    crate::composed_forward::State::Confirmed {
                        message_id: wire.id.clone(),
                    }
                } else {
                    crate::composed_forward::State::Uncertain(
                        "Bridge reports failure; check chat history before sending again".into(),
                    )
                },
            });
        }
        if (confirmed || failed) && !wire.id.is_empty() {
            emit(Event::BeeperForwardResolved {
                origin: api.base_url.clone(),
                account: account.into(),
                chat: chat.clone(),
                pending: pending.into(),
                final_id: wire.id.clone(),
            });
        }
        if failed {
            emit(Event::Info(
                "Beeper reports that a message failed to send".into(),
            ));
        }
        emit(Event::Messages {
            chat: chat.clone(),
            messages: mapped,
            older: false,
            complete: false,
        });
        if confirmed || failed {
            return false;
        }
    }
    // Timeout never prunes persisted identity: a later startup resolves it.
    if elapsed >= Duration::from_secs(60) {
        emit(Event::BeeperForwardFeedback {
            origin: api.base_url.clone(),
            account: account.into(),
            chat: chat.clone(),
            pending: pending.into(),
            state: crate::composed_forward::State::Uncertain(
                "Confirmation timed out; check chat history before sending again".into(),
            ),
        });
        emit(Event::Info(
            "Beeper forward confirmation timed out; check history before retrying".into(),
        ));
        false
    } else {
        true
    }
}

fn poll_draft_send(
    api: &Api,
    chat: &ChatId,
    pending_id: &str,
    elapsed: Duration,
    draft: Option<&(ChatId, u64)>,
    emit: &dyn Fn(Event),
) -> bool {
    poll_pending_send(api, chat, pending_id, elapsed, &|event| {
        if matches!(&event, Event::BeeperSendConfirmed { .. })
            && let Some((owner, id)) = draft
        {
            emit(Event::DraftSendConfirmed {
                owner: owner.clone(),
                id: *id,
            });
        }
        emit(event);
    })
}

fn poll_pending_send(
    api: &Api,
    chat: &ChatId,
    pending_id: &str,
    elapsed: Duration,
    emit: &dyn Fn(Event),
) -> bool {
    let message: Result<BeeperMessage, String> = api.get_message(chat, pending_id);
    match message {
        Ok(m) => {
            // Retrieving by pendingMessageID may resolve to the final ID.
            // The authenticated exact-chat lookup binds that alias; comparing
            // the returned ID with the pending ID rejects valid SUCCESS replies.
            let explicit_success = m.chat_id == *chat
                && m.is_sender == Some(true)
                && m.send_status.as_ref().is_some_and(|s| {
                    s.status == "SUCCESS"
                        || (!s.status.starts_with("FAIL_") && !s.delivered_to_users.is_empty())
                });
            if explicit_success && !m.account_id.is_empty() {
                emit(Event::BeeperSendConfirmed {
                    origin: api.base_url.clone(),
                    account: m.account_id.clone(),
                    chat: chat.clone(),
                });
            }
            let mapped = api.map_messages(&m, chat);
            let send_failed = mapped
                .iter()
                .any(|part| matches!(part.status, Delivery::Failed));
            // Some bridges (reported for WhatsApp) never attach a sendStatus.
            // Once the lookup has resolved to a final message ID that is ours,
            // in this chat, with no status at all, the message is no longer a
            // pending echo and nothing says it failed: stop polling quietly
            // rather than toasting after 60 seconds. This is not a delivery
            // confirmation, so no BeeperSendConfirmed is emitted for it.
            let resolved_without_status = m.id != pending_id
                && !m.id.is_empty()
                && m.chat_id == *chat
                && m.is_sender == Some(true)
                && m.send_status.is_none();
            let complete = explicit_success || resolved_without_status || send_failed;
            if send_failed {
                emit(Event::Info(
                    "Beeper reports that a message failed to send".into(),
                ));
            }
            emit(Event::Messages {
                chat: chat.clone(),
                messages: mapped,
                older: false,
                complete: false,
            });
            if !complete && elapsed >= Duration::from_secs(60) {
                emit(Event::Info("Beeper has not confirmed this send after 60 seconds; check history before retrying".into()));
                false
            } else {
                !complete
            }
        }
        Err(_) if elapsed < Duration::from_secs(60) => true,
        Err(_) => {
            emit(Event::Info(
                "Beeper send confirmation timed out; check history before retrying".into(),
            ));
            false
        }
    }
}

/// Returns true when the Server answered 404 for this chat: terminal,
/// the caller marks it dead instead of polling again.
fn poll_newer(
    api: &Api,
    chat: &ChatId,
    cursors: &mut HashMap<ChatId, ChatCursors>,
    feed_applied: &mut HashSet<String>,
    emit: &dyn Fn(Event),
) -> bool {
    // Empty chats may have no cursor. Keep polling the newest page until one exists.
    let mut newest = cursors.get(chat).and_then(|c| c.newest.clone());
    let mut seen = HashSet::new();
    if let Some(cursor) = &newest {
        seen.insert(cursor.clone());
    }
    let mut pages = 0;
    loop {
        if pages >= 32 {
            emit(Event::BeeperLiveState {
                chat: chat.clone(),
                error: Some(LiveTrouble::CatchingUp),
            });
            break;
        }
        pages += 1;
        match api.list_messages(
            chat,
            newest.as_deref(),
            if newest.is_some() {
                Some("after")
            } else {
                None
            },
        ) {
            Ok(page) => {
                let more = page.has_more;
                let next = page.newest_cursor.clone();
                let stalled = more
                    && newest.is_some()
                    && next.as_ref().is_none_or(|cursor| seen.contains(cursor));
                if !stalled {
                    emit(Event::BeeperLiveState {
                        chat: chat.clone(),
                        error: None,
                    });
                    if let Some(c) = cursors.get_mut(chat) {
                        c.newest = next.clone().or(c.newest.clone());
                    }
                }
                // Eligibility is decided here on the wire type, exactly as the
                // inventory does, so reactions, system notices and empty
                // events never become the chat row's preview.
                let preview = api.preview_of(chat, &page.items);
                let mut messages: Vec<Message> = page
                    .items
                    .iter()
                    .filter(|m| !m.is_hidden && !m.is_deleted)
                    .flat_map(|m| api.map_messages(m, chat))
                    .collect();
                messages.sort_by_key(|m| m.timestamp);
                emit_deleted(chat, &page.items, emit);
                if !messages.is_empty() {
                    let incoming = notification_rows(&messages);
                    emit(Event::Messages {
                        chat: chat.clone(),
                        messages,
                        older: false,
                        complete: false,
                    });
                    if let Some(event) = preview {
                        emit(event);
                    }
                    for message in incoming {
                        // Either live path may have shown this message
                        // already: the push feed applies and notifies at
                        // once, and this poll catches up right behind it
                        // (or just ahead of it). First notifier wins.
                        if !first_sighting(feed_applied, &message.id) {
                            continue;
                        }
                        emit(Event::Incoming {
                            chat: chat.clone(),
                            message: Box::new(api.addressed(chat, message, &page.items)),
                        });
                    }
                }
                // A bad continuation cursor must not discard valid messages on this page.
                if stalled {
                    emit(Event::BeeperLiveState {
                        chat: chat.clone(),
                        error: Some(LiveTrouble::Behind),
                    });
                    break;
                }
                if !more || newest.is_none() {
                    break;
                }
                let Some(next) = next else {
                    break;
                };
                if !seen.insert(next.clone()) {
                    break;
                }
                newest = Some(next);
            }
            Err(e) => {
                let trouble = live_trouble(e);
                let terminal = trouble == LiveTrouble::ChatGone;
                emit(Event::BeeperLiveState {
                    chat: chat.clone(),
                    error: Some(trouble),
                });
                if terminal {
                    return true;
                }
                break;
            }
        }
    }
    false
}

/// A `message.upserted` entry is usable only as a full hydrated message.
/// Beeper also sends id-only stubs and partial patches (a reactions update
/// carries the id and the reactions alone), and every field but `id` has a
/// serde default, so decoding alone cannot tell a stub from a message: a
/// stub would map to an empty message and the upsert-by-id merge would
/// erase the loaded text, media and sender. Require explicit identity and
/// content fields; anything less falls back to the ordinary poll, which
/// returns the full row.
fn hydrated_feed_message(entry: &serde_json::Value) -> bool {
    let Some(object) = entry.as_object() else {
        return false;
    };
    let non_empty = |key: &str| {
        object
            .get(key)
            .and_then(|value| value.as_str())
            .is_some_and(|text| !text.is_empty())
    };
    // isSender must be an explicit boolean: a partial own-message upsert
    // that omits it would map from_me to false, flipping an outgoing
    // message to incoming and notifying for the user's own send. The
    // timestamp must parse, or the message would sort at 0, ahead of the
    // whole transcript.
    let valid_timestamp = object
        .get("timestamp")
        .and_then(|value| value.as_str())
        .is_some_and(|ts| jiff::Timestamp::from_str(ts).is_ok());
    let explicit_sender = object
        .get("isSender")
        .and_then(|value| value.as_bool())
        .is_some();
    let has_content = non_empty("text")
        || object
            .get("attachments")
            .and_then(|value| value.as_array())
            .is_some_and(|items| !items.is_empty());
    non_empty("id")
        && non_empty("senderID")
        && non_empty("type")
        && valid_timestamp
        && explicit_sender
        && has_content
}

/// Apply a hydrated `message.upserted` payload without an HTTP round trip.
/// An open or watched (`live`) chat gets the messages at once; every chat gets
/// its row preview and any notification at once. Returns false when the
/// payload was unusable, so the caller's ordinary poll stays the fallback.
fn apply_feed_messages(
    api: &Api,
    chat: &ChatId,
    entries: Vec<serde_json::Value>,
    live: bool,
    feed_applied: &mut HashSet<String>,
    emit: &dyn Fn(Event),
) -> bool {
    if entries.is_empty() {
        return false;
    }
    let mut wires: Vec<BeeperMessage> = Vec::with_capacity(entries.len());
    for entry in entries {
        // A delete tombstone is usable with the id alone. Anything else
        // must be a full hydrated message, or the ordinary poll handles it.
        let tombstone = entry
            .get("isDeleted")
            .and_then(|value| value.as_bool())
            .unwrap_or(false);
        if !tombstone && !hydrated_feed_message(&entry) {
            return false;
        }
        match serde_json::from_value::<BeeperMessage>(entry) {
            // A payload naming another chat is never written into this one.
            Ok(wire) if wire.chat_id.is_empty() || wire.chat_id == *chat => wires.push(wire),
            _ => return false,
        }
    }
    let mut applied = false;
    for wire in wires.iter().filter(|m| m.is_deleted) {
        emit(Event::MessageDeleted {
            chat: chat.clone(),
            id: wire.id.clone(),
        });
        applied = true;
    }
    let visible: Vec<BeeperMessage> = wires
        .into_iter()
        .filter(|m| !m.is_hidden && !m.is_deleted)
        .collect();
    if visible.is_empty() {
        return applied;
    }
    // Eligibility is decided on the wire type, exactly as in the polls, so
    // reactions, system notices and empty events never become the preview.
    let preview = api.preview_of(chat, &visible);
    if live {
        let mut messages: Vec<Message> = visible
            .iter()
            .flat_map(|m| api.map_messages(m, chat))
            .collect();
        messages.sort_by_key(|m| m.timestamp);
        if !messages.is_empty() {
            // Notify only for messages neither path has shown yet; the
            // forward poll re-returns these ids until its cursor advances.
            let mut fresh = notification_rows(&messages);
            fresh.retain(|message| first_sighting(feed_applied, &message.id));
            // The UI merge upserts by id, exactly as for the receipt refresh:
            // scroll position, composer and read state are untouched.
            emit(Event::Messages {
                chat: chat.clone(),
                messages,
                older: false,
                complete: false,
            });
            if let Some(event) = preview {
                emit(event);
            }
            if !fresh.is_empty() {
                api.something_changed();
            }
            for message in fresh {
                emit(Event::Incoming {
                    chat: chat.clone(),
                    message: Box::new(api.addressed(chat, message, &visible)),
                });
            }
            return true;
        }
    }
    if let Some(event) = preview {
        emit(event);
        applied = true;
    }
    if announce(api, chat, &visible, feed_applied, emit) {
        api.something_changed();
        applied = true;
    }
    applied
}

/// Whether neither live path has told of this message yet. Notes that one has
/// now.
fn first_sighting(told: &mut HashSet<String>, id: &str) -> bool {
    if told.len() >= FEED_APPLIED_CAP {
        told.clear();
    }
    told.insert(crate::model::attachment_part(id).0.to_owned())
}

/// Tells the app of the new messages among `items`, so that they notify. For a
/// chat that is not open: its conversation is read when it opens. Returns
/// whether there were any.
fn announce(
    api: &Api,
    chat: &ChatId,
    items: &[BeeperMessage],
    told: &mut HashSet<String>,
    emit: &dyn Fn(Event),
) -> bool {
    let now = crate::util::now();
    let mut messages: Vec<Message> = items
        .iter()
        .filter(|m| has_content(m))
        .flat_map(|m| api.map_messages(m, chat))
        .filter(|m| now - m.timestamp <= crate::model::NEWS_SECS)
        .collect();
    messages.sort_by_key(|m| m.timestamp);
    let mut any = false;
    for message in notification_rows(&messages) {
        if first_sighting(told, &message.id) {
            any = true;
            emit(Event::Incoming {
                chat: chat.clone(),
                message: Box::new(api.addressed(chat, message, items)),
            });
        }
    }
    any
}

#[cfg(test)]
mod tests {
    //! Integration tests against a stub Beeper Client API (std TCP, no deps).
    //! They pin the demo's contract: multiple accounts on one network stay
    //! distinguishable, background startup/polling causes NO mutating HTTP
    //! calls, and only deliberate commands (send, mark-read, typing) POST.

    #[test]
    fn loaded_state_with_missing_store_and_existing_db_refuses_write() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("drafts.db");
        std::fs::write(&path, b"untouched existing database").unwrap();
        let mut store = None;
        assert!(!super::write_local_draft_state(
            true,
            &mut store,
            &path,
            "origin",
            "chat",
            "replace",
            &[]
        ));
        assert_eq!(
            std::fs::read(&path).unwrap(),
            b"untouched existing database"
        );
        assert!(store.is_none());
    }
    #[test]
    fn edited_picture_copy_is_counted_and_disposable_not_the_original() {
        let root = tempfile::tempdir().unwrap();
        let dirs = crate::paths::AppDirs::under(root.path()).as_account();
        let original = root.path().join("original.png");
        image::RgbaImage::from_pixel(8, 6, image::Rgba([20, 40, 80, 255]))
            .save(&original)
            .unwrap();
        let output = crate::backend::picture_edit::write_temporary(
            &crate::model::PictureSource::File(original.clone()),
            8,
            6,
            crate::model::PictureCrop::full(8, 6),
            0,
            &dirs.media_cache_dir(),
        )
        .unwrap();
        assert!(
            cache_files(&dirs)
                .unwrap()
                .iter()
                .any(|(_, path, _)| path == &output)
        );
        discard_temp_upload(&output);
        flush_temp_cleanup();
        assert!(!output.exists());
        assert!(original.exists());
    }

    #[test]
    fn trimming_and_clearing_the_cache_keep_registered_temp_uploads() {
        let root = tempfile::tempdir().unwrap();
        let dirs = crate::paths::AppDirs::under(root.path()).as_account();
        let cache = dirs.media_cache_dir();
        std::fs::create_dir_all(&cache).unwrap();
        // An older disposable download, then a staged crop output.
        let old = cache.join("beeper-download-old");
        std::fs::write(&old, vec![0u8; 64]).unwrap();
        let original = root.path().join("original.png");
        image::RgbaImage::from_pixel(8, 6, image::Rgba([20, 40, 80, 255]))
            .save(&original)
            .unwrap();
        let output = crate::backend::picture_edit::write_temporary(
            &crate::model::PictureSource::File(original),
            8,
            6,
            crate::model::PictureCrop::full(8, 6),
            0,
            &cache,
        )
        .unwrap();
        // Over budget, then an explicit Clear cache: the referenced crop
        // survives both while the unreferenced download goes.
        downloads::Cache::default().trim(&dirs, 1).unwrap();
        assert!(output.exists(), "a staged crop survives trimming");
        assert!(!old.exists(), "the unreferenced download was trimmed");
        downloads::Cache::default().trim(&dirs, 0).unwrap();
        assert!(output.exists(), "a staged crop survives Clear cache");
        // Once discarded, the same clearing reclaims it.
        discard_temp_upload(&output);
        flush_temp_cleanup();
        downloads::Cache::default().trim(&dirs, 0).unwrap();
        assert!(!output.exists());
    }

    #[test]
    fn supplied_preview_parsing_only_runs_for_text_with_metadata() {
        for (attachment, metadata, expected_parses) in [
            (false, false, 0),
            (true, false, 0),
            (true, true, 0),
            (false, true, 1),
        ] {
            let mut raw = serde_json::json!({
                "id":"parse-gate", "text":"https://example.org/story"
            });
            if metadata {
                raw["links"] = serde_json::json!([{
                    "url":"https://example.org/story", "title":"Story"
                }]);
            }
            if attachment {
                raw["attachments"] = serde_json::json!([{
                    "type":"img", "id":"mxc://example/image", "mimeType":"image/png"
                }]);
            }
            let wire: BeeperMessage = serde_json::from_value(raw).unwrap();
            SUPPLIED_PREVIEW_BODY_PARSES.with(|count| count.set(0));
            let message = map_message(&wire, "chat");
            assert_eq!(
                SUPPLIED_PREVIEW_BODY_PARSES.with(|count| count.get()),
                expected_parses,
                "attachment={attachment}, metadata={metadata}"
            );
            if attachment {
                assert!(matches!(message.content, Content::Image { .. }));
            } else {
                let Content::Text { text, preview } = message.content else {
                    panic!("text")
                };
                assert_eq!(text, "https://example.org/story");
                assert_eq!(preview.is_some(), metadata);
            }
        }
    }

    fn multi_attachment_wire() -> BeeperMessage {
        serde_json::from_value(serde_json::json!({
            "id": "album-1",
            "chatID": "chat",
            "senderID": "sender",
            "timestamp": "2026-11-19T10:00:00Z",
            "type": "IMAGE",
            "text": "the caption",
            "linkedMessageID": "earlier",
            "editedTimestamp": "2026-11-19T11:00:00Z",
            "reactions": [{"participantID": "someone", "reactionKey": "\u{1F44D}", "emoji": true}],
            "attachments": [
                {"id": "mxc://example/one", "type": "img", "mimeType": "image/jpeg", "fileName": "first.jpg"},
                {"id": "mxc://example/two", "type": "img", "mimeType": "image/jpeg", "fileName": "second.jpg"},
                {"id": "mxc://example/three", "type": "video", "mimeType": "video/mp4", "fileName": "clip.mp4", "duration": 12.0}
            ]
        }))
        .unwrap()
    }

    #[test]
    fn multi_attachment_message_maps_to_one_row_per_attachment() {
        let wire = multi_attachment_wire();
        let parts = map_messages(&wire, "chat");
        assert_eq!(parts.len(), 3, "every attachment gets its own row");
        assert_eq!(parts[0].id, "album-1");
        assert_eq!(parts[1].id, "album-1#att1");
        assert_eq!(parts[2].id, "album-1#att2");
        // Every part joins the album under the bridge message id.
        for part in &parts {
            assert_eq!(
                part.content.media().unwrap().album.as_deref(),
                Some("album-1")
            );
        }
        // The first part carries the message's identity.
        let Content::Image { caption, .. } = &parts[0].content else {
            panic!("first part is the captioned image")
        };
        assert_eq!(caption.as_deref(), Some("the caption"));
        assert!(parts[0].quoted.is_some());
        assert_eq!(parts[0].reactions.len(), 1);
        assert!(parts[0].edited);
        // The rest are plain album items.
        for part in &parts[1..] {
            let (Content::Image { caption, .. } | Content::Video { caption, .. }) = &part.content
            else {
                panic!("album item is a picture or a clip")
            };
            assert!(caption.is_none(), "the caption is not repeated per item");
            assert!(part.quoted.is_none());
            assert!(part.reactions.is_empty());
            assert!(part.mentions.is_empty());
            assert!(!part.edited);
        }
        assert!(matches!(parts[2].content, Content::Video { .. }));
        for part in &parts {
            assert_eq!(part.timestamp, parts[0].timestamp);
            assert_eq!(part.sender, parts[0].sender);
            assert_eq!(part.from_me, parts[0].from_me);
        }
    }

    #[test]
    fn single_attachment_keeps_the_legacy_mapping() {
        let mut wire = multi_attachment_wire();
        wire.attachments.truncate(1);
        let parts = map_messages(&wire, "chat");
        assert_eq!(parts.len(), 1);
        assert_eq!(parts[0].id, "album-1");
        assert_eq!(parts[0].content.media().unwrap().album, None);
        let Content::Image {
            caption: Some(caption),
            ..
        } = &parts[0].content
        else {
            panic!("single attachment keeps its caption")
        };
        assert_eq!(caption, "the caption");
    }

    #[test]
    fn attachments_without_a_source_are_skipped() {
        let mut wire = multi_attachment_wire();
        // No id and no srcURL: there is nothing to download or show.
        wire.attachments[0].id = None;
        let parts = map_messages(&wire, "chat");
        assert_eq!(parts.len(), 2);
        assert_eq!(parts[0].id, "album-1#att1");
        let Content::Image { caption, .. } = &parts[0].content else {
            panic!("first usable part carries the identity")
        };
        assert_eq!(caption.as_deref(), Some("the caption"));
        // The displayed id still names the wire attachment, so its download
        // fetches the right one.
        assert_eq!(crate::model::attachment_part(&parts[0].id), ("album-1", 1));
        assert_eq!(crate::model::attachment_part(&parts[1].id), ("album-1", 2));
        // The poll alerts once, on the first surviving part, and a quote jump
        // naming the bridge id lands on that same row.
        let alerts = notification_rows(&parts);
        assert_eq!(alerts.len(), 1);
        assert_eq!(alerts[0].id, "album-1#att1");
    }

    #[test]
    fn no_usable_attachment_stays_a_text_placeholder() {
        let mut wire = multi_attachment_wire();
        for attachment in &mut wire.attachments {
            attachment.id = None;
        }
        let parts = map_messages(&wire, "chat");
        assert_eq!(parts.len(), 1);
        assert_eq!(parts[0].id, "album-1");
        assert!(matches!(parts[0].content, Content::Text { .. }));
    }

    #[test]
    fn a_split_parts_id_resolves_to_the_bridge_message() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base_url = format!("http://{}", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0u8; 4096];
            let _ = stream.read(&mut request);
            let request = String::from_utf8_lossy(&request).to_string();
            assert!(
                request.starts_with("GET /v1/chats/chat/messages/album-1 "),
                "a part's displayed id must not reach the wire: {request}"
            );
            let body = r#"{"id":"album-1","chatID":"chat","text":"hi"}"#;
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
        });
        let api = Api::new(&BeeperConfig {
            base_url,
            token: "fixture".into(),
        })
        .unwrap();
        let message = api.get_message("chat", "album-1#att2").unwrap();
        assert_eq!(message.id, "album-1");
        server.join().unwrap();
    }

    #[test]
    fn supplied_previews_are_bound_to_original_message_links_without_fetching() {
        let raw = serde_json::json!({
            "id":"preview", "text":"A title (https://example.org/news?utm_source=chat#part)",
            "links":[{"title":"  Article\nheadline  ", "summary":"Short description", "url":"https://redirected.example/article", "originalURL":"https://example.org/news?utm_source=chat#part", "img":"http://127.0.0.1/private", "favicon":"file:///secret"}]
        });
        let wire: BeeperMessage = serde_json::from_value(raw.clone()).unwrap();
        let message = map_message(&wire, "chat");
        let Content::Text {
            text,
            preview: Some(preview),
        } = message.content
        else {
            panic!("supplied preview");
        };
        assert_eq!(
            text,
            "A title (https://example.org/news?utm_source=chat#part)"
        );
        assert_eq!(preview.url, "https://example.org/news?utm_source=chat#part");
        assert_eq!(preview.title.as_deref(), Some("Article headline"));
        assert_eq!(preview.description.as_deref(), Some("Short description"));
        assert!(
            message.thumbnail.is_none(),
            "supplied remote image URLs must never cause a network fetch"
        );
        for url in [
            "file:///secret",
            "https://unrelated.example/",
            "javascript:alert(1)",
        ] {
            let mut raw = raw.clone();
            raw["links"][0]["originalURL"] = url.into();
            let wire: BeeperMessage = serde_json::from_value(raw).unwrap();
            assert!(matches!(
                map_message(&wire, "chat").content,
                Content::Text { preview: None, .. }
            ));
        }
        let wire: BeeperMessage =
            serde_json::from_str(r#"{"id":"plain","text":"https://example.org/"}"#).unwrap();
        assert!(matches!(
            map_message(&wire, "chat").content,
            Content::Text { preview: None, .. }
        ));
    }

    #[test]
    fn supplied_original_url_is_authoritative_over_resolved_url() {
        let raw = serde_json::json!({"id":"preview", "text":"https://example.org/story", "links":[{"originalURL":"https://unrelated.example/redirect", "url":"https://example.org/story", "title":"Wrong article"}]});
        let wire: BeeperMessage = serde_json::from_value(raw.clone()).unwrap();
        assert!(matches!(
            map_message(&wire, "chat").content,
            Content::Text { preview: None, .. }
        ));
        let mut raw = raw;
        raw["links"][0]
            .as_object_mut()
            .unwrap()
            .remove("originalURL");
        let wire: BeeperMessage = serde_json::from_value(raw).unwrap();
        assert!(matches!(
            map_message(&wire, "chat").content,
            Content::Text {
                preview: Some(_),
                ..
            }
        ));
    }

    #[test]
    fn supplied_preview_chooses_body_link_order_and_bounds_metadata() {
        let wire: BeeperMessage = serde_json::from_value(serde_json::json!({"id":"multi", "text":"https://first.example/ then https://second.example/", "links":[
            {"url":"https://second.example/", "title":"second"},
            {"url":"https://first.example/", "title":"x".repeat(2000), "summary":"y".repeat(3000)}
        ]})).unwrap();
        let Content::Text {
            preview: Some(preview),
            ..
        } = map_message(&wire, "chat").content
        else {
            panic!()
        };
        assert_eq!(preview.url, "https://first.example/");
        assert_eq!(preview.title.unwrap().len(), 240);
        assert_eq!(preview.description.unwrap().len(), 600);
    }

    fn avatar_chat(kind: &str, chat_img: Option<&str>) -> BeeperChat {
        let mut value = serde_json::json!({
            "id": "chat-1", "accountID": "a", "network": "WhatsApp", "title": "Tea", "type": kind,
            "participants": {"items": [
                {"id": "@me:beeper.local", "isSelf": true, "imgURL": "file:///me.png"},
                {"id": "tea", "fullName": "Tea", "imgURL": "file:///tea.png"}
            ]}
        });
        if let Some(img) = chat_img {
            value["imgURL"] = serde_json::json!(img);
        }
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn a_direct_chat_without_its_own_avatar_shows_the_other_persons() {
        let api = Api::new(&BeeperConfig {
            base_url: "http://127.0.0.1:1".into(),
            token: "fixture".into(),
        })
        .unwrap();
        api.map_chat(&avatar_chat("single", None), &|c| c.network.clone());
        let sources = api.avatar_sources.lock().unwrap();
        assert_eq!(
            sources.get("chat-1").map(String::as_str),
            Some("file:///tea.png")
        );
    }

    #[test]
    fn a_borrowed_avatar_goes_when_the_contact_photo_is_removed() {
        let api = Api::new(&BeeperConfig {
            base_url: "http://127.0.0.1:1".into(),
            token: "fixture".into(),
        })
        .unwrap();
        let label = |c: &BeeperChat| c.network.clone();
        api.map_chat(&avatar_chat("single", None), &label);
        assert!(api.avatar_sources.lock().unwrap().contains_key("chat-1"));
        // The next inventory reports the participant without a picture.
        let mut gone = avatar_chat("single", None);
        for user in &mut gone.participants.as_mut().unwrap().items {
            if user.id == "tea" {
                user.image_url = None;
            }
        }
        api.map_chat(&gone, &label);
        let sources = api.avatar_sources.lock().unwrap();
        assert!(!sources.contains_key("chat-1"), "borrowed source dropped");
        // Participant-id sources are not touched by this.
        assert!(sources.contains_key("@me:beeper.local"));
    }

    #[test]
    fn an_inventory_without_participants_keeps_the_borrowed_avatar() {
        let api = Api::new(&BeeperConfig {
            base_url: "http://127.0.0.1:1".into(),
            token: "fixture".into(),
        })
        .unwrap();
        let label = |c: &BeeperChat| c.network.clone();
        api.map_chat(&avatar_chat("single", None), &label);
        let mut partial = avatar_chat("single", None);
        partial.participants = None;
        api.map_chat(&partial, &label);
        assert_eq!(
            api.avatar_sources
                .lock()
                .unwrap()
                .get("chat-1")
                .map(String::as_str),
            Some("file:///tea.png")
        );
    }

    #[test]
    fn a_picture_asked_for_too_early_is_fetched_once_it_is_named() {
        let api = Api::new(&BeeperConfig {
            base_url: "http://127.0.0.1:1".into(),
            token: "fixture".into(),
        })
        .unwrap();
        let (queue, wanted) = std::sync::mpsc::channel();
        api.missed_avatars.lock().unwrap().queue = Some(queue);
        let session = AvatarsUntilDropped(api.missed_avatars.clone());
        // The chat shown at start asks before the list of chats arrives.
        assert!(!api.knows_avatar("tea"));
        api.avatar_missed("tea", false);
        api.avatar_missed("nobody", false);
        assert!(wanted.try_recv().is_err());
        let label = |c: &BeeperChat| c.network.clone();
        api.map_chat(&avatar_chat("group", None), &label);
        assert_eq!(wanted.try_recv(), Ok(("tea".to_owned(), false)));
        api.map_chat(&avatar_chat("group", None), &label);
        assert!(wanted.try_recv().is_err(), "it is fetched once");
        drop(session);
        assert_eq!(
            wanted.try_recv(),
            Err(std::sync::mpsc::TryRecvError::Disconnected),
            "the worker can end"
        );
    }

    #[test]
    fn a_chat_owned_avatar_is_not_dropped_by_the_borrow_cleanup() {
        let api = Api::new(&BeeperConfig {
            base_url: "http://127.0.0.1:1".into(),
            token: "fixture".into(),
        })
        .unwrap();
        let label = |c: &BeeperChat| c.network.clone();
        api.map_chat(&avatar_chat("single", Some("file:///chat.png")), &label);
        let mut no_photo = avatar_chat("single", Some("file:///chat.png"));
        for user in &mut no_photo.participants.as_mut().unwrap().items {
            user.image_url = None;
        }
        api.map_chat(&no_photo, &label);
        assert_eq!(
            api.avatar_sources
                .lock()
                .unwrap()
                .get("chat-1")
                .map(String::as_str),
            Some("file:///chat.png")
        );
    }

    #[test]
    fn the_chats_own_avatar_wins_and_groups_never_borrow_a_members() {
        fn own(wire: &BeeperChat) -> Option<&str> {
            direct_chat_avatar(wire, Some("@me:beeper.local"))
        }
        assert_eq!(own(&avatar_chat("single", None)), Some("file:///tea.png"));
        assert_eq!(own(&avatar_chat("single", Some("file:///chat.png"))), None);
        assert_eq!(own(&avatar_chat("group", None)), None);
        let mut two = avatar_chat("single", None);
        two.participants.as_mut().unwrap().items.push(
            serde_json::from_value(serde_json::json!({"id": "x", "imgURL": "file:///x.png"}))
                .unwrap(),
        );
        assert_eq!(own(&two), None, "ambiguous: more than one other person");
    }

    #[test]
    fn own_user_and_opaque_ids_never_become_handles() {
        let wire: BeeperChat = serde_json::from_str(
            r#"{"id":"c2","accountID":"a","network":"Signal","title":"Anna Example","type":"single",
            "participants":{"items":[
              {"id":"@me:beeper.local","username":"my_name","phoneNumber":"+358401111111"},
              {"id":"contact42","fullName":"Anna Example"},
              {"id":"+358 40 222 2222"}]}}"#,
        )
        .unwrap();
        let chat = map_chat_for(&wire, &|c| c.network.clone(), Some("@me:beeper.local"));
        assert_eq!(chat.handles, ["+358402222222"]);
    }

    #[test]
    fn direct_chats_keep_only_the_other_persons_handles() {
        let wire: BeeperChat = serde_json::from_str(
            r#"{"id":"c1","accountID":"a","network":"Signal","title":"Anna Example","type":"single",
            "participants":{"items":[
              {"id":"@me:beeper.local","fullName":"Me","phoneNumber":"+358401111111","isSelf":true},
              {"id":"@anna:beeper.local","fullName":"Anna Example","phoneNumber":"+358 40 222 2222","username":"anna_x"}]}}"#,
        )
        .unwrap();
        let chat = map_chat(&wire, &|c| c.network.clone());
        assert_eq!(chat.handles, ["+358402222222", "anna_x"]);
    }

    #[test]
    fn gallery_backlog_parks_while_the_worker_is_busy_and_sends_when_free() {
        let (tx, rx) = std::sync::mpsc::sync_channel::<GalleryRequest>(1);
        let mut backlog = GalleryBacklog::default();
        let req = |m: &str, fresh| ("chat".to_string(), Some(m.to_string()), fresh);
        assert!(backlog.submit(&tx, req("a", true)).is_none()); // fills the queue
        // The worker is busy: these must park, not fail.
        assert!(backlog.submit(&tx, req("b", true)).is_none());
        assert!(backlog.submit(&tx, req("c", false)).is_none());
        assert!(backlog.flush(&tx).is_none()); // still full, stays parked
        assert_eq!(rx.recv().unwrap().1.as_deref(), Some("a"));
        assert!(backlog.flush(&tx).is_none());
        // The newest request won and kept the dropped one's reset.
        assert_eq!(rx.recv().unwrap(), req("c", true));
        assert!(backlog.flush(&tx).is_none());
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn gallery_backlog_reports_only_a_dead_worker() {
        let (tx, rx) = std::sync::mpsc::sync_channel::<GalleryRequest>(1);
        drop(rx);
        let mut backlog = GalleryBacklog::default();
        let request = ("chat".to_string(), None, false);
        assert_eq!(backlog.submit(&tx, request.clone()), Some(request));
    }

    #[test]
    fn csv_metadata_is_preserved() {
        assert_eq!(
            media_extension(
                Some("text/csv; charset=utf-8"),
                Some("report.csv"),
                None,
                b"a,b\n1,2"
            ),
            "csv"
        );
        assert_eq!(
            media_extension(
                Some("application/octet-stream"),
                Some("REPORT.CSV"),
                None,
                b"a,b"
            ),
            "csv"
        );
        assert_eq!(media_extension(None, None, Some("text/csv"), b"a,b"), "csv");
    }
    #[test]
    fn document_names_stay_allowlisted() {
        for ext in [
            "txt", "log", "csv", "docx", "xlsx", "pptx", "odt", "ods", "odp", "rtf",
        ] {
            assert_eq!(
                media_extension(None, Some(&format!("file.{ext}")), None, b""),
                ext
            );
        }
        for name in [
            "invoice.csv.exe",
            "script.command",
            "macro.docm",
            "unknown.xyz",
        ] {
            assert_eq!(media_extension(None, Some(name), None, b"MZ"), "bin");
        }
        assert_eq!(media_extension(None, None, None, b"a,b\n1,2"), "bin");
    }

    #[test]
    fn downloads_without_a_message_type_get_an_extension_from_name_header_or_bytes() {
        let mp4 = *b"\0\0\0\x18ftypisom\0\0\0\0";
        assert_eq!(media_extension(Some("video/mp4"), None, None, &[]), "mp4");
        assert_eq!(media_extension(None, Some("IMG_1.MOV"), None, &[]), "mov");
        assert_eq!(
            media_extension(Some(""), None, Some("video/mp4; x=1"), &[]),
            "mp4"
        );
        assert_eq!(media_extension(None, None, None, &mp4), "mp4");
        let iphone = *b"\0\0\0\x14ftypqt  \0\0\0\0";
        assert_eq!(media_extension(None, None, None, &iphone), "mov");
        let ebml = |doc: &[u8]| {
            let mut head = vec![0x1A, 0x45, 0xDF, 0xA3, 0x9F, 0x42, 0x82, 0x84];
            head.extend_from_slice(doc);
            head
        };
        assert_eq!(
            media_extension(None, Some("noext"), None, &ebml(b"webm")),
            "webm"
        );
        assert_eq!(media_extension(None, None, None, &ebml(b"matroska")), "mkv");
        assert_eq!(media_extension(None, None, None, &ebml(b"????")), "bin");
        // A major brand the table does not know falls back to the compatible brands.
        let mut iso8 = b"\0\0\0\x18ftypiso8\0\0\0\0".to_vec();
        iso8.extend_from_slice(b"iso8mp41");
        assert_eq!(media_extension(None, None, None, &iso8), "mp4");
        let mut m4a8 = b"\0\0\0\x18ftypzzzz\0\0\0\0".to_vec();
        m4a8.extend_from_slice(b"M4A zzzz");
        assert_eq!(media_extension(None, None, None, &m4a8), "m4a");
        for (brand, ext) in [
            (b"M4A ", "m4a"),
            (b"heic", "heic"),
            (b"avif", "avif"),
            (b"3gp4", "3gp"),
            (b"mp42", "mp4"),
            (b"zzzz", "bin"),
        ] {
            let mut head = b"\0\0\0\x18ftyp".to_vec();
            head.extend_from_slice(brand);
            head.extend_from_slice(&[0; 8]);
            assert_eq!(
                media_extension(None, None, None, &head),
                ext,
                "brand {brand:?}"
            );
        }
        assert_eq!(
            media_extension(None, None, Some("application/octet-stream"), b"junk"),
            "bin"
        );
    }

    use super::*;

    use crate::paths::AppDirs;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};

    fn pending_media_fixture(
        responses: Vec<(&'static str, u16, String)>,
    ) -> (Api, std::thread::JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let base_url = format!("http://{}", listener.local_addr().unwrap());
        let worker = std::thread::spawn(move || {
            let mut requests = Vec::new();
            for (expected, status, body) in responses {
                let start = Instant::now();
                let mut stream = loop {
                    match listener.accept() {
                        Ok((stream, _)) => break stream,
                        Err(error)
                            if error.kind() == std::io::ErrorKind::WouldBlock
                                && start.elapsed() < Duration::from_secs(10) =>
                        {
                            std::thread::sleep(Duration::from_millis(5))
                        }
                        Err(error) => panic!("waiting for {expected}: {error}"),
                    }
                };
                // An accepted socket inherits the listener's non-blocking mode on macOS.
                stream.set_nonblocking(false).unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                let mut request = Vec::new();
                let header_end = loop {
                    let mut buf = [0; 8192];
                    let n = stream.read(&mut buf).unwrap();
                    assert!(n > 0);
                    request.extend_from_slice(&buf[..n]);
                    if let Some(end) = request.windows(4).position(|w| w == b"\r\n\r\n") {
                        break end + 4;
                    }
                };
                let header = String::from_utf8_lossy(&request[..header_end]);
                assert!(header.starts_with(expected), "unexpected request: {header}");
                let length: usize = header
                    .lines()
                    .find_map(|line| {
                        line.to_ascii_lowercase()
                            .strip_prefix("content-length:")
                            .map(|n| n.trim().parse().unwrap())
                    })
                    .unwrap_or(0);
                while request.len() < header_end + length {
                    let mut buf = [0; 8192];
                    let n = stream.read(&mut buf).unwrap();
                    assert!(n > 0);
                    request.extend_from_slice(&buf[..n]);
                }
                requests.push(String::from_utf8(request).unwrap());
                write!(stream, "HTTP/1.1 {status} Fixture\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
            }
            requests
        });
        (
            Api::new(&BeeperConfig {
                base_url,
                token: "fixture".into(),
            })
            .unwrap(),
            worker,
        )
    }
    fn pending_media_job(origin: &str, path: &std::path::Path) -> crate::pending_media::Job {
        crate::pending_media::Job {
            local: "local-fixture".into(),
            temporary: false,
            member: crate::merged::Member {
                origin: origin.into(),
                account: "signal".into(),
                chat: "target".into(),
            },
            payload: crate::pending_media::Payload::File {
                path: path.into(),
                document: false,
            },
            caption: None,
            mentions: Vec::new(),
            quoting: None,
        }
    }
    #[test]
    fn audience_text_cancellation_during_destination_lookup_never_posts() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base_url = format!("http://{}", listener.local_addr().unwrap());
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buf = [0; 4096];
            let n = stream.read(&mut buf).unwrap();
            assert!(
                std::str::from_utf8(&buf[..n])
                    .unwrap()
                    .starts_with("GET /v1/chats/target ")
            );
            stop.store(true, Ordering::SeqCst);
            let body = r#"{"id":"target","accountID":"signal"}"#;
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            )
            .unwrap();
        });
        let api = Api::new(&BeeperConfig {
            base_url,
            token: "fixture".into(),
        })
        .unwrap();
        let mut job = pending_media_job(&api.base_url, std::path::Path::new("unused"));
        job.payload = crate::pending_media::Payload::Text("hello".into());
        assert!(matches!(
            api.send_pending_media(&job, &cancel),
            Err(crate::pending_media::State::NotSubmitted(_))
        ));
        server.join().unwrap();
    }
    #[test]
    fn audience_text_jobs_validate_destination_then_post_once_and_never_retry_ambiguous_response() {
        for (status, body, expected_unknown) in [
            (
                200,
                r#"{"chatID":"target","pendingMessageID":"pending"}"#,
                false,
            ),
            (503, "{}", true),
            (200, "not json", true),
        ] {
            let (api, server) = pending_media_fixture(vec![
                (
                    "GET /v1/chats/target ",
                    200,
                    r#"{"id":"target","accountID":"signal"}"#.into(),
                ),
                ("POST /v1/chats/target/messages ", status, body.into()),
            ]);
            let mut job = pending_media_job(&api.base_url, std::path::Path::new("unused"));
            job.payload = crate::pending_media::Payload::Text("hello".into());
            let result = api.send_pending_media(&job, &AtomicBool::new(false));
            if expected_unknown {
                assert!(matches!(
                    result,
                    Err(crate::pending_media::State::Unknown(_))
                ));
            } else {
                assert_eq!(result.unwrap().pending_id, "pending");
            }
            let requests = server.join().unwrap();
            assert_eq!(requests.len(), 2);
            let payload: serde_json::Value =
                serde_json::from_str(requests[1].split("\r\n\r\n").nth(1).unwrap()).unwrap();
            assert_eq!(payload, serde_json::json!({"text":"hello"}));
        }
    }
    #[test]
    fn audience_text_foreign_account_is_proven_unsent_without_post() {
        let (api, server) = pending_media_fixture(vec![(
            "GET /v1/chats/target ",
            200,
            r#"{"id":"target","accountID":"foreign"}"#.into(),
        )]);
        let mut job = pending_media_job(&api.base_url, std::path::Path::new("unused"));
        job.payload = crate::pending_media::Payload::Text("hello".into());
        assert!(matches!(
            api.send_pending_media(&job, &AtomicBool::new(false)),
            Err(crate::pending_media::State::NotSubmitted(_))
        ));
        assert_eq!(server.join().unwrap().len(), 1);
    }

    #[test]
    fn pending_media_submission_boundary_is_not_inferred_from_error_words() {
        for (upload_status, send_status, expected_unknown) in
            [(503, 200, false), (200, 503, true), (200, 200, false)]
        {
            let mut responses = vec![
                (
                    "GET /v1/chats/target ",
                    200,
                    r#"{"id":"target","accountID":"signal"}"#.into(),
                ),
                (
                    "POST /v1/assets/upload ",
                    upload_status,
                    r#"{"uploadID":"asset"}"#.into(),
                ),
            ];
            if upload_status == 200 {
                responses.push((
                    "GET /v1/chats/target ",
                    200,
                    r#"{"id":"target","accountID":"signal"}"#.into(),
                ));
                responses.push((
                    "POST /v1/chats/target/messages ",
                    send_status,
                    r#"{"chatID":"target","pendingMessageID":"pending"}"#.into(),
                ));
            }
            let (api, server) = pending_media_fixture(responses);
            let file = tempfile::NamedTempFile::new().unwrap();
            std::fs::write(file.path(), b"synthetic").unwrap();
            let result = api.send_pending_media(
                &pending_media_job(&api.base_url, file.path()),
                &AtomicBool::new(false),
            );
            match result {
                Ok(accepted) => {
                    assert_eq!(send_status, 200);
                    assert_eq!(upload_status, 200);
                    assert_eq!(accepted.pending_id, "pending");
                }
                Err(crate::pending_media::State::NotSubmitted(_)) => assert!(!expected_unknown),
                Err(crate::pending_media::State::Unknown(_)) => assert!(expected_unknown),
                other => panic!("unexpected {other:?}"),
            }
            server.join().unwrap();
        }
    }
    #[test]
    fn pending_media_acceptance_uses_requested_chat_when_omitted() {
        for (chat_field, pending, accepted) in [
            ("", "pending", true),
            (",\"chatID\":\"target\"", "pending", true),
            (",\"chatID\":\"foreign\"", "pending", false),
            ("", "", false),
        ] {
            let response = format!("{{\"pendingMessageID\":\"{pending}\"{chat_field}}}");
            let (api, server) = pending_media_fixture(vec![
                (
                    "GET /v1/chats/target ",
                    200,
                    r#"{"id":"target","accountID":"signal"}"#.into(),
                ),
                (
                    "POST /v1/assets/upload ",
                    200,
                    r#"{"uploadID":"asset"}"#.into(),
                ),
                (
                    "GET /v1/chats/target ",
                    200,
                    r#"{"id":"target","accountID":"signal"}"#.into(),
                ),
                ("POST /v1/chats/target/messages ", 200, response),
            ]);
            let file = tempfile::NamedTempFile::new().unwrap();
            std::fs::write(file.path(), b"synthetic").unwrap();
            let result = api.send_pending_media(
                &pending_media_job(&api.base_url, file.path()),
                &AtomicBool::new(false),
            );
            assert_eq!(
                result.is_ok(),
                accepted,
                "chat field {chat_field:?}, pending {pending:?}"
            );
            if let Ok(result) = result {
                assert_eq!(result.chat, "target");
            }
            server.join().unwrap();
        }
    }

    #[test]
    fn pending_media_poll_requires_exact_account_and_binds_final_id() {
        for (account, sender, expect_resolved) in [
            ("foreign", true, false),
            ("signal", false, false),
            ("signal", true, true),
        ] {
            let body = serde_json::json!({"id":"final","chatID":"target","accountID":account,"isSender":sender,"attachments":[{"type":"audio","id":"asset","isVoiceNote":true,"duration":1}],"sendStatus":{"status":"SUCCESS"}}).to_string();
            let (api, server) =
                pending_media_fixture(vec![("GET /v1/chats/target/messages/pending ", 200, body)]);
            let member = pending_media_job(&api.base_url, std::path::Path::new("unused")).member;
            let events = Mutex::new(Vec::new());
            let keep = poll_media_send(
                &api,
                "local",
                &member,
                "pending",
                Duration::from_secs(61),
                &|event| events.lock().unwrap().push(event),
            );
            assert!(!keep);
            let events = events.into_inner().unwrap();
            assert_eq!(events.iter().any(|e| matches!(e, Event::BeeperMediaResolved { local, message, complete: true, .. } if local == "local" && message.id == "final")), expect_resolved);
            assert_eq!(
                events.iter().any(|e| matches!(
                    e,
                    Event::BeeperMediaProgress {
                        state: crate::pending_media::State::Unknown(_),
                        ..
                    }
                )),
                !expect_resolved
            );
            server.join().unwrap();
        }
    }

    #[test]
    fn pending_media_sparse_success_is_confirmed_not_unknown_at_timeout() {
        let (api, server) = pending_media_fixture(vec![("GET /v1/chats/target/messages/pending ", 200,
            r#"{"id":"final","chatID":"target","accountID":"signal","isSender":true,"sendStatus":{"status":"SUCCESS"}}"#.into())]);
        let member = pending_media_job(&api.base_url, std::path::Path::new("unused")).member;
        let events = Mutex::new(Vec::new());
        assert!(!poll_media_send(
            &api,
            "local",
            &member,
            "pending",
            Duration::from_secs(61),
            &|e| events.lock().unwrap().push(e)
        ));
        let events = events.into_inner().unwrap();
        assert!(
            events
                .iter()
                .any(|e| matches!(e, Event::BeeperMediaResolved { complete: true, .. }))
        );
        assert!(!events.iter().any(|e| matches!(
            e,
            Event::BeeperMediaProgress {
                state: crate::pending_media::State::Unknown(_),
                ..
            }
        )));
        server.join().unwrap();
    }

    #[test]
    fn pending_media_final_id_without_send_status_is_done_not_a_false_timeout() {
        let (api, server) = pending_media_fixture(vec![(
            "GET /v1/chats/target/messages/pending ",
            200,
            r#"{"id":"final","chatID":"target","accountID":"signal","isSender":true}"#.into(),
        )]);
        let member = pending_media_job(&api.base_url, std::path::Path::new("unused")).member;
        let events = Mutex::new(Vec::new());
        let keep = poll_media_send(
            &api,
            "local",
            &member,
            "pending",
            Duration::from_secs(61),
            &|e| events.lock().unwrap().push(e),
        );
        assert!(!keep);
        let events = events.into_inner().unwrap();
        assert!(events.iter().any(|e| matches!(
            e,
            Event::BeeperMediaResolved { complete: true, message, .. } if message.id == "final"
        )));
        assert!(!events.iter().any(|e| matches!(
            e,
            Event::BeeperMediaProgress {
                state: crate::pending_media::State::Unknown(_),
                ..
            }
        )));
        server.join().unwrap();
    }

    #[test]
    fn pending_media_still_pending_id_without_status_keeps_polling() {
        let (api, server) = pending_media_fixture(vec![(
            "GET /v1/chats/target/messages/pending ",
            200,
            r#"{"id":"pending","chatID":"target","accountID":"signal","isSender":true}"#.into(),
        )]);
        let member = pending_media_job(&api.base_url, std::path::Path::new("unused")).member;
        let events = Mutex::new(Vec::new());
        let keep = poll_media_send(
            &api,
            "local",
            &member,
            "pending",
            Duration::from_secs(5),
            &|e| events.lock().unwrap().push(e),
        );
        assert!(keep);
        let events = events.into_inner().unwrap();
        assert!(events.iter().any(|e| matches!(
            e,
            Event::BeeperMediaResolved {
                complete: false,
                ..
            }
        )));
        server.join().unwrap();
    }

    #[test]
    fn pending_media_destination_mismatch_refuses_before_upload() {
        let (api, server) = pending_media_fixture(vec![(
            "GET /v1/chats/target ",
            200,
            r#"{"id":"target","accountID":"foreign"}"#.into(),
        )]);
        let result = api.send_pending_media(
            &pending_media_job(&api.base_url, std::path::Path::new("not-read")),
            &AtomicBool::new(false),
        );
        assert!(matches!(
            result,
            Err(crate::pending_media::State::NotSubmitted(_))
        ));
        assert_eq!(server.join().unwrap().len(), 1);
    }

    fn forward_fixture_item(origin: &str) -> crate::composed_forward::Item {
        crate::composed_forward::Item {
            origin: origin.into(),
            planned: true,
            source_chat: "source".into(),
            source_message: "message".into(),
            source_account: "telegram".into(),
            destination_account: "signal".into(),
            attachment: None,
            destination: "target".into(),
            text: "Forwarded from Ada (Telegram), date:\nhello @somebody".into(),
            state: crate::composed_forward::State::Waiting,
        }
    }

    /// A finite, timeout-bounded server. Assert every network request and payload,
    /// so a premature message POST cannot pass as a safe preparation failure.
    fn forward_fixture(
        responses: Vec<(&'static str, u16, String)>,
    ) -> (Api, std::thread::JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let base_url = format!("http://{}", listener.local_addr().unwrap());
        let worker = std::thread::spawn(move || {
            let mut requests = Vec::new();
            for (expected, status, body) in responses {
                let start = Instant::now();
                let mut stream = loop {
                    match listener.accept() {
                        Ok((stream, _)) => break stream,
                        Err(error)
                            if error.kind() == std::io::ErrorKind::WouldBlock
                                && start.elapsed() < Duration::from_secs(10) =>
                        {
                            std::thread::sleep(Duration::from_millis(5))
                        }
                        Err(error) => panic!("waiting for {expected}: {error}"),
                    }
                };
                // An accepted socket inherits the listener's non-blocking mode on macOS.
                stream.set_nonblocking(false).unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                let mut request = Vec::new();
                let header_end = loop {
                    let mut buf = [0; 8192];
                    let n = stream.read(&mut buf).unwrap();
                    assert!(n > 0);
                    request.extend_from_slice(&buf[..n]);
                    if let Some(end) = request.windows(4).position(|w| w == b"\r\n\r\n") {
                        break end + 4;
                    }
                };
                let header = String::from_utf8_lossy(&request[..header_end]);
                assert!(header.starts_with(expected), "unexpected request: {header}");
                let length: usize = header
                    .lines()
                    .find_map(|line| {
                        line.to_ascii_lowercase()
                            .strip_prefix("content-length:")
                            .map(|n| n.trim().parse().unwrap())
                    })
                    .unwrap_or(0);
                while request.len() < header_end + length {
                    let mut buf = [0; 8192];
                    let n = stream.read(&mut buf).unwrap();
                    assert!(n > 0);
                    request.extend_from_slice(&buf[..n]);
                }
                requests.push(String::from_utf8(request).unwrap());
                write!(stream, "HTTP/1.1 {status} Fixture\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
            }
            requests
        });
        (
            Api::new(&BeeperConfig {
                base_url,
                token: "fixture".into(),
            })
            .unwrap(),
            worker,
        )
    }
    fn forward_identity_responses() -> Vec<(&'static str, u16, String)> {
        vec![
            ("GET /v1/chats/source ", 200, r#"{"id":"source","accountID":"telegram"}"#.into()),
            ("GET /v1/chats/target ", 200, r#"{"id":"target","accountID":"signal"}"#.into()),
            ("GET /v1/chats/source/messages/message ", 200, r#"{"id":"message","chatID":"source","accountID":"telegram","text":"hello @somebody"}"#.into()),
        ]
    }
    fn forward_test_dirs() -> AccountDirs {
        AppDirs::under(
            &std::env::temp_dir().join(format!("solmu-forward-fixture-{}", std::process::id())),
        )
        .account(&"1".into())
    }
    #[test]
    fn composed_forward_accepts_pending_id_and_drops_source_mentions() {
        let mut responses = forward_identity_responses();
        responses.push((
            "POST /v1/chats/target/messages ",
            200,
            r#"{"pendingMessageID":"queued","chatID":"target"}"#.into(),
        ));
        let (api, server) = forward_fixture(responses);
        let item = forward_fixture_item(&api.base_url);
        let accepted = api
            .send_forward(&item, &forward_test_dirs(), &AtomicBool::new(false))
            .unwrap();
        assert_eq!(accepted.pending_id, "queued");
        let requests = server.join().unwrap();
        let payload: serde_json::Value =
            serde_json::from_str(requests.last().unwrap().split("\r\n\r\n").nth(1).unwrap())
                .unwrap();
        assert_eq!(payload, serde_json::json!({"text":item.text}));
        assert!(payload.get("mentions").is_none());
    }

    #[test]
    fn composed_forward_reuploads_only_the_selected_attachment_with_original_filename() {
        let mut responses = forward_identity_responses();
        let message = r#"{"id":"message","chatID":"source","accountID":"telegram","attachments":[{"id":"mxc://first","fileName":"first.txt","mimeType":"text/plain"},{"id":"mxc://second","fileName":"second.txt","mimeType":"text/plain"}]}"#;
        responses.last_mut().unwrap().2 = message.into();
        responses.extend([
            (
                "GET /v1/chats/source/messages/message ",
                200,
                message.into(),
            ),
            (
                "GET /v1/assets/serve?url=mxc%3A%2F%2Fsecond ",
                200,
                "second attachment".into(),
            ),
            (
                "POST /v1/assets/upload ",
                200,
                r#"{"uploadID":"uploaded-second"}"#.into(),
            ),
            (
                "POST /v1/chats/target/messages ",
                200,
                r#"{"pendingMessageID":"queued","chatID":"target"}"#.into(),
            ),
        ]);
        let (api, server) = forward_fixture(responses);
        let mut item = forward_fixture_item(&api.base_url);
        item.attachment = Some(1);
        let accepted = api
            .send_forward(&item, &forward_test_dirs(), &AtomicBool::new(false))
            .unwrap();
        assert_eq!(accepted.pending_id, "queued");
        let requests = server.join().unwrap();
        let json = |index: usize| {
            serde_json::from_str::<serde_json::Value>(
                requests[index].split("\r\n\r\n").nth(1).unwrap(),
            )
            .unwrap()
        };
        assert_eq!(
            multipart_field(&requests[5], "fileName").as_deref(),
            Some("second.txt")
        );
        assert!(requests[5].contains("second attachment"));
        assert_eq!(
            json(6),
            serde_json::json!({"text":item.text,"attachment":{"uploadID":"uploaded-second","fileName":"second.txt"}})
        );
        let _ = std::fs::remove_dir_all(forward_test_dirs().cache);
    }

    #[test]
    fn forwarding_a_later_attachment_part_sends_only_that_attachment() {
        let message = r#"{"id":"album-1","chatID":"source","accountID":"telegram","attachments":[{"id":"mxc://first","fileName":"first.txt","mimeType":"text/plain"},{"id":"mxc://second","fileName":"second.txt","mimeType":"text/plain"},{"id":"mxc://third","fileName":"third.txt","mimeType":"text/plain"}]}"#;
        let responses = vec![
            (
                "GET /v1/chats/source/messages/album-1 ",
                200,
                message.into(),
            ),
            (
                "GET /v1/chats/source ",
                200,
                r#"{"id":"source","accountID":"telegram"}"#.into(),
            ),
            (
                "GET /v1/chats/target ",
                200,
                r#"{"id":"target","accountID":"signal"}"#.into(),
            ),
            (
                "GET /v1/chats/source/messages/album-1 ",
                200,
                message.into(),
            ),
            (
                "GET /v1/chats/source/messages/album-1 ",
                200,
                message.into(),
            ),
            (
                "GET /v1/assets/serve?url=mxc%3A%2F%2Fthird ",
                200,
                "third attachment".into(),
            ),
            (
                "POST /v1/assets/upload ",
                200,
                r#"{"uploadID":"uploaded-third"}"#.into(),
            ),
            (
                "POST /v1/chats/target/messages ",
                200,
                r#"{"pendingMessageID":"queued","chatID":"target"}"#.into(),
            ),
        ];
        let (api, server) = forward_fixture(responses);
        let mut item = forward_fixture_item(&api.base_url);
        // The conversation list shows the third attachment under this id.
        item.source_message = "album-1#att2".into();
        item.planned = false;
        let planned = api.plan_forwards(vec![item]);
        assert_eq!(
            planned.len(),
            1,
            "a chosen part never expands into the whole set"
        );
        assert!(planned[0].planned);
        assert_eq!(
            planned[0].source_message, "album-1",
            "identity validates against the bridge id"
        );
        assert_eq!(planned[0].attachment, Some(2));
        let accepted = api
            .send_forward(&planned[0], &forward_test_dirs(), &AtomicBool::new(false))
            .unwrap();
        assert_eq!(accepted.pending_id, "queued");
        let requests = server.join().unwrap();
        let json = |index: usize| {
            serde_json::from_str::<serde_json::Value>(
                requests[index].split("\r\n\r\n").nth(1).unwrap(),
            )
            .unwrap()
        };
        assert_eq!(
            multipart_field(&requests[6], "fileName").as_deref(),
            Some("third.txt")
        );
        assert!(requests[6].contains("third attachment"));
        assert_eq!(
            json(7),
            serde_json::json!({"text":planned[0].text,"attachment":{"uploadID":"uploaded-third","fileName":"third.txt"}})
        );
        let _ = std::fs::remove_dir_all(forward_test_dirs().cache);
    }

    #[test]
    fn a_retry_after_a_failed_plan_keeps_the_selected_attachment() {
        let message = r#"{"id":"album-1","chatID":"source","accountID":"telegram","attachments":[{"id":"mxc://first","fileName":"first.txt","mimeType":"text/plain"},{"id":"mxc://second","fileName":"second.txt","mimeType":"text/plain"},{"id":"mxc://third","fileName":"third.txt","mimeType":"text/plain"}]}"#;
        let responses = vec![
            // The first planning attempt cannot fetch the source message.
            ("GET /v1/chats/source/messages/album-1 ", 500, "{}".into()),
            (
                "GET /v1/chats/source/messages/album-1 ",
                200,
                message.into(),
            ),
        ];
        let (api, server) = forward_fixture(responses);
        let mut item = forward_fixture_item(&api.base_url);
        // The conversation list shows the third attachment under this id.
        item.source_message = "album-1#att2".into();
        item.planned = false;
        let failed = api.plan_forwards(vec![item]);
        assert_eq!(failed.len(), 1);
        assert!(matches!(
            failed[0].state,
            crate::composed_forward::State::FailedBeforeSend(_)
        ));
        assert!(!failed[0].planned);
        assert_eq!(failed[0].source_message, "album-1");
        assert_eq!(
            failed[0].attachment,
            Some(2),
            "a failed plan keeps the chosen part for its retry"
        );
        let mut items = failed;
        crate::composed_forward::retry_failed(&mut items);
        let planned = api.plan_forwards(items);
        assert_eq!(
            planned.len(),
            1,
            "a retry never widens one selected part into the whole set"
        );
        assert!(planned[0].planned);
        assert_eq!(planned[0].attachment, Some(2));
        server.join().unwrap();
    }

    #[test]
    fn composed_forward_post_errors_and_sparse_acceptance_are_not_retryable() {
        for (status, body) in [
            (500, "{}"),
            (200, "{}"),
            (200, r#"{"pendingMessageID":"queued","chatID":"wrong"}"#),
        ] {
            let mut responses = forward_identity_responses();
            responses.push(("POST /v1/chats/target/messages ", status, body.into()));
            let (api, server) = forward_fixture(responses);
            assert!(matches!(
                api.send_forward(
                    &forward_fixture_item(&api.base_url),
                    &forward_test_dirs(),
                    &AtomicBool::new(false)
                ),
                Err(crate::composed_forward::State::Uncertain(_))
            ));
            server.join().unwrap();
        }
    }
    #[test]
    fn composed_forward_source_identity_failure_never_posts() {
        let mut responses = forward_identity_responses();
        responses.last_mut().unwrap().2 =
            r#"{"id":"message","chatID":"other","accountID":"telegram"}"#.into();
        let (api, server) = forward_fixture(responses);
        assert!(matches!(
            api.send_forward(
                &forward_fixture_item(&api.base_url),
                &forward_test_dirs(),
                &AtomicBool::new(false)
            ),
            Err(crate::composed_forward::State::FailedBeforeSend(_))
        ));
        assert_eq!(server.join().unwrap().len(), 3);
    }
    #[test]
    fn composed_forward_refuses_display_placeholders_from_nontext_sources() {
        for kind in ["LOCATION", "POLL", "CALL", "NOTICE", "IMAGE"] {
            let body = serde_json::json!({"id":"message","chatID":"source","accountID":"telegram","type":kind}).to_string();
            let (api, server) =
                forward_fixture(vec![("GET /v1/chats/source/messages/message ", 200, body)]);
            let mut item = forward_fixture_item(&api.base_url);
            item.planned = false;
            let planned = api.plan_forwards(vec![item]);
            assert!(
                matches!(
                    planned[0].state,
                    crate::composed_forward::State::FailedBeforeSend(_)
                ),
                "{kind}"
            );
            server.join().unwrap();
        }
    }

    #[test]
    fn favorites_that_cannot_be_read_do_not_look_empty() {
        let read = |stored: Option<Result<Vec<_>, &str>>| favorites_at_start(stored);
        assert!(matches!(read(None), Event::Favorites(none) if none.is_empty()));
        assert!(matches!(
            read(Some(Err("disk I/O error"))),
            Event::Failed(Failure::FavoritesUnread)
        ));
        assert!(
            matches!(read(Some(Ok(vec!["a".to_owned()]))), Event::Favorites(chats) if chats == ["a"])
        );
    }

    #[test]
    fn draft_keyring_warning_is_once_per_worker_session() {
        let events = Mutex::new(Vec::new());
        let mut shown = false;
        for _ in 0..4 {
            draft_keyring_warning(&mut shown, &|event| events.lock().unwrap().push(event));
        }
        assert!(shown);
        assert_eq!(events.lock().unwrap().len(), 1);
    }

    #[test]
    fn draft_identity_is_only_confirmed_for_explicit_success() {
        for (status, sender, expected) in [
            ("SUCCESS", true, true),
            ("FAIL_SEND", true, false),
            ("PENDING", true, false),
            ("SUCCESS", false, false),
        ] {
            let body = serde_json::json!({"id":"final", "chatID":"target", "accountID":"signal", "isSender":sender, "sendStatus":{"status":status}}).to_string();
            let (api, server) =
                forward_fixture(vec![("GET /v1/chats/target/messages/pending ", 200, body)]);
            let events = Mutex::new(Vec::new());
            let draft = ("composer-owner".to_owned(), 42);
            poll_draft_send(
                &api,
                &"target".into(),
                "pending",
                Duration::from_secs(1),
                Some(&draft),
                &|e| events.lock().unwrap().push(e),
            );
            let events = events.lock().unwrap();
            assert_eq!(events.iter().filter(|e| matches!(e, Event::DraftSendConfirmed { owner, id: 42 } if owner == "composer-owner")).count(), usize::from(expected), "{status}/{sender}");
            server.join().unwrap();
        }
    }

    #[test]
    fn composed_forward_poll_preserves_confirmation_failure_and_progress_feedback() {
        for (status, keep, confirmed, failed) in [
            ("SUCCESS", false, true, false),
            ("FAIL_SEND", false, false, true),
            ("PENDING", true, false, false),
        ] {
            let body = serde_json::json!({"id":"final", "chatID":"target", "accountID":"signal", "isSender":true, "sendStatus":{"status":status}}).to_string();
            let (api, server) =
                forward_fixture(vec![("GET /v1/chats/target/messages/pending ", 200, body)]);
            let events = Mutex::new(Vec::new());
            assert_eq!(
                poll_forward_mark(
                    &api,
                    &"target".into(),
                    "pending",
                    "signal",
                    Duration::ZERO,
                    &|e| events.lock().unwrap().push(e)
                ),
                keep,
                "{status}"
            );
            let events = events.into_inner().unwrap();
            assert_eq!(events.iter().any(|e| matches!(e, Event::BeeperSendConfirmed { account, chat, .. } if account == "signal" && chat == "target")), confirmed, "{status}");
            assert!(events.iter().any(|e| matches!(e, Event::Messages { chat, messages, .. } if chat == "target" && messages.len() == 1)), "{status}: missing chat feedback");
            assert_eq!(events.iter().any(|e| matches!(e, Event::Messages { messages, .. } if messages.iter().any(|m| matches!(m.status, Delivery::Failed)))), failed, "{status}");
            assert_eq!(
                events.iter().any(|e| matches!(e, Event::Info(_))),
                failed,
                "{status}"
            );
            assert_eq!(
                events.iter().any(|e| matches!(
                    e,
                    Event::BeeperForwardFeedback {
                        state: crate::composed_forward::State::Confirmed { .. },
                        ..
                    }
                )),
                confirmed,
                "{status}"
            );
            assert_eq!(
                events.iter().any(|e| matches!(
                    e,
                    Event::BeeperForwardFeedback {
                        state: crate::composed_forward::State::Uncertain(_),
                        ..
                    }
                )),
                failed,
                "{status}"
            );
            assert_eq!(
                events
                    .iter()
                    .any(|e| matches!(e, Event::BeeperForwardResolved { .. })),
                confirmed || failed,
                "{status}"
            );
            server.join().unwrap();
        }
    }

    #[test]
    fn composed_forward_timeout_is_unknown_and_never_confirmed() {
        let (api, server) = forward_fixture(vec![(
            "GET /v1/chats/target/messages/pending ",
            404,
            "{}".into(),
        )]);
        let events = Mutex::new(Vec::new());
        assert!(!poll_forward_mark(
            &api,
            &"target".into(),
            "pending",
            "signal",
            Duration::from_secs(61),
            &|e| events.lock().unwrap().push(e)
        ));
        let events = events.into_inner().unwrap();
        assert!(events.iter().any(|e|matches!(e,Event::BeeperForwardFeedback{pending,state:crate::composed_forward::State::Uncertain(_),..} if pending=="pending")));
        assert!(!events.iter().any(|e| matches!(
            e,
            Event::BeeperForwardResolved { .. } | Event::BeeperSendConfirmed { .. }
        )));
        server.join().unwrap();
    }

    #[test]
    fn composed_forward_feedback_rejects_foreign_message_identity() {
        for (chat, account, sender) in [
            ("foreign", "signal", true),
            ("target", "foreign", true),
            ("target", "signal", false),
        ] {
            let body = serde_json::json!({"id":"final", "chatID":chat, "accountID":account, "isSender":sender, "sendStatus":{"status":"SUCCESS"}}).to_string();
            let (api, server) =
                forward_fixture(vec![("GET /v1/chats/target/messages/pending ", 200, body)]);
            let events = Mutex::new(Vec::new());
            assert!(poll_forward_mark(
                &api,
                &"target".into(),
                "pending",
                "signal",
                Duration::ZERO,
                &|e| events.lock().unwrap().push(e)
            ));
            assert!(events.into_inner().unwrap().is_empty());
            server.join().unwrap();
        }
    }

    #[test]
    fn composed_forward_restart_reloads_exact_pending_identity_and_resolves_final_mark() {
        for (account, sender, expected) in [
            ("signal", true, true),
            ("foreign", true, false),
            ("signal", false, false),
        ] {
            let body=serde_json::json!({"id":"final","chatID":"target","accountID":account,"isSender":sender,"sendStatus":{"status":"SUCCESS"}}).to_string();
            let (api, server) =
                forward_fixture(vec![("GET /v1/chats/target/messages/pending ", 200, body)]);
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("settings.json");
            let mark = crate::composed_forward::ForwardedMessage {
                member: crate::merged::Member {
                    origin: api.base_url.clone(),
                    account: "signal".into(),
                    chat: "target".into(),
                },
                message: "pending".into(),
                pending: true,
            };
            std::fs::write(
                &path,
                serde_json::json!({"beeper":{"forwarded_messages":[mark]}}).to_string(),
            )
            .unwrap();
            let saved: serde_json::Value =
                serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
            let marks: Vec<crate::composed_forward::ForwardedMessage> =
                serde_json::from_value(saved["beeper"]["forwarded_messages"].clone()).unwrap();
            let restored = crate::composed_forward::unresolved_marks(marks.clone(), &api.base_url);
            assert_eq!(restored.len(), 1);
            assert!(crate::composed_forward::unresolved_marks(marks, "foreign-origin").is_empty());
            let events = Mutex::new(Vec::new());
            assert!(!poll_forward_mark(
                &api,
                &restored[0].member.chat,
                &restored[0].message,
                &restored[0].member.account,
                Duration::from_secs(61),
                &|e| events.lock().unwrap().push(e)
            ));
            assert_eq!(events.into_inner().unwrap().iter().any(|e| matches!(e,Event::BeeperForwardResolved {pending,final_id,..} if pending=="pending" && final_id=="final")),expected);
            server.join().unwrap();
        }
    }

    #[test]
    fn composed_forward_retry_replans_failed_preparation_without_losing_accepted_rows() {
        let (api, server) = forward_fixture(vec![
            ("GET /v1/chats/source/messages/message ", 503, "{}".into()),
            (
                "GET /v1/chats/source/messages/message ",
                200,
                r#"{"id":"message","attachments":[{"id":"mxc://one"},{"id":"mxc://two"}]}"#.into(),
            ),
        ]);
        let mut item = forward_fixture_item(&api.base_url);
        item.planned = false;
        let mut items = api.plan_forwards(vec![item]);
        assert!(!items[0].planned);
        assert!(matches!(
            items[0].state,
            crate::composed_forward::State::FailedBeforeSend(_)
        ));
        let mut accepted = forward_fixture_item(&api.base_url);
        accepted.state = crate::composed_forward::State::Accepted {
            pending_id: "previous".into(),
        };
        items.insert(0, accepted.clone());
        let retry = crate::composed_forward::prepare_retry(&mut items);
        assert_eq!(retry.len(), 1);
        assert_eq!(retry[0].0, 1);
        let expanded = crate::forward_results::expand_retry(retry, items.len(), |item| {
            api.plan_forwards(vec![item])
        });
        assert_eq!(expanded.len(), 2);
        assert_eq!(items[0], accepted);
        assert_eq!(expanded[0].0, 1);
        assert_eq!(expanded[1].0, 2);
        assert_eq!(expanded[0].1.attachment, Some(0));
        assert_eq!(expanded[1].1.attachment, Some(1));
        assert_eq!(expanded[1].1.text.lines().count(), 1);
        assert!(expanded[0].1.planned && expanded[1].1.planned);
        server.join().unwrap();
    }

    #[test]
    fn queue_confirmation_requires_explicit_success_not_pending_failure_or_sparse_echo() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base_url = format!("http://{}", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            for status in [
                None,
                Some("PENDING"),
                Some("FAIL_PERMANENT"),
                Some("SUCCESS"),
            ] {
                let (mut stream, _) = listener.accept().unwrap();
                let mut request = [0u8; 4096];
                let _ = stream.read(&mut request);
                let mut body = serde_json::json!({"id":"fixture","chatID":"chat","accountID":"work","isSender":true});
                if let Some(status) = status {
                    body["sendStatus"] = serde_json::json!({"status":status});
                }
                let body = body.to_string();
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            }
        });
        let api = Api::new(&BeeperConfig {
            base_url,
            token: "fixture".into(),
        })
        .unwrap();
        for confirmed in [false, false, false, true] {
            let events = Mutex::new(Vec::new());
            poll_pending_send(
                &api,
                &"chat".into(),
                "fixture",
                Duration::from_secs(1),
                &|e| events.lock().unwrap().push(e),
            );
            assert_eq!(
                events
                    .into_inner()
                    .unwrap()
                    .iter()
                    .any(|e| matches!(e,Event::BeeperSendConfirmed{account,..} if account=="work")),
                confirmed
            );
        }
        server.join().unwrap();
    }

    #[test]
    fn server_network_aliases_share_navigation_without_changing_account() {
        let accounts: Vec<BeeperAccount> = serde_json::from_str(
            r#"[
            {"accountID":"private-facebook","network":"Facebook","bridge":{"type":"facebookgo"}},
            {"accountID":"private-signal","bridge":{"type":"signal"}},
            {"accountID":"private-unknown","bridge":{"type":"new-unknown-protocol"}}
        ]"#,
        )
        .unwrap();
        let inventory = account_inventory(&accounts);
        assert_eq!(inventory[0].network, "Facebook/Messenger");
        assert_eq!(inventory[1].network, "Signal");
        assert_eq!(inventory[2].network, "");
        assert_eq!(inventory[0].id, "private-facebook");
        for alias in [
            "Facebook",
            "Facebook/Messenger",
            "facebook messenger",
            "Messenger",
        ] {
            let chat: BeeperChat = serde_json::from_value(serde_json::json!({
                "id":"original-chat", "accountID":"private-facebook", "network":alias
            }))
            .unwrap();
            let label = network_labeller(&[], &accounts);
            let mapped = map_chat(&chat, &label);
            assert_eq!(
                mapped.backend_network.as_deref(),
                Some(inventory[0].network.as_str())
            );
            assert_eq!(mapped.backend_account.as_deref(), Some("private-facebook"));
            assert_eq!(mapped.id, "original-chat");
        }
        assert_eq!(
            canonical_network("Unknown Custom Network"),
            "Unknown Custom Network"
        );
    }

    #[test]
    fn ordinary_send_omits_optional_reply_instead_of_json_null() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base_url = format!("http://{}", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut bytes = [0u8; 8192];
            let n = stream.read(&mut bytes).unwrap();
            let request = String::from_utf8_lossy(&bytes[..n]);
            let body: serde_json::Value =
                serde_json::from_str(request.split("\r\n\r\n").nth(1).unwrap()).unwrap();
            let status = if body.get("replyToMessageID").is_some() {
                400
            } else {
                200
            };
            let response = r#"{"pendingMessageID":"fixture"}"#;
            write!(stream,"HTTP/1.1 {status} Status\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{response}",response.len()).unwrap();
        });
        let api = Api::new(&BeeperConfig {
            base_url,
            token: "fixture".into(),
        })
        .unwrap();
        let result = api.send_text("fixture", "hello", None, &[]);
        server.join().unwrap();
        assert!(result.is_ok());
    }

    /// Somebody a message mentions.
    fn ada() -> crate::model::MentionRef {
        crate::model::MentionRef {
            user: "Ada".into(),
            id: "@ada:local-signal.localhost".into(),
        }
    }

    #[test]
    fn a_mentioned_person_is_posted_as_a_link() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base_url = format!("http://{}", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut bytes = [0u8; 8192];
            let n = stream.read(&mut bytes).unwrap();
            let request = String::from_utf8_lossy(&bytes[..n]);
            let body: serde_json::Value =
                serde_json::from_str(request.split("\r\n\r\n").nth(1).unwrap()).unwrap();
            let mentions_ok = body
                == serde_json::json!({
                    "text": "hi [Ada](https://matrix.to/#/@ada:local-signal.localhost)"
                });
            let status = if mentions_ok { 200 } else { 400 };
            let response = r#"{"pendingMessageID":"fixture"}"#;
            write!(stream,"HTTP/1.1 {status} Status\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{response}",response.len()).unwrap();
        });
        let api = Api::new(&BeeperConfig {
            base_url,
            token: "fixture".into(),
        })
        .unwrap();
        let result = api.send_text("fixture", "hi @Ada", None, &[ada()]);
        server.join().unwrap();
        assert!(result.is_ok());
    }

    #[test]
    fn chat_participant_names_survive_mapping() {
        let wire: BeeperChat = serde_json::from_str(
            r#"{
                "id": "!room:local", "accountID": "one", "network": "Signal",
                "title": "Family", "type": "group",
                "participants": {"items": [
                    {"id": "@anna:local-signal.localhost", "fullName": "Anna Example"},
                    {"id": "@bob:local-signal.localhost", "username": "bob"},
                    {"id": "@opaque:beeper.local", "fullName": "@opaque:beeper.local"}
                ]}
            }"#,
        )
        .unwrap();
        let chat = map_chat(&wire, &|c| c.network.clone());
        assert_eq!(
            chat.participant_names
                .get("@anna:local-signal.localhost")
                .map(String::as_str),
            Some("Anna Example")
        );
        assert_eq!(
            chat.participant_names
                .get("@bob:local-signal.localhost")
                .map(String::as_str),
            Some("bob")
        );
        // An opaque identity is nobody's name.
        assert!(!chat.participant_names.contains_key("@opaque:beeper.local"));
    }

    #[test]
    fn mention_labels_decode_like_the_body() {
        let raw = "<p>ask <a href=\"https://matrix.to/#/@tom:local-signal.localhost\">Tom &amp; Anna</a> and <a href=\"https://matrix.to/#/@dana:local-signal.localhost\">d&#x27;Angelo</a> \u{1f35e}</p>";
        let mentions = rich_text_mentions(raw);
        assert_eq!(mentions.len(), 2);
        assert_eq!(mentions[0].id, "@tom:local-signal.localhost");
        assert_eq!(mentions[0].user, "Tom & Anna");
        assert_eq!(mentions[1].user, "d'Angelo");
        // The body carries the very tokens the labels resolve to.
        let body = plain_rich_text(raw);
        assert!(body.contains("@Tom & Anna"), "{body}");
        assert!(body.contains("@d'Angelo"), "{body}");
    }

    #[test]
    fn matrix_mention_links_keep_the_name_without_the_url() {
        let raw = "<p>hey <a href=\"https://matrix.to/#/@wl_6ds:local-signal.localhost\">Mikael Kasurinen</a> look</p>";
        assert_eq!(plain_rich_text(raw), "hey @Mikael Kasurinen look");
        let mentions = rich_text_mentions(raw);
        assert_eq!(mentions.len(), 1);
        assert_eq!(mentions[0].id, "@wl_6ds:local-signal.localhost");
        assert_eq!(mentions[0].user, "Mikael Kasurinen");
        // Ordinary links keep their destination beside the label.
        let raw = "<p>see <a href=\"https://example.com/page\">this</a></p>";
        assert_eq!(plain_rich_text(raw), "see this (https://example.com/page)");
    }

    /// The shrug and table flip from Olli's Text Replacements keep every
    /// backslash, underscore, slash and bracket through the HTML mapper,
    /// plain or entity-encoded, so the echo of a sent message reads back as
    /// the text that was typed.
    #[test]
    fn the_expanded_shrug_survives_the_html_mapper() {
        let shrug = "\u{af}\\_(\u{30c4})_/\u{af}";
        assert_eq!(plain_rich_text(&format!("<p>{shrug}</p>")), shrug);
        assert_eq!(plain_rich_text(shrug), shrug);
        assert_eq!(
            plain_rich_text("<p>&#175;\\_(&#12484;)_&#47;&#175;</p>"),
            shrug
        );
        assert_eq!(
            plain_rich_text(&format!("<p>well {shrug} ok</p>")),
            format!("well {shrug} ok")
        );
        let flip = "(\u{256f}\u{b0}\u{25a1}\u{b0}\u{ff09}\u{256f}\u{fe35} \u{253b}\u{2501}\u{253b}";
        assert_eq!(plain_rich_text(&format!("<p>{flip}</p>")), flip);
    }

    #[test]
    fn inline_html_keeps_link_labels_destinations_and_breaks() {
        assert_eq!(plain_rich_text("Hello<br>next"), "Hello\nnext");
        assert_eq!(
            plain_rich_text(
                r#"Hello <a href="https://example.com/page" rel="noreferrer">Fixture Name</a>!"#
            ),
            "Hello Fixture Name (https://example.com/page)!"
        );
        assert_eq!(
            plain_rich_text(r#"Before <a href="javascript:alert(1)">safe label</a> after"#),
            "Before safe label after"
        );
        assert_eq!(
            plain_rich_text("ordinary < comparison > text"),
            "ordinary < comparison > text"
        );
    }

    #[test]
    fn numbered_send_and_edit_keep_original_markdown_on_the_wire() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base_url = format!("http://{}", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let mut captured = Vec::new();
            for _ in 0..2 {
                let (mut stream, _) = listener.accept().unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                let mut bytes = Vec::new();
                let mut buffer = [0; 4096];
                loop {
                    let n = stream.read(&mut buffer).unwrap();
                    assert!(n > 0);
                    bytes.extend_from_slice(&buffer[..n]);
                    if let Some(end) = bytes.windows(4).position(|v| v == b"\r\n\r\n") {
                        let head = String::from_utf8_lossy(&bytes[..end]);
                        let len: usize = head
                            .lines()
                            .find_map(|l| {
                                l.to_ascii_lowercase()
                                    .strip_prefix("content-length:")
                                    .and_then(|s| s.trim().parse().ok())
                            })
                            .unwrap();
                        if bytes.len() >= end + 4 + len {
                            captured.push((
                                head.lines().next().unwrap().to_owned(),
                                serde_json::from_slice::<serde_json::Value>(
                                    &bytes[end + 4..end + 4 + len],
                                )
                                .unwrap(),
                            ));
                            break;
                        }
                    }
                }
                let body = r#"{"pendingMessageID":"pending","chatID":"chat"}"#;
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            }
            captured
        });
        let api = Api::new(&BeeperConfig {
            base_url,
            token: "fixture".into(),
        })
        .unwrap();
        let source = "Try this:\n\n1. **Open** settings.\n2. Switch to dark style.";
        api.send_text("chat", source, None, &[]).unwrap();
        api.mutate(
            reqwest::Method::PUT,
            "/v1/chats/chat/messages/message",
            Some(serde_json::json!({"text":source})),
        )
        .unwrap();
        let requests = server.join().unwrap();
        assert!(requests[0].0.starts_with("POST /v1/chats/chat/messages "));
        assert!(
            requests[1]
                .0
                .starts_with("PUT /v1/chats/chat/messages/message ")
        );
        assert_eq!(requests[0].1, serde_json::json!({"text":source}));
        assert_eq!(requests[1].1, requests[0].1);
    }

    #[test]
    fn ordered_rich_lists_reject_bad_numbers_and_keep_style_boundaries() {
        assert_eq!(
            plain_rich_text(
                "<ol start='bad'><li value='NaN'><strong>Open</strong> settings</li><li>Next</li></ol>"
            ),
            "1. *Open* settings\n2. Next"
        );
        assert_eq!(
            plain_rich_text("<ol start='9223372036854775807'><li>last</li><li>next</li></ol>"),
            "9223372036854775807. last\n9223372036854775807. next"
        );
        assert_eq!(
            plain_rich_text("<ol start='&#51;'><li>three</li></ol><p>After</p>"),
            "3. three\n\nAfter"
        );
        assert_eq!(plain_rich_text("1. raw\n2. raw"), "1. raw\n2. raw");
    }

    #[test]
    fn ordered_rich_lists_keep_start_nested_counters_and_item_values() {
        assert_eq!(
            plain_rich_text(
                "<ol start=3><li>three<ul><li>child</li></ul></li><li value=8>eight</li><li>nine</li></ol>"
            ),
            "3. three\n  • child\n8. eight\n9. nine"
        );
        assert_eq!(
            plain_rich_text("<ol><li>outer<ol><li>inner</li></ol></li><li>next</li></ol>"),
            "1. outer\n  1. inner\n2. next"
        );
        assert_eq!(
            plain_rich_text("<ol><li>one</li></ol><ol><li>new</li></ol>"),
            "1. one\n1. new"
        );
        assert_eq!(
            plain_rich_text("<ol start='-1'><li>minus</li><li>zero</li></ol>"),
            "-1. minus\n0. zero"
        );
    }

    /// Bridge-labelled fixture matrix: the normalized-HTML shapes each
    /// network's bridge is expected to deliver through Beeper's `text`
    /// field, plus the raw/plain/Markdown fallbacks seen when a bridge does
    /// no conversion at all. Each expectation is the WhatsApp-style markup
    /// string the renderer (`crate::markup`) turns back into styled spans.
    /// These prove parser behaviour only; only live captures per bridge
    /// prove every bridge really sends these shapes.
    #[test]
    fn rich_html_reversed_lists_count_down_from_start_or_direct_item_count() {
        assert_eq!(
            plain_rich_text(
                "<ol reversed start=5><li>five</li><li value=2>two</li><li>one</li></ol>"
            ),
            "5. five\n2. two\n1. one"
        );
        assert_eq!(
            plain_rich_text("<ol reversed><li>two<ul><li>nested</li></ul></li><li>one</li></ol>"),
            "2. two\n  • nested\n1. one"
        );
        assert_eq!(
            plain_rich_text(
                "<ol reversed start=-9223372036854775808><li>min</li><li>still min</li></ol>"
            ),
            "-9223372036854775808. min\n-9223372036854775808. still min"
        );
    }

    #[test]
    fn literal_html_remains_searchable_after_mapping() {
        for (html, query) in [
            ("<p>run_widths.rs</p>", "run_widths.rs"),
            (
                "<p>https://example.com/a_b_c</p>",
                "https://example.com/a_b_c",
            ),
            ("<p>*literal*</p>", "*literal*"),
        ] {
            let mapped = plain_rich_text(html);
            let content = crate::model::Content::text(&mapped);
            let snippet = content.text_matching(query).expect("matching snippet");
            assert_eq!(crate::literal_hints::without_literal_hints(&snippet), query);
        }
    }

    #[test]
    fn rich_html_literal_markers_are_not_reinterpreted_as_styles() {
        assert_eq!(
            plain_rich_text("<p>*literal* _literal_ ~literal~ `literal`</p>"),
            "*\u{2063}literal*\u{2063} _\u{2063}literal_\u{2063} ~\u{2063}literal~\u{2063} `\u{2063}literal`\u{2063}"
        );
        assert_eq!(
            plain_rich_text("<strong>real *literal*</strong>"),
            "*real *\u{2063}literal*\u{2063}*"
        );
        assert_eq!(plain_rich_text("<code>*literal*</code>"), "`*literal*`");
    }

    #[test]
    fn rich_html_keeps_explicit_heading_levels() {
        assert_eq!(plain_rich_text("<h1>Heading</h1>"), "# Heading");
        assert_eq!(plain_rich_text("<h6>Heading</h6>"), "###### Heading");
    }
    #[test]
    fn rich_html_keeps_paragraphs_distinct_from_hard_breaks() {
        assert_eq!(plain_rich_text("<p>one</p><p>two</p>"), "one\n\ntwo");
        assert_eq!(plain_rich_text("<p>one<br>two</p>"), "one\ntwo");
    }
    #[test]
    fn rich_html_source_indent_does_not_add_paragraph_rows() {
        for separator in ["\n", "\r\n", "\n    ", "\n\n"] {
            let html = format!(
                "<p>First paragraph.</p>{separator}<p>Second paragraph.</p>{separator}<p>Third paragraph.</p>"
            );
            assert_eq!(
                plain_rich_text(&html),
                "First paragraph.\n\nSecond paragraph.\n\nThird paragraph."
            );
        }
        assert_eq!(
            plain_rich_text("<div>First</div>\n  <div>Second</div>"),
            "First\n\nSecond"
        );
        // Real in-paragraph whitespace and preformatted blank lines survive.
        assert_eq!(plain_rich_text("<p>First\n\nSecond</p>"), "First\n\nSecond");
        assert_eq!(
            plain_rich_text("<pre>first\n\nthird</pre>"),
            "```\nfirst\n\nthird\n```"
        );
        assert_eq!(plain_rich_text("First\n\n\nSecond"), "First\n\n\nSecond");
        assert_eq!(plain_rich_text("<p>one<br>two</p>"), "one\ntwo");
    }

    #[test]
    fn rich_html_keeps_breaks_inside_preformatted_code() {
        assert_eq!(
            plain_rich_text("<pre>first<br>second</pre>"),
            "```\nfirst\nsecond\n```"
        );
    }
    #[test]
    fn rich_html_table_fallback_keeps_cells_and_rows_without_raw_tags() {
        assert_eq!(
            plain_rich_text(
                "<table><tr><th>Name</th><th>Value</th></tr><tr><td>A</td><td>B</td></tr></table>"
            ),
            "Name | Value\nA | B"
        );
    }
    #[test]
    fn rich_html_list_source_whitespace_is_not_content() {
        assert_eq!(
            plain_rich_text("<ul>\n<li>one</li>\n<li>two</li>\n</ul>"),
            "• one\n• two"
        );
        assert_eq!(
            plain_rich_text("<ul>\n<li><b>one</b> <b>two</b></li>\n<li>next</li>\n</ul>"),
            "• *one* *two*\n• next"
        );
    }

    #[test]
    fn rich_text_style_fixture_matrix() {
        let fixtures: &[(&str, &str, &str)] = &[
            // WhatsApp: *bold*, _italic_, ~strike~, `mono` arrive as tags.
            ("whatsapp bold", "<p><strong>bold</strong></p>", "*bold*"),
            ("whatsapp bold b", "<p><b>bold</b></p>", "*bold*"),
            ("whatsapp italics", "<p><em>italics</em></p>", "_italics_"),
            ("whatsapp italics i", "<p><i>italics</i></p>", "_italics_"),
            (
                "whatsapp overstrike",
                "<p><del>overstrike</del></p>",
                "~overstrike~",
            ),
            ("telegram strike s", "<p><s>gone</s></p>", "~gone~"),
            (
                "signal strike strike",
                "<p><strike>gone</strike></p>",
                "~gone~",
            ),
            (
                "inline code",
                "<p>run <code>make test</code> now</p>",
                "run `make test` now",
            ),
            (
                "pre block",
                "<pre>line one\nline two</pre>",
                "```\nline one\nline two\n```",
            ),
            (
                "pre wrapping code",
                "<pre><code>fn main() {}</code></pre>",
                "```\nfn main() {}\n```",
            ),
            ("blockquote", "<blockquote>quoted</blockquote>", "> quoted"),
            (
                "blockquote paragraphs",
                "<blockquote><p>one</p><p>two</p></blockquote>",
                "> one\n> two",
            ),
            (
                "blockquote raw newline",
                "<blockquote>one\ntwo</blockquote>",
                "> one\n> two",
            ),
            (
                "nested bold italic",
                "<p><strong>bold <em>both</em></strong></p>",
                "*bold _both_*",
            ),
            (
                "styled entities",
                "<p><strong>a &amp; b</strong></p>",
                "*a & b*",
            ),
            (
                "bullet list",
                "<ul><li>one</li><li>two</li></ul>",
                "\u{2022} one\n\u{2022} two",
            ),
            (
                "numbered list keeps numbers",
                "<ol><li>one</li><li>two</li></ol>",
                "1. one\n2. two",
            ),
            (
                "styled link label",
                r#"<a href="https://example.com/page"><strong>Fixture</strong></a>"#,
                "*Fixture* (https://example.com/page)",
            ),
            // Raw fallbacks: no tags, so the field passes through untouched
            // and the renderer applies WhatsApp rules as it always has.
            (
                "raw whatsapp markers",
                "*bold* _italics_ ~overstrike~",
                "*bold* _italics_ ~overstrike~",
            ),
            ("raw bullet list", "* one\n* two", "* one\n* two"),
            (
                "markdown fallback stays literal",
                "**bold** and __italic__",
                "**bold** and __italic__",
            ),
            (
                "entity-escaped tags stay literal",
                "&lt;del&gt;literal&lt;/del&gt;",
                "<del>literal</del>",
            ),
            // A style that starts or ends mid-word gets a zero-width
            // boundary hint: the renderer's markers only open and close at
            // word boundaries, so a bare `a*b*c` would stay literal.
            (
                "bold mid-word",
                "<p>a<strong>b</strong>c</p>",
                "a\u{200B}*b*\u{200B}c",
            ),
            (
                "bold ending before a digit",
                "<p><strong>x</strong>2</p>",
                "*x*\u{200B}2",
            ),
            // The renderer parses styles per line, so a style spanning a
            // break closes at the line end and reopens on the next line.
            (
                "bold across a break",
                "<p><strong>one<br>two</strong></p>",
                "*one*\n*two*",
            ),
            (
                "bold across a raw newline",
                "<p><strong>one\ntwo</strong></p>",
                "*one*\n*two*",
            ),
            // Code content that carries backticks or fence lines is
            // backslash-escaped so it cannot close its own span or block.
            (
                "inline code with backticks",
                "<p><code>foo`bar`baz</code></p>",
                "`foo\\`bar\\`baz`",
            ),
            (
                "inline code with a backslash",
                "<p><code>a\\b</code></p>",
                "`a\\\\b`",
            ),
            (
                "pre holding a fence line",
                "<pre>first\n```\nsecond</pre>",
                "```\nfirst\n\\```\nsecond\n```",
            ),
            // A native backslash line keeps its bytes: only an exact
            // fence line is escaped.
            (
                "pre holding a backslash line",
                "<pre>\\home\\user</pre>",
                "```\n\\home\\user\n```",
            ),
            // Entities decode before escaping, so an entity-encoded
            // backtick or fence line cannot slip past it.
            (
                "entity backtick in code",
                "<p><code>foo&#96;bar</code></p>",
                "`foo\\`bar`",
            ),
            (
                "entity fence in pre",
                "<pre>a\n&#96;&#96;&#96;\nb</pre>",
                "```\na\n\\```\nb\n```",
            ),
            // The escape sits right before the backticks so the renderer
            // resolves it while the indentation survives.
            (
                "indented fence in pre",
                "<pre>  ```</pre>",
                "```\n  \\```\n```",
            ),
            // A neutral tag between a close and the next word keeps the
            // boundary hint; an empty style never emits a marker pair.
            (
                "neutral span keeps the boundary",
                "<strong>a</strong><span>b</span>",
                "*a*\u{200B}b",
            ),
            (
                "empty styled line stays clean",
                "<strong><br>word</strong>",
                "*word*",
            ),
            (
                "empty style pair vanishes",
                "<p><strong></strong>b</p>",
                "b",
            ),
            // Nested quotes keep the outer bar once the inner quote ends.
            (
                "nested blockquotes keep the outer bar",
                "<blockquote>outer<blockquote>inner</blockquote>tail</blockquote>",
                "> outer\n> inner\n> tail",
            ),
        ];
        for (label, raw, expected) in fixtures {
            assert_eq!(&plain_rich_text(raw), expected, "{label}");
        }
    }

    /// An intro paragraph and a quote whose HTML has empty paragraphs at
    /// its edges, a leading space in its text and pretty-printed source
    /// breaks between the tags: one paragraph break before the quote, no
    /// empty quote lines, no space after the quote marker.
    #[test]
    fn a_quote_after_an_intro_has_no_empty_lines_or_leading_space() {
        let quoted = "Hello, this quoted sentence is long enough to wrap in a bubble.";
        for raw in [
            format!("<p>Intro then:</p><blockquote><p></p><p> {quoted}</p><p></p></blockquote>"),
            format!(
                "<p>Intro then:</p>\n<blockquote>\n<p></p>\n<p> {quoted}</p>\n<p></p>\n</blockquote>\n"
            ),
            format!(
                "<p>Intro then:</p><blockquote><p><br></p><p>{quoted}</p><p><br></p></blockquote>"
            ),
            format!("<p>Intro then:</p><blockquote>\n\n {quoted}\n\n</blockquote>"),
        ] {
            assert_eq!(
                plain_rich_text(&raw),
                format!("Intro then:\n\n> {quoted}"),
                "{raw:?}"
            );
        }
    }

    /// The exact shapes behind the 2026-11-11 WhatsApp self-chat report:
    /// "*bold*", "_italics_", "~overstrike~" and a "* " bullet list
    /// arrived as unstyled plain text, overstrike as literal "<del>" tags.
    #[test]
    fn whatsapp_self_message_styles_survive() {
        let raw = "<p><strong>bold</strong></p><p><em>italics</em></p><p><del>overstrike</del></p><ul><li>one</li><li>two</li></ul>";
        assert_eq!(
            plain_rich_text(raw),
            "*bold*\n\n_italics_\n\n~overstrike~\n\n\u{2022} one\n\u{2022} two"
        );
    }

    /// Styling must never become an injection channel: blocked elements stay
    /// dropped, unsafe URLs stay label-only, event attributes never reach the
    /// output, and the mapper never emits raw HTML of its own.
    #[test]
    fn rich_text_styles_stay_safe() {
        assert_eq!(
            plain_rich_text("<p>a</p><script>alert(1)</script><p><strong>b</strong></p>"),
            "a\n\n*b*"
        );
        assert_eq!(
            plain_rich_text("<style>* { color: red }</style><p><em>x</em></p>"),
            "_x_"
        );
        assert_eq!(
            plain_rich_text(r#"<a href="https://example.com" onclick="alert(1)">x</a>"#),
            "x (https://example.com)"
        );
        assert_eq!(
            plain_rich_text(r#"<del><a href="javascript:alert(1)">x</a></del>"#),
            "~x~"
        );
        // An unknown tag stays literal text; styles around it still apply.
        assert_eq!(
            plain_rich_text("<strong>a</strong> <foo>bar</foo>"),
            "*a* <foo>bar</foo>"
        );
    }

    /// Malformed and crossing tags degrade to literal marker characters the
    /// renderer leaves unstyled, never to panics or raw HTML.
    #[test]
    fn rich_text_malformed_tags_degrade_safely() {
        assert_eq!(plain_rich_text("<strong>bold"), "*bold");
        // Overlapping styles style by their spans: a is bold, b is bold
        // and italic, c is italic; boundary hints keep the markers parsing.
        assert_eq!(
            plain_rich_text("<b>a<i>b</b>c</i>"),
            "*a\u{200B}_b*\u{200B}c_"
        );
        assert_eq!(plain_rich_text("<strong>ok</strong> <del"), "*ok* <del");
    }

    #[test]
    fn dropped_command_channel_stops_connected_control_worker() {
        let (base_url, _, stop) = start_stub();
        let dir = tempfile::tempdir().unwrap();
        let dirs = AppDirs::under(dir.path()).as_account();
        let (events, event_rx) = std::sync::mpsc::channel();
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        let ended = Arc::new(AtomicBool::new(false));
        let ended2 = ended.clone();
        let worker = std::thread::spawn(move || {
            run(
                BeeperConfig {
                    base_url,
                    token: "fixture".into(),
                },
                dirs,
                events,
                rx,
                Waker::default(),
            );
            ended2.store(true, Ordering::Relaxed);
        });
        collect_until(&event_rx, Duration::from_secs(5), &|e| {
            matches!(e, Event::Chats(_))
        });
        drop(tx);
        let start = Instant::now();
        while !ended.load(Ordering::Relaxed) && start.elapsed() < Duration::from_secs(2) {
            std::thread::sleep(Duration::from_millis(10));
        }
        let stopped = ended.load(Ordering::Relaxed);
        stop.store(true, Ordering::Relaxed);
        if stopped {
            worker.join().unwrap();
        }
        assert!(
            stopped,
            "closed command channel must stop background control polling"
        );
    }

    #[test]
    fn history_page_rejects_explicit_other_chat_before_mapping() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base_url = format!("http://{}", listener.local_addr().unwrap());
        let worker = std::thread::spawn(move || {
            for page in [true, false] {
                let (mut stream, _) = listener.accept().unwrap();
                let mut request = [0u8; 4096];
                let _ = stream.read(&mut request);
                let body = if page {
                    r#"{"items":[{"id":"foreign","chatID":"other","text":"wrong conversation"}],"newestCursor":"bad"}"#
                } else {
                    r#"{"id":"foreign","chatID":"other","text":"wrong conversation"}"#
                };
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            }
        });
        let api = Api::new(&BeeperConfig {
            base_url,
            token: "fixture".into(),
        })
        .unwrap();
        let result = api.list_messages("requested", None, None);
        assert!(
            result.is_err(),
            "foreign history must not be mapped into requested chat"
        );
        let error = result.err().unwrap();
        assert!(!error.contains("other"));
        assert!(!error.contains("wrong conversation"));
        assert!(api.get_message("requested", "foreign").is_err());
        worker.join().unwrap();
    }

    #[test]
    fn missing_older_cursor_remains_partial_and_never_refetches_latest_as_older() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let base_url = format!("http://{}", listener.local_addr().unwrap());
        let done = Arc::new(AtomicBool::new(false));
        let done2 = done.clone();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let requests2 = requests.clone();
        let server = std::thread::spawn(move || {
            while !done2.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        // An accepted socket inherits the listener's non-blocking mode on macOS.
                        stream.set_nonblocking(false).unwrap();
                        let mut request = [0u8; 8192];
                        let n = stream.read(&mut request).unwrap();
                        let request = String::from_utf8_lossy(&request[..n]);
                        let path = request
                            .lines()
                            .next()
                            .unwrap()
                            .split_whitespace()
                            .nth(1)
                            .unwrap();
                        requests2.lock().unwrap().push(path.to_string());
                        let body = if path == "/v1/accounts" {
                            "[]"
                        } else if path == "/v1/chats"
                            || path.starts_with("/v1/chats/live-watch/messages")
                        {
                            EMPTY_PAGE
                        } else {
                            r#"{"items":[{"id":"kept","timestamp":"2026-10-28T00:00:00Z","text":"keep"}],"hasMore":true}"#
                        };
                        write!(stream,"HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(5))
                    }
                    Err(e) => panic!("fixture: {e}"),
                }
            }
        });
        let dir = tempfile::tempdir().unwrap();
        let dirs = AppDirs::under(dir.path()).as_account();
        let (event_tx, event_rx) = std::sync::mpsc::channel();
        let (cmd_tx, cmd_rx) = tokio::sync::mpsc::unbounded_channel();
        let worker = std::thread::spawn(move || {
            run(
                BeeperConfig {
                    base_url,
                    token: "fixture".into(),
                },
                dirs,
                event_tx,
                cmd_rx,
                Waker::default(),
            )
        });
        collect_until(&event_rx, Duration::from_secs(5), &|e| {
            matches!(e, Event::Chats(_))
        });
        // Keep ordinary live polling active, but on a separate conversation.
        // Reads of fixture history below must come only from explicit commands.
        cmd_tx
            .send(Command::WatchBeeperChats(vec!["live-watch".into()]))
            .unwrap();
        cmd_tx
            .send(Command::LoadChat {
                chat: "fixture".into(),
                before: None,
            })
            .unwrap();
        let events = collect_until(&event_rx, Duration::from_secs(5), &|e| {
            matches!(e, Event::Messages { older: false, .. })
        });
        assert!(
            events
                .iter()
                .any(|e| matches!(e, Event::BeeperHistoryState { error: Some(_), .. }))
        );
        assert!(
            events.iter().any(
                |e| matches!(e,Event::Messages{complete:false,messages,..} if messages.len()==1)
            )
        );
        cmd_tx
            .send(Command::FetchOlder {
                chat: "fixture".into(),
                explicit: true,
            })
            .unwrap();
        let events = collect_until(&event_rx, Duration::from_secs(5), &|e| {
            matches!(e, Event::OlderFetched { .. })
        });
        assert!(
            events
                .iter()
                .any(|e| matches!(e, Event::OlderFetched { more: true, .. }))
        );
        cmd_tx
            .send(Command::LoadChat {
                chat: "fixture".into(),
                before: Some((1, "kept".into())),
            })
            .unwrap();
        let events = collect_until(&event_rx, Duration::from_secs(5), &|e| {
            matches!(e, Event::Messages { older: true, .. })
        });
        assert!(events.iter().any(|e|matches!(e,Event::Messages{older:true,complete:false,messages,..} if messages.is_empty())));
        // Prove that a background poll really occurred during this test.
        let start = Instant::now();
        while !requests
            .lock()
            .unwrap()
            .iter()
            .any(|path: &String| path.starts_with("/v1/chats/live-watch/messages"))
        {
            assert!(start.elapsed() < Duration::from_secs(5), "no poll");
            std::thread::sleep(Duration::from_millis(20));
        }
        cmd_tx.send(Command::Shutdown).unwrap();
        worker.join().unwrap();
        done.store(true, Ordering::Relaxed);
        server.join().unwrap();
        assert_eq!(
            requests
                .lock()
                .unwrap()
                .iter()
                .filter(|p| p.starts_with("/v1/chats/fixture/messages"))
                .count(),
            1
        );
    }

    #[test]
    fn older_history_cursors_never_claim_completion_when_broken() {
        assert!(history_cursor(None, None, true).is_err());
        assert!(history_cursor(Some(""), None, true).is_err());
        assert!(history_cursor(Some("old"), Some("old"), true).is_err());
        assert_eq!(
            history_cursor(Some("older"), Some("old"), true)
                .unwrap()
                .as_deref(),
            Some("older")
        );
        assert_eq!(
            history_cursor(None, Some("old"), false).unwrap().as_deref(),
            Some("old")
        );
    }

    #[test]
    fn pasted_image_encodes_a_lossless_png_with_alpha() {
        let rgba = vec![10, 20, 30, 128];
        let path = encode_pasted_image(1, 1, &rgba).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        assert!(take_temp_upload(&path), "the file is ours to clean");
        assert!(!take_temp_upload(&path), "the claim is spent");
        std::fs::remove_file(&path).unwrap();
        assert_eq!(&bytes[..4], b"\x89PNG");
        let decoded = image::load_from_memory_with_format(&bytes, image::ImageFormat::Png)
            .unwrap()
            .to_rgba8();
        assert_eq!(decoded.get_pixel(0, 0).0, [10, 20, 30, 128]);
    }

    #[test]
    fn pasted_image_with_invalid_pixels_is_rejected() {
        let error = encode_pasted_image(2, 2, &[1, 2, 3, 255]).unwrap_err();
        assert_eq!(error, "Clipboard image data is invalid");
    }

    #[test]
    fn plain_image_send_passes_the_unsupported_gate() {
        let command = Command::SendImage {
            chat: "work".into(),
            width: 1,
            height: 1,
            rgba: vec![1, 2, 3, 255],
            view_once: false,
            caption: Some("caption".into()),
            mentions: vec![],
            quoting: None,
        };
        let command = refuse_unsupported_payload(command).expect("plain image passes");
        assert!(matches!(command, Command::SendImage { .. }));
    }

    #[test]
    fn a_pasted_image_with_mentions_passes_the_unsupported_gate() {
        let command = Command::SendImage {
            chat: "work".into(),
            width: 1,
            height: 1,
            rgba: vec![1, 2, 3, 255],
            view_once: false,
            caption: Some("hi @Ada".into()),
            mentions: vec![ada()],
            quoting: None,
        };
        let command = refuse_unsupported_payload(command).expect("mentioned image passes");
        assert!(matches!(
            command,
            Command::SendImage { mentions, .. } if mentions == vec![ada()]
        ));
    }

    #[test]
    fn quoted_image_send_passes_the_unsupported_gate() {
        let command = Command::SendImage {
            chat: "work".into(),
            width: 1,
            height: 1,
            rgba: vec![1, 2, 3, 255],
            view_once: false,
            caption: None,
            mentions: vec![],
            quoting: Some(crate::model::ReplyTarget {
                id: "source".into(),
                chat: None,
            }),
        };
        let command = refuse_unsupported_payload(command).expect("quoted image passes");
        assert!(matches!(
            command,
            Command::SendImage {
                quoting: Some(_),
                ..
            }
        ));
    }

    #[test]
    fn unsupported_image_send_retains_pixels_caption_and_reply() {
        let reply = crate::model::ReplyTarget {
            id: "source".into(),
            chat: None,
        };
        let command = Command::SendImage {
            chat: "work".into(),
            width: 1,
            height: 1,
            rgba: vec![1, 2, 3, 255],
            view_once: true,
            caption: Some("keep caption".into()),
            mentions: vec![],
            quoting: Some(reply.clone()),
        };
        let event = refuse_unsupported_payload(command).expect_err("payload not returned");
        let Event::SendRefused {
            chat,
            quoting,
            unsent: super::super::Unsent::Image { rgba, caption, .. },
            ..
        } = *event
        else {
            panic!("payload not returned")
        };
        assert_eq!(chat, "work");
        assert_eq!(quoting, Some(reply));
        assert_eq!(rgba, vec![1, 2, 3, 255]);
        assert_eq!(caption.as_deref(), Some("keep caption"));
    }

    #[test]
    fn scoped_search_filters_chat_and_half_open_day_range() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base_url = format!("http://{}", listener.local_addr().unwrap());
        let worker = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0u8; 8192];
            let n = stream.read(&mut request).unwrap();
            let request = String::from_utf8_lossy(&request[..n]);
            assert!(request.contains("chatIDs=work%2Fchat"));
            assert!(request.contains("dateAfter="));
            assert!(request.contains("dateBefore="));
            let body = r#"{"items":[{"id":"before","chatID":"work/chat","timestamp":"2026-10-27T23:59:59Z"},{"id":"start","chatID":"work/chat","timestamp":"2026-10-28T00:00:00Z"},{"id":"end","chatID":"work/chat","timestamp":"2026-10-29T00:00:00Z"},{"id":"other","chatID":"other/chat","timestamp":"2026-10-28T12:00:00Z"}],"hasMore":true}"#;
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
        });
        let api = Api::new(&BeeperConfig {
            base_url,
            token: "fixture".into(),
        })
        .unwrap();
        let events = std::sync::Mutex::new(Vec::new());
        let from = jiff::Timestamp::from_str("2026-10-28T00:00:00Z")
            .unwrap()
            .as_second();
        run_chat_search(
            &api,
            "work/chat".into(),
            "fixture".into(),
            Some(from),
            Some(from + 86400),
            &|event| events.lock().unwrap().push(event),
        );
        let events = events.into_inner().unwrap();
        assert!(events.iter().any(|e|matches!(e,Event::ChatHits{messages,truncated:true,..} if messages.len()==1 && messages[0].id=="start")));
        worker.join().unwrap();
    }

    #[test]
    fn load_until_follows_older_cursor_and_emits_target() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base_url = format!("http://{}", listener.local_addr().unwrap());
        let worker = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0u8; 4096];
            let n = stream.read(&mut request).unwrap();
            let request = String::from_utf8_lossy(&request[..n]);
            assert!(request.contains("cursor=older"));
            assert!(request.contains("direction=before"));
            let body = r#"{"items":[{"id":"target","chatID":"chat","text":"fixture","timestamp":"2026-06-19T12:00:00Z"}],"hasMore":false}"#;
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
        });
        let api = Api::new(&BeeperConfig {
            base_url,
            token: "fixture".into(),
        })
        .unwrap();
        let mut cursors = HashMap::from([(
            "chat".into(),
            ChatCursors {
                oldest: Some("older".into()),
                newest: None,
                has_more_older: true,
            },
        )]);
        let events = std::sync::Mutex::new(Vec::new());
        load_until_message(&api, &mut cursors, "chat", "target", &|event| {
            events.lock().unwrap().push(event)
        });
        assert!(events.into_inner().unwrap().iter().any(|event| matches!(event, Event::Messages { messages, older: true, .. } if messages.iter().any(|m| m.id=="target"))));
        worker.join().unwrap();
    }

    #[test]
    fn load_until_stops_on_the_page_holding_a_split_parts_bridge_message() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base_url = format!("http://{}", listener.local_addr().unwrap());
        let worker = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0u8; 4096];
            let _ = stream.read(&mut request).unwrap();
            let body = r#"{"items":[{"id":"album-1","chatID":"chat","timestamp":"2026-06-01T00:00:00Z","type":"IMAGE","attachments":[{"id":"mxc://x/a","type":"img"},{"id":"mxc://x/b","type":"img"},{"id":"mxc://x/c","type":"img"}]}],"hasMore":false}"#;
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
        });
        let api = Api::new(&BeeperConfig {
            base_url,
            token: "fixture".into(),
        })
        .unwrap();
        let mut cursors = HashMap::from([(
            "chat".into(),
            ChatCursors {
                oldest: Some("start".into()),
                newest: None,
                has_more_older: true,
            },
        )]);
        let events = std::sync::Mutex::new(Vec::new());
        load_until_message(&api, &mut cursors, "chat", "album-1#att2", &|event| {
            events.lock().unwrap().push(event)
        });
        let events = events.into_inner().unwrap();
        assert!(
            events.iter().any(|event| matches!(event, Event::Messages { messages, older: true, .. } if messages.iter().any(|m| m.id == "album-1#att2"))),
            "the page's mapped parts reach the list"
        );
        assert!(
            events
                .iter()
                .any(|event| matches!(event, Event::OlderFetched { .. })),
            "finding the part's bridge message ends the walk"
        );
        worker.join().unwrap();
    }

    #[test]
    fn load_until_reaches_a_target_more_than_fifty_pages_back() {
        const TARGET_PAGE: usize = 120;
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base_url = format!("http://{}", listener.local_addr().unwrap());
        let worker = std::thread::spawn(move || {
            for page in 0..TARGET_PAGE {
                let (mut stream, _) = listener.accept().unwrap();
                let mut request = [0u8; 4096];
                let _ = stream.read(&mut request).unwrap();
                let body = if page + 1 == TARGET_PAGE {
                    r#"{"items":[{"id":"target","chatID":"chat","text":"old","timestamp":"2026-01-02T00:00:00Z"}],"hasMore":false}"#.to_owned()
                } else {
                    format!(
                        r#"{{"items":[{{"id":"filler{page}","chatID":"chat","text":"x","timestamp":"2026-06-01T00:00:00Z"}}],"hasMore":true,"oldestCursor":"c{page}"}}"#
                    )
                };
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            }
        });
        let api = Api::new(&BeeperConfig {
            base_url,
            token: "fixture".into(),
        })
        .unwrap();
        let mut cursors = HashMap::from([(
            "chat".into(),
            ChatCursors {
                oldest: Some("start".into()),
                newest: None,
                has_more_older: true,
            },
        )]);
        let events = std::sync::Mutex::new(Vec::new());
        load_until_message(&api, &mut cursors, "chat", "target", &|event| {
            events.lock().unwrap().push(event)
        });
        let events = events.into_inner().unwrap();
        assert!(
            events.iter().any(|event| matches!(event, Event::Messages { messages, older: true, .. } if messages.iter().any(|m| m.id == "target"))),
            "the jump walks past the old 50-page stop"
        );
        let batches = events
            .iter()
            .filter(|event| matches!(event, Event::Messages { .. }))
            .count();
        assert!(
            batches <= TARGET_PAGE / SEARCH_JUMP_FLUSH_PAGES + 1,
            "{batches} Messages events for {TARGET_PAGE} pages: pages are batched"
        );
        let delivered: usize = events
            .iter()
            .map(|event| match event {
                Event::Messages { messages, .. } => messages.len(),
                _ => 0,
            })
            .sum();
        assert_eq!(delivered, TARGET_PAGE, "batching drops no messages");
        worker.join().unwrap();
    }

    #[test]
    fn load_until_reports_the_actual_stop_without_a_false_page_limit() {
        let cases = [
            (
                500,
                r#"{"error":"fixture unavailable"}"#,
                "Search result history unavailable",
            ),
            (
                200,
                r#"{"items":[],"hasMore":true,"oldestCursor":"start"}"#,
                "cursor did not advance",
            ),
            (200, r#"{"items":[],"hasMore":false}"#, "no older messages"),
        ];
        for (status, body, expected) in cases {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let base_url = format!("http://{}", listener.local_addr().unwrap());
            let worker = std::thread::spawn(move || {
                let (mut stream, _) = listener.accept().unwrap();
                let mut request = [0u8; 4096];
                let _ = stream.read(&mut request).unwrap();
                write!(stream, "HTTP/1.1 {status} Fixture\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
            });
            let api = Api::new(&BeeperConfig {
                base_url,
                token: "fixture".into(),
            })
            .unwrap();
            let mut cursors = HashMap::from([(
                "chat".into(),
                ChatCursors {
                    oldest: Some("start".into()),
                    newest: None,
                    has_more_older: true,
                },
            )]);
            let events = std::sync::Mutex::new(Vec::new());
            load_until_message(&api, &mut cursors, "chat", "target", &|event| {
                events.lock().unwrap().push(event)
            });
            let events = events.into_inner().unwrap();
            let errors: Vec<_> = events
                .iter()
                .filter_map(|event| match event {
                    Event::BeeperHistoryState {
                        error: Some(error), ..
                    } => Some(error.as_str()),
                    _ => None,
                })
                .collect();
            assert_eq!(
                errors.len(),
                1,
                "one terminal cause, not a replacement: {errors:?}"
            );
            assert!(errors[0].contains(expected), "{errors:?}");
            assert!(
                !errors[0].contains("400-page"),
                "not a page-limit failure: {errors:?}"
            );
            assert!(
                events
                    .iter()
                    .any(|event| matches!(event, Event::OlderFetched { .. }))
            );
            worker.join().unwrap();
        }
    }

    #[test]
    fn load_until_distinguishes_missing_cursor_from_exhausted_history() {
        let api = Api::new(&BeeperConfig {
            base_url: "http://127.0.0.1:1".into(),
            token: "fixture".into(),
        })
        .unwrap();
        for (has_more_older, expected) in
            [(true, "cursor unavailable"), (false, "no older messages")]
        {
            let mut cursors = HashMap::from([(
                "chat".into(),
                ChatCursors {
                    oldest: None,
                    newest: None,
                    has_more_older,
                },
            )]);
            let events = std::sync::Mutex::new(Vec::new());
            load_until_message(&api, &mut cursors, "chat", "target", &|event| {
                events.lock().unwrap().push(event)
            });
            let events = events.into_inner().unwrap();
            let errors: Vec<_> = events
                .iter()
                .filter_map(|event| match event {
                    Event::BeeperHistoryState {
                        error: Some(error), ..
                    } => Some(error.as_str()),
                    _ => None,
                })
                .collect();
            assert_eq!(errors.len(), 1);
            assert!(errors[0].contains(expected), "{errors:?}");
            assert!(!errors[0].contains("400-page"), "{errors:?}");
        }
    }

    #[test]
    fn load_until_preserves_pages_and_distinguishes_cycle_from_real_limit() {
        for (cycle, count, target_last) in [
            (false, SEARCH_JUMP_MAX_PAGES, false),
            (true, 2, false),
            (true, SEARCH_JUMP_MAX_PAGES, false),
            (true, SEARCH_JUMP_MAX_PAGES, true),
        ] {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let base_url = format!("http://{}", listener.local_addr().unwrap());
            let worker = std::thread::spawn(move || {
                for page in 0..count {
                    let (mut stream, _) = listener.accept().unwrap();
                    let mut request = [0u8; 4096];
                    let _ = stream.read(&mut request).unwrap();
                    let next = if cycle && page + 1 == count {
                        "start".into()
                    } else {
                        format!("c{page}")
                    };
                    let id = if target_last && page + 1 == count {
                        "target".into()
                    } else {
                        format!("m{page}")
                    };
                    let body = format!(
                        r#"{{"items":[{{"id":"{id}","chatID":"chat","text":"fixture","timestamp":"2026-06-01T00:00:00Z"}}],"hasMore":true,"oldestCursor":"{next}"}}"#
                    );
                    write!(
                        stream,
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    )
                    .unwrap();
                }
            });
            let api = Api::new(&BeeperConfig {
                base_url,
                token: "fixture".into(),
            })
            .unwrap();
            let mut cursors = HashMap::from([(
                "chat".into(),
                ChatCursors {
                    oldest: Some("start".into()),
                    newest: None,
                    has_more_older: true,
                },
            )]);
            let events = std::sync::Mutex::new(Vec::new());
            load_until_message(&api, &mut cursors, "chat", "target", &|event| {
                events.lock().unwrap().push(event)
            });
            let events = events.into_inner().unwrap();
            let errors: Vec<_> = events
                .iter()
                .filter_map(|event| match event {
                    Event::BeeperHistoryState {
                        error: Some(error), ..
                    } => Some(error.as_str()),
                    _ => None,
                })
                .collect();
            if target_last {
                assert!(
                    errors.is_empty(),
                    "a found target is not a failed search: {errors:?}"
                );
            } else {
                assert_eq!(errors.len(), 1);
                assert!(
                    errors[0].contains(if cycle { "repeated" } else { "400-page" }),
                    "{errors:?}"
                );
                assert!(
                    !errors[0].contains("again to continue"),
                    "opening it again continues only while the chat keeps its pages: {errors:?}"
                );
            }
            let delivered: usize = events
                .iter()
                .map(|event| match event {
                    Event::Messages { messages, .. } => messages.len(),
                    _ => 0,
                })
                .sum();
            assert_eq!(delivered, count, "no good page lost at the stop");
            assert!(
                events
                    .iter()
                    .any(|event| matches!(event, Event::OlderFetched { more: true, .. }))
            );
            worker.join().unwrap();
        }
    }

    #[test]
    fn explicit_search_more_keeps_query_and_follows_oldest_cursor() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base_url = format!("http://{}", listener.local_addr().unwrap());
        let worker = std::thread::spawn(move || {
            for second in [false, true] {
                let (mut stream, _) = listener.accept().unwrap();
                let mut request = [0u8; 4096];
                let n = stream.read(&mut request).unwrap();
                let request = String::from_utf8_lossy(&request[..n]);
                assert!(request.contains("query=fixture"));
                assert_eq!(request.contains("cursor=next"), second);
                let body = if second {
                    r#"{"items":[],"hasMore":false}"#
                } else {
                    r#"{"items":[],"hasMore":true,"oldestCursor":"next"}"#
                };
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            }
        });
        let api = Api::new(&BeeperConfig {
            base_url,
            token: "fixture".into(),
        })
        .unwrap();
        let mut cache = CachedSearch::default();
        let first = cache.next(&api, vec![("query", "fixture".into())]).unwrap();
        assert!(first.has_more);
        let result = cache.next(&api, vec![("query", "fixture".into())]).unwrap();
        assert!(!result.has_more);
        assert_eq!(cache.pages, 2);
        // Exhausted results do not issue a third request.
        assert!(
            !cache
                .next(&api, vec![("query", "fixture".into())])
                .unwrap()
                .has_more
        );
        worker.join().unwrap();
    }

    #[test]
    fn search_cache_keeps_results_and_cursor_after_a_failed_page_and_can_retry() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base_url = format!("http://{}", listener.local_addr().unwrap());
        let worker = std::thread::spawn(move || {
            for index in 0..3 {
                let (mut stream, _) = listener.accept().unwrap();
                let mut request = [0u8; 4096];
                let n = stream.read(&mut request).unwrap();
                let request = String::from_utf8_lossy(&request[..n]);
                assert!(request.contains("query=fixture"));
                assert_eq!(request.contains("cursor=next"), index > 0);
                let body = match index {
                    0 => {
                        r#"{"items":[{"id":"one","chatID":"chat","text":"fixture","timestamp":"2026-06-19T12:00:00Z"}],"hasMore":true,"oldestCursor":"next"}"#
                    }
                    1 => "invalid-json",
                    _ => {
                        r#"{"items":[{"id":"one","chatID":"chat","text":"fixture","timestamp":"2026-06-19T12:00:00Z"},{"id":"two","chatID":"chat","text":"fixture","timestamp":"2026-06-19T11:00:00Z"}],"hasMore":false}"#
                    }
                };
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            }
        });
        let api = Api::new(&BeeperConfig {
            base_url,
            token: "fixture".into(),
        })
        .unwrap();
        let params = || vec![("query", "fixture".into())];
        let mut cache = CachedSearch::default();
        assert_eq!(cache.next(&api, params()).unwrap().items.len(), 1);
        assert!(cache.next(&api, params()).is_err());
        assert_eq!(cache.pages, 1);
        assert_eq!(cache.page.as_ref().unwrap().items.len(), 1);
        assert_eq!(cache.next(&api, params()).unwrap().items.len(), 2);
        assert_eq!(cache.pages, 2);
        worker.join().unwrap();
    }

    #[test]
    fn cache_limits_and_bad_cursors_do_not_issue_another_request() {
        let api = Api::new(&BeeperConfig {
            base_url: "http://127.0.0.1:9".into(),
            token: "fixture".into(),
        })
        .unwrap();
        let page = || {
            serde_json::from_str::<Page<BeeperMessage>>(
                r#"{"items":[],"hasMore":true,"oldestCursor":"next"}"#,
            )
            .unwrap()
        };
        let params = || vec![("query", "fixture".into())];
        let mut cache = CachedSearch {
            page: Some(page()),
            pages: 50,
            seen: HashSet::new(),
        };
        assert!(cache.next(&api, params()).unwrap().has_more);
        assert_eq!(cache.pages, 50);
        cache.pages = 1;
        cache.seen.insert("next".into());
        assert!(
            cache
                .next(&api, params())
                .unwrap_err()
                .contains("did not advance")
        );
        cache.seen.clear();
        cache.page.as_mut().unwrap().oldest_cursor = None;
        assert!(
            cache
                .next(&api, params())
                .unwrap_err()
                .contains("unavailable")
        );
        assert_eq!(cache.pages, 1);
    }

    #[test]
    fn first_search_page_reports_partial_results() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base_url = format!("http://{}", listener.local_addr().unwrap());
        let worker = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0u8; 4096];
            let _ = stream.read(&mut request);
            let body = r#"{"items":[],"hasMore":true}"#;
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
        });
        let api = Api::new(&BeeperConfig {
            base_url,
            token: "fixture".into(),
        })
        .unwrap();
        let events = std::sync::Mutex::new(Vec::new());
        run_message_search(&api, "fixture".into(), &|event| {
            events.lock().unwrap().push(event)
        });
        assert!(events.into_inner().unwrap().iter().any(|event| matches!(
            event,
            Event::BeeperSearchState {
                error: None,
                truncated: true,
                ..
            }
        )));
        worker.join().unwrap();
    }

    #[test]
    fn failed_search_returns_scoped_error_not_a_silent_empty_result() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base_url = format!("http://{}", listener.local_addr().unwrap());
        let worker = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0u8; 4096];
            let _ = stream.read(&mut request);
            write!(stream,"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}").unwrap();
        });
        let api = Api::new(&BeeperConfig {
            base_url,
            token: "fixture".into(),
        })
        .unwrap();
        let events = std::sync::Mutex::new(Vec::new());
        run_message_search(&api, "fixture query".into(), &|event| {
            events.lock().unwrap().push(event)
        });
        assert!(events.into_inner().unwrap().iter().any(|event| matches!(
            event,
            Event::BeeperSearchState {
                query,
                error: Some(crate::backend::SearchStop::Failed),
                ..
            } if query == "fixture query"
        )));
        worker.join().unwrap();
    }

    #[test]
    fn every_control_worker_exit_sets_upload_stop_flag() {
        let stopped = Arc::new(AtomicBool::new(false));
        {
            let _guard = StopUploads(stopped.clone());
            assert!(!upload_stopped(Some(&stopped)));
        }
        assert!(upload_stopped(Some(&stopped)));
    }

    #[test]
    fn upload_cancelled_after_asset_response_never_submits_message() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base_url = format!("http://{}", listener.local_addr().unwrap());
        let cancel = Arc::new(AtomicBool::new(false));
        let stopped = cancel.clone();
        let worker = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0u8; 8192];
            let _ = stream.read(&mut request);
            stopped.store(true, Ordering::SeqCst);
            let body = r#"{"uploadID":"fixture-upload"}"#;
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
            drop(stream);
            listener.set_nonblocking(true).unwrap();
            std::thread::sleep(Duration::from_millis(100));
            assert!(
                listener.accept().is_err(),
                "message submission started after cancellation"
            );
        });
        let api = Api::new(&BeeperConfig {
            base_url,
            token: "fixture".into(),
        })
        .unwrap();
        let file = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(file.path(), b"fixture").unwrap();
        assert!(
            api.send_file_cancellable("chat", file.path(), true, None, Some(&cancel))
                .unwrap_err()
                .contains("stopped")
        );
        worker.join().unwrap();
    }

    fn capture_voice_send(reply: Option<&str>) -> (Result<SendAccepted, String>, String) {
        capture_typed_send(reply, Attachment::Voice(7))
    }

    fn capture_typed_send(
        reply: Option<&str>,
        kind: Attachment,
    ) -> (Result<SendAccepted, String>, String) {
        let (result, requests) = capture_typed_send_both(reply, kind);
        let last = requests
            .split("\n--NEXT--\n")
            .filter(|s| !s.is_empty())
            .last()
            .unwrap_or_default()
            .to_owned();
        (result, last)
    }

    fn capture_typed_send_both(
        reply: Option<&str>,
        kind: Attachment,
    ) -> (Result<SendAccepted, String>, String) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base_url = format!("http://{}", listener.local_addr().unwrap());
        let worker = std::thread::spawn(move || {
            let mut sent = String::new();
            for body in [
                r#"{"uploadID":"up1"}"#,
                r#"{"pendingMessageID":"p1","chatID":"chat"}"#,
            ] {
                let (mut stream, _) = listener.accept().unwrap();
                // Read until the declared body has arrived: headers and body
                // can come in separate segments.
                let mut request = Vec::new();
                let mut chunk = [0u8; 4096];
                loop {
                    let n = stream.read(&mut chunk).unwrap();
                    if n == 0 {
                        break;
                    }
                    request.extend_from_slice(&chunk[..n]);
                    let text = String::from_utf8_lossy(&request).to_string();
                    let Some((head, body)) = text.split_once("\r\n\r\n") else {
                        continue;
                    };
                    let want = head
                        .to_ascii_lowercase()
                        .split("content-length:")
                        .nth(1)
                        .and_then(|rest| rest.split_whitespace().next()?.parse().ok())
                        .unwrap_or(0usize);
                    if body.len() >= want {
                        break;
                    }
                }
                sent.push_str(&String::from_utf8_lossy(&request));
                sent.push_str("\n--NEXT--\n");
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            }
            sent
        });
        let api = Api::new(&BeeperConfig {
            base_url,
            token: "fixture".into(),
        })
        .unwrap();
        let file = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(file.path(), b"ogg").unwrap();
        let result = api.send_attachment("chat", file.path(), kind, None, reply, None);
        (result, worker.join().unwrap())
    }

    #[test]
    fn linked_typed_media_uses_native_type_and_retains_reply() {
        for (kind, expected) in [(Attachment::Gif, "gif"), (Attachment::Sticker, "sticker")] {
            let (result, request) = capture_typed_send(Some("source-message"), kind);
            assert_eq!(result.unwrap().chat, "chat");
            assert!(request.starts_with("POST /v1/chats/chat/messages "));
            let value: serde_json::Value =
                serde_json::from_str(request.split_once("\r\n\r\n").unwrap().1).unwrap();
            assert_eq!(value["attachment"]["type"], expected);
            assert_eq!(value["replyToMessageID"], "source-message");
            assert!(value.get("text").is_none());
        }
    }

    #[test]
    fn image_send_uploads_the_file_name_and_caption_without_a_type_override() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base_url = format!("http://{}", listener.local_addr().unwrap());
        let worker = std::thread::spawn(move || {
            let mut sent = String::new();
            for body in [
                r#"{"uploadID":"up1"}"#,
                r#"{"pendingMessageID":"p1","chatID":"chat"}"#,
            ] {
                let (mut stream, _) = listener.accept().unwrap();
                let mut request = Vec::new();
                let mut chunk = [0u8; 4096];
                loop {
                    let n = stream.read(&mut chunk).unwrap();
                    if n == 0 {
                        break;
                    }
                    request.extend_from_slice(&chunk[..n]);
                    let text = String::from_utf8_lossy(&request).to_string();
                    let Some((head, body)) = text.split_once("\r\n\r\n") else {
                        continue;
                    };
                    let want = head
                        .to_ascii_lowercase()
                        .split("content-length:")
                        .nth(1)
                        .and_then(|rest| rest.split_whitespace().next()?.parse().ok())
                        .unwrap_or(0usize);
                    if body.len() >= want {
                        break;
                    }
                }
                sent = String::from_utf8_lossy(&request).to_string();
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            }
            sent
        });
        let api = Api::new(&BeeperConfig {
            base_url,
            token: "fixture".into(),
        })
        .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let image = dir.path().join("harbor.png");
        std::fs::write(&image, b"jpeg").unwrap();
        let result = api
            .send_attachment(
                "chat",
                &image,
                Attachment::Auto,
                Some("a caption"),
                None,
                None,
            )
            .unwrap();
        assert_eq!(result.pending_id, "p1");
        let request = worker.join().unwrap();
        // Beeper picks the type from the uploaded file; the client sends no
        // override, and the caption is the message's text.
        assert!(request.contains(r#""fileName":"harbor.png""#), "{request}");
        assert!(!request.contains(r#""type":"#), "{request}");
        assert!(request.contains(r#""text":"a caption""#), "{request}");
    }

    fn upload_part_type(name: &str, mime: Option<&str>) -> String {
        let (_, body) = multipart_upload_body(b"bytes", name, mime);
        let text = String::from_utf8_lossy(&body).into_owned();
        let marker = format!("name=\"file\"; filename=\"{name}\"\r\nContent-Type: ");
        let start = text.find(&marker).expect("the file part") + marker.len();
        text[start..].split("\r\n").next().unwrap().to_string()
    }

    #[test]
    fn an_image_upload_part_carries_the_type_of_its_extension() {
        assert_eq!(upload_part_type("shot.png", None), "image/png");
        assert_eq!(upload_part_type("photo.jpg", None), "image/jpeg");
        assert_eq!(upload_part_type("photo.JPEG", None), "image/jpeg");
    }

    #[test]
    fn an_upload_part_keeps_an_explicit_type_and_falls_back_for_unknown_names() {
        assert_eq!(
            upload_part_type("note.ogg", Some("audio/ogg; codecs=opus")),
            "audio/ogg; codecs=opus"
        );
        assert_eq!(
            upload_part_type("noextension", None),
            "application/octet-stream"
        );
    }

    #[test]
    fn voice_send_declares_a_voice_note_with_its_duration() {
        let (result, request) = capture_voice_send(None);
        assert_eq!(result.unwrap().pending_id, "p1");
        assert!(request.contains(r#""type":"voice-note""#), "{request}");
        assert!(request.contains(r#""duration":7"#), "{request}");
        assert!(!request.contains("replyToMessageID"), "{request}");
    }

    fn multipart_field(request: &str, name: &str) -> Option<String> {
        let marker = format!("name=\"{name}\"\r\n\r\n");
        let start = request.find(&marker)? + marker.len();
        let end = request[start..].find("\r\n")?;
        Some(request[start..start + end].to_string())
    }

    #[test]
    fn recorded_voice_declares_opus_mime_on_upload_and_message() {
        let (result, requests) = capture_typed_send_both(None, Attachment::Voice(7));
        assert!(result.is_ok());
        let requests: Vec<_> = requests
            .split("\n--NEXT--\n")
            .filter(|s| !s.is_empty())
            .collect();
        assert_eq!(requests.len(), 2);
        let upload_mime = multipart_field(requests[0], "mimeType");
        let send: serde_json::Value =
            serde_json::from_str(requests[1].split_once("\r\n\r\n").unwrap().1).unwrap();
        assert_eq!(upload_mime.as_deref(), Some("audio/ogg; codecs=opus"));
        assert_eq!(send["attachment"]["mimeType"], "audio/ogg; codecs=opus");
        assert_eq!(send["attachment"]["type"], "voice-note");
        assert_eq!(send["attachment"]["duration"], 7);
    }

    #[test]
    fn ordinary_audio_upload_keeps_auto_detected_mime() {
        let (result, requests) = capture_typed_send_both(None, Attachment::Auto);
        assert!(result.is_ok());
        for request in requests.split("\n--NEXT--\n").filter(|s| !s.is_empty()) {
            if request.contains("name=\"fileName\"") {
                assert!(multipart_field(request, "mimeType").is_none());
                continue;
            }
            let body: serde_json::Value =
                serde_json::from_str(request.split_once("\r\n\r\n").unwrap().1).unwrap();
            assert!(body.get("mimeType").is_none());
            assert!(
                body.get("attachment")
                    .is_none_or(|a| a.get("mimeType").is_none() && a.get("type").is_none())
            );
        }
    }

    #[test]
    fn voice_reply_carries_the_quoted_message_id() {
        let (result, request) = capture_voice_send(Some("msg-42"));
        assert!(result.is_ok());
        assert!(
            request.contains(r#""replyToMessageID":"msg-42""#),
            "{request}"
        );
    }

    #[test]
    fn a_partial_upload_does_not_requote_the_unsent_suffix() {
        let quote = Some(crate::model::ReplyTarget {
            id: "source".into(),
            chat: None,
        });
        assert_eq!(first_unsent(&quote, 0), quote);
        assert_eq!(first_unsent(&quote, 1), None);
        assert_eq!(first_unsent(&None::<crate::model::ReplyTarget>, 0), None);
    }

    #[test]
    fn a_quoted_attachment_carries_the_file_and_the_reply_together() {
        let (result, request) = capture_typed_send(Some("msg-42"), Attachment::Document);
        assert!(result.is_ok());
        let value: serde_json::Value =
            serde_json::from_str(request.split_once("\r\n\r\n").unwrap().1).unwrap();
        assert_eq!(value["attachment"]["type"], "file");
        assert_eq!(value["attachment"]["uploadID"], "up1");
        assert_eq!(value["replyToMessageID"], "msg-42");
    }

    #[test]
    fn only_a_sent_recording_is_deleted() {
        let dir = tempfile::tempdir().unwrap();
        let recording = dir.path().join("voice-note-1.ogg");
        let document = dir.path().join("report.pdf");
        std::fs::write(&recording, b"ogg").unwrap();
        std::fs::write(&document, b"pdf").unwrap();
        discard_sent_recording(false, &document);
        assert!(document.exists());
        discard_sent_recording(true, &recording);
        assert!(!recording.exists());
    }

    #[test]
    fn failed_voice_upload_keeps_the_recording() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base_url = format!("http://{}", listener.local_addr().unwrap());
        let worker = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0u8; 8192];
            let _ = stream.read(&mut request);
            write!(
                stream,
                "HTTP/1.1 500 Error\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            )
            .unwrap();
        });
        let api = Api::new(&BeeperConfig {
            base_url,
            token: "fixture".into(),
        })
        .unwrap();
        let file = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(file.path(), b"ogg").unwrap();
        assert!(
            api.send_attachment("chat", file.path(), Attachment::Voice(3), None, None, None)
                .is_err()
        );
        assert!(file.path().exists());
        worker.join().unwrap();
    }

    #[test]
    fn attachment_reader_bounds_bytes_after_open() {
        let file = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(file.path(), b"12345").unwrap();
        assert!(
            read_attachment_bounded(file.path(), 4)
                .unwrap_err()
                .contains("limit")
        );
        assert_eq!(read_attachment_bounded(file.path(), 5).unwrap(), b"12345");
    }

    #[test]
    fn failed_account_refresh_is_not_masked_by_successful_chat_refresh() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base_url = format!("http://{}", listener.local_addr().unwrap());
        let worker = std::thread::spawn(move || {
            for (status, body) in [(503, "{}"), (200, r#"{"items":[],"hasMore":false}"#)] {
                let (mut stream, _) = listener.accept().unwrap();
                let mut request = [0u8; 4096];
                let _ = stream.read(&mut request);
                write!(stream,"HTTP/1.1 {status} Status\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
            }
        });
        let api = Api::new(&BeeperConfig {
            base_url,
            token: "fixture".into(),
        })
        .unwrap();
        let mut accounts: Vec<BeeperAccount> = serde_json::from_str(ACCOUNTS_JSON).unwrap();
        let old = accounts.len();
        let events = std::sync::Mutex::new(Vec::new());
        refresh_inventory(&api, &mut accounts, &|event| {
            events.lock().unwrap().push(event)
        });
        assert_eq!(accounts.len(), old);
        let events = events.into_inner().unwrap();
        assert!(events.iter().any(|e| matches!(e, Event::Chats(_))));
        assert!(events.iter().any(|e|matches!(e,Event::Link(LinkStatus::Disconnected{reason}) if reason.contains("account inventory"))));
        assert!(
            !events
                .iter()
                .any(|e| matches!(e, Event::Link(LinkStatus::Connected)))
        );
        worker.join().unwrap();
    }

    #[test]
    fn pending_lookup_accepts_final_id_but_not_foreign_or_unconfirmed_messages() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base_url = format!("http://{}", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            for (chat, sender, status) in [
                ("chat", true, Some("SUCCESS")),
                ("foreign", true, Some("SUCCESS")),
                ("chat", false, Some("SUCCESS")),
                ("chat", true, Some("PENDING")),
                ("chat", true, None),
            ] {
                let (mut stream, _) = listener.accept().unwrap();
                let mut request = [0u8; 4096];
                let length = stream.read(&mut request).unwrap();
                assert!(
                    String::from_utf8_lossy(&request[..length])
                        .starts_with("GET /v1/chats/chat/messages/pending-fixture ")
                );
                let mut body = serde_json::json!({"id":"final-fixture", "chatID":chat,
                    "accountID":"work", "isSender":sender});
                if let Some(status) = status {
                    body["sendStatus"] = serde_json::json!({"status":status});
                }
                let body = body.to_string();
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            }
        });
        let api = Api::new(&BeeperConfig {
            base_url,
            token: "fixture".into(),
        })
        .unwrap();
        // A resolved final id with no sendStatus (last case) ends polling
        // quietly: no confirmation event and no "check history" toast.
        for (success, toast) in [
            (true, false),
            (false, true),
            (false, true),
            (false, true),
            (false, false),
        ] {
            let events = Mutex::new(Vec::new());
            assert!(!poll_pending_send(
                &api,
                &"chat".into(),
                "pending-fixture",
                Duration::from_secs(61),
                &|event| events.lock().unwrap().push(event)
            ));
            let events = events.into_inner().unwrap();
            assert_eq!(events.iter().any(|event| matches!(event, Event::BeeperSendConfirmed { account, chat, .. } if account == "work" && chat == "chat")), success);
            assert_eq!(
                events.iter().any(
                    |event| matches!(event, Event::Info(text) if text.contains("check history before retrying"))
                ),
                toast
            );
        }
        server.join().unwrap();
    }

    #[test]
    fn resolved_final_id_without_send_status_stops_polling_without_a_toast() {
        for (status, expect_done) in [(None, true), (Some("PENDING"), false)] {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let base_url = format!("http://{}", listener.local_addr().unwrap());
            let worker = std::thread::spawn(move || {
                let (mut stream, _) = listener.accept().unwrap();
                let mut request = [0u8; 4096];
                let _ = stream.read(&mut request);
                let mut body = serde_json::json!({"id":"final-event","chatID":"chat","accountID":"wa","isSender":true});
                if let Some(status) = status {
                    body["sendStatus"] = serde_json::json!({"status":status});
                }
                let body = body.to_string();
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            });
            let api = Api::new(&BeeperConfig {
                base_url,
                token: "fixture".into(),
            })
            .unwrap();
            let events = Mutex::new(Vec::new());
            let keep = poll_pending_send(
                &api,
                &"chat".into(),
                "pending-id",
                Duration::from_secs(61),
                &|e| events.lock().unwrap().push(e),
            );
            let events = events.into_inner().unwrap();
            assert!(!keep, "past the deadline polling always ends");
            let toasted = events
                .iter()
                .any(|e| matches!(e, Event::Info(text) if text.contains("60 seconds")));
            assert_eq!(toasted, !expect_done);
            assert!(
                !events
                    .iter()
                    .any(|e| matches!(e, Event::BeeperSendConfirmed { .. }))
            );
            worker.join().unwrap();
        }
    }

    #[test]
    fn still_pending_confirmation_at_deadline_warns_without_claiming_failure() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base_url = format!("http://{}", listener.local_addr().unwrap());
        let worker = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0u8; 4096];
            let _ = stream.read(&mut request);
            let body =
                r#"{"id":"pending-fixture","isSender":true,"sendStatus":{"status":"PENDING"}}"#;
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
        });
        let api = Api::new(&BeeperConfig {
            base_url,
            token: "fixture".into(),
        })
        .unwrap();
        let events = std::sync::Mutex::new(Vec::new());
        assert!(!poll_pending_send(
            &api,
            &"fixture-chat".into(),
            "pending-fixture",
            Duration::from_secs(61),
            &|event| events.lock().unwrap().push(event)
        ));
        assert!(events.into_inner().unwrap().iter().any(|event|matches!(event,Event::Info(text) if text.contains("check history before retrying"))));
        worker.join().unwrap();
    }

    #[test]
    fn invalid_live_cursor_keeps_last_good_cursor_and_reports_gap() {
        for next in [None, Some("seed")] {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let base_url = format!("http://{}", listener.local_addr().unwrap());
            let worker = std::thread::spawn(move || {
                // Permit a second request so a bad implementation fails assertions,
                // rather than waiting on a connection that will never be served.
                listener.set_nonblocking(true).unwrap();
                let until = Instant::now() + Duration::from_millis(250);
                while Instant::now() < until {
                    if let Ok((mut stream, _)) = listener.accept() {
                        // An accepted socket inherits the listener's non-blocking mode on macOS.
                        stream.set_nonblocking(false).unwrap();
                        let mut request = [0u8; 4096];
                        let _ = stream.read(&mut request);
                        let body=serde_json::json!({"items":[{"id":"arrived","text":"fixture","isSender":false}],"hasMore":true,"newestCursor":next}).to_string();
                        write!(stream,"HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
                    } else {
                        std::thread::sleep(Duration::from_millis(1));
                    }
                }
            });
            let api = Api::new(&BeeperConfig {
                base_url,
                token: "fixture".into(),
            })
            .unwrap();
            let chat = "fixture-chat".to_string();
            let mut cursors = HashMap::new();
            cursors.insert(
                chat.clone(),
                ChatCursors {
                    oldest: None,
                    newest: Some("seed".into()),
                    has_more_older: false,
                },
            );
            let events = std::sync::Mutex::new(Vec::new());
            poll_newer(&api, &chat, &mut cursors, &mut HashSet::new(), &|event| {
                events.lock().unwrap().push(event)
            });
            assert_eq!(cursors[&chat].newest.as_deref(), Some("seed"));
            let events = events.into_inner().unwrap();
            assert!(events.iter().any(|event|matches!(event,Event::Messages{messages,..} if messages.iter().any(|m|m.id=="arrived"))));
            assert!(matches!(
                events.last(),
                Some(Event::BeeperLiveState {
                    error: Some(LiveTrouble::Behind),
                    ..
                })
            ));
            worker.join().unwrap();
        }
    }

    #[test]
    fn live_poll_yields_after_32_advancing_pages() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base_url = format!("http://{}", listener.local_addr().unwrap());
        let worker = std::thread::spawn(move || {
            for index in 0..32 {
                let (mut stream, _) = listener.accept().unwrap();
                let mut request = [0u8; 4096];
                let _ = stream.read(&mut request);
                let body =
                    format!(r#"{{"items":[],"hasMore":true,"newestCursor":"next-{index}"}}"#);
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            }
        });
        let api = Api::new(&BeeperConfig {
            base_url,
            token: "fixture".into(),
        })
        .unwrap();
        let chat = "fixture-chat".to_string();
        let mut cursors = HashMap::new();
        cursors.insert(
            chat.clone(),
            ChatCursors {
                oldest: None,
                newest: Some("seed".into()),
                has_more_older: false,
            },
        );
        let events = std::sync::Mutex::new(Vec::new());
        poll_newer(&api, &chat, &mut cursors, &mut HashSet::new(), &|event| {
            events.lock().unwrap().push(event)
        });
        assert_eq!(cursors[&chat].newest.as_deref(), Some("next-31"));
        assert!(matches!(
            events.into_inner().unwrap().last(),
            Some(Event::BeeperLiveState {
                error: Some(LiveTrouble::CatchingUp),
                ..
            })
        ));
        worker.join().unwrap();
    }

    #[test]
    fn background_history_failure_is_visible_and_recovery_clears_it() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base_url = format!("http://{}", listener.local_addr().unwrap());
        let worker = std::thread::spawn(move || {
            for status in [503, 200] {
                let (mut stream, _) = listener.accept().unwrap();
                let mut request = [0u8; 4096];
                let _ = stream.read(&mut request);
                let body = r#"{"items":[],"hasMore":false}"#;
                write!(stream,"HTTP/1.1 {status} Status\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
            }
        });
        let api = Api::new(&BeeperConfig {
            base_url,
            token: "fixture".into(),
        })
        .unwrap();
        let mut cursors = HashMap::new();
        let events = std::sync::Mutex::new(Vec::new());
        let emit = |event| events.lock().unwrap().push(event);
        poll_newer(
            &api,
            &"fixture-chat".into(),
            &mut cursors,
            &mut HashSet::new(),
            &emit,
        );
        poll_newer(
            &api,
            &"fixture-chat".into(),
            &mut cursors,
            &mut HashSet::new(),
            &emit,
        );
        let events = events.into_inner().unwrap();
        assert!(
            matches!(&events[0],Event::BeeperLiveState{chat,error:Some(_)} if chat=="fixture-chat")
        );
        assert!(
            matches!(&events[1],Event::BeeperLiveState{chat,error:None} if chat=="fixture-chat")
        );
        worker.join().unwrap();
    }

    /// What a live message is announced as, with the first account's id and
    /// the id this chat knows us by both different from the account's own.
    fn announced(change: serde_json::Value) -> Message {
        let api = Api::new(&BeeperConfig {
            base_url: "http://127.0.0.1:1".into(),
            token: "fixture".into(),
        })
        .unwrap();
        let ids = [("first", "@me-first:local"), ("acc", "@me:local")];
        api.own_ids
            .lock()
            .unwrap()
            .extend(ids.map(|(a, b)| (a.into(), b.into())));
        let here = ("acc".to_owned(), "group".to_owned());
        api.chat_self_ids
            .lock()
            .unwrap()
            .insert(here, vec!["@me-here:local".into()]);
        let mut earlier = feed_entry("mine", "group", "earlier");
        earlier["isSender"] = true.into();
        let mut entry = feed_entry("m1", "group", "hello");
        entry
            .as_object_mut()
            .unwrap()
            .extend(change.as_object().unwrap().clone());
        let events = std::sync::Mutex::new(Vec::new());
        let emit = |event| events.lock().unwrap().push(event);
        let (chat, mut applied) = ("group".to_owned(), HashSet::new());
        let entries = vec![earlier, feed_entry("theirs", "group", "earlier"), entry];
        assert!(apply_feed_messages(
            &api,
            &chat,
            entries,
            true,
            &mut applied,
            &emit
        ));
        let events = events.into_inner().unwrap();
        for event in &events {
            // The conversation shows what the network sent.
            if let Event::Messages { messages, .. } = event {
                assert!(messages.iter().all(|m| m.mentions.is_empty()));
            }
        }
        let mut incoming = events.into_iter().filter_map(|event| match event {
            Event::Incoming { message, .. } if message.id == "m1" => Some(*message),
            _ => None,
        });
        incoming.next().expect("the message is announced")
    }

    #[test]
    fn an_announced_message_tells_whether_it_is_for_us() {
        let mentions = |ids: serde_json::Value| {
            let message = announced(serde_json::json!({ "mentions": ids }));
            message
                .mentions
                .into_iter()
                .map(|m| m.id)
                .collect::<Vec<_>>()
        };
        assert_eq!(mentions(serde_json::json!(["@me:local"])), ["@me:local"]);
        assert_eq!(
            mentions(serde_json::json!(["@grace:local", "@me-here:local"])),
            ["@me:local"],
            "the chat's own name for us"
        );
        let everyone = [crate::mentions::ALL_ID];
        assert_eq!(mentions(serde_json::json!(["@room"])), everyone);
        for nobody in [
            serde_json::json!(["@grace:local", "@me-first:local"]),
            serde_json::json!(null),
            serde_json::json!("not a list"),
        ] {
            assert!(mentions(nobody).is_empty());
        }

        let answered = |id: &str| {
            let message = announced(serde_json::json!({ "linkedMessageID": id }));
            message.quoted.expect("a reply").sender
        };
        assert_eq!(answered("mine"), "@me:local");
        assert_eq!(answered("theirs"), "");
        assert_eq!(answered("not-found"), "", "nobody answers here");
    }

    fn feed_entry(id: &str, chat: &str, text: &str) -> serde_json::Value {
        serde_json::json!({
            "id": id,
            "chatID": chat,
            "accountID": "acc",
            "senderID": "@bob:beeper.local",
            "senderName": "Bob",
            "sortKey": "01",
            "timestamp": "2026-11-29T11:00:00.000Z",
            "text": text,
            "type": "TEXT",
            "isSender": false
        })
    }

    #[test]
    fn a_feed_upsert_applies_a_hydrated_message_without_http() {
        // No server at all on this port: every event seen here came from the
        // payload, not from a poll.
        let api = Api::new(&BeeperConfig {
            base_url: "http://127.0.0.1:1".into(),
            token: "fixture".into(),
        })
        .unwrap();
        let chat: ChatId = "feed-chat".into();
        let entries = vec![feed_entry("m1", "feed-chat", "hello")];
        let events = std::sync::Mutex::new(Vec::new());
        let emit = |event| events.lock().unwrap().push(event);
        let mut applied = HashSet::new();
        assert!(apply_feed_messages(
            &api,
            &chat,
            entries,
            true,
            &mut applied,
            &emit
        ));
        assert!(applied.contains("m1"));
        let events = events.into_inner().unwrap();
        assert!(events.iter().any(|e| matches!(
            e,
            Event::Messages { chat: c, messages, .. }
                if c == "feed-chat" && messages.iter().any(|m| m.id == "m1")
        )));
        assert!(events.iter().any(|e| matches!(
            e,
            Event::ChatPreview { chat: c, .. } if c == "feed-chat"
        )));
        assert!(events.iter().any(|e| matches!(
            e,
            Event::Incoming { message, .. } if message.id == "m1"
        )));
    }

    #[test]
    fn a_feed_upsert_for_an_unwatched_chat_updates_the_row_and_announces_it() {
        let api = Api::new(&BeeperConfig {
            base_url: "http://127.0.0.1:1".into(),
            token: "fixture".into(),
        })
        .unwrap();
        let chat: ChatId = "feed-chat".into();
        let mut new = feed_entry("m1", "feed-chat", "hello");
        new["timestamp"] = jiff::Timestamp::now().to_string().into();
        // Somebody reacted to an old message: that is no news.
        let entries = vec![feed_entry("old", "feed-chat", "long ago"), new];
        let events = std::sync::Mutex::new(Vec::new());
        let emit = |event| events.lock().unwrap().push(event);
        let mut applied = HashSet::new();
        assert!(apply_feed_messages(
            &api,
            &chat,
            entries,
            false,
            &mut applied,
            &emit
        ));
        assert_eq!(applied, HashSet::from(["m1".to_owned()]));
        let events = events.into_inner().unwrap();
        assert!(events.iter().any(|e| matches!(
            e,
            Event::ChatPreview { chat: c, .. } if c == "feed-chat"
        )));
        // The conversation is read when the chat opens.
        assert!(!events.iter().any(|e| matches!(e, Event::Messages { .. })));
        let announced = events.iter().filter_map(|e| match e {
            Event::Incoming { message, .. } => Some(message.id.as_str()),
            _ => None,
        });
        assert_eq!(announced.collect::<Vec<_>>(), ["m1"]);
    }

    #[test]
    fn an_unusable_feed_payload_falls_back_to_polling() {
        let api = Api::new(&BeeperConfig {
            base_url: "http://127.0.0.1:1".into(),
            token: "fixture".into(),
        })
        .unwrap();
        let chat: ChatId = "feed-chat".into();
        let events = std::sync::Mutex::new(Vec::new());
        let emit = |event| events.lock().unwrap().push(event);
        let mut applied = HashSet::new();
        // An ids-only event carries nothing to apply.
        assert!(!apply_feed_messages(
            &api,
            &chat,
            Vec::new(),
            true,
            &mut applied,
            &emit
        ));
        // An entry that is not a message payload.
        assert!(!apply_feed_messages(
            &api,
            &chat,
            vec![serde_json::json!({"unexpected": true})],
            true,
            &mut applied,
            &emit,
        ));
        // A payload routed to another chat is never written into this one.
        assert!(!apply_feed_messages(
            &api,
            &chat,
            vec![feed_entry("m9", "other-chat", "stray")],
            true,
            &mut applied,
            &emit,
        ));
        assert!(events.lock().unwrap().is_empty());
    }

    #[test]
    fn an_id_only_feed_entry_falls_back_to_polling() {
        let api = Api::new(&BeeperConfig {
            base_url: "http://127.0.0.1:1".into(),
            token: "fixture".into(),
        })
        .unwrap();
        let chat: ChatId = "feed-chat".into();
        let events = std::sync::Mutex::new(Vec::new());
        let emit = |event| events.lock().unwrap().push(event);
        let mut applied = HashSet::new();
        // An id-only stub still decodes: every field but id has a serde
        // default. Mapping it would upsert an empty message over the loaded
        // one, erasing text, media and sender, so it must fall back instead.
        assert!(!apply_feed_messages(
            &api,
            &chat,
            vec![serde_json::json!({"id": "m1"})],
            true,
            &mut applied,
            &emit
        ));
        assert!(applied.is_empty());
        assert!(events.lock().unwrap().is_empty());
    }

    #[test]
    fn a_reaction_patch_feed_entry_falls_back_to_polling() {
        let api = Api::new(&BeeperConfig {
            base_url: "http://127.0.0.1:1".into(),
            token: "fixture".into(),
        })
        .unwrap();
        let chat: ChatId = "feed-chat".into();
        let events = std::sync::Mutex::new(Vec::new());
        let emit = |event| events.lock().unwrap().push(event);
        let mut applied = HashSet::new();
        // A reactions patch is an id plus the reactions alone. It decodes
        // to an empty message, which the upsert-by-id merge would write
        // over the loaded one; the ordinary poll returns the full row.
        assert!(!apply_feed_messages(
            &api,
            &chat,
            vec![serde_json::json!({
                "id": "m1",
                "reactions": [{"participantID": "@bob:beeper.local", "reactionKey": "thumbsup"}]
            })],
            true,
            &mut applied,
            &emit
        ));
        assert!(applied.is_empty());
        assert!(events.lock().unwrap().is_empty());
    }

    #[test]
    fn an_id_only_delete_tombstone_still_applies() {
        let api = Api::new(&BeeperConfig {
            base_url: "http://127.0.0.1:1".into(),
            token: "fixture".into(),
        })
        .unwrap();
        let chat: ChatId = "feed-chat".into();
        let events = std::sync::Mutex::new(Vec::new());
        let emit = |event| events.lock().unwrap().push(event);
        let mut applied = HashSet::new();
        // A tombstone needs the id alone; the hydration gate must not
        // reject it.
        assert!(apply_feed_messages(
            &api,
            &chat,
            vec![serde_json::json!({"id": "m1", "isDeleted": true})],
            true,
            &mut applied,
            &emit
        ));
        let events = events.into_inner().unwrap();
        assert!(events.iter().any(|e| matches!(
            e,
            Event::MessageDeleted { chat: c, id } if c == "feed-chat" && id == "m1"
        )));
        assert!(!events.iter().any(|e| matches!(e, Event::Messages { .. })));
        assert!(!events.iter().any(|e| matches!(e, Event::Incoming { .. })));
        assert!(
            !events
                .iter()
                .any(|e| matches!(e, Event::ChatPreview { .. }))
        );
    }

    #[test]
    fn a_feed_entry_without_is_sender_falls_back_to_polling() {
        let api = Api::new(&BeeperConfig {
            base_url: "http://127.0.0.1:1".into(),
            token: "fixture".into(),
        })
        .unwrap();
        let chat: ChatId = "feed-chat".into();
        let events = std::sync::Mutex::new(Vec::new());
        let emit = |event| events.lock().unwrap().push(event);
        let mut applied = HashSet::new();
        // A partial own-message upsert can omit isSender; mapping it would
        // flip an outgoing message to incoming and could wrongly notify.
        let mut missing = feed_entry("m1", "feed-chat", "hello");
        missing.as_object_mut().unwrap().remove("isSender");
        assert!(!apply_feed_messages(
            &api,
            &chat,
            vec![missing],
            true,
            &mut applied,
            &emit
        ));
        // A non-boolean isSender is no better.
        let mut wrong_type = feed_entry("m2", "feed-chat", "hello");
        wrong_type["isSender"] = serde_json::json!("false");
        assert!(!apply_feed_messages(
            &api,
            &chat,
            vec![wrong_type],
            true,
            &mut applied,
            &emit
        ));
        assert!(applied.is_empty());
        assert!(events.lock().unwrap().is_empty());
    }

    #[test]
    fn a_feed_entry_with_an_unparseable_timestamp_falls_back_to_polling() {
        let api = Api::new(&BeeperConfig {
            base_url: "http://127.0.0.1:1".into(),
            token: "fixture".into(),
        })
        .unwrap();
        let chat: ChatId = "feed-chat".into();
        let events = std::sync::Mutex::new(Vec::new());
        let emit = |event| events.lock().unwrap().push(event);
        let mut applied = HashSet::new();
        // A timestamp that does not parse would sort the message at 0,
        // ahead of the whole transcript.
        let mut entry = feed_entry("m1", "feed-chat", "hello");
        entry["timestamp"] = serde_json::json!("not-a-time");
        assert!(!apply_feed_messages(
            &api,
            &chat,
            vec![entry],
            true,
            &mut applied,
            &emit
        ));
        assert!(applied.is_empty());
        assert!(events.lock().unwrap().is_empty());
    }

    #[test]
    fn a_feed_upsert_marks_deleted_messages() {
        let api = Api::new(&BeeperConfig {
            base_url: "http://127.0.0.1:1".into(),
            token: "fixture".into(),
        })
        .unwrap();
        let chat: ChatId = "feed-chat".into();
        let mut entry = feed_entry("m2", "feed-chat", "gone");
        entry["isDeleted"] = serde_json::json!(true);
        let events = std::sync::Mutex::new(Vec::new());
        let emit = |event| events.lock().unwrap().push(event);
        let mut applied = HashSet::new();
        assert!(apply_feed_messages(
            &api,
            &chat,
            vec![entry],
            true,
            &mut applied,
            &emit
        ));
        let events = events.into_inner().unwrap();
        assert!(events.iter().any(|e| matches!(
            e,
            Event::MessageDeleted { chat: c, id } if c == "feed-chat" && id == "m2"
        )));
        assert!(!events.iter().any(|e| matches!(e, Event::Messages { .. })));
        assert!(!events.iter().any(|e| matches!(e, Event::Incoming { .. })));
    }

    #[test]
    fn the_poll_does_not_notify_again_for_messages_the_feed_already_showed() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base_url = format!("http://{}", listener.local_addr().unwrap());
        let worker = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0u8; 4096];
            let _ = stream.read(&mut request);
            let body = r#"{"items":[
              {"id":"m1","chatID":"feed-chat","accountID":"acc","senderID":"@bob:beeper.local","senderName":"Bob","sortKey":"01","timestamp":"2026-11-29T11:00:00.000Z","text":"hello","type":"TEXT","isSender":false},
              {"id":"m2","chatID":"feed-chat","accountID":"acc","senderID":"@bob:beeper.local","senderName":"Bob","sortKey":"02","timestamp":"2026-11-29T11:00:01.000Z","text":"again","type":"TEXT","isSender":false}
            ],"hasMore":false,"newestCursor":"c1"}"#;
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
        });
        let api = Api::new(&BeeperConfig {
            base_url,
            token: "fixture".into(),
        })
        .unwrap();
        let chat: ChatId = "feed-chat".into();
        let mut cursors = HashMap::new();
        let mut feed_applied = HashSet::from(["m1".to_string()]);
        let events = std::sync::Mutex::new(Vec::new());
        let emit = |event| events.lock().unwrap().push(event);
        assert!(!poll_newer(
            &api,
            &chat,
            &mut cursors,
            &mut feed_applied,
            &emit
        ));
        worker.join().unwrap();
        let events = events.into_inner().unwrap();
        // Both messages still merge into the conversation and the row...
        assert!(events.iter().any(|e| matches!(
            e,
            Event::Messages { messages, .. } if messages.iter().any(|m| m.id == "m1")
        )));
        // ...the message the feed already showed is not notified again...
        assert!(!events.iter().any(|e| matches!(
            e,
            Event::Incoming { message, .. } if message.id == "m1"
        )));
        // ...while the one only the poll saw notifies and is remembered.
        assert!(events.iter().any(|e| matches!(
            e,
            Event::Incoming { message, .. } if message.id == "m2"
        )));
        assert!(feed_applied.contains("m2"));
    }

    #[test]
    fn the_feed_does_not_notify_again_for_messages_the_poll_already_showed() {
        let api = Api::new(&BeeperConfig {
            base_url: "http://127.0.0.1:1".into(),
            token: "fixture".into(),
        })
        .unwrap();
        let chat: ChatId = "feed-chat".into();
        let entries = vec![feed_entry("m1", "feed-chat", "hello")];
        let events = std::sync::Mutex::new(Vec::new());
        let emit = |event| events.lock().unwrap().push(event);
        // The poll delivered and notified this message just before the
        // hydrated event arrived.
        let mut applied = HashSet::from(["m1".to_string()]);
        assert!(apply_feed_messages(
            &api,
            &chat,
            entries,
            true,
            &mut applied,
            &emit
        ));
        let events = events.into_inner().unwrap();
        // The conversation and row still update at once...
        assert!(events.iter().any(|e| matches!(
            e,
            Event::Messages { messages, .. } if messages.iter().any(|m| m.id == "m1")
        )));
        // ...but the notification is not repeated.
        assert!(!events.iter().any(|e| matches!(e, Event::Incoming { .. })));
    }

    #[test]
    fn startup_outage_recovers_without_losing_or_replaying_queued_text() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let base_url = format!("http://{}", listener.local_addr().unwrap());
        let healthy = Arc::new(AtomicBool::new(false));
        let stop = Arc::new(AtomicBool::new(false));
        let requests: Requests = Arc::new(Mutex::new(Vec::new()));
        let (h, done, log) = (healthy.clone(), stop.clone(), requests.clone());
        let server = std::thread::spawn(move || {
            while !done.load(Ordering::Relaxed) {
                if let Ok((mut stream, _)) = listener.accept() {
                    // An accepted socket inherits the listener's non-blocking mode on macOS.
                    stream.set_nonblocking(false).unwrap();
                    stream
                        .set_read_timeout(Some(Duration::from_secs(1)))
                        .unwrap();
                    let mut bytes = [0u8; 8192];
                    let n = stream.read(&mut bytes).unwrap_or(0);
                    let request = String::from_utf8_lossy(&bytes[..n]);
                    let mut parts = request.split_whitespace();
                    let method = parts.next().unwrap_or("").to_owned();
                    let path = parts.next().unwrap_or("").to_owned();
                    log.lock()
                        .unwrap()
                        .push((method, path.clone(), String::new()));
                    let ok = h.load(Ordering::Relaxed);
                    let body = if !ok {
                        "{}".to_string()
                    } else if path == "/v1/accounts" {
                        ACCOUNTS_JSON.to_string()
                    } else if path.contains("/messages") {
                        HISTORY_JSON.replace("!fam:beeper.local", "exact-work")
                    } else {
                        CHATS_JSON.to_string()
                    };
                    let status = if ok { "200 OK" } else { "503 Unavailable" };
                    let _ = write!(
                        stream,
                        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                } else {
                    std::thread::sleep(Duration::from_millis(10));
                }
            }
        });
        let root = tempfile::tempdir().unwrap();
        let dirs = AppDirs::under(root.path()).as_account();
        let (events, event_rx) = std::sync::mpsc::channel();
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        let worker = std::thread::spawn(move || {
            run(
                BeeperConfig {
                    base_url,
                    token: "fixture".into(),
                },
                dirs,
                events,
                rx,
                Waker::default(),
            )
        });
        // A start says "connecting" for a while before it tells of an outage.
        let told_by = START_PATIENCE + Duration::from_secs(5);
        let disconnected = collect_until(&event_rx, told_by, &|e| {
            matches!(e, Event::Link(LinkStatus::Disconnected { .. }))
        });
        tx.send(Command::SendText {
            draft: None,
            chat: "exact-work".into(),
            text: "retain this".into(),
            quoting: None,
            mentions: vec![],
        })
        .unwrap();
        let refused = collect_until(&event_rx, Duration::from_secs(2), &|e| {
            matches!(e, Event::BeeperSendUncertain { .. })
        });
        tx.send(Command::EditText {
            chat: "exact-work".into(),
            id: "edit-source".into(),
            text: "retain edit".into(),
            mentions: vec![],
        })
        .unwrap();
        let edit = collect_until(&event_rx, Duration::from_secs(2), &|e| {
            matches!(e, Event::BeeperEditUncertain { .. })
        });
        tx.send(Command::SendFiles {
            chat: "exact-work".into(),
            paths: vec![std::path::PathBuf::from("fixture-kept.txt")],
            documents: true,
            view_once: false,
            caption: Some("retain caption".into()),
            mentions: vec![],
            quoting: None,
        })
        .unwrap();
        let files = collect_until(&event_rx, Duration::from_secs(2), &|e| {
            matches!(e, Event::BeeperFilesUncertain { .. })
        });
        tx.send(Command::SendQuickReply {
            chat: "exact-work".into(),
            text: "quick reply never replaces draft".into(),
            quoting: "original".to_owned().into(),
        })
        .unwrap();
        let quick = collect_until(&event_rx, Duration::from_secs(2), &|e| {
            matches!(e, Event::Failed(Failure::QuickReply { .. }))
        });
        assert!(quick.iter().any(
            |e| matches!(e, Event::Failed(Failure::QuickReply { text, .. })
            if text == "quick reply never replaces draft")
        ));
        assert!(!quick.iter().any(|e| matches!(
            e,
            Event::BeeperSendUncertain { .. } | Event::SendRefused { .. }
        )));
        healthy.store(true, Ordering::Relaxed);
        let recovered = collect_until(&event_rx, Duration::from_secs(8), &|e| {
            matches!(e, Event::Chats(_))
        });
        healthy.store(false, Ordering::Relaxed);
        tx.send(Command::SendText {
            draft: None,
            chat: "exact-work".into(),
            text: "do not replay after drop".into(),
            quoting: None,
            mentions: vec![],
        })
        .unwrap();
        let dropped = collect_until(&event_rx, Duration::from_secs(3), &|e| {
            matches!(e, Event::BeeperSendUncertain { .. })
        });
        healthy.store(true, Ordering::Relaxed);
        tx.send(Command::LoadChat {
            chat: "exact-work".into(),
            before: None,
        })
        .unwrap();
        let resumed = collect_until(
            &event_rx,
            Duration::from_secs(3),
            &|e| matches!(e,Event::Messages {messages,..} if !messages.is_empty()),
        );
        tx.send(Command::Shutdown).unwrap();
        worker.join().unwrap();
        stop.store(true, Ordering::Relaxed);
        server.join().unwrap();
        assert!(edit.iter().any(|e| matches!(e,Event::BeeperEditUncertain {chat,id,text,..} if chat=="exact-work" && id=="edit-source" && text=="retain edit")));
        assert!(files.iter().any(|e| matches!(e,Event::BeeperFilesUncertain {chat,paths,documents,caption,..} if chat=="exact-work" && paths==&vec![std::path::PathBuf::from("fixture-kept.txt")] && *documents && caption.as_deref()==Some("retain caption"))));
        assert!(dropped.iter().any(
            |e| matches!(e,Event::BeeperSendUncertain {text,..} if text=="do not replay after drop")
        ));
        assert!(
            resumed
                .iter()
                .any(|e| matches!(e,Event::Messages {messages,..} if !messages.is_empty()))
        );
        assert!(
            disconnected
                .iter()
                .any(|e| matches!(e, Event::Link(LinkStatus::Disconnected { .. })))
        );
        assert!(refused.iter().any(|e| matches!(e,Event::BeeperSendUncertain {chat,text,..} if chat=="exact-work" && text=="retain this")),"startup must return unsent text, not silently consume it");
        assert!(
            recovered
                .iter()
                .any(|e| matches!(e,Event::Chats(chats) if !chats.is_empty()))
        );
        assert_eq!(
            requests
                .lock()
                .unwrap()
                .iter()
                .filter(|(method, _, _)| method == "POST")
                .count(),
            1,
            "only deliberate post-connect attempt, no startup or recovery replay"
        );
    }

    #[test]
    fn decode_errors_never_echo_response_values_or_private_paths() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base_url = format!("http://{}", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0u8; 4096];
            let _ = stream.read(&mut request);
            let body = r#""secret-response-value""#;
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
        });
        let api = Api::new(&BeeperConfig {
            base_url,
            token: "fixture".into(),
        })
        .unwrap();
        let error = api
            .get::<Vec<BeeperAccount>>("/private-account-path", &[])
            .unwrap_err();
        assert!(!error.contains("secret-response-value"));
        assert!(!error.contains("private-account-path"));
        server.join().unwrap();
    }

    #[test]
    fn account_inventory_carries_own_user_ids() {
        let accounts: Vec<BeeperAccount> = serde_json::from_str(
            r#"[{"accountID":"work","network":"WhatsApp","user":{"id":"@me:beeper.local","fullName":"Me"}},{"accountID":"empty"}]"#,
        )
        .unwrap();
        let inventory = account_inventory(&accounts);
        assert_eq!(
            inventory[0].own_user_id.as_deref(),
            Some("@me:beeper.local")
        );
        assert_eq!(inventory[1].own_user_id, None);
    }

    #[test]
    fn a_missing_chat_is_told_apart_from_a_failure() {
        assert!(not_found("Beeper API GET returned 404 Not Found"));
        assert!(not_found("Beeper API POST returned 404 Not Found"));
        assert!(not_found("Beeper change refused: 404 Not Found"));
        assert!(!not_found(
            "Beeper API GET returned 500 Internal Server Error"
        ));
        assert!(!not_found("Beeper read failed: connection refused"));
        let gone = "Beeper API GET returned 404 Not Found";
        let broken = "Beeper API GET returned 500 Internal Server Error";
        assert_eq!(live_trouble(gone.into()), LiveTrouble::ChatGone);
        assert_eq!(
            live_trouble(broken.into()),
            LiveTrouble::Failed(broken.into())
        );
        for older in [false, true] {
            assert_eq!(history_failure(gone, older), Failure::ChatGone);
        }
        assert_eq!(history_failure(broken, false), Failure::ChatNotLoaded);
        assert_eq!(history_failure(broken, true), Failure::OlderNotLoaded);
        use crate::backend::Refusal;
        for (error, reason) in [
            ("Beeper send returned 404 Not Found", Refusal::ChatGone),
            (
                "Beeper send returned 422 Unprocessable",
                Refusal::NotAccepted,
            ),
            ("Beeper send returned 408 Request Timeout", Refusal::Unclear),
            ("Beeper send returned 502 Bad Gateway", Refusal::Unclear),
            (
                "Attachment upload returned 404 Not Found; message was not submitted",
                Refusal::NotUploaded,
            ),
            (
                "Send request outcome unknown; check history before retrying",
                Refusal::Unclear,
            ),
        ] {
            assert_eq!(refusal_of(error), reason, "{error}");
        }
    }

    #[test]
    fn account_inventory_includes_chatless_accounts_without_guessing_network() {
        let accounts: Vec<BeeperAccount> = serde_json::from_str(r#"[{"accountID":"empty-one","network":"Signal","status":"disconnected","user":{"id":"own","fullName":"Work"}},{"accountID":"unknown"}]"#).unwrap();
        let inventory = account_inventory(&accounts);
        assert_eq!(inventory.len(), 2);
        assert_eq!(inventory[0].id, "empty-one");
        assert_eq!(inventory[0].network, "Signal");
        assert_eq!(inventory[0].status, "disconnected");
        assert_eq!(inventory[1].network, "");
        assert_eq!(inventory[1].name, "unknown");
        assert_eq!(inventory[1].status, "Not supplied");
    }

    #[test]
    fn rich_html_stays_safe_and_opaque_names_are_not_presented_as_names() {
        // Styles survive as renderer markup; scripts and raw HTML never do.
        assert_eq!(
            plain_rich_text("<p>Hi &amp; welcome</p><br><p>Next <b>bold</b></p>"),
            "Hi & welcome\n\nNext *bold*"
        );
        assert_eq!(
            plain_rich_text(
                "<p>Safe<script>secret()</script><img src='https://invalid/image'> end</p>"
            ),
            "Safe end"
        );
        assert_eq!(plain_rich_text("a < b && c > d"), "a < b && c > d");
        assert_eq!(
            plain_rich_text("<p>&lt;script&gt;not executed&lt;/script&gt; &#x1f600;</p>"),
            "<script>not executed</script> 😀"
        );
        let wire:BeeperChat=serde_json::from_str(r#"{"id":"!room:local","accountID":"one","network":"LinkedIn","title":"@opaque:beeper.local"}"#).unwrap();
        assert_eq!(
            map_chat(&wire, &|c| c.network.clone()).name,
            "LinkedIn conversation (name unavailable)"
        );
        assert!(readable_name(&Some("@opaque:beeper.local".into())).is_none());
        assert_eq!(
            readable_name(&Some("Sarah W.".into())).as_deref(),
            Some("Sarah W.")
        );
    }

    #[test]
    fn avatar_sources_refuse_external_hosts_and_use_authenticated_assets_with_limits() {
        assert!(avatar_source("https://example.org/profile.png").is_err());
        assert!(avatar_source("data:image/svg+xml,<svg>bad</svg>").is_err());
        // Use a native absolute path: /tmp/... has no drive on Windows.
        let local_path = std::env::temp_dir().join("profile image.png");
        let expected = reqwest::Url::from_file_path(&local_path).unwrap();
        assert!(expected.as_str().contains("profile%20image.png"));
        assert_eq!(
            avatar_source(local_path.to_str().unwrap()).unwrap(),
            expected.as_str()
        );
        assert!(avatar_source("relative/profile image.png").is_err());
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let mut png = Vec::new();
        image::DynamicImage::new_rgb8(4, 4)
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut req = [0; 4096];
            let n = stream.read(&mut req).unwrap();
            let req = String::from_utf8_lossy(&req[..n]);
            assert!(req.starts_with("GET /v1/assets/serve?url=mxc%3A%2F%2Ffixture%2Favatar "));
            assert!(
                req.to_ascii_lowercase()
                    .contains("authorization: bearer local-fixture")
            );
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                png.len()
            )
            .unwrap();
            stream.write_all(&png).unwrap();
        });
        let api = Api::new(&BeeperConfig {
            base_url: base,
            token: "local-fixture".into(),
        })
        .unwrap();
        api.avatar_sources
            .lock()
            .unwrap()
            .insert("chat".into(), "mxc://fixture/avatar".into());
        let root = tempfile::tempdir().unwrap();
        let dirs = crate::paths::AppDirs::under(root.path()).as_account();
        let path = api.download_avatar("chat", &dirs).unwrap();
        assert!(path.is_file());
        assert!(
            path.file_name()
                .unwrap()
                .to_str()
                .unwrap()
                .starts_with("beeper-avatar-")
        );
        assert_eq!(api.download_avatar("chat", &dirs).unwrap(), path);
        server.join().unwrap();
        assert!(measure_cache(&dirs).is_ok());
        api.avatar_sources
            .lock()
            .unwrap()
            .insert("remote".into(), "https://example.org/private".into());
        assert!(api.download_avatar("remote", &dirs).is_err());
        assert!(api.download_avatar("missing", &dirs).is_err());
    }

    const ACCOUNTS_JSON: &str = r#"[
      {"accountID":"local-whatsapp*ba*111","bridge":{"id":"whatsapp","provider":"local","type":"whatsapp"},"status":"connected","user":{"id":"@me:beeper.local","fullName":"Personal"}},
      {"accountID":"local-whatsapp*ba*222","bridge":{"id":"whatsapp","provider":"local","type":"whatsapp"},"status":"connected","user":{"id":"@me-work:beeper.local","fullName":"Work"}},
      {"accountID":"slackgo.T01-U01","bridge":{"id":"slackgo","provider":"cloud","type":"slack"},"status":"connected","user":{"id":"@demo:slack","fullName":"Demo user"}}
    ]"#;

    const CHATS_JSON: &str = r#"{"items":[
      {"id":"!fam:beeper.local","accountID":"local-whatsapp*ba*111","network":"WhatsApp","title":"Family","type":"group","unreadCount":3,"lastActivity":"2026-10-27T14:02:11.000Z"},
      {"id":"!alice:beeper.local","accountID":"local-whatsapp*ba*222","network":"WhatsApp","title":"Alice (work)","type":"single","unreadCount":0,"lastActivity":"2026-10-26T09:40:00.000Z"},
      {"id":"!standup:beeper.local","accountID":"slackgo.T01-U01","network":"Slack","title":"Eng standup","type":"group","unreadCount":12,"lastActivity":"2026-10-27T08:15:00.000Z"}
    ],"hasMore":false,"oldestCursor":null,"newestCursor":null}"#;

    const HISTORY_JSON: &str = r#"{"items":[
      {"id":"m1","chatID":"!fam:beeper.local","senderID":"@bob:beeper.local","senderName":"Bob","sortKey":"01","timestamp":"2026-10-27T13:58:02.000Z","text":"hello","type":"TEXT","isSender":false},
      {"id":"m2","chatID":"!fam:beeper.local","senderID":"@me:beeper.local","sortKey":"02","timestamp":"2026-10-27T13:59:44.000Z","text":"hi","type":"TEXT","isSender":true},
      {"id":"m3","chatID":"!fam:beeper.local","senderID":"@alice:beeper.local","senderName":"Alice","sortKey":"03","timestamp":"2026-10-27T14:00:10.000Z","type":"IMAGE","isSender":false,"attachments":[{"type":"img","fileName":"cake.jpg","mimeType":"image/jpeg"}]}
    ],"hasMore":true,"oldestCursor":"c-oldest","newestCursor":"c-newest"}"#;

    const OLDER_JSON: &str = r#"{"items":[
      {"id":"m0","chatID":"!fam:beeper.local","senderID":"@alice:beeper.local","senderName":"Alice","sortKey":"00","timestamp":"2026-10-20T18:00:00.000Z","text":"old news","type":"TEXT","isSender":false}
    ],"hasMore":false,"oldestCursor":null,"newestCursor":"c-older"}"#;

    const EMPTY_PAGE: &str =
        r#"{"items":[],"hasMore":false,"oldestCursor":null,"newestCursor":null}"#;

    type Requests = Arc<Mutex<Vec<(String, String, String)>>>;

    fn start_stub() -> (String, Requests, Arc<AtomicBool>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        listener.set_nonblocking(true).unwrap();
        let requests: Requests = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let (reqs, stop2) = (requests.clone(), stop.clone());
        std::thread::spawn(move || {
            loop {
                if stop2.load(Ordering::Relaxed) {
                    return;
                }
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        // The listener polls nonblocking. Accepted sockets can
                        // inherit that mode, so make fixture reads explicitly
                        // blocking before relying on the read timeout.
                        stream.set_nonblocking(false).unwrap();
                        stream
                            .set_read_timeout(Some(Duration::from_secs(2)))
                            .unwrap();
                        let mut buf = Vec::new();
                        let mut chunk = [0u8; 8192];
                        let (mut headers_done, mut body_len) = (false, 0usize);
                        loop {
                            match stream.read(&mut chunk) {
                                Ok(0) => break,
                                Ok(n) => {
                                    buf.extend_from_slice(&chunk[..n]);
                                    if !headers_done
                                        && let Some(pos) =
                                            buf.windows(4).position(|w| w == b"\r\n\r\n")
                                    {
                                        headers_done = true;
                                        let head = String::from_utf8_lossy(&buf[..pos]);
                                        body_len = head
                                            .lines()
                                            .find(|l| {
                                                l.to_ascii_lowercase()
                                                    .starts_with("content-length:")
                                            })
                                            .and_then(|l| l[15..].trim().parse().ok())
                                            .unwrap_or(0);
                                    }
                                    if headers_done {
                                        let head_end =
                                            buf.windows(4).position(|w| w == b"\r\n\r\n").unwrap()
                                                + 4;
                                        if buf.len() >= head_end + body_len {
                                            break;
                                        }
                                    }
                                }
                                Err(_) => break,
                            }
                        }
                        let text = String::from_utf8_lossy(&buf).to_string();
                        let mut lines = text.lines();
                        let request_line = lines.next().unwrap_or("");
                        let mut parts = request_line.split_whitespace();
                        let method = parts.next().unwrap_or("").to_string();
                        let path = parts.next().unwrap_or("").to_string();
                        // A preconnected socket can time out before any HTTP request.
                        // It must not become a fake mutation in fixture assertions.
                        if method.is_empty() || path.is_empty() {
                            continue;
                        }
                        let body_start = text.find("\r\n\r\n").map(|p| p + 4).unwrap_or(0);
                        let body = text[body_start..].to_string();
                        reqs.lock()
                            .unwrap()
                            .push((method.clone(), path.clone(), body));
                        let (base, query) = path.split_once('?').unwrap_or((path.as_str(), ""));
                        if base == "/v1/chats/fail-history/messages" {
                            let _ = stream.write_all(b"HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                            continue;
                        }
                        let payload = match (method.as_str(), base) {
                        ("GET", "/v1/accounts") => ACCOUNTS_JSON.to_string(),
                        ("GET", "/v1/chats") => CHATS_JSON.to_string(),
                        ("GET", "/v1/messages/search") => EMPTY_PAGE.to_string(),
                        ("GET", p) if p.ends_with("/messages") => {
                            if query.contains("direction=before") {
                                OLDER_JSON.to_string()
                            } else {
                                HISTORY_JSON.to_string()
                            }
                        }
                        ("GET", p) if p.contains("/messages/") => {
                            let id = p.split("/messages/").nth(1).unwrap_or("").replace("%2F", "/");
                            serde_json::json!({"id":id,"chatID":"work/chat","accountID":"local-whatsapp*ba*222","timestamp":"2026-10-27T17:00:00Z","text":"updated fixture","isSender":true,"editedTimestamp":"2026-10-27T17:00:00Z","reactions":[{"participantID":"@me-work:beeper.local","reactionKey":"👍","emoji":true}]}).to_string()
                        },
                        ("GET", p) if p.starts_with("/v1/chats/") => r#"{"id":"work/chat","accountID":"local-whatsapp*ba*222","network":"WhatsApp","title":"Work fixture","isArchived":true,"capabilities":{"archive":true,"delete":2,"deleteForMe":true}}"#.to_string(),
                        ("POST", p) if p.starts_with("/v1/assets/upload") => r#"{"uploadID":"stub-upload"}"#.to_string(),
                        ("POST", p) if p.ends_with("/messages") => r#"{"pendingMessageID":"pending-test"}"#.to_string(),
                        ("PATCH", p) if p.starts_with("/v1/chats/") => {
                            r#"{"id":"work/chat","isMuted":true,"isArchived":true,"isPinned":false}"#
                                .to_string()
                        }
                        _ => "{}".to_string(),
                    };
                        let response = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            payload.len(),
                            payload
                        );
                        let _ = stream.write_all(response.as_bytes());
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    Err(_) => std::thread::sleep(Duration::from_millis(10)),
                }
            }
        });
        (format!("http://127.0.0.1:{port}"), requests, stop)
    }

    #[test]
    fn stub_ignores_idle_connections_without_losing_the_next_request() {
        let (base_url, requests, stop) = start_stub();
        let address = base_url.trim_start_matches("http://");
        let idle = std::net::TcpStream::connect(address).unwrap();
        std::thread::sleep(Duration::from_millis(2300));
        assert!(requests.lock().unwrap().is_empty());
        drop(idle);
        let mut next = std::net::TcpStream::connect(address).unwrap();
        next.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        write!(
            next,
            "GET /v1/accounts HTTP/1.1\r\nHost: fixture\r\nConnection: close\r\n\r\n"
        )
        .unwrap();
        let mut response = String::new();
        next.read_to_string(&mut response).unwrap();
        stop.store(true, Ordering::Relaxed);
        assert!(response.starts_with("HTTP/1.1 200 OK"));
        let recorded = requests.lock().unwrap();
        assert_eq!(recorded.len(), 1);
        assert_eq!(recorded[0].0, "GET");
        assert_eq!(recorded[0].1, "/v1/accounts");
    }

    fn collect_until(
        rx: &std::sync::mpsc::Receiver<Event>,
        deadline: Duration,
        want: &dyn Fn(&Event) -> bool,
    ) -> Vec<Event> {
        let start = Instant::now();
        let mut out = Vec::new();
        while start.elapsed() < deadline {
            match rx.recv_timeout(Duration::from_millis(100)) {
                Ok(ev) => {
                    let hit = want(&ev);
                    out.push(ev);
                    if hit {
                        return out;
                    }
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return out,
            }
        }
        out
    }

    #[test]
    fn restored_history_completion_is_tagged_and_emitted_only_after_the_fetch_result() {
        let (base_url, _requests, stop) = start_stub();
        let dir = tempfile::tempdir().unwrap();
        let dirs = AppDirs::under(dir.path()).as_account();
        let (event_tx, event_rx) = std::sync::mpsc::channel();
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        let worker = std::thread::spawn(move || {
            run(
                BeeperConfig {
                    base_url,
                    token: "test".into(),
                },
                dirs,
                event_tx,
                rx,
                Waker::default(),
            )
        });
        collect_until(&event_rx, Duration::from_secs(5), &|event| {
            matches!(event, Event::Chats(_))
        });
        tx.send(Command::LoadChat {
            chat: "!fam:beeper.local".into(),
            before: None,
        })
        .unwrap();
        let ordinary = collect_until(
            &event_rx,
            Duration::from_secs(5),
            &|event| matches!(event, Event::Messages { chat, older: false, .. } if chat == "!fam:beeper.local"),
        );
        assert!(
            !ordinary
                .iter()
                .any(|event| matches!(event, Event::BeeperRestoredHistory { .. }))
        );
        for (chat, token, success) in [
            ("!fam:beeper.local", 41, true),
            ("foreign-chat", 42, false),
            ("fail-history", 43, false),
        ] {
            tx.send(Command::LoadRestoredChat {
                chat: chat.into(),
                token,
            })
            .unwrap();
            let events = collect_until(
                &event_rx,
                Duration::from_secs(5),
                &|event| matches!(event, Event::BeeperRestoredHistory { token: got, .. } if *got == token),
            );
            assert!(
                matches!(events.last(), Some(Event::BeeperRestoredHistory { token: got, success: got_success, .. }) if *got == token && *got_success == success)
            );
            assert!(events.iter().any(|event| matches!(event, Event::Messages { chat: got, older: false, .. } if got == chat)), "history (or failure placeholder) arrives before completion");
        }
        tx.send(Command::Shutdown).unwrap();
        worker.join().unwrap();
        stop.store(true, Ordering::Relaxed);
    }

    /// A stand-in Send Later scheduler that holds each request until it is
    /// released (or 8 s pass, inside the client's 10 s timeout), like one
    /// reached through a slow SSH tunnel. Records "METHOD path" in order.
    struct SlowScheduler {
        url: String,
        requests: Arc<Mutex<Vec<String>>>,
        release: Arc<AtomicBool>,
        stop: Arc<AtomicBool>,
    }

    impl SlowScheduler {
        fn start() -> Self {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            listener.set_nonblocking(true).unwrap();
            let url = format!("http://{}", listener.local_addr().unwrap());
            let requests = Arc::new(Mutex::new(Vec::new()));
            let release = Arc::new(AtomicBool::new(false));
            let stop = Arc::new(AtomicBool::new(false));
            let (log, released, done) = (requests.clone(), release.clone(), stop.clone());
            std::thread::spawn(move || {
                while !done.load(Ordering::Relaxed) {
                    let Ok((mut stream, _)) = listener.accept() else {
                        std::thread::sleep(Duration::from_millis(5));
                        continue;
                    };
                    let (log, released) = (log.clone(), released.clone());
                    std::thread::spawn(move || {
                        // An accepted socket inherits the listener's non-blocking mode on macOS.
                        stream.set_nonblocking(false).unwrap();
                        stream
                            .set_read_timeout(Some(Duration::from_secs(2)))
                            .unwrap();
                        let mut request = Vec::new();
                        let mut chunk = [0u8; 8192];
                        let header_end = loop {
                            match stream.read(&mut chunk) {
                                Ok(0) | Err(_) => return,
                                Ok(n) => request.extend_from_slice(&chunk[..n]),
                            }
                            if let Some(end) = request.windows(4).position(|w| w == b"\r\n\r\n") {
                                break end + 4;
                            }
                        };
                        let head = String::from_utf8_lossy(&request[..header_end]).to_string();
                        let length: usize = head
                            .lines()
                            .find_map(|line| {
                                line.to_ascii_lowercase()
                                    .strip_prefix("content-length:")
                                    .and_then(|n| n.trim().parse().ok())
                            })
                            .unwrap_or(0);
                        while request.len() < header_end + length {
                            match stream.read(&mut chunk) {
                                Ok(0) | Err(_) => break,
                                Ok(n) => request.extend_from_slice(&chunk[..n]),
                            }
                        }
                        let mut parts = head.split_whitespace();
                        let method = parts.next().unwrap_or("").to_string();
                        let path = parts.next().unwrap_or("").to_string();
                        log.lock().unwrap().push(format!("{method} {path}"));
                        let held = Instant::now();
                        while !released.load(Ordering::Relaxed)
                            && held.elapsed() < Duration::from_secs(8)
                        {
                            std::thread::sleep(Duration::from_millis(5));
                        }
                        let body = match (method.as_str(), path.as_str()) {
                            ("GET", "/v1/scheduled") => "[]",
                            ("POST", "/v1/scheduled") => r#"{"id":"fixture-id"}"#,
                            _ => "{}",
                        };
                        let _ = write!(
                            stream,
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                            body.len()
                        );
                    });
                }
            });
            Self {
                url,
                requests,
                release,
                stop,
            }
        }

        fn requests(&self) -> Vec<String> {
            self.requests.lock().unwrap().clone()
        }

        /// Waits until the scheduler has seen `count` requests.
        fn wait_for(&self, count: usize) -> bool {
            let start = Instant::now();
            while start.elapsed() < Duration::from_secs(5) {
                if self.requests.lock().unwrap().len() >= count {
                    return true;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            false
        }

        fn release(&self) {
            self.release.store(true, Ordering::Relaxed);
        }

        fn list(&self, quiet: bool) -> Command {
            Command::ListScheduled {
                scheduler_url: self.url.clone(),
                scheduler_token: String::new(),
                quiet,
            }
        }
    }

    impl Drop for SlowScheduler {
        fn drop(&mut self) {
            self.release.store(true, Ordering::Relaxed);
            self.stop.store(true, Ordering::Relaxed);
        }
    }

    /// Starts the Beeper worker against the stub and waits for its chat list.
    fn connected_worker() -> (
        tokio::sync::mpsc::UnboundedSender<Command>,
        std::sync::mpsc::Receiver<Event>,
        std::thread::JoinHandle<()>,
        Arc<AtomicBool>,
        tempfile::TempDir,
    ) {
        let (base_url, _requests, stop) = start_stub();
        let dir = tempfile::tempdir().unwrap();
        let dirs = AppDirs::under(dir.path()).as_account();
        let (event_tx, event_rx) = std::sync::mpsc::channel();
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        let worker = std::thread::spawn(move || {
            run(
                BeeperConfig {
                    base_url,
                    token: "test".into(),
                },
                dirs,
                event_tx,
                rx,
                Waker::default(),
            )
        });
        let connected = collect_until(&event_rx, Duration::from_secs(5), &|event| {
            matches!(event, Event::Chats(_))
        });
        assert!(
            connected.iter().any(|e| matches!(e, Event::Chats(_))),
            "the stub Beeper connects"
        );
        (tx, event_rx, worker, stop, dir)
    }

    fn opened(event: &Event) -> bool {
        matches!(event, Event::Messages { chat, older: false, .. } if chat == "!fam:beeper.local")
    }

    #[test]
    fn a_slow_scheduler_does_not_hold_up_opening_a_chat() {
        let scheduler = SlowScheduler::start();
        let (tx, event_rx, worker, stop, _dir) = connected_worker();
        // The composer's background refresh after the window regains focus.
        tx.send(scheduler.list(true)).unwrap();
        assert!(
            scheduler.wait_for(1),
            "the scheduler was asked for its queue"
        );
        let asked = Instant::now();
        tx.send(Command::LoadChat {
            chat: "!fam:beeper.local".into(),
            before: None,
        })
        .unwrap();
        let before_answer = collect_until(&event_rx, Duration::from_secs(3), &opened);
        let waited = asked.elapsed();
        scheduler.release();
        let after_answer = collect_until(&event_rx, Duration::from_secs(5), &|e| {
            matches!(e, Event::ScheduledList(_))
        });
        tx.send(Command::Shutdown).unwrap();
        worker.join().unwrap();
        stop.store(true, Ordering::Relaxed);
        assert!(
            before_answer.iter().any(opened),
            "the chat must open while the scheduler is still answering; waited {waited:?}"
        );
        assert!(
            !before_answer
                .iter()
                .any(|e| matches!(e, Event::ScheduledList(_))),
            "the queue arrived before the chat"
        );
        assert!(
            before_answer
                .iter()
                .chain(&after_answer)
                .any(|e| matches!(e, Event::ScheduledList(items) if items.is_empty())),
            "the queue still arrives once the scheduler answers"
        );
    }

    #[test]
    fn queue_refreshes_waiting_behind_a_slow_one_are_asked_once() {
        let scheduler = SlowScheduler::start();
        let (tx, event_rx, worker, stop, _dir) = connected_worker();
        tx.send(scheduler.list(true)).unwrap();
        assert!(
            scheduler.wait_for(1),
            "the scheduler was asked for its queue"
        );
        // Three more refreshes while the first is unanswered; the last is
        // the Scheduled messages dialog, which reports a failure.
        tx.send(scheduler.list(true)).unwrap();
        tx.send(scheduler.list(true)).unwrap();
        tx.send(scheduler.list(false)).unwrap();
        // Commands are handled in order, so once the chat opens all three
        // have been passed on.
        tx.send(Command::LoadChat {
            chat: "!fam:beeper.local".into(),
            before: None,
        })
        .unwrap();
        collect_until(&event_rx, Duration::from_secs(3), &opened);
        scheduler.release();
        let mut events = collect_until(&event_rx, Duration::from_secs(5), &|e| {
            matches!(e, Event::ScheduledList(_))
        });
        events.extend(collect_until(&event_rx, Duration::from_secs(1), &|_| false));
        tx.send(Command::Shutdown).unwrap();
        worker.join().unwrap();
        stop.store(true, Ordering::Relaxed);
        let asked = scheduler
            .requests()
            .iter()
            .filter(|r| r.as_str() == "GET /v1/scheduled")
            .count();
        assert_eq!(
            asked, 2,
            "the unanswered request, then one for everything queued behind it"
        );
        assert_eq!(
            events
                .iter()
                .filter(|e| matches!(e, Event::ScheduledList(_)))
                .count(),
            2
        );
    }

    #[test]
    fn a_queue_refresh_after_scheduling_or_cancelling_reflects_it() {
        let scheduler = SlowScheduler::start();
        scheduler.release();
        let (tx, event_rx, worker, stop, _dir) = connected_worker();
        tx.send(Command::ScheduleSend {
            scheduler_url: scheduler.url.clone(),
            scheduler_token: String::new(),
            account: "local-whatsapp*ba*222".into(),
            chat: "!fam:beeper.local".into(),
            text: "later".into(),
            due_at: 4_102_444_800,
            quoting: None,
            replaces: None,
            repeat: None,
        })
        .unwrap();
        tx.send(Command::ScheduledAction {
            scheduler_url: scheduler.url.clone(),
            scheduler_token: String::new(),
            id: "fixture-id".into(),
            action: "cancel".into(),
        })
        .unwrap();
        tx.send(scheduler.list(true)).unwrap();
        let mut events = collect_until(&event_rx, Duration::from_secs(5), &|e| {
            matches!(e, Event::ScheduledList(_))
        });
        events.extend(collect_until(&event_rx, Duration::from_secs(1), &|_| false));
        tx.send(Command::Shutdown).unwrap();
        worker.join().unwrap();
        stop.store(true, Ordering::Relaxed);
        let requests = scheduler.requests();
        assert_eq!(
            requests.get(..2),
            Some(
                &[
                    "POST /v1/scheduled".to_string(),
                    "POST /v1/scheduled/fixture-id/cancel".to_string()
                ][..]
            ),
            "{requests:?}"
        );
        assert!(
            requests[2..].iter().all(|r| r == "GET /v1/scheduled") && requests.len() > 2,
            "every list follows the schedule and the cancel: {requests:?}"
        );
        let accepted = events
            .iter()
            .position(|e| matches!(e, Event::ScheduledAccepted));
        let listed = events
            .iter()
            .position(|e| matches!(e, Event::ScheduledList(_)));
        assert!(
            matches!((accepted, listed), (Some(a), Some(l)) if a < l),
            "the schedule is acknowledged before the queue that shows it"
        );
        assert!(!events.iter().any(|e| matches!(
            e,
            Event::ScheduleFailed(_) | Event::ScheduledListFailed { .. }
        )));
    }

    /// History requests (opening a chat, older pages, quoted originals) run
    /// beside the control worker: a slow request there, or another chat's
    /// page, must not hold them up.
    mod history_lane {
        use super::*;

        const FAM: &str = "!fam:beeper.local";
        const ALICE: &str = "!alice:beeper.local";

        /// A stand-in Beeper Desktop that answers each connection on its own
        /// thread, like the real one, and holds the requests `held` picks:
        /// until `release`, until `barrier` held requests have been waiting
        /// at once, or for 8 s (inside the client's timeout), whichever is
        /// first.
        struct SlowBeeper {
            url: String,
            requests: Arc<Mutex<Vec<(String, String)>>>,
            /// The path and body of each request that changes something.
            #[cfg_attr(not(feature = "demo"), allow(dead_code))]
            changes: Arc<Mutex<Vec<(String, String)>>>,
            release: Arc<AtomicBool>,
            stop: Arc<AtomicBool>,
            held_most: Arc<std::sync::atomic::AtomicUsize>,
        }

        type Held = Arc<dyn Fn(&str, &str) -> bool + Send + Sync>;

        fn decode(segment: &str) -> String {
            let bytes = segment.as_bytes();
            let mut out = Vec::new();
            let mut i = 0;
            while i < bytes.len() {
                if bytes[i] == b'%'
                    && i + 2 < bytes.len()
                    && let Ok(b) = u8::from_str_radix(&segment[i + 1..i + 3], 16)
                {
                    out.push(b);
                    i += 3;
                } else {
                    out.push(bytes[i]);
                    i += 1;
                }
            }
            String::from_utf8_lossy(&out).into_owned()
        }

        /// A page of `chat`'s history in the shape Beeper Desktop sends.
        fn history_page(chat: &str, query: &str) -> String {
            let item = |id: &str, at: &str| serde_json::json!({"id":id,"chatID":chat,"senderID":"@bob:beeper.local","senderName":"Bob","sortKey":id,"timestamp":at,"text":"fixture","type":"TEXT","isSender":false});
            if query.contains("direction=after") {
                return EMPTY_PAGE.into();
            }
            if query.contains("direction=before") {
                return serde_json::json!({"items":[item("m0","2026-10-20T18:00:00.000Z")],"hasMore":false,"oldestCursor":null,"newestCursor":"c-older"}).to_string();
            }
            serde_json::json!({"items":[item("m1","2026-10-27T13:58:02.000Z"),item("m2","2026-10-27T13:59:44.000Z")],"hasMore":true,"oldestCursor":"c-oldest","newestCursor":"c-newest"}).to_string()
        }

        impl SlowBeeper {
            fn start(held: Held, barrier: usize) -> Self {
                use std::sync::atomic::AtomicUsize;
                let listener = TcpListener::bind("127.0.0.1:0").unwrap();
                listener.set_nonblocking(true).unwrap();
                let url = format!("http://{}", listener.local_addr().unwrap());
                let requests = Arc::new(Mutex::new(Vec::new()));
                let changes = Arc::new(Mutex::new(Vec::new()));
                let writes = changes.clone();
                let release = Arc::new(AtomicBool::new(false));
                let stop = Arc::new(AtomicBool::new(false));
                let held_now = Arc::new(AtomicUsize::new(0));
                let held_most = Arc::new(AtomicUsize::new(0));
                let (log, released, done, now, most) = (
                    requests.clone(),
                    release.clone(),
                    stop.clone(),
                    held_now.clone(),
                    held_most.clone(),
                );
                std::thread::spawn(move || {
                    while !done.load(Ordering::Relaxed) {
                        let Ok((mut stream, _)) = listener.accept() else {
                            std::thread::sleep(Duration::from_millis(5));
                            continue;
                        };
                        let writes = writes.clone();
                        let (log, released, now, most, held) = (
                            log.clone(),
                            released.clone(),
                            now.clone(),
                            most.clone(),
                            held.clone(),
                        );
                        std::thread::spawn(move || {
                            stream.set_nonblocking(false).unwrap();
                            stream
                                .set_read_timeout(Some(Duration::from_secs(2)))
                                .unwrap();
                            let mut request = Vec::new();
                            let mut chunk = [0u8; 8192];
                            let header_end = loop {
                                match stream.read(&mut chunk) {
                                    Ok(0) | Err(_) => return,
                                    Ok(n) => request.extend_from_slice(&chunk[..n]),
                                }
                                if let Some(end) = request.windows(4).position(|w| w == b"\r\n\r\n")
                                {
                                    break end + 4;
                                }
                            };
                            let head = String::from_utf8_lossy(&request[..header_end]).to_string();
                            let length: usize = head
                                .lines()
                                .find_map(|line| {
                                    line.to_ascii_lowercase()
                                        .strip_prefix("content-length:")
                                        .and_then(|n| n.trim().parse().ok())
                                })
                                .unwrap_or(0);
                            while request.len() < header_end + length {
                                match stream.read(&mut chunk) {
                                    Ok(0) | Err(_) => break,
                                    Ok(n) => request.extend_from_slice(&chunk[..n]),
                                }
                            }
                            let mut parts = head.split_whitespace();
                            let method = parts.next().unwrap_or("").to_string();
                            let path = decode(parts.next().unwrap_or(""));
                            log.lock().unwrap().push((method.clone(), path.clone()));
                            if method != "GET" {
                                let body = String::from_utf8_lossy(
                                    &request[header_end..(header_end + length).min(request.len())],
                                );
                                writes
                                    .lock()
                                    .unwrap()
                                    .push((path.clone(), body.into_owned()));
                            }
                            if held(&method, &path) {
                                let count = now.fetch_add(1, Ordering::SeqCst) + 1;
                                most.fetch_max(count, Ordering::SeqCst);
                                let start = Instant::now();
                                // Once `barrier` requests have waited at once
                                // the barrier stays open: `most` never falls,
                                // so a request that is slow to look still
                                // leaves after the others have gone.
                                while !released.load(Ordering::Relaxed)
                                    && most.load(Ordering::SeqCst) < barrier
                                    && start.elapsed() < Duration::from_secs(8)
                                {
                                    std::thread::sleep(Duration::from_millis(5));
                                }
                                now.fetch_sub(1, Ordering::SeqCst);
                            }
                            let (base, query) = path.split_once('?').unwrap_or((&path, ""));
                            let body = match (method.as_str(), base) {
                                ("GET", "/v1/accounts") => ACCOUNTS_JSON.to_string(),
                                ("GET", "/v1/chats") => CHATS_JSON.to_string(),
                                ("GET", p) if p.ends_with("/messages") => {
                                    let chat = p
                                        .trim_start_matches("/v1/chats/")
                                        .trim_end_matches("/messages");
                                    history_page(chat, query)
                                }
                                ("GET", p) if p.contains("/messages/") => {
                                    let (chat, id) = p
                                        .trim_start_matches("/v1/chats/")
                                        .split_once("/messages/")
                                        .unwrap_or(("", ""));
                                    serde_json::json!({"id":id,"chatID":chat,"accountID":"local-whatsapp*ba*111","senderID":"@bob:beeper.local","senderName":"Bob","timestamp":"2026-10-01T10:00:00Z","text":"quoted original","type":"TEXT","isSender":false}).to_string()
                                }
                                _ => "{}".to_string(),
                            };
                            let _ = write!(
                                stream,
                                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                                body.len()
                            );
                        });
                    }
                });
                Self {
                    url,
                    requests,
                    changes,
                    release,
                    stop,
                    held_most,
                }
            }

            fn requests(&self) -> Vec<(String, String)> {
                self.requests.lock().unwrap().clone()
            }

            /// Waits until a request `seen` picks has arrived.
            fn wait_for(&self, seen: impl Fn(&str, &str) -> bool) -> bool {
                let start = Instant::now();
                while start.elapsed() < Duration::from_secs(5) {
                    if self.requests().iter().any(|(m, p)| seen(m, p)) {
                        return true;
                    }
                    std::thread::sleep(Duration::from_millis(5));
                }
                false
            }

            fn release(&self) {
                self.release.store(true, Ordering::Relaxed);
            }

            /// Starts the Beeper worker against this server and waits for
            /// its chat list.
            fn connect(
                &self,
            ) -> (
                tokio::sync::mpsc::UnboundedSender<Command>,
                std::sync::mpsc::Receiver<Event>,
                std::thread::JoinHandle<()>,
                tempfile::TempDir,
            ) {
                let dir = tempfile::tempdir().unwrap();
                let dirs = AppDirs::under(dir.path()).as_account();
                let (event_tx, event_rx) = std::sync::mpsc::channel();
                let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
                let base_url = self.url.clone();
                let worker = std::thread::spawn(move || {
                    run(
                        BeeperConfig {
                            base_url,
                            token: "test".into(),
                        },
                        dirs,
                        event_tx,
                        rx,
                        Waker::default(),
                    )
                });
                let connected = collect_until(&event_rx, Duration::from_secs(5), &|event| {
                    matches!(event, Event::Chats(_))
                });
                assert!(
                    connected.iter().any(|e| matches!(e, Event::Chats(_))),
                    "the stand-in Beeper connects"
                );
                (tx, event_rx, worker, dir)
            }
        }

        impl Drop for SlowBeeper {
            fn drop(&mut self) {
                self.release.store(true, Ordering::Relaxed);
                self.stop.store(true, Ordering::Relaxed);
            }
        }

        fn first_page(chat: &'static str) -> impl Fn(&Event) -> bool {
            move |event| matches!(event, Event::Messages { chat: got, older: false, .. } if got == chat)
        }

        /// A request for a page of a chat's history.
        fn is_history(method: &str, path: &str) -> bool {
            method == "GET" && path.split('?').next().unwrap_or("").ends_with("/messages")
        }

        fn load(chat: &str, before: Option<(i64, &str)>) -> Command {
            Command::LoadChat {
                chat: chat.into(),
                before: before.map(|(at, id)| (at, id.into())),
            }
        }

        fn shut_down(
            tx: tokio::sync::mpsc::UnboundedSender<Command>,
            worker: std::thread::JoinHandle<()>,
        ) {
            tx.send(Command::Shutdown).unwrap();
            worker.join().unwrap();
        }

        #[test]
        fn a_slow_read_mark_does_not_hold_up_opening_a_chat() {
            let beeper = SlowBeeper::start(
                Arc::new(|method, path| method == "POST" && path.ends_with("/read")),
                usize::MAX,
            );
            let (tx, events, worker, _dir) = beeper.connect();
            tx.send(Command::MarkRead {
                chat: ALICE.into(),
                receipts: true,
            })
            .unwrap();
            assert!(
                beeper.wait_for(|m, p| m == "POST" && p.ends_with("/read")),
                "the read mark reached Beeper"
            );
            let asked = Instant::now();
            tx.send(load(FAM, None)).unwrap();
            let answered = collect_until(&events, Duration::from_secs(3), &first_page(FAM));
            let waited = asked.elapsed();
            beeper.release();
            shut_down(tx, worker);
            assert!(
                answered.iter().any(first_page(FAM)),
                "the chat must open while the read mark is still unanswered; waited {waited:?}"
            );
        }

        #[test]
        fn a_slow_read_mark_does_not_hold_up_quoted_originals() {
            let beeper = SlowBeeper::start(
                Arc::new(|method, path| method == "POST" && path.ends_with("/read")),
                usize::MAX,
            );
            let (tx, events, worker, _dir) = beeper.connect();
            tx.send(Command::MarkRead {
                chat: ALICE.into(),
                receipts: true,
            })
            .unwrap();
            assert!(beeper.wait_for(|m, p| m == "POST" && p.ends_with("/read")));
            tx.send(Command::ResolveQuotes {
                chat: FAM.into(),
                refs: vec![("m2".into(), "q1".into())],
            })
            .unwrap();
            let resolved = collect_until(&events, Duration::from_secs(3), &|e| {
                matches!(e, Event::QuoteResolved { .. })
            });
            beeper.release();
            shut_down(tx, worker);
            assert!(
                resolved.iter().any(|e| matches!(
                    e,
                    Event::QuoteResolved { chat, message, quoted }
                        if chat == FAM && message == "m2" && quoted.id == "q1"
                )),
                "the quoted original must arrive while the read mark is still unanswered"
            );
        }

        /// With the native tests only: they wait on real threads and sockets.
        #[cfg(feature = "demo")]
        mod sends_beside_reads {
            use super::*;

            /// Holds the requests `held` picks from the moment the switch is on.
            fn once_on(held: fn(&str, &str) -> bool) -> (Arc<AtomicBool>, Held) {
                let on = Arc::new(AtomicBool::new(false));
                let switch = on.clone();
                (
                    on,
                    Arc::new(move |method, path| {
                        switch.load(Ordering::SeqCst) && held(method, path)
                    }),
                )
            }

            /// The chat list, not one chat.
            fn is_chat_list(method: &str, path: &str) -> bool {
                method == "GET" && path.split('?').next() == Some("/v1/chats")
            }

            fn chat_lists(beeper: &SlowBeeper) -> usize {
                let lists = beeper.requests();
                lists.iter().filter(|(m, p)| is_chat_list(m, p)).count()
            }

            fn text(chat: &str, text: &str) -> Command {
                Command::SendText {
                    draft: None,
                    chat: chat.into(),
                    text: text.into(),
                    quoting: None,
                    mentions: Vec::new(),
                }
            }

            /// The texts Beeper was asked to send, in order, once there are
            /// `count` of them or `within` has passed.
            fn sent(beeper: &SlowBeeper, count: usize, within: Duration) -> Vec<String> {
                let start = Instant::now();
                loop {
                    let texts: Vec<String> = beeper
                        .changes
                        .lock()
                        .unwrap()
                        .iter()
                        .filter(|(path, _)| path.ends_with("/messages"))
                        .filter_map(|(_, body)| {
                            let body: serde_json::Value = serde_json::from_str(body).ok()?;
                            Some(body.get("text")?.as_str()?.to_owned())
                        })
                        .collect();
                    if texts.len() >= count || start.elapsed() > within {
                        return texts;
                    }
                    std::thread::sleep(Duration::from_millis(5));
                }
            }

            #[test]
            fn a_slow_chat_list_does_not_hold_up_sends_or_their_order() {
                let (on, held) = once_on(is_chat_list);
                let beeper = SlowBeeper::start(held, usize::MAX);
                let (tx, _events, worker, _dir) = beeper.connect();
                let before = chat_lists(&beeper);
                on.store(true, Ordering::SeqCst);
                tx.send(Command::Resumed).unwrap();
                let start = Instant::now();
                while chat_lists(&beeper) == before && start.elapsed() < Duration::from_secs(5) {
                    std::thread::sleep(Duration::from_millis(5));
                }
                assert!(chat_lists(&beeper) > before, "the chat list is asked for");
                for n in 0..5 {
                    tx.send(text(FAM, &format!("note {n}"))).unwrap();
                }
                let sent = sent(&beeper, 5, Duration::from_secs(3));
                beeper.release();
                shut_down(tx, worker);
                assert_eq!(
                    sent,
                    ["note 0", "note 1", "note 2", "note 3", "note 4"],
                    "every text leaves in order while the chat list is unanswered"
                );
            }

            #[test]
            fn a_slow_poll_of_the_open_chat_does_not_hold_up_a_send_in_it() {
                fn is_poll(method: &str, path: &str) -> bool {
                    is_history(method, path) && path.contains("direction=after")
                }
                let (on, held) = once_on(is_poll);
                let beeper = SlowBeeper::start(held, usize::MAX);
                let (tx, events, worker, _dir) = beeper.connect();
                tx.send(load(FAM, None)).unwrap();
                let opened = collect_until(&events, Duration::from_secs(5), &first_page(FAM));
                assert!(opened.iter().any(first_page(FAM)));
                let polls = |beeper: &SlowBeeper| {
                    let requests = beeper.requests();
                    requests.iter().filter(|(m, p)| is_poll(m, p)).count()
                };
                let before = polls(&beeper);
                on.store(true, Ordering::SeqCst);
                tx.send(Command::Resumed).unwrap();
                let start = Instant::now();
                while polls(&beeper) == before && start.elapsed() < Duration::from_secs(5) {
                    std::thread::sleep(Duration::from_millis(5));
                }
                assert!(polls(&beeper) > before, "the open chat is polled");
                tx.send(text(FAM, "first")).unwrap();
                tx.send(text(FAM, "second")).unwrap();
                let sent = sent(&beeper, 2, Duration::from_secs(3));
                let polled = polls(&beeper);
                beeper.release();
                // The poll on the way may have missed the texts: another follows.
                let start = Instant::now();
                while polls(&beeper) == polled && start.elapsed() < Duration::from_secs(2) {
                    std::thread::sleep(Duration::from_millis(5));
                }
                let polled_again = polls(&beeper) > polled;
                shut_down(tx, worker);
                assert_eq!(
                    sent,
                    ["first", "second"],
                    "sent while the poll is unanswered"
                );
                assert!(polled_again, "the sent texts are asked for right after");
            }

            /// A chat list asked for before a change can still say what was true
            /// before it, so it is asked for again instead of being shown.
            #[test]
            fn a_chat_list_from_before_a_change_is_not_shown() {
                let (on, held) = once_on(is_chat_list);
                let beeper = SlowBeeper::start(held, usize::MAX);
                let (tx, events, worker, _dir) = beeper.connect();
                let before = chat_lists(&beeper);
                on.store(true, Ordering::SeqCst);
                tx.send(Command::Resumed).unwrap();
                let start = Instant::now();
                while chat_lists(&beeper) == before && start.elapsed() < Duration::from_secs(5) {
                    std::thread::sleep(Duration::from_millis(5));
                }
                let on_the_way = chat_lists(&beeper);
                assert!(on_the_way > before, "the chat list is asked for");
                tx.send(Command::MarkRead {
                    chat: ALICE.into(),
                    receipts: true,
                })
                .unwrap();
                let marked = beeper.wait_for(|m, p| m == "POST" && p.ends_with("/read"));
                // The answer to the read mark is in before the list is.
                std::thread::sleep(Duration::from_millis(200));
                while events.try_recv().is_ok() {}
                beeper.release();
                let shown = collect_until(&events, Duration::from_secs(5), &|event| {
                    matches!(event, Event::Chats(_))
                });
                let asked = chat_lists(&beeper);
                shut_down(tx, worker);
                assert!(marked, "the read mark leaves while the list is unanswered");
                assert!(shown.iter().any(|event| matches!(event, Event::Chats(_))));
                assert!(
                    asked > on_the_way,
                    "the list shown was asked for after the change"
                );
            }
        }

        #[test]
        fn a_linked_persons_chats_load_side_by_side() {
            // Each first page is answered only once both are waiting, so
            // one-at-a-time loading cannot answer either within 3 s.
            let beeper = SlowBeeper::start(Arc::new(is_history), 2);
            let (tx, events, worker, _dir) = beeper.connect();
            tx.send(load(FAM, None)).unwrap();
            tx.send(load(ALICE, None)).unwrap();
            let mut answered = collect_until(&events, Duration::from_secs(3), &first_page(FAM));
            answered.extend(collect_until(
                &events,
                Duration::from_secs(3).saturating_sub(Duration::from_millis(1)),
                &first_page(ALICE),
            ));
            let most = beeper.held_most.load(Ordering::SeqCst);
            beeper.release();
            shut_down(tx, worker);
            assert_eq!(most, 2, "both chats' pages were asked for at once");
            assert!(answered.iter().any(first_page(FAM)));
            assert!(answered.iter().any(first_page(ALICE)));
        }

        #[test]
        fn an_older_page_waits_for_the_first_and_pages_from_its_cursor() {
            let beeper = SlowBeeper::start(
                Arc::new(|method, path| is_history(method, path) && !path.contains("cursor=")),
                usize::MAX,
            );
            let (tx, events, worker, _dir) = beeper.connect();
            tx.send(load(FAM, None)).unwrap();
            tx.send(load(FAM, Some((1, "m1")))).unwrap();
            assert!(beeper.wait_for(is_history));
            std::thread::sleep(Duration::from_millis(200));
            beeper.release();
            let got = collect_until(
                &events,
                Duration::from_secs(5),
                &|e| matches!(e, Event::Messages { chat, older: true, .. } if chat == FAM),
            );
            shut_down(tx, worker);
            let first = got.iter().position(first_page(FAM));
            let older = got.iter().position(
                |e| matches!(e, Event::Messages { chat, older: true, .. } if chat == FAM),
            );
            assert!(
                matches!((first, older), (Some(f), Some(o)) if f < o),
                "the first page is applied before the older one"
            );
            let pages: Vec<_> = beeper
                .requests()
                .into_iter()
                .filter(|(m, p)| is_history(m, p) && p.contains(FAM))
                .map(|(_, p)| p)
                .collect();
            assert!(
                pages.len() >= 2
                    && !pages[0].contains("cursor=")
                    && pages[1].contains("cursor=c-oldest")
                    && pages[1].contains("direction=before"),
                "the older page starts at the first page's oldest cursor: {pages:?}"
            );
        }

        #[test]
        fn opening_a_chat_twice_while_its_page_is_on_the_way_asks_once() {
            let beeper = SlowBeeper::start(Arc::new(is_history), usize::MAX);
            let (tx, events, worker, _dir) = beeper.connect();
            tx.send(load(FAM, None)).unwrap();
            assert!(beeper.wait_for(is_history));
            tx.send(load(FAM, None)).unwrap();
            std::thread::sleep(Duration::from_millis(200));
            beeper.release();
            let mut got = collect_until(&events, Duration::from_secs(3), &first_page(FAM));
            got.extend(collect_until(&events, Duration::from_millis(600), &|_| {
                false
            }));
            shut_down(tx, worker);
            let asked = beeper
                .requests()
                .into_iter()
                .filter(|(m, p)| is_history(m, p) && p.contains(FAM) && !p.contains("cursor="))
                .count();
            assert_eq!(asked, 1, "the page already on the way answers both");
            assert!(got.iter().any(first_page(FAM)));
        }
    }

    #[test]
    fn fresh_send_and_edit_submit_the_same_markdown_text_without_display_conversion() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base_url = format!("http://{}", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let mut captured = Vec::new();
            for _ in 0..4 {
                let (mut stream, _) = listener.accept().unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                let mut bytes = Vec::new();
                let mut buffer = [0; 4096];
                loop {
                    let n = stream.read(&mut buffer).unwrap();
                    assert!(n > 0);
                    bytes.extend_from_slice(&buffer[..n]);
                    if let Some(end) = bytes.windows(4).position(|v| v == b"\r\n\r\n") {
                        let head = String::from_utf8_lossy(&bytes[..end]);
                        let len: usize = head
                            .lines()
                            .find_map(|l| {
                                l.to_ascii_lowercase()
                                    .strip_prefix("content-length:")
                                    .and_then(|s| s.trim().parse().ok())
                            })
                            .unwrap();
                        if bytes.len() >= end + 4 + len {
                            captured.push((
                                head.lines().next().unwrap().to_owned(),
                                serde_json::from_slice::<serde_json::Value>(
                                    &bytes[end + 4..end + 4 + len],
                                )
                                .unwrap(),
                            ));
                            break;
                        }
                    }
                }
                let body = r#"{"pendingMessageID":"pending","chatID":"chat"}"#;
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            }
            captured
        });
        let api = Api::new(&BeeperConfig {
            base_url,
            token: "fixture".into(),
        })
        .unwrap();
        let prepared =
            crate::rich_edit::markdown("<p>wait matrix WA don't support editing?</p>").unwrap();
        assert_eq!(prepared, "wait matrix WA don't support editing?");
        let sources = ["**hello**\n\n- first\n- second", prepared.as_str()];
        for source in sources {
            api.send_text("chat", source, None, &[]).unwrap();
            api.mutate(
                reqwest::Method::PUT,
                "/v1/chats/chat/messages/message",
                Some(serde_json::json!({"text":source})),
            )
            .unwrap();
        }
        let requests = server.join().unwrap();
        for (requests, source) in requests.as_chunks::<2>().0.iter().zip(sources) {
            assert!(requests[0].0.starts_with("POST /v1/chats/chat/messages "));
            assert!(
                requests[1]
                    .0
                    .starts_with("PUT /v1/chats/chat/messages/message ")
            );
            assert_eq!(requests[0].1, serde_json::json!({"text":source}));
            assert_eq!(requests[1].1, requests[0].1);
        }
    }

    #[test]
    fn edit_preparation_preserves_markup_and_requires_the_exact_own_message() {
        let value = serde_json::json!({"id":"message","chatID":"chat","accountID":"account","isSender":true,
            "text":"<p>hello</p><ul><li>first</li><li><strong>second</strong></li></ul>"});
        let wire: BeeperMessage = serde_json::from_value(value.clone()).unwrap();
        let markdown = editable_markdown(&wire, "chat", "message", "account").unwrap();
        assert!(markdown.contains("- first\n- **second**"));
        assert!(!markdown.contains('•'));
        for (field, bad) in [
            ("id", serde_json::json!("other")),
            ("chatID", serde_json::json!("other")),
            ("accountID", serde_json::json!("other")),
            ("isSender", serde_json::json!(false)),
            ("isDeleted", serde_json::json!(true)),
            ("isHidden", serde_json::json!(true)),
            ("attachments", serde_json::json!([{"type":"img"}])),
        ] {
            let mut changed = value.clone();
            changed[field] = bad;
            let wire = serde_json::from_value(changed).unwrap();
            assert!(
                editable_markdown(&wire, "chat", "message", "account").is_err(),
                "{field}"
            );
        }
        let mut mentions = value;
        mentions["text"] =
            serde_json::json!("<a href=\"https://matrix.to/#/@ada:synthetic\">Ada</a>, look");
        let wire = serde_json::from_value(mentions).unwrap();
        assert_eq!(
            editable_markdown(&wire, "chat", "message", "account"),
            Err(crate::rich_edit::Error::Mention),
        );
    }

    #[test]
    fn edit_refusal_retains_proposal_and_message_identity() {
        let (base_url, requests, stop) = start_stub();
        let dir = tempfile::tempdir().unwrap();
        let dirs = AppDirs::under(dir.path()).as_account();
        let (event_tx, event_rx) = std::sync::mpsc::channel();
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        let worker = std::thread::spawn(move || {
            run(
                BeeperConfig {
                    base_url,
                    token: "test".into(),
                },
                dirs,
                event_tx,
                rx,
                Waker::default(),
            )
        });
        collect_until(&event_rx, Duration::from_secs(5), &|e| {
            matches!(e, Event::Chats(_))
        });
        tx.send(Command::EditText {
            chat: "work/chat".into(),
            id: "message".into(),
            text: "proposed words".into(),
            mentions: vec![ada()],
        })
        .unwrap();
        let events = collect_until(&event_rx, Duration::from_secs(5), &|e| {
            matches!(e, Event::BeeperEditUncertain { .. })
        });
        assert!(events.iter().any(|e| matches!(e,Event::BeeperEditUncertain {chat,id,text,..} if chat=="work/chat" && id=="message" && text=="proposed words")));
        tx.send(Command::Shutdown).unwrap();
        worker.join().unwrap();
        assert!(
            requests
                .lock()
                .unwrap()
                .iter()
                .all(|(method, _, _)| method == "GET")
        );
        stop.store(true, Ordering::Relaxed);
    }

    #[test]
    fn growing_media_reserves_actual_bytes_and_never_evicts_its_partial() {
        let root = tempfile::tempdir().unwrap();
        let dirs = AppDirs::under(root.path()).as_account();
        std::fs::create_dir_all(dirs.media_cache_dir()).unwrap();
        let partial = dirs.media_cache_dir().join("beeper-active.part");
        std::fs::write(&partial, [1u8; 9]).unwrap();
        let cache = downloads::Cache::default();
        let claim = cache.claim(&partial);
        assert!(claim.reserve(&dirs, 10, 11).is_err());
        assert_eq!(std::fs::metadata(&partial).unwrap().len(), 9);
        assert!(claim.reserve(&dirs, 10, 10).is_ok());
    }

    #[test]
    fn downloading_three_small_album_images_keeps_all_three_files() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            for index in 0..3 {
                for metadata in [true, false] {
                    let (mut stream, _) = listener.accept().unwrap();
                    let mut buffer = [0u8; 4096];
                    let _ = stream.read(&mut buffer);
                    let body = if metadata {
                        format!(
                            r#"{{"id":"media{index}","attachments":[{{"type":"img","id":"mxc://x/{index}","mimeType":"image/png"}}]}}"#
                        )
                    } else {
                        format!("tiny image {index}")
                    };
                    write!(
                        stream,
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    )
                    .unwrap();
                }
            }
        });
        let api = Api::new(&BeeperConfig {
            base_url: base,
            token: "test".into(),
        })
        .unwrap();
        let root = tempfile::tempdir().unwrap();
        let dirs = AppDirs::under(root.path()).as_account();
        let paths: Vec<_> = (0..3)
            .map(|index| {
                api.download_media("chat", &format!("media{index}"), &dirs, true)
                    .unwrap()
            })
            .collect();
        server.join().unwrap();
        for (index, path) in paths.iter().enumerate() {
            assert_eq!(
                std::fs::read_to_string(path).unwrap(),
                format!("tiny image {index}")
            );
        }
    }

    #[test]
    fn unknown_length_media_never_leaves_a_file_above_cache_budget() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buffer = [0u8; 4096];
            let _ = stream.read(&mut buffer);
            let body = r#"{"id":"media","attachments":[{"type":"img","id":"mxc://x/a","mimeType":"image/png"}]}"#;
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            )
            .unwrap();
            drop(stream);
            let (mut stream, _) = listener.accept().unwrap();
            let _ = stream.read(&mut buffer);
            write!(stream, "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n").unwrap();
            let bytes = [7u8; 65536];
            for _ in 0..257 {
                if stream.write_all(&bytes).is_err() {
                    break;
                }
            }
        });
        let api = Api::new(&BeeperConfig {
            base_url: base,
            token: "test".into(),
        })
        .unwrap();
        let root = tempfile::tempdir().unwrap();
        let dirs = AppDirs::under(root.path()).as_account();
        set_cache_budget(&dirs, 16).unwrap();
        assert!(
            api.download_media("chat", "media", &dirs, false)
                .unwrap_err()
                .contains("“Cache limit”")
        );
        assert_eq!(measure_cache(&dirs).unwrap().bytes_total(), 0);
        assert!(
            std::fs::read_dir(dirs.media_cache_dir())
                .unwrap()
                .next()
                .is_none()
        );
        server.join().unwrap();
    }

    #[test]
    fn reminder_commands_use_server_contract_and_clear_route() {
        let (base_url, requests, stop) = start_stub();
        let dir = tempfile::tempdir().unwrap();
        let dirs = AppDirs::under(dir.path()).as_account();
        let (event_tx, event_rx) = std::sync::mpsc::channel();
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        let worker = std::thread::spawn(move || {
            run(
                BeeperConfig {
                    base_url,
                    token: "test".into(),
                },
                dirs,
                event_tx,
                rx,
                Waker::default(),
            )
        });
        collect_until(&event_rx, Duration::from_secs(5), &|e| {
            matches!(e, Event::Chats(_))
        });
        tx.send(Command::SetBeeperReminder {
            chat: "work/chat".into(),
            at: Some("2026-10-28T14:00:00Z".into()),
            unless_reply: false,
        })
        .unwrap();
        collect_until(
            &event_rx,
            Duration::from_secs(5),
            &|e| matches!(e, Event::Info(text) if text == REMINDER_SET),
        );
        tx.send(Command::SetBeeperReminder {
            chat: "work/chat".into(),
            at: None,
            unless_reply: false,
        })
        .unwrap();
        collect_until(
            &event_rx,
            Duration::from_secs(5),
            &|e| matches!(e, Event::Info(text) if text == REMINDER_CLEARED),
        );
        tx.send(Command::SetBeeperReminder {
            chat: "work/chat".into(),
            at: Some("invalid".into()),
            unless_reply: false,
        })
        .unwrap();
        collect_until(
            &event_rx,
            Duration::from_secs(5),
            &|e| matches!(e, Event::Info(text) if text.contains("Invalid reminder")),
        );
        tx.send(Command::Shutdown).unwrap();
        worker.join().unwrap();
        let requests = requests.lock().unwrap();
        let writes: Vec<_> = requests
            .iter()
            .filter(|(method, _, _)| method != "GET")
            .collect();
        assert_eq!(writes.len(), 2);
        assert_eq!(writes[0].0, "POST");
        assert_eq!(writes[1].0, "DELETE");
        assert!(
            writes
                .iter()
                .all(|(_, path, _)| path == "/v1/chats/work%2Fchat/reminders")
        );
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&writes[0].2).unwrap(),
            serde_json::json!({"reminder":{"remindAt":"2026-10-28T14:00:00Z","dismissOnIncomingMessage":false}})
        );
        stop.store(true, Ordering::Relaxed);
    }

    #[test]
    fn reaction_removal_uses_current_own_key_and_account() {
        let (base_url, requests, stop) = start_stub();
        let dir = tempfile::tempdir().unwrap();
        let dirs = AppDirs::under(dir.path()).as_account();
        let (event_tx, event_rx) = std::sync::mpsc::channel();
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        let worker = std::thread::spawn(move || {
            run(
                BeeperConfig {
                    base_url,
                    token: "test".into(),
                },
                dirs,
                event_tx,
                rx,
                Waker::default(),
            )
        });
        collect_until(&event_rx, Duration::from_secs(5), &|e| {
            matches!(e, Event::Chats(_))
        });
        tx.send(Command::Unreact {
            chat: "work/chat".into(),
            message: "m/4".into(),
            emoji: "👍".into(),
        })
        .unwrap();
        let events = collect_until(&event_rx, Duration::from_secs(5), &|e| {
            matches!(e, Event::MessageUpdated(_))
        });
        assert!(events.iter().any(|e| matches!(e, Event::MessageUpdated(m) if m.reactions.first().is_some_and(|r| r.from_me))));
        tx.send(Command::Shutdown).unwrap();
        worker.join().unwrap();
        let requests = requests.lock().unwrap();
        let writes: Vec<_> = requests
            .iter()
            .filter(|(method, _, _)| method != "GET")
            .collect();
        assert_eq!(writes.len(), 1);
        assert_eq!(writes[0].0, "DELETE");
        assert_eq!(
            writes[0].1,
            "/v1/chats/work%2Fchat/messages/m%2F4/reactions/%F0%9F%91%8D"
        );
        stop.store(true, Ordering::Relaxed);
    }

    #[test]
    fn a_change_chat_patch_reads_the_returned_chat() {
        let (base, _requests, stop) = start_stub();
        let api = Api::new(&BeeperConfig {
            base_url: base,
            token: "test".into(),
        })
        .unwrap();
        assert_eq!(
            api.change_chat("work/chat", "isMuted", true).unwrap(),
            Some(true)
        );
        assert_eq!(
            api.change_chat("work/chat", "isPinned", true).unwrap(),
            Some(false)
        );
        // A field the answer does not carry stays unknown, not a refusal.
        assert_eq!(
            api.change_chat("work/chat", "isLowPriority", true).unwrap(),
            None
        );
        stop.store(true, Ordering::Relaxed);
    }

    #[test]
    fn a_contradicting_synced_state_earns_one_named_report() {
        // Agreement stays quiet; contradiction names where the intent holds.
        assert!(Api::unconfirmed_state("isMuted", true, true, true).is_none());
        let report = Api::unconfirmed_state("isMuted", true, false, true).unwrap();
        assert!(report.contains("hasn't confirmed the mute"));
        assert!(report.contains("still holds in Solmu"));
        let report = Api::unconfirmed_state("isArchived", false, true, false).unwrap();
        assert!(report.contains("hasn't confirmed the unarchive"));
        assert!(report.contains("check the chat before relying on it"));
    }

    #[test]
    fn get_chat_reads_one_chats_own_record() {
        let (base, _requests, stop) = start_stub();
        let api = Api::new(&BeeperConfig {
            base_url: base,
            token: "test".into(),
        })
        .unwrap();
        let chat = api.get_chat("work/chat").unwrap();
        assert_eq!(chat.id, "work/chat");
        assert!(!chat.is_muted);
        stop.store(true, Ordering::Relaxed);
    }

    #[test]
    fn readonly_worker_refuses_new_chat_and_message_mutations() {
        // Boundary coverage does not rely on a process-global environment flag.
        let (base, requests, stop) = start_stub();
        let mut api = Api::new(&BeeperConfig {
            base_url: base,
            token: "test".into(),
        })
        .unwrap();
        api.read_only = true;
        for (method, path, body) in [
            (
                reqwest::Method::PATCH,
                "/v1/chats/x",
                Some(serde_json::json!({"isMuted":true})),
            ),
            (
                reqwest::Method::PUT,
                "/v1/chats/x/messages/y",
                Some(serde_json::json!({"text":"no"})),
            ),
            (
                reqwest::Method::DELETE,
                "/v1/chats/x/messages/y?forEveryone=true",
                None,
            ),
            (
                reqwest::Method::DELETE,
                "/v1/chats/x/messages/y/reactions/key",
                None,
            ),
        ] {
            assert!(api.mutate(method, path, body).is_err());
        }
        assert!(
            api.post(
                "/v1/chats/x/reminders",
                serde_json::json!({"reminder":{"remindAt":"2026-10-28T14:00:00Z"}})
            )
            .is_err()
        );
        assert!(
            api.mutate(reqwest::Method::DELETE, "/v1/chats/x/reminders", None)
                .is_err()
        );
        assert!(
            api.post("/v1/chats/x/archive", serde_json::json!({"archived":true}))
                .is_err()
        );
        assert!(
            api.post(
                "/v1/chats/x/messages/y/reactions",
                serde_json::json!({"reactionKey":"👍"})
            )
            .is_err()
        );
        assert!(requests.lock().unwrap().is_empty());
        stop.store(true, Ordering::Relaxed);
    }

    #[test]
    fn reaction_source_accepts_absent_ids_but_rejects_conflicting_ids() {
        let chat: BeeperChat =
            serde_json::from_value(serde_json::json!({"id":"chat","accountID":"work"})).unwrap();
        for (wire_chat, wire_account, expected) in [
            ("", "", true),
            ("chat", "", true),
            ("", "work", true),
            ("chat", "work", true),
            ("other", "work", false),
            ("chat", "other", false),
        ] {
            let wire: BeeperMessage = serde_json::from_value(
                serde_json::json!({"id":"message","chatID":wire_chat,"accountID":wire_account}),
            )
            .unwrap();
            assert_eq!(
                reaction_source_matches(&wire, &chat, "chat"),
                expected,
                "{wire_chat}/{wire_account}"
            );
            assert!(!reaction_source_matches(&wire, &chat, "other"));
        }
    }

    #[test]
    fn chat_self_identity_marks_and_removes_bridged_own_reaction() {
        let (base, _, stop) = start_stub();
        let api = Api::new(&BeeperConfig {
            base_url: base,
            token: "test".into(),
        })
        .unwrap();
        api.own_ids
            .lock()
            .unwrap()
            .insert("work".into(), "account-self".into());
        let chat: BeeperChat = serde_json::from_value(serde_json::json!({"id":"chat", "accountID":"work", "participants":{"items":[{"id":"bridge-self", "isSelf":true},{"id":"other", "isSelf":false}]}})).unwrap();
        api.map_chat(&chat, &|_| "network".into());
        let wire: BeeperMessage = serde_json::from_value(serde_json::json!({"id":"message", "chatID":"chat", "accountID":"work", "reactions":[{"participantID":"bridge-self","reactionKey":"❤️","emoji":true},{"participantID":"other","reactionKey":"👍","emoji":true}]})).unwrap();
        let mapped = api.map_message(&wire, "chat");
        assert!(mapped.reactions[0].from_me);
        assert!(!mapped.reactions[1].from_me);
        assert_eq!(
            current_own_reaction_key(&wire, &chat, Some("account-self"), "❤️").as_deref(),
            Some("❤️")
        );
        assert_eq!(
            current_own_reaction_key(&wire, &chat, Some("account-self"), "👍"),
            None,
            "someone else's"
        );
        assert!(!api.is_us("other-account", "chat", "bridge-self"));
        assert!(!api.is_us("work", "other-chat", "bridge-self"));
        let no_self: BeeperChat = serde_json::from_value(serde_json::json!({"id":"chat", "accountID":"work", "participants":{"items":[{"id":"other","isSelf":false}]}})).unwrap();
        assert_eq!(
            current_own_reaction_key(&wire, &no_self, Some("unknown-self"), "❤️"),
            None
        );
        stop.store(true, Ordering::Relaxed);
    }

    #[test]
    fn own_reactions_follow_message_account_not_first_account() {
        let (base, _, stop) = start_stub();
        let api = Api::new(&BeeperConfig {
            base_url: base,
            token: "test".into(),
        })
        .unwrap();
        api.accounts().unwrap();
        let wire: BeeperMessage = serde_json::from_value(
            serde_json::json!({"id":"r", "accountID":"local-whatsapp*ba*222", "reactions":[
                {"participantID":"@me-work:beeper.local","reactionKey":"👍","emoji":true},
                {"participantID":"@me:beeper.local","reactionKey":"❤️","emoji":true}
            ]}),
        )
        .unwrap();
        let mapped = api.map_message(&wire, "chat");
        assert!(mapped.reactions[0].from_me);
        assert!(!mapped.reactions[1].from_me);
        stop.store(true, Ordering::Relaxed);
    }

    #[test]
    fn backend_command_dispatch_routes_archive_mute_pin_edit_delete_reaction() {
        let (base_url, requests, stop) = start_stub();
        let dir = tempfile::tempdir().unwrap();
        let dirs = AppDirs::under(dir.path()).as_account();
        let (event_tx, event_rx) = std::sync::mpsc::channel();
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        let worker = std::thread::spawn(move || {
            run(
                BeeperConfig {
                    base_url,
                    token: "test".into(),
                },
                dirs,
                event_tx,
                rx,
                Waker::default(),
            )
        });
        collect_until(&event_rx, Duration::from_secs(5), &|e| {
            matches!(e, Event::Chats(_))
        });
        for command in [
            Command::SetArchived("work/chat".into(), true),
            Command::SetPinned("work/chat".into(), true),
            Command::SetMuted("work/chat".into(), Some(0)),
            Command::EditText {
                chat: "work/chat".into(),
                id: "m/1".into(),
                text: "edited".into(),
                mentions: vec![],
            },
            Command::DeleteLocal {
                chat: "work/chat".into(),
                id: "m/2".into(),
            },
            Command::Revoke {
                chat: "work/chat".into(),
                id: "m/3".into(),
            },
            Command::React {
                chat: "work/chat".into(),
                message: "m/4".into(),
                emoji: "👍".into(),
            },
        ] {
            tx.send(command).unwrap();
        }
        let started = Instant::now();
        while requests
            .lock()
            .unwrap()
            .iter()
            .filter(|(method, _, _)| method != "GET")
            .count()
            < 7
            && started.elapsed() < Duration::from_secs(5)
        {
            std::thread::sleep(Duration::from_millis(20));
        }
        tx.send(Command::Shutdown).unwrap();
        worker.join().unwrap();
        let requests = requests.lock().unwrap();
        let writes: Vec<_> = requests
            .iter()
            .filter(|(method, _, _)| method != "GET")
            .collect();
        assert_eq!(writes.len(), 7);
        assert!(
            writes
                .iter()
                .all(|(_, path, _)| path.starts_with("/v1/chats/work%2Fchat"))
        );
        assert!(writes.iter().any(|(method,path,_)| method == "DELETE" && path.ends_with("?forEveryone=false")));
        assert!(
            writes
                .iter()
                .any(|(method, path, _)| method == "DELETE" && path.ends_with("?forEveryone=true"))
        );
        stop.store(true, Ordering::Relaxed);
    }

    #[test]
    fn cache_eviction_only_touches_disposable_owned_files() {
        let root = tempfile::tempdir().unwrap();
        let dirs = AppDirs::under(root.path()).as_account();
        std::fs::create_dir_all(dirs.media_cache_dir()).unwrap();
        std::fs::create_dir_all(&dirs.state).unwrap();
        std::fs::write(dirs.archive_db(), b"message history").unwrap();
        let folder = dirs.media_cache_dir();
        std::fs::write(folder.join("saved-user-download.pdf"), b"saved").unwrap();
        std::fs::write(folder.join("beeper-old.jpg"), [1u8; 8]).unwrap();
        std::thread::sleep(Duration::from_millis(20));
        std::fs::write(folder.join("beeper-new.jpg"), [2u8; 8]).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(dirs.archive_db(), folder.join("beeper-linked.db")).unwrap();
        downloads::Cache::default().trim(&dirs, 8).unwrap();
        assert!(!folder.join("beeper-old.jpg").exists());
        assert!(folder.join("beeper-new.jpg").exists());
        assert_eq!(measure_cache(&dirs).unwrap().bytes_total(), 8);
        downloads::Cache::default().trim(&dirs, 0).unwrap();
        assert!(dirs.archive_db().exists());
        assert!(folder.join("saved-user-download.pdf").exists());
        assert_eq!(measure_cache(&dirs).unwrap().bytes_total(), 0);
        assert_eq!(cache_budget(&dirs), 256 * 1024 * 1024);
        set_cache_budget(&dirs, 64).unwrap();
        assert_eq!(cache_budget(&dirs), 64 * 1024 * 1024);
    }

    #[test]
    fn account_identity_is_not_a_display_label() {
        let one: BeeperChat = serde_json::from_str(
            r#"{"id":"a","accountID":"one","network":"WhatsApp","title":"Same"}"#,
        )
        .unwrap();
        let two: BeeperChat = serde_json::from_str(
            r#"{"id":"b","accountID":"two","network":"WhatsApp","title":"Same"}"#,
        )
        .unwrap();
        assert_eq!(
            map_chat(&one, &|_| "Same".into())
                .backend_account
                .as_deref(),
            Some("one")
        );
        assert_eq!(
            map_chat(&two, &|_| "Same".into())
                .backend_account
                .as_deref(),
            Some("two")
        );
    }

    #[test]
    fn chat_and_message_changes_use_exact_sdk_verbs_and_fields() {
        let (base, reqs, stop) = start_stub();
        let api = Api::new(&BeeperConfig {
            base_url: base,
            token: "test".into(),
        })
        .unwrap();
        api.change_chat("chat/a", "isPinned", true).unwrap();
        api.change_chat("chat/a", "isMuted", false).unwrap();
        api.post(
            "/v1/chats/chat%2Fa/archive",
            serde_json::json!({"archived":true}),
        )
        .unwrap();
        api.mutate(
            reqwest::Method::PUT,
            "/v1/chats/chat%2Fa/messages/m%2F1",
            Some(serde_json::json!({"text":"edited"})),
        )
        .unwrap();
        api.mutate(
            reqwest::Method::DELETE,
            "/v1/chats/chat%2Fa/messages/m%2F1?forEveryone=false",
            None,
        )
        .unwrap();
        api.post(
            "/v1/chats/chat%2Fa/messages/m%2F1/reactions",
            serde_json::json!({"reactionKey":"👍"}),
        )
        .unwrap();
        let captured = reqs.lock().unwrap();
        assert_eq!(captured[0].0, "PATCH");
        assert_eq!(captured[0].1, "/v1/chats/chat%2Fa");
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&captured[0].2).unwrap(),
            serde_json::json!({"isPinned":true})
        );
        assert_eq!(captured[3].0, "PUT");
        assert_eq!(captured[4].0, "DELETE");
        assert!(captured[4].1.ends_with("?forEveryone=false"));
        let mut readonly = api.clone();
        readonly.read_only = true;
        assert!(readonly.change_chat("x", "isPinned", true).is_err());
        assert!(
            readonly
                .mutate(reqwest::Method::DELETE, "/x", None)
                .is_err()
        );
        assert_eq!(captured.len(), 6);
        stop.store(true, Ordering::Relaxed);
    }

    #[test]
    fn deleting_every_part_of_one_bridge_message_reports_success_for_each() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let message_gets = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let stop = Arc::new(AtomicBool::new(false));
        let (gets2, stop2) = (message_gets.clone(), stop.clone());
        let server = std::thread::spawn(move || {
            while !stop2.load(Ordering::Relaxed) {
                let Ok((mut stream, _)) = listener.accept() else {
                    std::thread::sleep(Duration::from_millis(5));
                    continue;
                };
                let gets2 = gets2.clone();
                std::thread::spawn(move || {
                    // An accepted socket inherits the listener's non-blocking mode on macOS.
                    stream.set_nonblocking(false).unwrap();
                    let mut buffer = [0u8; 4096];
                    let length = stream.read(&mut buffer).unwrap();
                    let request = String::from_utf8_lossy(&buffer[..length]);
                    let path = request.split_whitespace().nth(1).unwrap_or("");
                    let body = if request.starts_with("DELETE ") {
                        "{}".to_string()
                    } else if path == "/v1/accounts" {
                        ACCOUNTS_JSON.to_string()
                    } else if path.starts_with("/v1/chats?") {
                        CHATS_JSON.to_string()
                    } else if path == "/v1/chats/chat" {
                        r#"{"id":"chat","accountID":"bridge","capabilities":{"deleteForMe":true}}"#
                            .to_string()
                    } else if path == "/v1/chats/chat/messages/album-1" {
                        if gets2.fetch_add(1, Ordering::Relaxed) == 0 {
                            r#"{"id":"album-1","chatID":"chat","accountID":"bridge","text":"hi"}"#
                                .to_string()
                        } else {
                            // The first part's delete already removed the
                            // bridge message: the next part meets its tombstone.
                            r#"{"id":"album-1","chatID":"chat","accountID":"bridge","isDeleted":true}"#
                                .to_string()
                        }
                    } else if path.starts_with("/v1/chats/chat/messages") {
                        r#"{"items":[],"hasMore":false}"#.to_string()
                    } else {
                        "{}".to_string()
                    };
                    let _ = write!(
                        stream,
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                });
            }
        });
        let dir = tempfile::tempdir().unwrap();
        let dirs = AppDirs::under(dir.path()).as_account();
        let (event_tx, event_rx) = std::sync::mpsc::channel();
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        std::thread::spawn({
            let base = base.clone();
            move || {
                run(
                    BeeperConfig {
                        base_url: base,
                        token: "test".into(),
                    },
                    dirs,
                    event_tx,
                    rx,
                    Waker::default(),
                )
            }
        });
        collect_until(&event_rx, Duration::from_secs(5), &|e| {
            matches!(e, Event::Chats(_))
        });
        // Two parts of one bridge message are selected and deleted together.
        let expected = crate::merged::Member {
            origin: base,
            account: "bridge".into(),
            chat: "chat".into(),
        };
        for request in 0..2u64 {
            tx.send(Command::BatchDelete {
                request,
                expected: expected.clone(),
                chat: "chat".into(),
                id: "album-1#att2".into(),
                everyone: false,
            })
            .unwrap();
        }
        let events = collect_until(&event_rx, Duration::from_secs(10), &|e| {
            matches!(
                e,
                Event::MutationResult {
                    request: Some(1),
                    result: Ok(()),
                    ..
                }
            )
        });
        for done in 0..2u64 {
            assert!(
                events.iter().any(|e| matches!(
                    e,
                    Event::MutationResult {
                        request: r,
                        result: Ok(()),
                        ..
                    } if *r == Some(done)
                )),
                "delete request {done} reports success, not a false failure from the tombstone"
            );
        }
        stop.store(true, Ordering::Relaxed);
        let _ = server.join();
    }

    #[test]
    fn slow_media_does_not_block_control_commands() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let read_seen = Arc::new(AtomicBool::new(false));
        let media_started = Arc::new(AtomicBool::new(false));
        let stop = Arc::new(AtomicBool::new(false));
        let (read2, media2, stop2) = (read_seen.clone(), media_started.clone(), stop.clone());
        let server = std::thread::spawn(move || {
            while !stop2.load(Ordering::Relaxed) {
                let Ok((mut stream, _)) = listener.accept() else {
                    std::thread::sleep(Duration::from_millis(5));
                    continue;
                };
                let (read2, media2) = (read2.clone(), media2.clone());
                std::thread::spawn(move || {
                    // An accepted socket inherits the listener's non-blocking mode on macOS.
                    stream.set_nonblocking(false).unwrap();
                    let mut buffer = [0u8; 4096];
                    let length = stream.read(&mut buffer).unwrap();
                    let request = String::from_utf8_lossy(&buffer[..length]);
                    let path = request.split_whitespace().nth(1).unwrap_or("");
                    let body = if path.contains("/assets/serve") {
                        media2.store(true, Ordering::Relaxed);
                        std::thread::sleep(Duration::from_secs(2));
                        "image"
                    } else if path.ends_with("/messages/media") {
                        r#"{"id":"media","attachments":[{"type":"img","id":"mxc://x/a"}]}"#
                    } else if path == "/v1/accounts" {
                        ACCOUNTS_JSON
                    } else if path.starts_with("/v1/chats?") {
                        CHATS_JSON
                    } else {
                        if request.starts_with("POST ") && path.ends_with("/read") {
                            read2.store(true, Ordering::Relaxed);
                        }
                        "{}"
                    };
                    let _ = write!(
                        stream,
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                });
            }
        });
        let dir = tempfile::tempdir().unwrap();
        let dirs = AppDirs::under(dir.path()).as_account();
        let (event_tx, event_rx) = std::sync::mpsc::channel();
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        let worker = std::thread::spawn(move || {
            run(
                BeeperConfig {
                    base_url: base,
                    token: "test".into(),
                },
                dirs,
                event_tx,
                rx,
                Waker::default(),
            )
        });
        collect_until(&event_rx, Duration::from_secs(5), &|e| {
            matches!(e, Event::Chats(_))
        });
        tx.send(Command::Download {
            manual: false,
            card: None,
            chat: "chat".into(),
            message: "media".into(),
        })
        .unwrap();
        let deadline = Instant::now();
        while !media_started.load(Ordering::Relaxed) && deadline.elapsed() < Duration::from_secs(3)
        {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(media_started.load(Ordering::Relaxed));
        tx.send(Command::MarkRead {
            chat: "chat".into(),
            receipts: true,
        })
        .unwrap();
        let deadline = Instant::now();
        while !read_seen.load(Ordering::Relaxed) && deadline.elapsed() < Duration::from_millis(800)
        {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(
            read_seen.load(Ordering::Relaxed),
            "Control command blocked on media stream"
        );
        collect_until(&event_rx, Duration::from_secs(4), &|e| {
            matches!(e, Event::Media { .. })
        });
        tx.send(Command::Shutdown).unwrap();
        worker.join().unwrap();
        stop.store(true, Ordering::Relaxed);
        server.join().unwrap();
    }

    #[test]
    fn slow_upload_does_not_block_control_commands() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let read_seen = Arc::new(AtomicBool::new(false));
        let upload_started = Arc::new(AtomicBool::new(false));
        let stop = Arc::new(AtomicBool::new(false));
        let (read2, media2, stop2) = (read_seen.clone(), upload_started.clone(), stop.clone());
        let server = std::thread::spawn(move || {
            while !stop2.load(Ordering::Relaxed) {
                let Ok((mut stream, _)) = listener.accept() else {
                    std::thread::sleep(Duration::from_millis(5));
                    continue;
                };
                let (read2, media2) = (read2.clone(), media2.clone());
                std::thread::spawn(move || {
                    // An accepted socket inherits the listener's non-blocking mode on macOS.
                    stream.set_nonblocking(false).unwrap();
                    let mut buffer = [0u8; 4096];
                    let length = stream.read(&mut buffer).unwrap();
                    let request = String::from_utf8_lossy(&buffer[..length]);
                    let path = request.split_whitespace().nth(1).unwrap_or("");
                    let body = if path.contains("/assets/upload") {
                        media2.store(true, Ordering::Relaxed);
                        std::thread::sleep(Duration::from_secs(2));
                        r#"{"uploadID":"slow-upload"}"#
                    } else if request.starts_with("POST ") && path.ends_with("/messages") {
                        r#"{"pendingMessageID":"pending-upload","chatID":"chat"}"#
                    } else if path.ends_with("/messages/media") {
                        r#"{"id":"media","attachments":[{"type":"img","id":"mxc://x/a"}]}"#
                    } else if path == "/v1/accounts" {
                        ACCOUNTS_JSON
                    } else if path.starts_with("/v1/chats?") {
                        CHATS_JSON
                    } else {
                        if request.starts_with("POST ") && path.ends_with("/read") {
                            read2.store(true, Ordering::Relaxed);
                        }
                        "{}"
                    };
                    let _ = write!(
                        stream,
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                });
            }
        });
        let dir = tempfile::tempdir().unwrap();
        let dirs = AppDirs::under(dir.path()).as_account();
        let (event_tx, event_rx) = std::sync::mpsc::channel();
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        let worker = std::thread::spawn(move || {
            run(
                BeeperConfig {
                    base_url: base,
                    token: "test".into(),
                },
                dirs,
                event_tx,
                rx,
                Waker::default(),
            )
        });
        collect_until(&event_rx, Duration::from_secs(5), &|e| {
            matches!(e, Event::Chats(_))
        });
        let path = dir.path().join("small.txt");
        std::fs::write(&path, b"test").unwrap();
        tx.send(Command::SendFiles {
            chat: "chat".into(),
            paths: vec![path],
            documents: true,
            view_once: false,
            caption: None,
            mentions: vec![],
            quoting: None,
        })
        .unwrap();
        let deadline = Instant::now();
        while !upload_started.load(Ordering::Relaxed) && deadline.elapsed() < Duration::from_secs(3)
        {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(upload_started.load(Ordering::Relaxed));
        tx.send(Command::MarkRead {
            chat: "chat".into(),
            receipts: true,
        })
        .unwrap();
        let deadline = Instant::now();
        while !read_seen.load(Ordering::Relaxed) && deadline.elapsed() < Duration::from_millis(800)
        {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(
            read_seen.load(Ordering::Relaxed),
            "Control command blocked on upload stream"
        );
        std::thread::sleep(Duration::from_secs(3));
        tx.send(Command::Shutdown).unwrap();
        worker.join().unwrap();
        stop.store(true, Ordering::Relaxed);
        server.join().unwrap();
    }

    #[test]
    fn empty_chat_without_cursor_is_still_polled() {
        let (base_url, requests, stop) = start_stub();
        let api = Api::new(&BeeperConfig {
            base_url,
            token: "test".into(),
        })
        .unwrap();
        let chat = "!fam:beeper.local".to_string();
        let mut cursors = HashMap::new();
        cursors.insert(
            chat.clone(),
            ChatCursors {
                oldest: None,
                newest: None,
                has_more_older: false,
            },
        );
        let events = std::sync::Mutex::new(Vec::new());
        poll_newer(&api, &chat, &mut cursors, &mut HashSet::new(), &|e| {
            events.lock().unwrap().push(e)
        });
        assert!(!requests.lock().unwrap().is_empty());
        assert!(
            events
                .lock()
                .unwrap()
                .iter()
                .any(|e| matches!(e, Event::Messages { .. }))
        );
        stop.store(true, Ordering::Relaxed);
    }

    #[test]
    fn readonly_blocks_every_post_at_http_boundary() {
        let (base_url, requests, stop) = start_stub();
        let mut api = Api::new(&BeeperConfig {
            base_url,
            token: "test".into(),
        })
        .unwrap();
        api.read_only = true;
        assert!(api.mark_read("chat").is_err());
        assert!(api.mark_unread("chat").is_err());
        assert!(api.typing("chat", true).is_err());
        assert!(api.send_text("chat", "hello", None, &[]).is_err());
        assert!(
            api.send_file("chat", std::path::Path::new("missing"), false, None)
                .is_err()
        );
        assert!(requests.lock().unwrap().is_empty());
        stop.store(true, Ordering::Relaxed);
    }

    #[test]
    fn attachment_upload_then_send_routes_to_selected_chat_only() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let worker = std::thread::spawn(move || {
            for index in 0..2 {
                let (mut stream, _) = listener.accept().unwrap();
                let mut buffer = [0u8; 8192];
                let length = stream.read(&mut buffer).unwrap();
                let request = String::from_utf8_lossy(&buffer[..length]);
                let body = if index == 0 {
                    assert!(request.starts_with("POST /v1/assets/upload "));
                    assert!(request.contains("\r\n\r\nhello\r\n"));
                    r#"{"uploadID":"upload-one"}"#
                } else {
                    assert!(request.starts_with("POST /v1/chats/work-account-chat/messages "));
                    assert!(
                        request.contains("upload-one")
                            && request.contains("caption")
                            && request.contains("file")
                    );
                    r#"{"pendingMessageID":"pending-one","chatID":"work-account-chat"}"#
                };
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                )
                .unwrap();
            }
        });
        let api = Api::new(&BeeperConfig {
            base_url: base,
            token: "test".into(),
        })
        .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("hello.txt");
        std::fs::write(&path, b"hello").unwrap();
        let accepted = api
            .send_file("work-account-chat", &path, true, Some("caption"))
            .unwrap();
        assert_eq!(accepted.chat, "work-account-chat");
        worker.join().unwrap();
    }

    /// A file goes up as multipart form data, not as base64 JSON. Beeper
    /// Server rejects the base64 JSON body above roughly 10 MB (an 8 MB file
    /// came back 413) while the multipart endpoint takes the same file.
    #[test]
    fn attachment_upload_is_multipart_with_the_raw_bytes() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let file: Vec<u8> = (0..1_000_000u32).map(|n| (n % 251) as u8).collect();
        let expected = file.clone();
        let worker = std::thread::spawn(move || {
            for index in 0..2 {
                let (mut stream, _) = listener.accept().unwrap();
                let mut data = Vec::new();
                let mut chunk = [0u8; 65536];
                let (head_end, length) = loop {
                    let read = stream.read(&mut chunk).unwrap();
                    assert!(read > 0, "request ended early");
                    data.extend_from_slice(&chunk[..read]);
                    if let Some(at) = data.windows(4).position(|w| w == b"\r\n\r\n") {
                        let head = String::from_utf8_lossy(&data[..at]).to_ascii_lowercase();
                        let length = head
                            .lines()
                            .find_map(|l| l.strip_prefix("content-length: "))
                            .and_then(|v| v.trim().parse::<usize>().ok())
                            .unwrap_or(0);
                        break (at + 4, length);
                    }
                };
                while data.len() < head_end + length {
                    let read = stream.read(&mut chunk).unwrap();
                    assert!(read > 0, "body ended early");
                    data.extend_from_slice(&chunk[..read]);
                }
                let head = String::from_utf8_lossy(&data[..head_end]).to_string();
                let body = if index == 0 {
                    assert!(
                        head.starts_with("POST /v1/assets/upload "),
                        "multipart endpoint, got: {}",
                        head.lines().next().unwrap_or("")
                    );
                    assert!(
                        head.to_ascii_lowercase()
                            .contains("content-type: multipart/form-data; boundary="),
                        "multipart content type"
                    );
                    let payload = &data[head_end..];
                    assert!(
                        payload
                            .windows(expected.len())
                            .any(|w| w == expected.as_slice()),
                        "the file's raw bytes are in the body"
                    );
                    assert!(
                        payload.len() < expected.len() + 2048,
                        "no base64 growth: {} bytes for {}",
                        payload.len(),
                        expected.len()
                    );
                    assert!(String::from_utf8_lossy(payload).contains("name=\"file\""));
                    r#"{"uploadID":"upload-multipart"}"#
                } else {
                    assert!(head.starts_with("POST /v1/chats/chat/messages "));
                    assert!(
                        String::from_utf8_lossy(&data[head_end..]).contains("upload-multipart")
                    );
                    r#"{"pendingMessageID":"pending-multipart","chatID":"chat"}"#
                };
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                )
                .unwrap();
            }
        });
        let api = Api::new(&BeeperConfig {
            base_url: base,
            token: "test".into(),
        })
        .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("clip.mp4");
        std::fs::write(&path, &file).unwrap();
        api.send_file("chat", &path, false, None).unwrap();
        worker.join().unwrap();
    }

    /// A server without the multipart endpoint (404 or 405) still gets the
    /// file through the base64 JSON endpoint.
    #[test]
    fn a_server_without_the_multipart_endpoint_gets_the_base64_upload() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let worker = std::thread::spawn(move || {
            for index in 0..3 {
                let (mut stream, _) = listener.accept().unwrap();
                let mut buffer = [0u8; 8192];
                let length = stream.read(&mut buffer).unwrap();
                let request = String::from_utf8_lossy(&buffer[..length]);
                let (status, body) = match index {
                    0 => {
                        assert!(request.starts_with("POST /v1/assets/upload "));
                        ("404 Not Found", "{}")
                    }
                    1 => {
                        assert!(request.starts_with("POST /v1/assets/upload/base64 "));
                        assert!(request.contains("aGVsbG8="));
                        ("200 OK", r#"{"uploadID":"upload-fallback"}"#)
                    }
                    _ => {
                        assert!(request.starts_with("POST /v1/chats/chat/messages "));
                        assert!(request.contains("upload-fallback"));
                        (
                            "200 OK",
                            r#"{"pendingMessageID":"pending-fallback","chatID":"chat"}"#,
                        )
                    }
                };
                write!(
                    stream,
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                )
                .unwrap();
            }
        });
        let api = Api::new(&BeeperConfig {
            base_url: base,
            token: "test".into(),
        })
        .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("hello.txt");
        std::fs::write(&path, b"hello").unwrap();
        api.send_file("chat", &path, true, None).unwrap();
        worker.join().unwrap();
    }

    #[test]
    fn the_multipart_body_keeps_the_name_safe_and_the_boundary_out_of_the_file() {
        let (boundary, body) =
            multipart_upload_body(b"data", "a\"b\r\nc.txt", Some("audio/ogg; codecs=opus"));
        let text = String::from_utf8_lossy(&body);
        assert!(text.contains("filename=\"a_b__c.txt\""));
        assert!(text.contains("name=\"fileName\"\r\n\r\na\"b  c.txt\r\n"));
        assert!(text.contains("name=\"mimeType\"\r\n\r\naudio/ogg; codecs=opus\r\n"));
        assert!(text.ends_with(&format!("\r\n--{boundary}--\r\n")));
        // Each upload gets its own boundary.
        let (first, _) = multipart_upload_body(b"", "x", None);
        let (second, _) = multipart_upload_body(first.as_bytes(), "x", None);
        assert_ne!(first, second);
    }

    #[test]
    fn attachment_send_omits_the_text_field_without_a_caption() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let worker = std::thread::spawn(move || {
            for index in 0..2 {
                let (mut stream, _) = listener.accept().unwrap();
                let mut buffer = [0u8; 8192];
                let length = stream.read(&mut buffer).unwrap();
                let request = String::from_utf8_lossy(&buffer[..length]);
                let body = if index == 0 {
                    assert!(request.starts_with("POST /v1/assets/upload "));
                    r#"{"uploadID":"upload-no-caption"}"#
                } else {
                    assert!(request.starts_with("POST /v1/chats/chat/messages "));
                    assert!(request.contains("upload-no-caption"));
                    // An explicit null text is not the contract's optional
                    // string; without a caption the field goes away.
                    assert!(!request.contains("\"text\""));
                    r#"{"pendingMessageID":"pending-no-caption","chatID":"chat"}"#
                };
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                )
                .unwrap();
            }
        });
        let api = Api::new(&BeeperConfig {
            base_url: base,
            token: "test".into(),
        })
        .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("hello.txt");
        std::fs::write(&path, b"hello").unwrap();
        let accepted = api.send_file("chat", &path, false, None).unwrap();
        assert_eq!(accepted.pending_id, "pending-no-caption");
        worker.join().unwrap();
    }

    #[test]
    fn attachment_send_error_names_the_rejected_field() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let worker = std::thread::spawn(move || {
            for index in 0..2 {
                let (mut stream, _) = listener.accept().unwrap();
                let mut buffer = [0u8; 8192];
                let length = stream.read(&mut buffer).unwrap();
                let _ = String::from_utf8_lossy(&buffer[..length]);
                let (status, body) = if index == 0 {
                    ("200 OK", r#"{"uploadID":"upload-refused"}"#)
                } else {
                    (
                        "400 Bad Request",
                        r#"{"error":{"path":["text"],"message":"expected string, received null","input":"REDACTED-CONTENT"}}"#,
                    )
                };
                write!(
                    stream,
                    "HTTP/1.1 {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    status,
                    body.len(),
                    body
                )
                .unwrap();
            }
        });
        let api = Api::new(&BeeperConfig {
            base_url: base,
            token: "test".into(),
        })
        .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("hello.txt");
        std::fs::write(&path, b"hello").unwrap();
        let error = api.send_file("chat", &path, false, None).unwrap_err();
        assert!(error.contains("400"), "{error}");
        assert!(error.contains("invalid field text"), "{error}");
        // The server's message/input values never reach the error.
        assert!(!error.contains("REDACTED-CONTENT"), "{error}");
        worker.join().unwrap();
    }

    #[test]
    fn attachment_send_error_names_rejected_mentions() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let worker = std::thread::spawn(move || {
            for index in 0..2 {
                let (mut stream, _) = listener.accept().unwrap();
                let mut buffer = [0u8; 8192];
                let _ = stream.read(&mut buffer).unwrap();
                let (status, body) = if index == 0 {
                    ("200 OK", r#"{"uploadID":"upload-refused"}"#)
                } else {
                    (
                        "400 Bad Request",
                        r#"{"error":{"path":["mentions",0],"message":"unknown user","input":"REDACTED-CONTENT"}}"#,
                    )
                };
                write!(
                    stream,
                    "HTTP/1.1 {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    status,
                    body.len(),
                    body
                )
                .unwrap();
            }
        });
        let api = Api::new(&BeeperConfig {
            base_url: base,
            token: "test".into(),
        })
        .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("hello.txt");
        std::fs::write(&path, b"hello").unwrap();
        let error = api.send_file("chat", &path, false, None).unwrap_err();
        assert!(error.contains("invalid field mentions"), "{error}");
        assert!(!error.contains("REDACTED-CONTENT"), "{error}");
        worker.join().unwrap();
    }

    /// Requests the stub has recorded: method, path and body.
    type Recorded = [(String, String, String)];

    /// Runs the worker against the stub, sends `command`, and returns the
    /// events seen until `done`, with the message bodies posted to chats.
    fn send_files_through_stub(
        command: Command,
        done: &dyn Fn(&Recorded, &[Event]) -> bool,
    ) -> (Vec<Event>, Vec<serde_json::Value>) {
        let (base_url, requests, stop) = start_stub();
        let dir = tempfile::tempdir().unwrap();
        let dirs = AppDirs::under(dir.path()).as_account();
        let (event_tx, event_rx) = std::sync::mpsc::channel();
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        let worker = std::thread::spawn(move || {
            run(
                BeeperConfig {
                    base_url,
                    token: "test".into(),
                },
                dirs,
                event_tx,
                rx,
                Waker::default(),
            )
        });
        collect_until(&event_rx, Duration::from_secs(5), &|e| {
            matches!(e, Event::Chats(_))
        });
        tx.send(command).unwrap();
        let start = Instant::now();
        let mut events: Vec<Event> = Vec::new();
        while start.elapsed() < Duration::from_secs(8) && !done(&requests.lock().unwrap(), &events)
        {
            if let Ok(event) = event_rx.recv_timeout(Duration::from_millis(50)) {
                events.push(event);
            }
        }
        events.extend(event_rx.try_iter());
        tx.send(Command::Shutdown).unwrap();
        worker.join().unwrap();
        stop.store(true, Ordering::Relaxed);
        let sends = requests
            .lock()
            .unwrap()
            .iter()
            .filter(|(method, path, _)| {
                method == "POST" && path.starts_with("/v1/chats/") && path.ends_with("/messages")
            })
            .map(|(_, _, body)| serde_json::from_str(body).unwrap())
            .collect();
        (events, sends)
    }

    fn posted_messages(requests: &Recorded) -> usize {
        requests
            .iter()
            .filter(|(method, path, _)| {
                method == "POST" && path.starts_with("/v1/chats/") && path.ends_with("/messages")
            })
            .count()
    }

    #[test]
    fn a_captioned_file_batch_posts_its_mentions_with_the_caption_only() {
        let dir = tempfile::tempdir().unwrap();
        let first = dir.path().join("first.txt");
        let second = dir.path().join("second.txt");
        std::fs::write(&first, b"one").unwrap();
        std::fs::write(&second, b"two").unwrap();
        let (events, sends) = send_files_through_stub(
            Command::SendFiles {
                chat: "chat".into(),
                paths: vec![first, second],
                documents: true,
                view_once: false,
                caption: Some("hi @Ada".into()),
                mentions: vec![ada()],
                quoting: None,
            },
            &|requests, _| posted_messages(requests) >= 2,
        );
        assert!(
            !events
                .iter()
                .any(|e| matches!(e, Event::BeeperFilesUncertain { .. })),
            "files with a mentioned caption were kept: {events:?}"
        );
        assert_eq!(sends.len(), 2, "{sends:?}");
        assert_eq!(
            sends[0]["text"],
            "hi [Ada](https://matrix.to/#/@ada:local-signal.localhost)"
        );
        assert!(sends[1].get("text").is_none(), "{}", sends[1]);
    }

    /// A view-once batch is refused as the app refuses one: the files and
    /// caption come back still marked view-once, and the reason is a
    /// refusal the app words (and translates) for the user, not English
    /// text made here.
    #[test]
    fn view_once_files_are_refused_for_the_app_to_word() {
        let (events, sends) = send_files_through_stub(
            Command::SendFiles {
                chat: "chat".into(),
                paths: vec![std::path::PathBuf::from("kept.jpg")],
                documents: false,
                view_once: true,
                caption: Some("caption".into()),
                mentions: vec![],
                quoting: None,
            },
            &|_, events| {
                events.iter().any(|e| {
                    matches!(
                        e,
                        Event::SendRefused { .. } | Event::BeeperFilesUncertain { .. }
                    )
                })
            },
        );
        assert!(sends.is_empty(), "{sends:?}");
        assert!(
            events.iter().any(|e| matches!(
                e,
                Event::SendRefused {
                    reason: crate::backend::Refusal::UnsupportedViewOnce,
                    unsent: crate::backend::Unsent::Files {
                        paths,
                        view_once: true,
                        caption: Some(caption),
                        ..
                    },
                    ..
                } if caption == "caption" && paths == &vec![std::path::PathBuf::from("kept.jpg")]
            )),
            "view-once files come back as a refusal, got {events:?}"
        );
        let source = include_str!("beeper.rs");
        let literal = ["view-once is not available", " in this chat"].concat();
        assert!(
            !source.contains(&literal),
            "the backend words no user-facing view-once refusal itself"
        );
    }

    #[test]
    fn read_receipts_in_every_shape_the_api_sends_count_as_read() {
        use serde_json::json;
        for (seen, expected) in [
            (json!(true), Delivery::Read),
            (json!("2026-11-03T07:48:00Z"), Delivery::Read),
            (json!({"a": "2026-11-03T07:48:00Z"}), Delivery::ReadBySome),
            (json!({"a": false, "b": true}), Delivery::ReadBySome),
            (json!(false), Delivery::Sent),
            (json!(""), Delivery::Sent),
            (json!({"a": false}), Delivery::Sent),
            (json!({}), Delivery::Sent),
            (json!({"@me": "2026-11-03T07:48:00Z"}), Delivery::Sent),
        ] {
            let wire = json!({
                "id": "x", "isSender": true, "senderID": "@me",
                "seen": seen.clone(),
                "sendStatus": {"status": "SUCCESS"}
            });
            let m: BeeperMessage = serde_json::from_value(wire).unwrap();
            assert_eq!(map_message(&m, "chat").status, expected, "{seen}");
        }
    }

    #[test]
    fn a_seen_timestamp_becomes_the_read_time_and_nothing_invents_one() {
        use serde_json::json;
        use std::str::FromStr;
        let read_at = |seen: serde_json::Value| {
            let wire = json!({
                "id": "x", "isSender": true, "senderID": "@me",
                "seen": seen, "sendStatus": {"status": "SUCCESS"}
            });
            let m: BeeperMessage = serde_json::from_value(wire).unwrap();
            map_message(&m, "chat").read_at
        };
        let stamp = jiff::Timestamp::from_str("2026-11-03T07:48:00Z")
            .expect("valid")
            .as_second();
        // A timestamp string is the read time.
        assert_eq!(read_at(json!("2026-11-03T07:48:00Z")), Some(stamp));
        // A single other reader's map entry is too.
        assert_eq!(
            read_at(json!({"@me": "2026-11-01T00:00:00Z", "them": "2026-11-03T07:48:00Z"})),
            Some(stamp)
        );
        // Several readers: no single time to show.
        assert_eq!(
            read_at(json!({"a": "2026-11-03T07:48:00Z", "b": "2026-11-03T08:00:00Z"})),
            None
        );
        // Bare "read" without a time, an unreadable string, and unread states
        // all stay unrecorded.
        assert_eq!(read_at(json!(true)), None);
        assert_eq!(read_at(json!("soon")), None);
        assert_eq!(read_at(json!(false)), None);
        assert_eq!(read_at(json!({"a": false})), None);
    }

    #[test]
    fn a_chat_preview_shows_what_the_bridge_reported_not_always_sent() {
        let preview = |wire: serde_json::Value| {
            let m: BeeperMessage = serde_json::from_value(wire).unwrap();
            preview_status(&m)
        };
        let read = serde_json::json!({"id": "x", "isSender": true, "seen": true});
        assert_eq!(preview(read), Delivery::Read);
        let bare = serde_json::json!({"id": "x", "isSender": true});
        assert_eq!(preview(bare), Delivery::Sent);
        let incoming = serde_json::json!({"id": "x", "isSender": false});
        assert_eq!(preview(incoming), Delivery::None);
    }

    #[test]
    fn bridge_delivery_status_is_not_reported_as_success() {
        for (status, expected) in [
            ("PENDING", Delivery::Pending),
            ("FAIL_PERMANENT", Delivery::Failed),
            ("SUCCESS", Delivery::Sent),
            ("", Delivery::Unknown),
        ] {
            let wire =
                serde_json::json!({"id":"x", "isSender":true, "sendStatus":{"status":status}});
            let m: BeeperMessage = serde_json::from_value(wire).unwrap();
            assert_eq!(map_message(&m, "chat").status, expected);
        }
    }

    /// FAIL_PERMANENT is kept apart from FAIL_RETRIABLE: sending the same
    /// message again cannot get through, so the interface offers no retry.
    #[test]
    fn a_permanent_send_failure_is_kept_apart_from_a_retriable_one() {
        for (status, refused) in [
            ("FAIL_PERMANENT", true),
            ("FAIL_RETRIABLE", false),
            ("PENDING", false),
            ("SUCCESS", false),
        ] {
            let wire = serde_json::json!({"id":"x", "isSender":true,
                "sendStatus":{"status":status, "reason":"m.event_not_handled"}});
            let m: BeeperMessage = serde_json::from_value(wire).unwrap();
            let mapped = serde_json::to_value(map_message(&m, "chat")).unwrap();
            assert_eq!(
                mapped.get("refused").and_then(serde_json::Value::as_bool),
                Some(refused).filter(|refused| *refused),
                "{status}"
            );
        }
    }

    /// The Server's real statuses (upper case, FAIL_*) mark a message that
    /// never became final, so no delete is sent for it.
    #[test]
    fn a_failed_or_pending_message_is_never_final() {
        for (status, expected) in [
            ("FAIL_PERMANENT", true),
            ("FAIL_RETRIABLE", true),
            ("PENDING", true),
            ("pending", true),
            ("SUCCESS", false),
        ] {
            let wire =
                serde_json::json!({"id":"x", "isSender":true, "sendStatus":{"status":status}});
            let m: BeeperMessage = serde_json::from_value(wire).unwrap();
            assert_eq!(never_final(&m), expected, "{status}");
        }
        let bare: BeeperMessage = serde_json::from_value(serde_json::json!({"id":"x"})).unwrap();
        assert!(!never_final(&bare));
    }

    /// The chat's own text limit, when the bridge reports one.
    #[test]
    fn the_chat_text_limit_is_carried() {
        let wire: BeeperChat =
            serde_json::from_str(r#"{"id":"x","capabilities":{"maxTextLength":2000}}"#).unwrap();
        let mapped = map_chat(&wire, &|c| c.network.clone());
        assert_eq!(
            serde_json::to_value(&mapped.mutation_capabilities).unwrap()["maxTextLength"],
            2000
        );
    }

    #[test]
    fn attachment_download_size_limit_is_streamed_and_cleaned() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let worker = std::thread::spawn(move || {
            for index in 0..2 {
                let (mut stream, _) = listener.accept().unwrap();
                let mut buffer = [0u8; 4096];
                let _ = stream.read(&mut buffer);
                if index == 0 {
                    let body = r#"{"id":"media","attachments":[{"type":"img","id":"mxc://x/media","mimeType":"image/png","fileSize":1}]}"#;
                    write!(
                        stream,
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    )
                    .unwrap();
                } else {
                    write!(
                        stream,
                        "HTTP/1.1 200 OK\r\nContent-Length: 67108865\r\nConnection: close\r\n\r\n"
                    )
                    .unwrap();
                }
            }
        });
        let api = Api::new(&BeeperConfig {
            base_url: base,
            token: "test".into(),
        })
        .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let dirs = AppDirs::under(dir.path()).as_account();
        assert!(
            api.download_media("chat", "media", &dirs, false)
                .unwrap_err()
                .contains("limit")
        );
        assert!(!dirs.media_cache_dir().exists());
        worker.join().unwrap();
    }

    #[test]
    fn unsafe_endpoint_configuration_is_refused() {
        for base in [
            "http://example.com",
            "file:///tmp/anything",
            "https://user:pass@example.com",
            "http://127.0.0.1?token=secret",
            "http://127.0.0.1/#private",
            "https://example.com/v1/accounts",
        ] {
            assert!(
                Api::new(&BeeperConfig {
                    base_url: base.into(),
                    token: "test".into()
                })
                .is_err()
            );
        }
    }

    #[test]
    fn malformed_inventory_page_reports_disconnect_without_replacing_chats() {
        for body in [
            "{}",
            r#"{"error":"private server response"}"#,
            r#"{"items":null}"#,
        ] {
            let (api, server) = forward_fixture(vec![
                ("GET /v1/accounts ", 200, ACCOUNTS_JSON.into()),
                ("GET /v1/chats?", 200, body.into()),
            ]);
            let events = Mutex::new(Vec::new());
            let mut accounts = Vec::new();
            refresh_inventory(&api, &mut accounts, &|event| {
                events.lock().unwrap().push(event)
            });
            server.join().unwrap();
            let events = events.into_inner().unwrap();
            assert!(
                events
                    .iter()
                    .any(|event| matches!(event, Event::Link(LinkStatus::Disconnected { .. })))
            );
            assert!(!events.iter().any(|event| matches!(event, Event::Chats(_))));
        }
    }

    #[test]
    fn inventory_recovery_reenables_read_endpoint_but_healthy_polls_do_not() {
        let (api, server) = forward_fixture(vec![
            ("POST /v1/chats/chat/read ", 404, "{}".into()),
            ("GET /v1/accounts ", 200, "[]".into()),
            ("GET /v1/chats?", 200, r#"{"items":[]}"#.into()),
            ("GET /v1/accounts ", 500, "{}".into()),
            ("GET /v1/chats?", 500, "{}".into()),
            ("GET /v1/accounts ", 200, "[]".into()),
            ("GET /v1/chats?", 200, r#"{"items":[]}"#.into()),
            ("POST /v1/chats/chat/read ", 200, "{}".into()),
        ]);
        let mut sync = crate::read_sync::ReadSync::default();
        let mut read = || {
            api.post("/v1/chats/chat/read", serde_json::json!({}))
                .map(|_| ())
        };
        assert_eq!(
            sync.mark("chat", false, &mut read),
            crate::read_sync::Outcome::Unavailable
        );
        let mut accounts = Vec::new();
        sync.connection_state(refresh_inventory(&api, &mut accounts, &|_| {}));
        assert_eq!(
            sync.mark("chat", false, || panic!("healthy retry")),
            crate::read_sync::Outcome::Skipped
        );
        sync.connection_state(refresh_inventory(&api, &mut accounts, &|_| {}));
        sync.connection_state(refresh_inventory(&api, &mut accounts, &|_| {}));
        assert_eq!(
            sync.mark("chat", false, &mut read),
            crate::read_sync::Outcome::Synced
        );
        server.join().unwrap();
    }

    #[test]
    fn valid_empty_inventory_remains_a_successful_refresh() {
        let (api, server) = forward_fixture(vec![
            ("GET /v1/accounts ", 200, "[]".into()),
            ("GET /v1/chats?", 200, r#"{"items":[]}"#.into()),
        ]);
        let events = Mutex::new(Vec::new());
        refresh_inventory(&api, &mut Vec::new(), &|event| {
            events.lock().unwrap().push(event)
        });
        server.join().unwrap();
        let events = events.into_inner().unwrap();
        assert!(
            events
                .iter()
                .any(|event| matches!(event, Event::Chats(chats) if chats.is_empty()))
        );
        assert!(
            events
                .iter()
                .any(|event| matches!(event, Event::Link(LinkStatus::Connected)))
        );
    }

    #[test]
    fn malformed_search_page_keeps_earlier_results_and_can_retry_the_same_cursor() {
        let first = r#"{"items":[{"id":"one","chatID":"chat","text":"fixture"}],"hasMore":true,"oldestCursor":"next"}"#;
        let last = r#"{"items":[{"id":"two","chatID":"chat","text":"fixture"}],"hasMore":false}"#;
        let (api, server) = forward_fixture(vec![
            ("GET /v1/messages/search?", 200, first.into()),
            (
                "GET /v1/messages/search?",
                200,
                r#"{"error":"private server response"}"#.into(),
            ),
            ("GET /v1/messages/search?", 200, last.into()),
        ]);
        let params = || vec![("query", "fixture".into())];
        let mut cache = CachedSearch::default();
        assert_eq!(cache.next(&api, params()).unwrap().items.len(), 1);
        assert!(cache.next(&api, params()).is_err());
        assert_eq!(cache.pages, 1);
        assert_eq!(cache.page.as_ref().unwrap().items[0].id, "one");
        assert_eq!(
            cache.page.as_ref().unwrap().oldest_cursor.as_deref(),
            Some("next")
        );
        let page = cache.next(&api, params()).unwrap();
        assert_eq!(
            page.items
                .iter()
                .map(|item| item.id.as_str())
                .collect::<Vec<_>>(),
            ["one", "two"]
        );
        let requests = server.join().unwrap();
        assert!(!requests[0].contains("cursor=next"));
        assert!(requests[1].contains("cursor=next"));
        assert!(requests[2].contains("cursor=next"));
    }

    #[test]
    fn malformed_history_page_is_not_a_successful_end_of_history() {
        let (api, server) = forward_fixture(vec![(
            "GET /v1/chats/chat/messages ",
            200,
            r#"{"error":"private server response"}"#.into(),
        )]);
        assert!(api.list_messages("chat", None, None).is_err());
        server.join().unwrap();
    }

    #[test]
    fn chat_inventory_stops_at_row_and_page_bounds() {
        assert!(check_chat_inventory_bounds(100_000, 1).is_ok());
        assert!(check_chat_inventory_bounds(100_001, 1).is_err());
        assert!(check_chat_inventory_bounds(0, 1000).is_ok());
        assert!(check_chat_inventory_bounds(0, 1001).is_err());
    }

    #[test]
    fn advancing_empty_chat_pages_cannot_run_forever() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base_url = format!("http://{}", listener.local_addr().unwrap());
        let worker = std::thread::spawn(move || {
            for index in 0..1000 {
                let (mut stream, _) = listener.accept().unwrap();
                let mut request = [0u8; 4096];
                let _ = stream.read(&mut request);
                let body =
                    format!(r#"{{"items":[],"hasMore":true,"oldestCursor":"cursor-{index}"}}"#);
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            }
        });
        let api = Api::new(&BeeperConfig {
            base_url,
            token: "fixture".into(),
        })
        .unwrap();
        assert!(api.list_chats().unwrap_err().contains("1000 pages"));
        worker.join().unwrap();
    }

    #[test]
    fn send_confirmation_is_bounded_and_never_replayed() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base_url = format!("http://{}", listener.local_addr().unwrap());
        let worker = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0u8; 4096];
            let _ = stream.read(&mut request);
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: 99999999\r\nConnection: close\r\n\r\n"
            )
            .unwrap();
        });
        let api = Api::new(&BeeperConfig {
            base_url,
            token: "fixture".into(),
        })
        .unwrap();
        let error = api
            .send_text("fixture-chat", "fixture-message", None, &[])
            .unwrap_err();
        assert!(error.contains("16 MB"));
        assert!(error.contains("check history before retrying"));
        worker.join().unwrap();
    }

    #[test]
    fn all_chat_pages_are_loaded_and_account_names_stay_unique() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let worker = std::thread::spawn(move || {
            for index in 0..2 {
                let (mut stream, _) = listener.accept().unwrap();
                let mut buffer = [0u8; 4096];
                let length = stream.read(&mut buffer).unwrap();
                let request = String::from_utf8_lossy(&buffer[..length]);
                if index == 1 {
                    assert!(request.contains("cursor=next-page"));
                }
                let body = if index == 0 {
                    r#"{"items":[{"id":"a","accountID":"one","network":"WhatsApp"}],"hasMore":true,"oldestCursor":"next-page"}"#
                } else {
                    r#"{"items":[{"id":"b","accountID":"two","network":"WhatsApp"}],"hasMore":false}"#
                };
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                )
                .unwrap();
            }
        });
        let api = Api::new(&BeeperConfig {
            base_url: base,
            token: "test".into(),
        })
        .unwrap();
        let chats = api.list_chats().unwrap().items;
        assert_eq!(chats.len(), 2);
        let accounts: Vec<BeeperAccount> = serde_json::from_str(r#"[{"accountID":"one","user":{"id":"u1","fullName":"Same"}},{"accountID":"two","user":{"id":"u2","fullName":"Same"}}]"#).unwrap();
        let label = network_labeller(&chats, &accounts);
        assert_ne!(label(&chats[0]), label(&chats[1]));
        worker.join().unwrap();
    }

    #[test]
    fn csv_document_download_keeps_extension_and_bytes_through_authenticated_asset_api() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let worker = std::thread::spawn(move || {
            for index in 0..2 {
                let (mut stream, _) = listener.accept().unwrap();
                let mut buffer = [0u8; 4096];
                let length = stream.read(&mut buffer).unwrap();
                let request = String::from_utf8_lossy(&buffer[..length]);
                let body = if index == 0 {
                    assert!(request.contains("/v1/chats/chat/messages/document"));
                    r#"{"id":"document","attachments":[{"type":"file","id":"mxc://example/document","fileName":"report.CSV","mimeType":"application/octet-stream","fileSize":8}]}"#
                } else {
                    assert!(request.contains("/v1/assets/serve?url=mxc"));
                    "a,b\n1,2\n"
                };
                write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body).unwrap();
            }
        });
        let api = Api::new(&BeeperConfig {
            base_url: base,
            token: "test".into(),
        })
        .unwrap();
        let directory = tempfile::tempdir().unwrap();
        let dirs = AppDirs::under(directory.path()).as_account();
        let path = api.download_media("chat", "document", &dirs, true).unwrap();
        assert_eq!(path.extension().and_then(|ext| ext.to_str()), Some("csv"));
        assert!(crate::safety::can_open_attachment(&path));
        assert_eq!(std::fs::read(&path).unwrap(), b"a,b\n1,2\n");
        worker.join().unwrap();
    }

    #[test]
    fn media_download_uses_api_not_source_host() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let worker = std::thread::spawn(move || {
            for index in 0..2 {
                let (mut stream, _) = listener.accept().unwrap();
                let mut buffer = [0u8; 4096];
                let length = stream.read(&mut buffer).unwrap();
                let request = String::from_utf8_lossy(&buffer[..length]);
                assert!(request.starts_with("GET "));
                let body = if index == 0 {
                    assert!(request.contains("/v1/chats/chat/messages/media"));
                    r#"{"id":"media","attachments":[{"type":"img","id":"mxc://untrusted.example/media","mimeType":"image/png","size":{"width":12,"height":8}}]}"#
                } else {
                    assert!(request.contains("/v1/assets/serve?url=mxc"));
                    "test-image-bytes"
                };
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                )
                .unwrap();
            }
        });
        let api = Api::new(&BeeperConfig {
            base_url: base,
            token: "test".into(),
        })
        .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let dirs = AppDirs::under(dir.path()).as_account();
        let path = api.download_media("chat", "media", &dirs, false).unwrap();
        assert!(path.starts_with(dirs.media_cache_dir()));
        assert_eq!(std::fs::read(path).unwrap(), b"test-image-bytes");
        worker.join().unwrap();
        let m: BeeperMessage = serde_json::from_str(r#"{"id":"media","attachments":[{"type":"audio","id":"mxc://x/a","isVoiceNote":true,"duration":3.0}]}"#).unwrap();
        assert!(matches!(
            map_message(&m, "chat").content,
            Content::Audio {
                voice_note: true,
                seconds: Some(3),
                ..
            }
        ));
    }

    #[test]
    fn polling_merges_content_not_just_notifications() {
        let (base_url, _requests, stop) = start_stub();
        let api = Api::new(&BeeperConfig {
            base_url,
            token: "test".into(),
        })
        .unwrap();
        let chat = "!fam:beeper.local".to_string();
        let mut cursors = HashMap::new();
        cursors.insert(
            chat.clone(),
            ChatCursors {
                oldest: None,
                newest: Some("newest".into()),
                has_more_older: false,
            },
        );
        let events = std::sync::Mutex::new(Vec::new());
        poll_newer(&api, &chat, &mut cursors, &mut HashSet::new(), &|e| {
            events.lock().unwrap().push(e)
        });
        let events = events.into_inner().unwrap();
        assert!(events.iter().any(
            |e| matches!(e, Event::Messages { older: false, messages, .. } if !messages.is_empty())
        ));
        assert!(events.iter().any(|e| matches!(e, Event::Incoming { .. })));
        stop.store(true, Ordering::Relaxed);
    }

    #[test]
    fn startup_is_read_only_and_labels_same_network_accounts() {
        let (base_url, requests, stop) = start_stub();
        let dir = tempfile::tempdir().unwrap();
        let dirs = AppDirs::under(dir.path()).as_account();
        let (event_tx, event_rx) = std::sync::mpsc::channel();
        let (cmd_tx, cmd_rx) = tokio::sync::mpsc::unbounded_channel();
        let worker = std::thread::spawn(move || {
            run(
                BeeperConfig {
                    base_url,
                    token: "test-token".to_string(),
                },
                dirs,
                event_tx,
                cmd_rx,
                Waker::default(),
            )
        });

        // Startup: Link(Connected) and a Chats snapshot arrive.
        let events = collect_until(&event_rx, Duration::from_secs(5), &|ev| {
            matches!(ev, Event::Chats(_))
        });
        assert!(
            events.iter().any(|ev| matches!(
                ev,
                Event::Link(status) if status.is_connected()
            )),
            "expected Link(Connected), got {events:?}"
        );
        let chats = events
            .iter()
            .find_map(|ev| match ev {
                Event::Chats(chats) => Some(chats.clone()),
                _ => None,
            })
            .expect("chat snapshot");
        assert_eq!(chats.len(), 3);

        // Same-network accounts are disambiguated by account identity;
        // a solo network stays bare; identities do not leak across networks.
        let by_id: HashMap<&str, &Chat> = chats.iter().map(|c| (c.id.as_str(), c)).collect();
        assert_eq!(
            by_id["!fam:beeper.local"].network.as_deref(),
            Some("WhatsApp · Personal")
        );
        assert_eq!(
            by_id["!alice:beeper.local"].network.as_deref(),
            Some("WhatsApp · Work")
        );
        assert_eq!(
            by_id["!standup:beeper.local"].network.as_deref(),
            Some("Slack")
        );
        assert_eq!(by_id["!fam:beeper.local"].kind, ChatKind::Group);
        assert_eq!(by_id["!alice:beeper.local"].kind, ChatKind::Direct);
        assert_eq!(by_id["!fam:beeper.local"].unread, 3);

        // Let background timers tick: still no mutating request.
        std::thread::sleep(Duration::from_millis(600));
        assert!(
            requests
                .lock()
                .unwrap()
                .iter()
                .all(|(method, _, _)| method == "GET"),
            "startup/polling must be read-only: {:?}",
            requests.lock().unwrap()
        );

        // Opening a chat pages history (GETs only).
        cmd_tx
            .send(Command::LoadChat {
                chat: "!fam:beeper.local".to_string(),
                before: None,
            })
            .unwrap();
        let events = collect_until(&event_rx, Duration::from_secs(5), &|ev| {
            matches!(ev, Event::Messages { older: false, .. })
        });
        let messages = events
            .iter()
            .find_map(|ev| match ev {
                Event::Messages { messages, .. } => Some(messages.clone()),
                _ => None,
            })
            .expect("messages");
        assert_eq!(messages.len(), 3);
        assert!(!messages[2].from_me);
        // The image renders as a labelled text placeholder in this demo.
        match &messages.iter().find(|m| m.id == "m3").unwrap().content {
            Content::Text { text, .. } => assert_eq!(text, "[image: cake.jpg]"),
            other => panic!("expected text placeholder, got {other:?}"),
        }

        cmd_tx
            .send(Command::LoadChat {
                chat: "!fam:beeper.local".to_string(),
                before: Some((1, "m1".to_string())),
            })
            .unwrap();
        let older_events = collect_until(&event_rx, Duration::from_secs(5), &|ev| {
            matches!(ev, Event::Messages { older: true, .. })
        });
        assert!(older_events.iter().any(|ev| matches!(ev,
            Event::Messages { older: true, messages, .. } if messages.len() == 1)));

        cmd_tx
            .send(Command::LoadChat {
                chat: "!fam:beeper.local".into(),
                before: None,
            })
            .unwrap();
        collect_until(&event_rx, Duration::from_secs(5), &|ev| {
            matches!(ev, Event::Messages { older: false, .. })
        });
        cmd_tx
            .send(Command::FetchOlder {
                chat: "!fam:beeper.local".to_string(),
                explicit: true,
            })
            .unwrap();
        let events = collect_until(&event_rx, Duration::from_secs(5), &|ev| {
            matches!(ev, Event::OlderFetched { .. })
        });
        assert!(events.iter().any(|ev| matches!(
            ev,
            Event::Messages { older: true, messages, .. } if messages.len() == 1
        )));
        assert!(
            requests
                .lock()
                .unwrap()
                .iter()
                .all(|(method, _, _)| method == "GET")
        );

        // Deliberate actions POST - and only they do.
        cmd_tx
            .send(Command::SendText {
                draft: None,
                chat: "!fam:beeper.local".to_string(),
                text: "on my way".to_string(),
                quoting: None,
                mentions: Vec::new(),
            })
            .unwrap();
        cmd_tx
            .send(Command::MarkRead {
                chat: "!fam:beeper.local".to_string(),
                receipts: true,
            })
            .unwrap();
        cmd_tx
            .send(Command::Composing {
                chat: "!fam:beeper.local".to_string(),
                composing: true,
            })
            .unwrap();
        // Wait for the three commands, not a fixed time: a loaded CI runner
        // took longer than 800 ms. The short grace after catches a stray POST.
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while requests
            .lock()
            .unwrap()
            .iter()
            .filter(|(m, _, _)| m == "POST")
            .count()
            < 3
            && std::time::Instant::now() < deadline
        {
            std::thread::sleep(Duration::from_millis(20));
        }
        std::thread::sleep(Duration::from_millis(200));
        let posts: Vec<(String, String)> = requests
            .lock()
            .unwrap()
            .iter()
            .filter(|(m, _, _)| m == "POST")
            .map(|(_, p, b)| (p.clone(), b.clone()))
            .collect();
        assert_eq!(posts.len(), 3, "only the deliberate commands may POST");
        assert!(posts[0].0.ends_with("/messages") && posts[0].1.contains("on my way"));
        assert!(posts[1].0.ends_with("/read"));
        assert!(posts[2].0.ends_with("/typing") && posts[2].1.contains("typing"));

        cmd_tx.send(Command::Shutdown).unwrap();
        worker.join().unwrap();
        stop.store(true, Ordering::Relaxed);
    }

    #[test]
    fn content_free_preview_is_not_shown_as_a_message_placeholder() {
        let chat: BeeperChat = serde_json::from_value(serde_json::json!({
            "id":"c1", "accountID":"a1", "network":"WhatsApp",
            "preview":{"id":"r1","senderID":"s","sortKey":"1","timestamp":"2026-11-02T19:28:00Z","isSender":false}
        }))
        .unwrap();
        let mapped = map_chat(&chat, &|c| c.network.clone());
        assert!(mapped.last.is_none(), "no \"[message]\" placeholder");
        let real: BeeperChat = serde_json::from_value(serde_json::json!({
            "id":"c1", "accountID":"a1", "network":"WhatsApp",
            "preview":{"id":"m1","senderID":"s","sortKey":"1","timestamp":"2026-11-02T19:28:00Z","isSender":false,"text":"no panic","type":"TEXT"}
        }))
        .unwrap();
        assert_eq!(
            map_chat(&real, &|c| c.network.clone())
                .last
                .unwrap()
                .summary,
            "no panic"
        );
    }

    #[test]
    fn tag_free_rich_text_decodes_one_level() {
        // Live-payload evidence (2026-11-03 probe of the reported Dropbox
        // message): the Server sends a TEXT payload with the link separator
        // already entity-escaped - wire bytes 26 61 6d 70 3b ("&amp;"), zero
        // bare ampersands in the 113-char text, no HTML branch. The field's
        // contract is rich text, so the wire form decodes one level.
        assert_eq!(
            plain_rich_text(
                "https://www.dropbox.com/scl/fi/aaa/bbb/hh_uunista_ulos.mp4?rlkey=k&amp;dl=0"
            ),
            "https://www.dropbox.com/scl/fi/aaa/bbb/hh_uunista_ulos.mp4?rlkey=k&dl=0"
        );
        assert_eq!(
            plain_rich_text("see (https://x.test/?a=1&amp;b=2). then &amp; more"),
            "see (https://x.test/?a=1&b=2). then & more"
        );
        // One level only: typed literally, "&amp;" arrives double-escaped
        // and a single decode restores the literal.
        assert_eq!(
            plain_rich_text("https://x.test/?q=1&amp;amp;r=2"),
            "https://x.test/?q=1&amp;r=2"
        );
        // Percent-encoded text is not entity encoding and stays untouched.
        assert_eq!(
            plain_rich_text("https://x.test/?q=a%26amp%3Bb&r=%2B1"),
            "https://x.test/?q=a%26amp%3Bb&r=%2B1"
        );
        assert_eq!(
            plain_rich_text("https://x.test/?a=1&#38;b=2 and https://x.test/?a=1&#x26;b=2"),
            "https://x.test/?a=1&b=2 and https://x.test/?a=1&b=2"
        );
    }

    #[test]
    fn server_escaped_text_decodes_one_level() {
        // The reported WhatsApp quote, exactly as it arrived on the wire.
        assert_eq!(
            plain_rich_text("&quot;t\u{e4}\u{e4}h\u{e4}n on ku tilausty\u{f6} meille&quot;"),
            "\"t\u{e4}\u{e4}h\u{e4}n on ku tilausty\u{f6} meille\""
        );
        // Every entity in the wire form decodes.
        assert_eq!(
            plain_rich_text("&quot;a&quot; &amp; &lt;b&gt; &#8220;c&#8221;"),
            "\"a\" & <b> \u{201c}c\u{201d}"
        );
        // One level only: a typed "&quot;" arrived double-escaped on the
        // wire, and a single decode restores exactly the typed literal.
        assert_eq!(plain_rich_text("&amp;quot;"), "&quot;");
        // A hand-typed entity arrives double-escaped and stays literal.
        assert_eq!(
            plain_rich_text("&amp;quot;tagged&amp;quot; and &amp;amp;"),
            "&quot;tagged&quot; and &amp;"
        );
        // Unknown entity names stay literal, so even a contract-violating
        // bridge's unrecognized escapes pass through undamaged.
        assert_eq!(plain_rich_text("&quot;a&quot; &bogus;"), "\"a\" &bogus;");
    }

    #[test]
    fn a_link_showing_its_address_is_not_repeated_in_parentheses() {
        // The reported Yle share: the bridge marked the pasted URL up as an
        // anchor whose text is the address itself.
        assert_eq!(
            plain_rich_text(
                r#"<a href="https://yle.fi/a/7-10106742?utm_source=a&amp;utm_medium=b">https://yle.fi/a/7-10106742?utm_source=a&amp;utm_medium=b</a>"#
            ),
            "https://yle.fi/a/7-10106742?utm_\u{2063}source=a&utm_\u{2063}medium=b"
        );
        // A trailing-slash difference still reads as the same address.
        assert_eq!(
            plain_rich_text(r#"<a href="https://example.com/">https://example.com</a>"#),
            "https://example.com"
        );
        // A distinct label keeps the parenthesized destination.
        assert_eq!(
            plain_rich_text(r#"<a href="https://example.com/page">this</a>"#),
            "this (https://example.com/page)"
        );
    }

    #[test]
    fn a_bridge_autolink_of_a_file_name_is_not_repeated_as_an_address() {
        // The reported case: "run_widths.rs" arrived with `widths.rs` marked
        // up as an anchor to http://widths.rs. The address is only the label
        // with a scheme, so the text stays and the renderer decides.
        assert_eq!(
            plain_rich_text(r#"run_<a href="http://widths.rs">widths.rs</a>"#),
            "run_\u{2063}widths.rs"
        );
        assert_eq!(
            plain_rich_text(r#"<a href="https://example.com">example.com</a>"#),
            "example.com"
        );
        // Unicode spaces before the anchor (U+00A0, U+2003) are not one byte.
        for space in ["&#160;", "&#8195;"] {
            for s in ["http", "https"] {
                let html = format!(r#"Hi{space}<a href="{s}://example.com">example.com</a>"#);
                assert!(plain_rich_text(&html).contains("example.com"), "{html}");
            }
        }
        // An http-only address retains its explicit destination in the source.
        // Bubble painting hides the redundant suffix, but never guesses HTTPS.
        assert_eq!(
            plain_rich_text(r#"<a href="http://example.com">example.com</a>"#),
            "example.com (http://example.com)"
        );
        // A different label still shows where the link goes.
        assert_eq!(
            plain_rich_text(r#"<a href="http://example.com/x">see</a>"#),
            "see (http://example.com/x)"
        );
    }

    /// The live row preview picks by wire type, never by the text shown: a
    /// reaction event has no preview, a message whose text is literally
    /// "[message]" does.
    #[test]
    fn a_page_preview_event_uses_the_newest_previewable_message() {
        let page: Vec<BeeperMessage> = serde_json::from_value(serde_json::json!([
            {"id":"m1","chatID":"c1","accountID":"a","senderID":"s","sortKey":"1",
             "timestamp":"2026-11-03T09:47:00Z","isSender":true,"type":"TEXT","text":"kerro lisää"},
            {"id":"r1","chatID":"c1","accountID":"a","senderID":"s","sortKey":"2",
             "timestamp":"2026-11-03T09:48:00Z","isSender":false,"type":"REACTION"}
        ]))
        .unwrap();
        let Some(Event::ChatPreview { chat, last, .. }) =
            chat_preview_of(&"c1".into(), &page, None)
        else {
            panic!("expected a preview");
        };
        assert_eq!(chat, "c1");
        assert_eq!(last.summary, "kerro lisää");
        assert!(chat_preview_of(&"c1".into(), &[], None).is_none());
    }

    #[test]
    fn live_preview_eligibility_follows_the_wire_type_not_the_label() {
        let item = |id: &str, kind: &str, text: Option<&str>, at: &str| -> BeeperMessage {
            let mut value = serde_json::json!({
                "id": id, "chatID": "c1", "accountID": "a1", "senderID": "s",
                "sortKey": "1", "timestamp": at, "isSender": true, "type": kind
            });
            if let Some(text) = text {
                value["text"] = serde_json::json!(text);
            }
            serde_json::from_value(value).unwrap()
        };
        let reaction_newest = vec![
            item("m1", "TEXT", Some("real"), "2026-11-03T09:47:00Z"),
            item("r1", "REACTION", None, "2026-11-03T09:48:00Z"),
        ];
        assert_eq!(newest_content_message(reaction_newest).unwrap().id, "m1");
        let literal = vec![item(
            "m2",
            "TEXT",
            Some("[message]"),
            "2026-11-03T09:49:00Z",
        )];
        let found = newest_content_message(literal).unwrap();
        assert_eq!(body_of(&found).0, "[message]");
        assert!(!body_of(&found).1, "typed text is not a label");
    }

    #[test]
    fn reaction_preview_separates_actor_from_original_message_ownership() {
        let mut message: BeeperMessage = serde_json::from_value(serde_json::json!({
            "id":"m", "senderID":"other", "isSender":false, "text":"hello",
            "reactions":[{"participantID":"self", "reactionKey":"❤️", "emoji":true}]
        }))
        .unwrap();
        let render =
            |message: &BeeperMessage, own| Chat::last_preview(message, "hello".into(), false, own);
        let mine = render(&message, Some("self"));
        assert!(!mine.from_me, "original remains incoming");
        assert_eq!(
            mine.summary_in(crate::i18n::Locale::English),
            "You reacted ❤️ to the message \"hello\""
        );
        assert!(
            render(&message, None)
                .summary_in(crate::i18n::Locale::English)
                .starts_with("Reactions ")
        );
        message.reactions.push(BeeperReaction {
            participant_id: "other".into(),
            reaction_key: "👍".into(),
            emoji: true,
        });
        assert!(
            render(&message, Some("self"))
                .summary_in(crate::i18n::Locale::English)
                .starts_with("Reactions ")
        );
        message.reactions.reverse();
        assert_eq!(
            render(&message, Some("self")).reaction.unwrap().from_me,
            None,
            "list order is not chronology"
        );
    }

    #[test]
    fn a_reaction_on_the_newest_message_leads_the_list_preview() {
        let preview = |reactions: serde_json::Value| {
            let chat: BeeperChat = serde_json::from_value(serde_json::json!({
                "id":"c1", "accountID":"a1", "network":"WhatsApp",
                "preview":{"id":"m1","senderID":"s","sortKey":"1","timestamp":"2026-11-03T09:47:00Z","isSender":true,"text":"joo, kunhan saan sen rakennettua","type":"TEXT","reactions":reactions}
            }))
            .unwrap();
            map_chat(&chat, &|c| c.network.clone()).last.unwrap()
        };
        let one = preview(serde_json::json!([
            {"participantID":"p","reactionKey":"🤝","emoji":true}
        ]));
        assert_eq!(
            one.summary_in(crate::i18n::Locale::English),
            "🤝 to your message \"joo, kunhan saan sen rakennettua\""
        );
        assert_eq!(one.full, one.summary);
        assert!(one.from_me, "the sent message keeps its ownership");
        let many = preview(serde_json::json!([
            {"participantID":"p","reactionKey":"👍","emoji":true},
            {"participantID":"q","reactionKey":"🤝","emoji":true},
            {"participantID":"r","reactionKey":"👍","emoji":true},
            {"participantID":"s","reactionKey":"sticker-id","emoji":false}
        ]));
        assert_eq!(
            many.summary_in(crate::i18n::Locale::English),
            "👍2 🤝 to your message \"joo, kunhan saan sen rakennettua\""
        );
        // A removed reaction leaves the plain text again.
        let none = preview(serde_json::json!([]));
        assert_eq!(none.summary, "joo, kunhan saan sen rakennettua");
    }

    #[test]
    fn newest_content_message_skips_empty_hidden_and_system_events() {
        let items: Vec<BeeperMessage> = serde_json::from_value(serde_json::json!([
            {"id":"old","senderID":"s","timestamp":"2026-11-02T19:00:00Z","isSender":false,"text":"older","type":"TEXT"},
            {"id":"real","senderID":"s","timestamp":"2026-11-02T19:27:00Z","isSender":true,"text":"no panic","type":"TEXT"},
            {"id":"react","senderID":"s","timestamp":"2026-11-02T19:28:00Z","isSender":false,"type":"REACTION"},
            {"id":"blank","senderID":"s","timestamp":"2026-11-02T19:29:00Z","isSender":false},
            {"id":"sys","senderID":"s","timestamp":"2026-11-02T19:30:00Z","isSender":false,"text":"joined","type":"SYSTEM"},
            {"id":"hidden","senderID":"s","timestamp":"2026-11-02T19:31:00Z","isSender":false,"text":"x","type":"TEXT","isHidden":true}
        ]))
        .unwrap();
        assert_eq!(newest_content_message(items).unwrap().id, "real");
        assert!(newest_content_message(Vec::new()).is_none());
    }

    #[test]
    fn placeholder_labels_cover_media_kinds() {
        let mut m: BeeperMessage = serde_json::from_str(
            r#"{"id":"x","senderID":"s","sortKey":"1","timestamp":"2026-10-27T00:00:00Z"}"#,
        )
        .unwrap();
        assert_eq!(body_of(&m).0, "[message]");
        m.message_type = Some("IMAGE".to_string());
        assert_eq!(body_of(&m).0, "[image]");
        m.message_type = Some("VOICE".to_string());
        assert_eq!(body_of(&m).0, "[voice message]");
        m.message_type = Some("VIDEO".to_string());
        m.attachments = vec![BeeperAttachment {
            kind: Some("video".to_string()),
            file_name: Some("clip.mp4".to_string()),
            mime_type: None,
            ..Default::default()
        }];
        assert_eq!(body_of(&m).0, "[video: clip.mp4]");
        m.text = Some("caption wins".to_string());
        assert_eq!(body_of(&m).0, "caption wins");
    }

    #[test]
    fn the_chat_list_names_what_was_sent_and_not_its_file() {
        let line = |json: &str| {
            let m: BeeperMessage = serde_json::from_str(json).unwrap();
            list_line(&m)
        };
        let clip = |gif: bool| {
            line(&format!(
                r#"{{"id":"x","senderID":"s","sortKey":"1","timestamp":"2026-10-27T00:00:00Z","type":"VIDEO","attachments":[{{"id":"mxc://a/b","type":"video","isGif":{gif},"fileName":"solmu-media-1-2-3.mp4"}}]}}"#
            ))
        };
        assert_eq!(clip(true), ("GIF".to_owned(), true));
        assert_eq!(clip(false), ("Video".to_owned(), true));
        let bare = r#"{"id":"x","senderID":"s","sortKey":"1","timestamp":"2026-10-27T00:00:00Z","type":"IMAGE"}"#;
        assert_eq!(line(bare), ("Photo".to_owned(), true));
        let words = r#"{"id":"x","senderID":"s","sortKey":"1","timestamp":"2026-10-27T00:00:00Z","type":"IMAGE","text":"Look"}"#;
        assert_eq!(line(words), ("Look".to_owned(), false));
    }

    #[test]
    fn a_file_made_for_a_message_goes_out_under_a_plain_name() {
        let made = std::path::Path::new("/tmp/solmu-media-1-2-3.mp4");
        assert_eq!(upload_name(made, &Attachment::Gif), "GIF.mp4");
        let pasted = std::path::Path::new("/tmp/pasted-image-1-a.png");
        assert_eq!(upload_name(pasted, &Attachment::Auto), "Photo.png");
        let own = std::path::Path::new("/tmp/holiday.mp4");
        assert_eq!(upload_name(own, &Attachment::Auto), "holiday.mp4");
    }

    #[test]
    fn a_poll_without_text_gets_an_honest_placeholder() {
        let m: BeeperMessage = serde_json::from_str(
            r#"{"id":"x","senderID":"s","sortKey":"1","timestamp":"2026-10-27T00:00:00Z","type":"POLL"}"#,
        )
        .unwrap();
        assert_eq!(body_of(&m).0, "[poll]");
    }

    #[test]
    fn undocumented_message_fields_are_tolerated() {
        // A bridge may already send poll payloads the schema does not
        // document; unknown fields must never break the mapping.
        let m: BeeperMessage = serde_json::from_str(
            r#"{"id":"x","senderID":"s","sortKey":"1","timestamp":"2026-10-27T00:00:00Z","type":"POLL","poll":{"question":"q","options":["a","b"]},"futureField":1}"#,
        )
        .unwrap();
        assert_eq!(body_of(&m).0, "[poll]");
    }

    #[test]
    fn destructive_capabilities_are_per_chat_and_missing_is_unknown() {
        let wire: BeeperChat = serde_json::from_str(r#"{"id":"x","capabilities":{"archive":true,"delete":2,"deleteForMe":false,"deleteMaxAge":300}}"#).unwrap();
        let mapped = map_chat(&wire, &|c| c.network.clone());
        assert_eq!(mapped.mutation_capabilities.archive, Some(true));
        assert_eq!(mapped.mutation_capabilities.delete_for_me, Some(false));
        assert_eq!(mapped.mutation_capabilities.delete_max_age, Some(300));
        let unknown: BeeperChat = serde_json::from_str(r#"{"id":"x"}"#).unwrap();
        assert_eq!(
            map_chat(&unknown, &|c| c.network.clone()).mutation_capabilities,
            Default::default()
        );
    }

    #[test]
    fn chat_poll_capability_is_carried() {
        let label = |c: &BeeperChat| c.network.clone();
        let with: BeeperChat = serde_json::from_str(
            r#"{"id":"!a:b","accountID":"acc","network":"WhatsApp","title":"T","capabilities":{"poll":2}}"#,
        )
        .unwrap();
        assert_eq!(map_chat(&with, &label).poll_capability, Some(2));
        let without: BeeperChat = serde_json::from_str(
            r#"{"id":"!a:b","accountID":"acc","network":"WhatsApp","title":"T"}"#,
        )
        .unwrap();
        assert_eq!(map_chat(&without, &label).poll_capability, None);
    }

    #[test]
    fn chat_ids_are_url_encoded() {
        assert_eq!(encode_segment("!a:b.c/d e"), "%21a%3Ab.c%2Fd%20e");
    }
}

#[cfg(test)]
mod code_language_bridge_tests {
    use super::*;
    #[test]
    fn explicit_html_language_survives_but_a_shell_first_line_is_code() {
        for html in [
            r#"<pre><code class="language-zsh">echo hello</code></pre>"#,
            r#"<pre data-language="zsh">echo hello</pre>"#,
        ] {
            let mapped = plain_rich_text(html);
            assert_eq!(mapped, "```zsh\necho hello\n```");
        }
        let mapped = plain_rich_text("<pre>zsh\necho hello</pre>");
        assert_eq!(mapped, "```\nzsh\necho hello\n```");
        // The WhatsApp bridge keeps the text between the sender's backticks:
        // "```zsh" on the opening line arrives as the first content line.
        assert_eq!(
            plain_rich_text("<pre><code>zsh\necho hello\n</code></pre>"),
            "```zsh\necho hello\n```"
        );
        // A bare opening fence leaves a line break first: the word is code,
        // and that line break is the fence line's own, not a blank line.
        assert_eq!(
            plain_rich_text("<pre><code>\nzsh\necho hello\n</code></pre>"),
            "```\nzsh\necho hello\n```"
        );
        // Without a closing line of its own, or as the only line, it stays.
        for html in [
            "<pre><code>zsh\necho hello</code></pre>",
            "<pre><code>zsh\n</code></pre>",
            "<pre><code>echo hi\npwd\n</code></pre>",
        ] {
            assert!(plain_rich_text(html).starts_with("```\n"), "{html:?}");
        }
        assert!(html_code_language(r#"code class="language-zsh`bad""#).is_none());
    }
}

/// What the chat list says of a chat's unread messages. With the native
/// tests only.
#[cfg(all(test, feature = "demo"))]
mod unread_marks {
    use super::*;

    fn listed(kind: &str, extra: serde_json::Value) -> Chat {
        let mut chat = serde_json::json!({
            "id": "club", "accountID": "made-up", "network": "Made up",
            "title": "Club", "type": kind, "unreadCount": 3
        });
        for (key, value) in extra.as_object().unwrap() {
            chat[key] = value.clone();
        }
        map_chat(&serde_json::from_value(chat).unwrap(), &|_| {
            "Made up".into()
        })
    }

    #[test]
    fn an_unread_mention_in_a_group_is_known() {
        let mentions = |kind: &str, count: i64| {
            let count = serde_json::json!({ "unreadMentionsCount": count });
            listed(kind, count).unread_mention.is_some()
        };
        assert!(mentions("group", 1));
        assert!(!mentions("group", 0));
        assert!(!mentions("single", 1), "all of it is for us");
        let silent = listed("group", serde_json::json!({}));
        assert!(silent.unread_mention.is_none());
    }

    /// The next list took the dot from a chat marked unread by hand, and
    /// a mark made on another device never showed.
    #[test]
    fn a_chat_marked_unread_keeps_its_mark() {
        let marked = |marked: bool| {
            let marked = serde_json::json!({ "unreadCount": 0, "isMarkedUnread": marked });
            listed("single", marked).marked_unread
        };
        assert!(marked(true));
        assert!(!marked(false));
    }
}
