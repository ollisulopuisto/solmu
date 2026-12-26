//! Channel bridge between the UI and asynchronous runtime.
//!
//! A dedicated tokio runtime owns the Beeper connection and media
//! work. Commands and events cross channels, and events wake the UI.

use std::path::PathBuf;

use tokio::sync::mpsc;

use crate::model::{
    Chat, ChatId, Contact, Gif, GifError, Message, PollDraft, StickerPack, StorageStats,
};
use crate::paths::AccountDirs;

pub(crate) mod picture_edit;

// Re-exported so the picker can detect pasted Signal pack links.
pub mod beeper;
mod linked_media;
pub mod local_ai;
mod local_files;
pub(crate) mod sticker_store;
mod update_commands;
/// Chats a free account pins; the worker enforces the cap.
pub const PINNED_CHATS: usize = 3;
/// Chats a WhatsApp Premium ("Plus") account pins.
pub const PLUS_PINNED_CHATS: usize = 20;

/// Result of a deletion request, without protocol errors crossing the bridge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MessageRemovalOutcome {
    Accepted,
    /// The library cannot establish whether the write was accepted.
    Uncertain,
}

/// Beeper connection state.
#[derive(Clone, Debug, PartialEq)]
pub enum LinkStatus {
    Starting,
    Connecting,
    Connected,
    /// Connection dropped and automatic reconnection is active.
    Disconnected {
        reason: String,
    },
    /// Device unlinked by the phone.
    LoggedOut,
    Failed(String),
}

impl LinkStatus {
    pub fn is_connected(&self) -> bool {
        matches!(self, Self::Connected)
    }

    /// The banner's connection wording: what the state means for the
    /// user's messages, never how Solmu reaches the network. A technical
    /// reason or failure stays out of it; callers show a known `cause`
    /// beside it and the raw `detail` behind a Details control.
    pub fn connection_copy(&self, locale: crate::i18n::Locale, beeper: bool) -> String {
        use crate::i18n::gettext;
        // One literal per branch, so each reaches the catalogs.
        match self {
            Self::Starting | Self::Connecting => {
                if beeper {
                    gettext(locale, "Connecting to Beeper…")
                } else {
                    gettext(locale, "Connecting to WhatsApp…")
                }
            }
            Self::Connected => {
                if beeper {
                    gettext(locale, "Loading your chats…")
                } else {
                    gettext(locale, "Linked. Waiting for your chats…")
                }
            }
            Self::Disconnected { .. } => {
                if beeper {
                    gettext(
                        locale,
                        "Offline. Messages can’t be sent until Solmu reconnects.",
                    )
                } else {
                    // This banner has a Retry button.
                    gettext(
                        locale,
                        "Offline. Messages can’t be sent until Solmu reconnects. Retry to reconnect now.",
                    )
                }
            }
            Self::Failed(_) => {
                if beeper {
                    gettext(locale, "Can’t connect to your Beeper account.")
                } else {
                    gettext(locale, "Can’t connect to WhatsApp.")
                }
            }
            Self::LoggedOut => {
                if beeper {
                    gettext(locale, "You’re signed out of Beeper.")
                } else {
                    gettext(locale, "Not linked to a phone")
                }
            }
        }
        .into_owned()
    }

    /// The sign-in card's wording, which has no messages to send: while
    /// offline, the chats are what waits. Otherwise as `connection_copy`.
    pub fn sign_in_copy(&self, locale: crate::i18n::Locale) -> String {
        match self {
            Self::Disconnected { .. } => crate::i18n::gettext(
                locale,
                "Offline. Your chats will load when Solmu reconnects.",
            )
            .into_owned(),
            _ => self.connection_copy(locale, true),
        }
    }

    /// The cause behind an offline or failed state, when the technical
    /// detail names one the user can act on. `None` when it is unknown.
    pub fn cause(&self) -> Option<ConnectionCause> {
        let text = self.detail()?.to_lowercase();
        let any = |needles: &[&str]| needles.iter().any(|needle| text.contains(needle));
        if any(&["no answer yet from the computer"]) {
            Some(ConnectionCause::ServerAway)
        } else if any(&["beeper_access_token is empty"]) {
            Some(ConnectionCause::NotSignedIn)
        } else if any(&["returned 401", "returned 403", "invalid token characters"]) {
            Some(ConnectionCause::SignInRejected)
        } else if any(&[
            "endpoint url",
            "root url",
            "must use https",
            "credentials in the endpoint",
        ]) {
            Some(ConnectionCause::AddressSetting)
        } else if any(&[
            "could not connect",
            "connection refused",
            "timed out",
            "transport failed",
        ]) {
            Some(ConnectionCause::Unreachable)
        } else {
            None
        }
    }

    /// The technical reason behind an offline or failed state, for the
    /// Details control under the plain copy. `None` for the other states.
    pub fn detail(&self) -> Option<&str> {
        match self {
            Self::Disconnected { reason: text } | Self::Failed(text) => {
                Some(text.as_str()).filter(|text| !text.trim().is_empty())
            }
            _ => None,
        }
    }
}

/// A connection problem whose cause Solmu knows and the user can act on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConnectionCause {
    /// The computer that runs Beeper has not answered since the start.
    ServerAway,
    NotSignedIn,
    SignInRejected,
    Unreachable,
    AddressSetting,
}

impl ConnectionCause {
    /// The cause in the user's words, with what they can do about it.
    pub fn copy(self, locale: crate::i18n::Locale) -> String {
        use crate::i18n::gettext;
        match self {
            Self::ServerAway => gettext(
                locale,
                "Solmu can’t reach the computer that runs Beeper. If its address has changed, quit Solmu and hold Option while you open it again.",
            ),
            Self::NotSignedIn => gettext(locale, "Solmu isn’t signed in to Beeper yet."),
            Self::SignInRejected => gettext(
                locale,
                "Beeper didn’t accept the saved sign-in. Sign in again.",
            ),
            Self::Unreachable => gettext(
                locale,
                "Solmu can’t reach Beeper. Make sure Beeper is running.",
            ),
            Self::AddressSetting => gettext(locale, "The Beeper address in Settings isn’t valid."),
        }
        .into_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::{ConnectionCause, LinkStatus};
    use crate::i18n::Locale;

    #[test]
    fn connection_copy_matches_backend_and_does_not_claim_linked_when_offline() {
        let en = Locale::English;
        assert_eq!(
            LinkStatus::Connecting.connection_copy(en, true),
            "Connecting to Beeper…"
        );
        assert_eq!(
            LinkStatus::Connected.connection_copy(en, true),
            "Loading your chats…"
        );
        let disconnected = LinkStatus::Disconnected {
            reason: "Connection refused".into(),
        };
        let text = disconnected.connection_copy(en, true);
        assert_eq!(
            text,
            "Offline. Messages can’t be sent until Solmu reconnects."
        );
        assert!(!text.contains("Linked"));
        assert_eq!(disconnected.detail(), Some("Connection refused"));
        assert_eq!(
            LinkStatus::Connecting.connection_copy(en, false),
            "Connecting to WhatsApp…"
        );
        let failed = LinkStatus::Failed("BEEPER_ACCESS_TOKEN is empty".into());
        assert_eq!(
            failed.connection_copy(en, true),
            "Can’t connect to your Beeper account."
        );
        assert_eq!(failed.detail(), Some("BEEPER_ACCESS_TOKEN is empty"));
        assert_eq!(failed.cause(), Some(ConnectionCause::NotSignedIn));
        assert_eq!(
            LinkStatus::Disconnected {
                reason: "Beeper chat refresh failed: connection timed out".into()
            }
            .cause(),
            Some(ConnectionCause::Unreachable)
        );
        assert_eq!(LinkStatus::Failed("odd".into()).cause(), None);
        assert_eq!(
            disconnected.sign_in_copy(en),
            "Offline. Your chats will load when Solmu reconnects."
        );
        assert_eq!(LinkStatus::Connected.detail(), None);
    }
}

/// Oldest loaded message timestamp and id used as a page boundary.
pub type PageKey = (i64, String);

#[derive(Clone, Debug)]
pub struct CreatedPoll {
    pub id: String,
    pub secret: Vec<u8>,
    pub creator: String,
    pub recipients: Vec<String>,
}

#[derive(Debug)]
pub enum Command {
    BatchArchive {
        request: u64,
        expected: crate::merged::Member,
        chat: ChatId,
    },
    BatchDelete {
        request: u64,
        expected: crate::merged::Member,
        chat: ChatId,
        id: String,
        everyone: bool,
    },
    BeeperMedia(crate::pending_media::Job),
    RefreshPoll {
        chat: ChatId,
        message: String,
    },
    PollHistoryFailed {
        chat: ChatId,
        message: String,
        requested: std::time::Instant,
    },
    CreatePoll {
        chat: ChatId,
        draft: PollDraft,
    },
    PollCreated {
        chat: ChatId,
        draft: PollDraft,
        result: Result<CreatedPoll, String>,
    },
    VotePoll {
        chat: ChatId,
        message: String,
        choices: Vec<usize>,
    },
    PollVoted {
        chat: ChatId,
        message: String,
        choices: Vec<usize>,
        at: i64,
        result: Result<String, String>,
    },
    PollDecoded {
        vote: crate::archive::PollVote,
        choices: Option<Vec<usize>>,
    },
    /// One-click quoted send. Failures are reported without touching drafts.
    SendQuickReply {
        chat: ChatId,
        text: String,
        quoting: crate::model::ReplyTarget,
    },
    SendText {
        draft: Option<(ChatId, u64)>,
        chat: ChatId,
        text: String,
        quoting: Option<crate::model::ReplyTarget>,
        mentions: Vec<String>,
    },
    SendLocation {
        chat: ChatId,
        latitude: f64,
        longitude: f64,
        quoting: Option<crate::model::ReplyTarget>,
    },
    ReplyInteractive {
        chat: ChatId,
        message: String,
        button: usize,
        choice: Option<usize>,
    },
    /// Forwards archived messages to each chat in `to_chats`, oldest first.
    /// The whole batch is refused when it names more chats than
    /// [`forward_limit`](crate::model::forward_limit) allows for these messages.
    /// Resume identity-only confirmation reads; never submits messages.
    BeeperResumeForwards(Vec<crate::composed_forward::ForwardedMessage>),
    BeeperForward {
        generation: u64,
        prepared: bool,
        append_at: usize,
        items: Vec<(usize, crate::composed_forward::Item)>,
    },
    Forward {
        from_chat: ChatId,
        messages: Vec<String>,
        to_chats: Vec<ChatId>,
    },
    /// Asks how many chats these messages may be forwarded to at once,
    /// answered with [`Event::ForwardLimit`].
    ForwardLimit {
        from_chat: ChatId,
        messages: Vec<String>,
    },
    /// Updates our typing state in a chat.
    Composing {
        chat: ChatId,
        composing: bool,
    },
    /// Stores the open chat's unsent text, so it survives a restart.
    SaveDraft {
        chat: ChatId,
        text: String,
    },
    WriteDraftState {
        chat: ChatId,
        revision: u64,
        text: String,
        shelf: Vec<crate::draft_state::Parked>,
    },
    /// Marks a visible chat read and optionally sends receipts.
    MarkRead {
        chat: ChatId,
        receipts: bool,
    },
    /// Marks a chat with nothing pending as unread, here and on the phone.
    MarkUnread(ChatId),
    /// Follows one of our group messages' receipts while "Message info" is
    /// open, or stops following with `None`.
    WatchReceipts(Option<(ChatId, String)>),
    /// Result of a private read-state update to the other linked devices.
    ReadSyncFinished {
        chat: ChatId,
        through: i64,
        success: bool,
    },
    /// Result of an unread mark sent to the other linked devices, keyed by
    /// when the mark was made.
    UnreadSyncFinished {
        chat: ChatId,
        marked_at: i64,
        success: bool,
    },
    /// Loads archived chat messages before an optional boundary.
    LoadChat {
        chat: ChatId,
        before: Option<PageKey>,
    },
    /// A chat's newest page, without making it the open chat.
    LoadLatest(ChatId),
    /// Fresh initial history for a restored source, with an opaque request token.
    LoadRestoredChat {
        chat: ChatId,
        token: u64,
    },
    /// Asks for one chat's active pins, for the line under its header.
    LoadPins(ChatId),
    /// Requests messages before the archive's earliest message. `explicit`
    /// marks a request the reader made by scrolling to the top: only those
    /// report a phone that did not answer, since automatic requests (short
    /// or empty chats) are often legitimately left unanswered.
    FetchOlder {
        chat: ChatId,
        explicit: bool,
    },
    /// Requests phone history immediately before an archived message to repair
    /// gaps or ordering inside an already loaded conversation.
    ReloadHistory {
        chat: ChatId,
        message: String,
    },
    /// Whether the background may fetch older history, and the chat the reader
    /// has open, so it is asked for its older messages first.
    SetHistoryPrefetch {
        on: bool,
        focused: Option<ChatId>,
    },
    /// A page of the chat's photos and playable videos, answered by
    /// `Event::ChatMedia`. `None` asks for the newest page; `around` centres it
    /// on one message, so a viewer opened on a photo older than the newest
    /// page still has an album to step through. Any view that lists a chat's
    /// photos and clips (the viewer's album, a chat's media panel) asks this
    /// way and tells its answer apart by `chat` and `around`.
    LoadChatMedia {
        chat: ChatId,
        around: Option<String>,
        /// True for an open/live refresh; false continues the older edge.
        fresh: bool,
    },
    Download {
        /// Asked for by the reader: no size limit, a deadline that grows
        /// with the file.
        manual: bool,
        card: Option<usize>,
        chat: ChatId,
        message: String,
    },
    /// Downloads a motion photo's clip.
    DownloadMotion {
        chat: ChatId,
        message: String,
    },
    /// Requests a profile picture; `full` selects the info-dialog size.
    FetchAvatar {
        id: String,
        full: bool,
    },
    /// Loads archived messages from `id` through the current page.
    LoadUntil {
        chat: ChatId,
        id: String,
        before: PageKey,
    },
    /// Searches visible archived message text.
    SearchMessages {
        query: String,
    },
    /// Expands a global search by one cursor page.
    SearchMessagesMore {
        query: String,
    },
    /// Expands an in-chat search by one cursor page.
    SearchChatMessagesMore {
        chat: ChatId,
        query: String,
        from: Option<i64>,
        until: Option<i64>,
    },
    /// Background search across exact linked member chats, separate from history loading.
    SearchLinkedMessages {
        request: u64,
        members: Vec<crate::merged::Member>,
        query: String,
        from: Option<i64>,
        until: Option<i64>,
    },
    StopLinkedSearch,
    /// Searches one chat, optionally inside a Unix-second day range.
    SearchChatMessages {
        chat: ChatId,
        query: String,
        from: Option<i64>,
        until: Option<i64>,
    },
    /// Stars or unstars one archived message.
    SetStar {
        chat: ChatId,
        message: String,
        starred: bool,
    },
    /// Asks for the starred messages.
    LoadStarred,
    /// Result of a star or unstar request.
    Starred {
        chat: ChatId,
        message: String,
        starred: bool,
        /// Which attempt this answer belongs to. A later click or a phone
        /// update wins, and this answer is ignored.
        generation: u64,
        /// The account that asked. A request that outlives its account must
        /// not write the next one, whose generations start over.
        session: u64,
        result: Result<(), String>,
    },
    /// Lists one chat's pictures, videos, documents and links for the info
    /// panel. `request` comes back with the answer, so a late answer to an
    /// earlier request is told apart from the one being waited for.
    ListChatShared {
        chat: ChatId,
        request: u64,
    },
    /// Creates an archive chat before its first message is sent.
    EnsureChat {
        chat: ChatId,
        name: String,
    },
    /// Internal: the id a phone-history request went out under, which the
    /// phone's answer names. `serial` is the worker's number for the request.
    OlderSent {
        chat: ChatId,
        serial: u64,
        request: String,
    },
    /// Internal result for a failed phone-history request.
    OlderFailed {
        chat: ChatId,
        serial: u64,
        error: String,
    },
    /// Internal group-metadata failure.
    GroupInfoFailed {
        chat: ChatId,
        request_generation: u64,
        /// Whether the server refusal is permanent.
        permanent: bool,
    },
    PrepareEdit {
        chat: ChatId,
        id: String,
        account: String,
        request: u64,
    },
    EditText {
        chat: ChatId,
        id: String,
        text: String,
        mentions: Vec<String>,
    },
    /// Internal: WhatsApp's answer to an edit sent from here. The archive
    /// takes the new text only once WhatsApp accepts it.
    EditSettled {
        chat: ChatId,
        id: String,
        /// Orders edits sent from here, so a late answer to an older one
        /// cannot replace a newer one.
        generation: u64,
        accepted: Result<(crate::model::Content, Vec<crate::model::MentionRef>), String>,
    },
    Revoke {
        chat: ChatId,
        id: String,
    },
    DeleteLocal {
        chat: ChatId,
        id: String,
    },
    /// Completion of the account's deletion sync, before removing our copy.
    MessageDeletedForMe {
        generation: u64,
        chat: ChatId,
        id: String,
        outcome: MessageRemovalOutcome,
    },
    /// Selects files with the desktop picker for the composer. `documents`
    /// stages them to go as documents, pictures included.
    PickFiles {
        chat: ChatId,
        documents: bool,
    },
    /// Sends files with the caption on the first.
    SendFiles {
        chat: ChatId,
        paths: Vec<PathBuf>,
        /// Sends every file as a document with its original bytes, instead
        /// of turning pictures, videos and audio into media messages.
        documents: bool,
        /// Sends the one supported photo as a WhatsApp view-once message.
        view_once: bool,
        caption: Option<String>,
        mentions: Vec<String>,
        /// The message the first file replies to.
        quoting: Option<crate::model::ReplyTarget>,
    },
    /// Sends a clipboard image as straight-alpha RGBA.
    SendImage {
        chat: ChatId,
        width: u32,
        height: u32,
        rgba: Vec<u8>,
        /// Sends this pasted picture as a WhatsApp view-once message.
        view_once: bool,
        caption: Option<String>,
        mentions: Vec<String>,
        quoting: Option<crate::model::ReplyTarget>,
    },
    /// Syncs chat mute state. `Some(0)` is indefinite and `None` unmutes.
    SetMuted(ChatId, Option<i64>),
    /// Locks or unlocks a chat (the locked folder).
    SetLocked(ChatId, bool),
    /// Creates a label; the worker owns the clock for its id.
    CreateLabel {
        name: String,
        color_hex: String,
    },
    /// Renames and recolours a label.
    UpdateLabel {
        id: String,
        name: String,
        color_hex: String,
    },
    /// Deletes a label and takes it off every chat.
    DeleteLabel(String),
    /// Replaces the labels of one chat.
    SetChatLabels {
        chat: ChatId,
        labels: Vec<String>,
    },
    /// Normalizes, encodes, and sends mono 48 kHz push-to-talk audio.
    SendVoice {
        chat: ChatId,
        samples: Vec<f32>,
        quoting: Option<crate::model::ReplyTarget>,
    },
    /// Sends a played receipt for a voice message.
    MarkPlayed {
        chat: ChatId,
        message: String,
        sender: String,
        receipts: bool,
    },
    /// Sends a WebP sticker.
    SendSticker {
        chat: ChatId,
        path: PathBuf,
        quoting: Option<crate::model::ReplyTarget>,
    },
    /// Saves a sticker file.
    SaveSticker {
        path: PathBuf,
    },
    /// Internal: the phone received one favorite change, or refused it.
    FavoritePushed {
        hash: String,
        updated_at: i64,
        result: Result<Vec<u8>, String>,
    },
    /// Internal: every queued favorite change was sent.
    FavoritesPushed,
    /// Internal: the one-time replay of the phone's favorites finished.
    FavoritesRecovered {
        complete: bool,
    },
    /// Internal: the one-time replay of the phone's contacts, for the first
    /// names saved before Solmu kept them, finished.
    FirstNamesRecovered {
        complete: bool,
    },
    /// Internal: the one-time replay of the phone's stars, for those made
    /// before Solmu followed them, finished.
    StarsRecovered {
        complete: bool,
    },
    /// Internal: a favorite from the phone finished downloading.
    FavoriteFetched {
        hash: String,
        result: Result<PathBuf, String>,
    },
    /// Takes a sticker out of Recent here and on the phone.
    RemoveRecentSticker {
        path: PathBuf,
    },
    /// Removes a saved sticker.
    ForgetSticker {
        path: PathBuf,
    },
    /// Imports a pack from a signal.art link.
    ImportStickerUrl {
        url: String,
    },
    /// Selects and imports a .wastickers or zip archive.
    PickStickerArchive,
    /// Asks for an audio file to use as a notification sound.
    PickNotificationSound {
        mention: bool,
    },
    /// Asks for an audio file for one chat's notifications.
    PickChatSound(ChatId),
    /// Asks for a folder for new downloads.
    PickDownloadFolder,
    /// Asks for a wallpaper image and copies it into the state directory.
    PickWallpaperImage,
    /// Deletes the copied wallpaper image.
    RemoveWallpaperImage,
    /// Changes our display name and About text; `None` keeps the current one.
    SetProfile {
        name: Option<String>,
        about: Option<String>,
    },
    /// Asks for a picture and makes it our profile picture.
    PickProfilePicture,
    /// Internal: a picked picture, cropped and encoded as JPEG.
    SetProfilePicture(Vec<u8>),
    /// Renames a group on WhatsApp, for everyone in it.
    SetGroupName {
        chat: ChatId,
        name: String,
    },
    /// Asks for a picture and makes it the group's photo.
    PickGroupPicture(ChatId),
    /// Sets the group's photo to a JPEG, or removes it with `None`.
    SetGroupPicture {
        chat: ChatId,
        jpeg: Option<Vec<u8>>,
    },
    /// Asks for a picture for a group being created, and answers with
    /// `Event::NewGroupPicture`: cropped and encoded as a group photo is.
    PickNewGroupPicture,
    /// Creates a group with us as its admin, answered by `Event::GroupCreated`.
    /// `members` are canonical chat ids; `picture` a staged JPEG from
    /// `PickNewGroupPicture`, set once the group exists.
    CreateGroup {
        request: u64,
        subject: String,
        members: Vec<ChatId>,
        picture: Option<std::path::PathBuf>,
    },
    /// Internal: WhatsApp answered `CreateGroup`.
    GroupCreated {
        request: u64,
        result: Result<CreatedGroup, crate::new_group::CreateFailure>,
        picture: Option<std::path::PathBuf>,
    },
    /// Asks for a group's invite link, answered by `Event::GroupInviteLink`;
    /// `reset` revokes the old link first, for admins.
    GroupInviteLink {
        chat: ChatId,
        reset: bool,
    },
    /// Adds people to a group, answered by `Event::GroupMembersAdded`.
    /// `members` are canonical chat ids.
    AddGroupMembers {
        chat: ChatId,
        members: Vec<ChatId>,
    },
    /// Changes one of a group's permissions, for its admins: `members`
    /// true lets every member (for approval, turns it on).
    SetGroupPermission {
        chat: ChatId,
        permission: crate::group_admin::Permission,
        members: bool,
    },
    /// Makes a member an admin, dismisses one, or removes them.
    ChangeGroupMember {
        chat: ChatId,
        member: ChatId,
        change: crate::group_admin::MemberChange,
    },
    /// Internal: WhatsApp answered one of the group management commands.
    GroupManaged {
        chat: ChatId,
        answer: GroupAnswer,
    },
    /// Internal: WhatsApp answered a change to a group's name or photo.
    GroupEdited {
        chat: ChatId,
        edit: GroupEdit,
        result: Result<(), String>,
    },
    /// Internal: the server accepted a profile change.
    ProfileSaved {
        name: Option<String>,
        about: Option<String>,
        picture: bool,
    },
    /// Where new downloads go; `None` is the cache.
    SetDownloadFolder(Option<std::path::PathBuf>),
    /// Whether archived chats stay archived when a new message arrives or is
    /// sent; when not, a new message unarchives the chat here.
    SetKeepChatsArchived(bool),
    /// The machine woke up from sleep: a link open across it can still look
    /// established while nothing arrives, so reconnect it now.
    Resumed,
    /// Asks where to save a copy of an attachment, then copies it there.
    SaveAttachmentAs {
        source: std::path::PathBuf,
        name: String,
    },
    /// The reader tried to open this message's attachment and its file is
    /// gone: finds it again or lets it download again.
    AttachmentMissing {
        chat: ChatId,
        message: String,
        card: Option<usize>,
        path: PathBuf,
    },
    /// Opens the log, or shows it in its folder, off the interface thread;
    /// only a failure reports back.
    OpenLog(PathBuf),
    /// Asks for one folder, then saves every named attachment into it.
    SaveAttachments {
        files: Vec<(std::path::PathBuf, String)>,
    },
    /// Reads and decodes an image file off the UI thread for clipboard writing.
    PrepareClipboardImage(PathBuf),
    /// Deletes an imported pack directory.
    DeleteStickerPack {
        dir: PathBuf,
    },
    /// Internal pack-import result. An empty error means the picker was canceled.
    StickerPackImported {
        result: Result<String, String>,
    },
    /// Downloads a sticker pack shared in a chat so it can be viewed.
    ViewStickerPack {
        chat: ChatId,
        message: String,
    },
    /// Internal: a shared sticker pack finished downloading.
    StickerPackViewed {
        result: Result<(StickerPack, String), String>,
    },
    /// Copies a viewed pack into the packs here.
    AddStickerPack {
        dir: PathBuf,
        name: String,
    },
    /// Sends a pack as a WhatsApp sticker pack message.
    SendStickerPack {
        chat: ChatId,
        dir: PathBuf,
    },
    /// Chooses a picture to make a sticker from.
    PickStickerPicture,
    /// Internal: the chosen picture, its size, and whether it has see-through
    /// pixels; or an empty error when the choice was cancelled.
    StickerPicturePicked {
        result: Result<(PathBuf, u32, u32, bool), String>,
    },
    /// Makes a sticker from a picture, then adds it to favorites or, with a
    /// chat, sends it there.
    MakeSticker {
        source: PathBuf,
        crop: crate::model::StickerCrop,
        transparent: bool,
        emojis: Vec<String>,
        chat: Option<ChatId>,
        quoting: Option<crate::model::ReplyTarget>,
    },
    /// Internal: a made sticker, and where it goes.
    StickerMade {
        result: Result<PathBuf, String>,
        chat: Option<ChatId>,
        quoting: Option<crate::model::ReplyTarget>,
    },
    /// Reads a staged picture's size, so the cropper can open on it.
    InspectPicture {
        target: crate::app::AttachmentId,
        path: PathBuf,
    },
    /// Internal: the inspected picture's size, or why it could not be read.
    PictureInspected {
        target: crate::app::AttachmentId,
        result: Result<(u32, u32), String>,
    },
    /// Turns and crops a staged picture, writing the result beside the media
    /// cache so it can be sent in place of the original.
    ApplyPictureEdit {
        target: crate::app::AttachmentId,
        source: crate::model::PictureSource,
        width: u32,
        height: u32,
        crop: crate::model::PictureCrop,
        turns: u8,
    },
    /// Internal: the edited picture, ready to replace the staged attachment.
    PictureEdited {
        target: crate::app::AttachmentId,
        result: Result<PathBuf, String>,
    },
    /// Creates an empty local sticker pack under the given name.
    CreateStickerPack {
        name: String,
    },
    /// Files a sticker into a local pack by its content, or takes it out.
    /// The sticker's own file stays where it is.
    SetStickerPack {
        pack: PathBuf,
        sticker: PathBuf,
        member: bool,
    },
    /// Saves a name through contact sync. `first_name` is the short display
    /// name; `to_phone` also adds it to the phone's address book.
    SaveContact {
        id: String,
        full_name: String,
        first_name: Option<String>,
        to_phone: bool,
    },
    /// Internal contact-save result.
    ContactSaved {
        generation: u64,
        id: String,
        name: String,
        first_name: Option<String>,
        error: Option<String>,
    },
    /// Checks a number, optionally saves it, and opens its chat.
    NewContact {
        request: u64,
        phone: String,
        full_name: Option<String>,
        first_name: Option<String>,
        to_phone: bool,
    },
    /// Internal number-lookup result.
    ContactChecked {
        generation: u64,
        request: u64,
        phone: String,
        full_name: Option<String>,
        first_name: Option<String>,
        to_phone: bool,
        registered: Result<bool, String>,
    },
    /// Prepare a sticker locally before it joins the owning linked draft.
    PrepareSticker {
        owner: ChatId,
        source: PathBuf,
        crop: crate::model::StickerCrop,
        transparent: bool,
    },
    /// Retrieve a public GIF without using the authenticated Beeper client.
    PrepareGif {
        owner: ChatId,
        gif: Gif,
    },
    /// Send a staged native GIF or sticker with its exact source/reply.
    SendTypedMedia {
        chat: ChatId,
        path: PathBuf,
        kind: MediaKind,
        caption: Option<String>,
        quoting: Option<crate::model::ReplyTarget>,
    },
    /// Downloads and sends a GIF as a short looping video.
    SendGif {
        chat: ChatId,
        gif: Gif,
        quoting: Option<crate::model::ReplyTarget>,
    },
    /// Searches GIPHY or lists trending results for an empty query.
    SearchGifs {
        query: String,
        key: String,
    },
    /// Loads recent and saved stickers for the picker.
    RecentStickers,
    React {
        chat: ChatId,
        message: String,
        emoji: String,
    },
    SetArchived(ChatId, bool),
    /// Beeper server reminder; None clears it. ISO8601 UTC timestamp.
    WatchBeeperChats(Vec<ChatId>),
    /// Mirror Beeper pins into favorites: each chat's current pin flag, from
    /// the latest list the bridge sent.
    MirrorPins(Vec<(ChatId, bool)>),
    /// Stores the bounded startup view of the open chats for the next launch.
    SaveSnapshot(crate::snapshot::Snapshot),
    /// Removes the stored startup view: logout, removal or cleared data.
    ClearSnapshot,
    /// Resolve the authors and previews of quoted messages that were not
    /// in the loaded page: (message holding the quote, quoted message id).
    ResolveQuotes {
        chat: ChatId,
        refs: Vec<(String, String)>,
    },
    SetBeeperReminder {
        chat: ChatId,
        at: Option<String>,
        /// The reminder goes away if someone writes in the chat first.
        unless_reply: bool,
    },
    /// Lists the companion scheduler's queue.
    ListScheduled {
        scheduler_url: String,
        scheduler_token: String,
        /// A background refresh: an unreachable scheduler is not announced.
        quiet: bool,
    },
    /// Acts on one scheduled item (cancel, retry, send-now).
    ScheduledAction {
        scheduler_url: String,
        scheduler_token: String,
        id: String,
        action: String,
    },
    /// Schedules a message through the solmu-scheduler companion service.
    ScheduleSend {
        scheduler_url: String,
        scheduler_token: String,
        account: String,
        chat: ChatId,
        text: String,
        due_at: i64,
        quoting: Option<String>,
        replaces: Option<String>,
        repeat: Option<crate::recurrence::Repeat>,
    },
    /// Leaves a group or channel. `archive` also hides the chat in Archived.
    LeaveGroup {
        chat: ChatId,
        archive: bool,
    },
    /// Deletes a chat on the phone, then here once the phone agreed.
    DeleteChat(ChatId),
    /// Whether the phone deleted a chat requested through `DeleteChat`.
    ChatDeleted {
        chat: ChatId,
        deleted: bool,
        through: i64,
    },
    /// Clears a chat's messages on the phone, then here once the phone
    /// agreed. The chat itself stays.
    ClearChat(ChatId),
    /// Whether the phone cleared a chat requested through `ClearChat`.
    ChatCleared {
        chat: ChatId,
        cleared: bool,
        through: i64,
    },
    SetPinned(ChatId, bool),
    /// Pins or unpins one message for everyone in the chat.
    SetMessagePinned {
        chat: ChatId,
        message: String,
        pinned: bool,
    },
    /// Result of a pin or unpin request.
    MessagePinned {
        chat: ChatId,
        message: String,
        pinned: bool,
        /// When the click was made. An older answer cannot overwrite a newer one.
        at: i64,
        /// Which attempt this answer belongs to.
        generation: u64,
        /// The link the request was sent on: an answer that outlives a
        /// logout must not write the next account's archive.
        session: u64,
        expires_at: i64,
        result: Result<(), String>,
    },
    /// Marks a chat as a favorite, or removes the mark. Persisted locally;
    /// Beeper has no favorites of its own to sync with.
    SetFavorite(ChatId, bool),
    /// Moves a favorite to a new zero-based place in the favorites order.
    MoveFavorite {
        chat: ChatId,
        position: usize,
    },
    /// The phone answered a favorites list sent at `at` holding the queued
    /// changes up to `through`.
    FavoritesSent {
        through: i64,
        at: i64,
        success: bool,
    },
    /// Asks the backend to let this account go; `AccountRemoved` answers.
    RemoveAccount,
    Reconnect,
    /// Use this proxy setting and reconnect. Empty follows the environment.
    SetProxy(String),
    /// Sets aside an unreadable archive and the linked session, then starts
    /// over with a new archive and a new link.
    StartOverArchive,
    /// Whether the person is looking at Solmu. While they are not, the
    /// linked phone keeps receiving push notifications.
    SetOnline(bool),
    Shutdown,
    /// Internal send result.
    Sent {
        chat: ChatId,
        id: String,
        error: Option<String>,
    },
    /// Internal attachment-download result.
    Downloaded {
        card: Option<usize>,
        chat: ChatId,
        id: String,
        result: Result<PathBuf, String>,
    },
    /// Internal motion-clip download result.
    MotionDownloaded {
        chat: ChatId,
        id: String,
        result: Result<PathBuf, String>,
    },
    /// Internal recent-sticker download result.
    StickerFetched {
        hash: String,
        result: Result<PathBuf, String>,
    },
    /// Internal profile-picture result.
    AvatarFetched {
        id: String,
        full: bool,
        path: Option<PathBuf>,
    },
    /// Internal retryable profile-picture failure.
    AvatarFailed {
        id: String,
        full: bool,
    },
    /// Internal account about-text result.
    MeInfo {
        about: Option<String>,
    },
    /// Internal GIPHY result.
    GifResults {
        query: String,
        results: Result<Vec<Gif>, GifError>,
    },
    /// Measures this account's media cache for Settings, answered by
    /// `Event::StorageStats` with the same `token`.
    LoadStorageStats {
        token: u64,
    },
    /// Deletes the files in this account's media cache, never the archive,
    /// so attachments download again when viewed. Answered like
    /// `LoadStorageStats`, with `cleared` set.
    ClearMediaCache {
        token: u64,
    },
    /// Internal: a measurement made off the runtime, after a clear when
    /// `cleared`.
    StorageMeasured {
        stats: Option<StorageStats>,
        token: u64,
        cleared: bool,
    },
    /// Internal file-picker result.
    Picked {
        chat: ChatId,
        paths: Vec<PathBuf>,
        documents: bool,
    },
    /// Internal uploaded attachment ready for archiving and sending.
    Outbound {
        chat: ChatId,
        row: Box<Message>,
        raw: Vec<u8>,
    },
    /// Internal send audience. The sender waits for it to be archived.
    GroupRecipients {
        chat: ChatId,
        id: String,
        recipients: Vec<String>,
        lids: Vec<(String, String)>,
        stored: tokio::sync::mpsc::UnboundedSender<bool>,
    },
    /// Internal group metadata result.
    GroupInfo {
        chat: ChatId,
        /// Metadata request operation that produced this reply.
        request_generation: u64,
        name: Option<String>,
        description: String,
        /// Description notice generation when this metadata was requested.
        description_generation: u64,
        participants: Vec<String>,
        read_only: bool,
        ephemeral_expiration: Option<u32>,
        ephemeral_setting_timestamp: Option<i64>,
        /// The chat's leave generation when this metadata was asked for. A
        /// snapshot older than a confirmed leave cannot undo it.
        leave_generation: u64,
        /// Whether only admins may edit the group's name and photo.
        info_locked: bool,
        /// Whether we are an admin of the group.
        admin: bool,
        /// The chat's rename generation when this metadata was asked for. A
        /// snapshot older than a rename made here cannot restore the old name.
        subject_generation: u64,
        /// The group's permissions and admins.
        settings: crate::model::GroupSettings,
        /// The chat's management generation when this metadata was asked
        /// for. A snapshot older than a permission or member change made here
        /// cannot undo it.
        settings_generation: u64,
    },
    /// Internal pairing-code result.
    PairCode {
        result: Result<String, String>,
    },
    /// Internal account read-receipt setting.
    ReceiptsPrivacy {
        disabled: bool,
    },
    /// Full account privacy snapshot, or a failed fetch.
    AccountPrivacy {
        values: Vec<(crate::privacy::PrivacyKind, crate::privacy::PrivacyChoice)>,
        failed: bool,
    },
    /// Asks the phone for the account privacy snapshot again.
    FetchAccountPrivacy,
    /// Writes one account privacy category on the phone.
    SetAccountPrivacy {
        kind: crate::privacy::PrivacyKind,
        choice: crate::privacy::PrivacyChoice,
    },
    /// A confirmed SET for one category.
    AccountPrivacySaved {
        kind: crate::privacy::PrivacyKind,
    },
    /// A failed SET; the interface restores the last snapshot.
    AccountPrivacyFailed {
        kind: crate::privacy::PrivacyKind,
    },
    /// Internal: followed channels and whether each is muted on the server.
    ChannelMutes(Vec<(String, bool)>),
    /// Internal: every followed channel and the name the server gives it
    /// (blank when it has none), from the query numbered `generation`.
    ChannelNames {
        generation: u64,
        names: Vec<(String, String)>,
    },
    /// Internal: the pictures of followed channels, or `None` when the list
    /// could not be read.
    ChannelPictures(Option<Vec<(ChatId, ChannelPicture)>>),
    /// Looks up the group behind an invite code without joining.
    PreviewInvite(String),
    /// Joins the group behind an invite code.
    JoinInvite(String),
    /// Internal result of joining through an invite.
    InviteJoined {
        code: String,
        result: Result<(ChatId, bool), String>,
    },
    /// Ask GitHub whether a newer release exists.
    CheckForUpdates,
    InspectUpdate,
    DownloadUpdate {
        release: crate::updates::Release,
        source: crate::updates::Source,
    },
    InstallUpdate {
        prepared: Box<crate::updates::Prepared>,
        arguments: Vec<String>,
    },
}

/// Read-only Beeper account inventory, including accounts with no chats.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BeeperAccountInfo {
    pub id: String,
    pub name: String,
    pub network: String,
    pub status: String,
    /// The account's own user id from /v1/accounts, when the Server
    /// supplies it: the account-identifier contract that proves a listed
    /// direct chat is the chat with ourselves.
    pub own_user_id: Option<String>,
}

#[derive(Debug)]
pub enum Event {
    /// A chat is read again from its newest page, and this is that page's first
    /// message. The page follows.
    HistoryFrom {
        chat: ChatId,
        first: (i64, String),
    },
    MutationResult {
        request: Option<u64>,
        archived: Option<bool>,
        chat: ChatId,
        message: Option<String>,
        everyone: bool,
        result: Result<(), String>,
    },
    BeeperMediaProgress {
        local: String,
        member: crate::merged::Member,
        state: crate::pending_media::State,
    },
    BeeperMediaResolved {
        local: String,
        member: crate::merged::Member,
        message: Box<Message>,
        complete: bool,
    },
    BeeperForwardRetryPrepared {
        generation: u64,
        items: Vec<(usize, crate::composed_forward::Item)>,
    },
    BeeperForwardPrepared {
        generation: u64,
        items: Vec<crate::composed_forward::Item>,
    },
    BeeperForwardMarked {
        origin: String,
        account: String,
        chat: ChatId,
        message: String,
    },
    BeeperForwardProgress {
        generation: u64,
        index: usize,
        state: crate::composed_forward::State,
    },
    BeeperForwardFeedback {
        origin: String,
        account: String,
        chat: ChatId,
        pending: String,
        state: crate::composed_forward::State,
    },
    BeeperForwardResolved {
        origin: String,
        account: String,
        chat: ChatId,
        pending: String,
        final_id: String,
    },

    BeeperAccounts {
        origin: String,
        accounts: Vec<BeeperAccountInfo>,
    },
    InteractiveReplyState {
        chat: ChatId,
        message: String,
        pending: bool,
    },
    PollCreated {
        chat: ChatId,
        error: Option<String>,
    },
    /// How many chats these messages may be forwarded to at once: one when
    /// any of them was forwarded many times, as on WhatsApp.
    ForwardLimit {
        from_chat: ChatId,
        messages: Vec<String>,
        limit: usize,
    },
    PollVoted {
        chat: ChatId,
        message: String,
        error: Option<String>,
    },
    Link(LinkStatus),
    /// Linked account identity.
    Me {
        id: String,
        /// Our privacy id (`@lid`), when known.
        lid: Option<String>,
        name: Option<String>,
        about: Option<String>,
    },
    /// Full chat list, newest first.
    Chats(Vec<Chat>),
    /// Every label in creation order. Chats carry the labels they wear.
    Labels(Vec<crate::model::Label>),
    /// The saved startup view from the last session, sent before any live
    /// data. The app paints it marked as saved until the live list arrives.
    Snapshot(crate::snapshot::Snapshot),
    /// Unsent text stored for each chat, sent once at startup.
    Drafts(Vec<(ChatId, String)>),
    DraftShelf(Vec<(ChatId, Vec<crate::draft_state::Parked>)>),
    DraftShelfUnavailable,
    DraftWritten {
        chat: ChatId,
        revision: u64,
        ok: bool,
    },
    /// The favorites in bar order, sent at startup and after each change.
    Favorites(Vec<ChatId>),
    /// The starred messages of one chat, for the mark in the conversation.
    Stars {
        chat: ChatId,
        ids: Vec<String>,
    },
    /// A star that changed in the archive: one the server accepted for a
    /// click here (`local`), or one made on the phone or another device.
    StarChanged {
        chat: ChatId,
        message: String,
        starred: bool,
        local: bool,
    },
    /// The starred messages, newest star first.
    StarredList(Vec<crate::archive::Starred>),
    /// Messages in one chat matching a search, newest first, echoing the
    /// query and range asked for so a stale answer can be told apart.
    ChatHits {
        chat: ChatId,
        query: String,
        from: Option<i64>,
        until: Option<i64>,
        messages: Vec<Message>,
        /// Whether the archive held more matches than `messages` carries, so
        /// the pane can say so instead of dropping them silently.
        truncated: bool,
    },
    LinkedSearch {
        request: u64,
        members: Vec<crate::merged::Member>,
        messages: Vec<Message>,
        completed: usize,
        total: usize,
        pages: usize,
        running: bool,
        partial: bool,
        error: Option<String>,
    },
    /// One chat's media, documents and links, newest first, for the info
    /// panel, or why they could not be listed.
    ChatShared {
        request: u64,
        result: Result<crate::model::ChatMedia, String>,
    },
    /// What the info panel lists for a chat changed in the archive: a
    /// picture, a video, a document or a linked text was filed, imported,
    /// edited, revoked or deleted, or the chat was cleared.
    ChatSharedChanged(ChatId),
    /// A page of a chat's photos and playable videos, oldest first, answering
    /// `Command::LoadChatMedia` with the `around` it was asked with.
    ChatMedia {
        chat: ChatId,
        around: Option<String>,
        items: Vec<crate::model::MediaItem>,
    },
    /// Beeper album page, cumulative within its exact source chat.
    BeeperViewerMedia {
        chat: ChatId,
        around: Option<String>,
        result: Result<(Vec<crate::model::MediaItem>, bool), String>,
    },
    ChatUpdated(Box<Chat>),
    /// Active pins of one chat, for the line under its header.
    Pins {
        chat: ChatId,
        items: Vec<crate::archive::Pinned>,
    },
    /// A pin the server accepted, or refused, for one message.
    PinChanged {
        chat: ChatId,
        message: String,
        pinned: bool,
    },
    /// Chat messages in ascending order. `older` prepends them; `complete`
    /// means the archive has no earlier rows.
    Messages {
        chat: ChatId,
        messages: Vec<Message>,
        older: bool,
        complete: bool,
    },
    MessageUpdated(Box<Message>),
    /// The account's media cache as measured, `None` when it could not be
    /// read. `cleared` says the cache was just emptied, so files the
    /// interface still points into it are gone.
    StorageStats {
        stats: Option<StorageStats>,
        token: u64,
        cleared: bool,
    },
    /// Files selected for the composer, to go as documents when `documents`.
    Picked {
        chat: ChatId,
        paths: Vec<PathBuf>,
        documents: bool,
    },
    /// The chat row's newest previewable message, as the worker's own
    /// eligibility rules (the ones the inventory uses) chose it. Sent only for
    /// messages that are new to the forward poll, never for receipt refreshes
    /// that re-return old ones.
    ChatPreview {
        chat: ChatId,
        activity: i64,
        last: crate::model::LastMessage,
    },
    /// Live incoming message for desktop notification.
    Incoming {
        chat: ChatId,
        message: Box<Message>,
    },
    Contacts(Vec<Contact>),
    /// Message search results with their query, newest first.
    SearchHits {
        query: String,
        messages: Vec<Message>,
    },
    Typing {
        chat: ChatId,
        sender: String,
        composing: bool,
    },
    Presence {
        id: String,
        online: bool,
        last_seen: Option<i64>,
    },
    Avatar {
        id: String,
        full: bool,
        path: Option<PathBuf>,
        /// Width times height from the file header, read by the worker so
        /// the UI never touches the file; 0 when unknown.
        pixels: u64,
    },
    MessageDeleted {
        chat: ChatId,
        id: String,
    },
    /// A chat was deleted here or on a linked device.
    ChatRemoved {
        chat: ChatId,
    },
    /// A chat's messages were cleared while the chat itself stays.
    ChatCleared {
        chat: ChatId,
        through: i64,
    },
    PreparedMedia {
        owner: ChatId,
        kind: MediaKind,
        result: Result<PathBuf, String>,
    },
    TypedMediaUncertain {
        chat: ChatId,
        path: PathBuf,
        kind: MediaKind,
        caption: Option<String>,
        quoting: Option<crate::model::ReplyTarget>,
        message: String,
    },
    /// GIF search results or failure.
    Gifs {
        query: String,
        results: Result<Vec<Gif>, GifError>,
    },
    /// A picture chosen for the sticker maker: its file, size, and whether it
    /// has see-through pixels.
    StickerPicture {
        path: PathBuf,
        width: u32,
        height: u32,
        transparent: bool,
    },
    /// A staged picture's size, so the cropper can open on it.
    PictureInspected {
        target: crate::app::AttachmentId,
        result: Result<(u32, u32), String>,
    },
    /// An edited picture, ready to replace the staged attachment, or why it
    /// could not be written.
    PictureEdited {
        target: crate::app::AttachmentId,
        result: Result<PathBuf, String>,
    },
    /// A shared sticker pack, ready to view, with its publisher; or why it
    /// could not be opened.
    StickerPackPreview(Result<(StickerPack, String), String>),
    /// The favorite stickers after one was added or removed, or why it was not.
    FavoriteStickers {
        added: bool,
        result: Result<Vec<PathBuf>, String>,
    },
    /// Favorite stickers, packs, recent stickers, and stickers others sent,
    /// for the picker, with the emojis each sticker is tagged with.
    Stickers {
        favorites: Vec<PathBuf>,
        packs: Vec<StickerPack>,
        recent: Vec<PathBuf>,
        received: Vec<PathBuf>,
        emojis: std::collections::HashMap<PathBuf, Vec<String>>,
    },
    Media {
        card: Option<usize>,
        chat: ChatId,
        message: String,
        result: Result<PathBuf, String>,
    },
    /// A motion photo's clip finished downloading, or failed.
    Motion {
        chat: ChatId,
        message: String,
        result: Result<PathBuf, String>,
    },
    /// Link-time history sync state.
    Syncing(bool),
    /// Reported history-sync percentage.
    SyncProgress(u32),
    /// Phone-history result. `more` indicates whether another request may help.
    /// `silent` marks a background page the reader did not ask for, which must
    /// not count against the phone's answers.
    OlderFetched {
        chat: ChatId,
        more: bool,
        silent: bool,
    },
    /// Whether account privacy disables direct-chat read receipts.
    ReceiptsPrivacy {
        disabled: bool,
    },
    /// Account privacy snapshot from the phone, or a failed fetch.
    AccountPrivacy {
        values: Vec<(crate::privacy::PrivacyKind, crate::privacy::PrivacyChoice)>,
        failed: bool,
    },
    /// A confirmed SET for one category.
    AccountPrivacySaved {
        kind: crate::privacy::PrivacyKind,
    },
    /// A failed SET.
    AccountPrivacyFailed {
        kind: crate::privacy::PrivacyKind,
    },
    /// How many chats this account may pin: more with WhatsApp Plus.
    PinLimit(usize),
    /// The followed message's receipts, sent when following starts and
    /// whenever one arrives.
    Receipts(crate::model::MessageReceipts),
    /// An audio file chosen for one chat's notifications.
    ChatSoundPicked {
        chat: ChatId,
        path: std::path::PathBuf,
    },
    /// A folder chosen for new downloads.
    DownloadFolderPicked(std::path::PathBuf),
    /// The copy of a chosen wallpaper image, or why it could not be used.
    WallpaperImagePicked(Result<std::path::PathBuf, String>),
    /// An audio file chosen as a notification sound.
    NotificationSoundPicked {
        mention: bool,
        path: std::path::PathBuf,
    },
    /// The group behind an invite link.
    InvitePreview {
        code: String,
        result: Result<crate::model::InviteInfo, String>,
    },
    /// Joining through an invite finished; `pending` means admins must
    /// approve first.
    InviteJoined {
        code: String,
        result: Result<(ChatId, bool), String>,
    },
    /// A picture picked for a group being created, staged as a JPEG.
    NewGroupPicture(Result<std::path::PathBuf, String>),
    /// A group's invite link, or why it could not be had.
    GroupInviteLink {
        chat: ChatId,
        reset: bool,
        result: Result<crate::group_admin::InviteLink, crate::group_admin::Failure>,
    },
    /// `Command::AddGroupMembers` finished.
    GroupMembersAdded {
        chat: ChatId,
        result: Result<crate::group_admin::Added, crate::group_admin::Failure>,
    },
    /// `Command::SetGroupPermission` finished; on success the chat is
    /// already updated.
    GroupPermissionSaved {
        chat: ChatId,
        permission: crate::group_admin::Permission,
        result: Result<(), crate::group_admin::Failure>,
    },
    /// `Command::ChangeGroupMember` finished.
    GroupMemberChanged {
        chat: ChatId,
        member: ChatId,
        change: crate::group_admin::MemberChange,
        result: Result<(), crate::group_admin::Failure>,
    },
    /// `Command::CreateGroup` finished: the group is filed and can open.
    GroupCreated {
        request: u64,
        result: Result<crate::new_group::Created, crate::new_group::CreateFailure>,
    },
    /// Number lookup failed without opening a chat.
    ContactFailed {
        request: u64,
        error: String,
    },
    /// Number lookup succeeded and its chat can open.
    ContactReady {
        request: u64,
        id: String,
        name: Option<String>,
    },
    /// Informational toast message.
    Info(String),
    /// A quoted message fetched by id because it was outside the loaded
    /// page: (message holding the quote, resolved quote).
    QuoteResolved {
        chat: ChatId,
        message: String,
        quoted: crate::model::Quoted,
    },
    /// The companion scheduler's queue, after `Command::ListScheduled` or a
    /// `ScheduledAction` (which always re-lists so the UI stays current).
    ScheduledList(Vec<crate::scheduler::ScheduledMessage>),
    /// `Command::ListScheduled` failed; `quiet` repeats the request's flag.
    ScheduledListFailed {
        quiet: bool,
    },
    /// The scheduler accepted the message; the UI clears the composer.
    ScheduledAccepted,
    /// Scheduling failed; preserve the draft and allow a deliberate retry.
    ScheduleFailed(String),
    /// A decoded image ready to be written to the clipboard on the interface thread.
    ClipboardImage(Result<crate::model::DecodedImage, String>),
    /// A newer release than this build exists.
    UpdateAvailable {
        version: String,
        url: String,
    },
    /// A check found nothing newer (`None`) or failed (`Some(error)`).
    UpdateCheckDone(Option<String>),
    UpdateSupport(Result<crate::updates::Installation, String>),
    UpdateProgress {
        received: u64,
        total: u64,
    },
    UpdateDownloaded(Result<Box<crate::updates::Prepared>, String>),
    UpdateInstalling(Result<(), String>),
    /// A send was refused before anything left this computer. It returns
    /// what was being sent so the user loses neither text nor a recording.
    SendRefused {
        chat: ChatId,
        quoting: Option<crate::model::ReplyTarget>,
        unsent: Unsent,
        reason: Refusal,
    },
    /// The backend is done with this account: its folders can be deleted.
    AccountRemoved,
    /// The API outcome is uncertain. Restore text without automatically retrying.
    BeeperEditPrepared {
        chat: ChatId,
        id: String,
        request: u64,
        result: Result<String, crate::rich_edit::Error>,
    },
    BeeperEditUncertain {
        chat: ChatId,
        id: String,
        text: String,
        message: String,
    },
    /// Tagged initial-fetch outcome, after its messages or failure placeholder.
    BeeperRestoredHistory {
        chat: ChatId,
        token: u64,
        success: bool,
    },
    BeeperHistoryState {
        chat: ChatId,
        error: Option<String>,
    },
    BeeperLiveState {
        chat: ChatId,
        error: Option<String>,
    },
    BeeperSearchState {
        query: String,
        error: Option<SearchStop>,
        truncated: bool,
    },
    BeeperChatSearchError {
        chat: ChatId,
        query: String,
        from: Option<i64>,
        until: Option<i64>,
        error: SearchStop,
    },
    DraftSendConfirmed {
        owner: ChatId,
        id: u64,
    },
    BeeperSendConfirmed {
        origin: String,
        account: String,
        chat: ChatId,
    },
    BeeperSendUncertain {
        chat: ChatId,
        text: String,
        message: String,
    },
    BeeperFilesUncertain {
        chat: ChatId,
        paths: Vec<PathBuf>,
        documents: bool,
        caption: Option<String>,
        /// The reply quote the files carried, so it comes back with them.
        quoting: Option<crate::model::ReplyTarget>,
        message: String,
    },
    /// A voice note's upload or send failed or ended uncertain. The recording
    /// and its quote come back so the user can check history and resend by hand.
    BeeperVoiceUncertain {
        chat: ChatId,
        quoting: Option<crate::model::ReplyTarget>,
        samples: Vec<f32>,
        message: String,
    },
    Error(String),
    /// A change to a group's name or photo went to WhatsApp (`saving`), or
    /// WhatsApp answered it.
    GroupSaving {
        chat: ChatId,
        saving: bool,
    },
}

/// A change to a group's info, as sent to WhatsApp.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GroupEdit {
    /// The new subject.
    Name(String),
    /// A new photo, or none.
    Picture { removed: bool },
}

/// WhatsApp's answer to a group management command, read on the runtime and
/// filed by the worker.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GroupAnswer {
    Link {
        reset: bool,
        result: Result<crate::group_admin::InviteLink, crate::group_admin::Failure>,
    },
    Added(Result<Vec<MemberAnswer>, crate::group_admin::Failure>),
    Permission {
        permission: crate::group_admin::Permission,
        members: bool,
        result: Result<(), crate::group_admin::Failure>,
    },
    Member {
        member: ChatId,
        change: crate::group_admin::MemberChange,
        result: Result<Vec<MemberAnswer>, crate::group_admin::Failure>,
    },
}

/// What WhatsApp said about one person in a member change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemberAnswer {
    /// The person's canonical chat id.
    pub id: ChatId,
    /// WhatsApp's error code for them, such as "403"; `None` when accepted.
    pub error: Option<String>,
}

/// A group WhatsApp created for `Command::CreateGroup`, read on the runtime
/// and filed by the worker.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CreatedGroup {
    /// The group's canonical chat id.
    pub chat: ChatId,
    pub subject: String,
    /// The members under canonical chat ids, ourselves included.
    pub participants: Vec<String>,
    /// Whether we are an admin, as the creator is.
    pub admin: bool,
    pub info_locked: bool,
    pub read_only: bool,
    /// Its permissions and admins.
    pub settings: crate::model::GroupSettings,
    /// When WhatsApp made it, in Unix seconds.
    pub created_at: i64,
    /// The people picked whom WhatsApp did not add. Empty when the members
    /// could not be confirmed.
    pub unadded: Vec<ChatId>,
}

/// Where a channel's picture lives on WhatsApp's media servers, as the
/// channel's metadata names it. Channels have no profile picture a contact
/// lookup would find.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChannelPicture {
    /// The full-size picture's direct path.
    pub full: Option<String>,
    /// The small preview's direct path.
    pub preview: Option<String>,
}

/// Why message search stopped before the oldest match. The app words it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchStop {
    /// The search read as many pages as it reads; older messages were not
    /// searched.
    PageLimit,
    /// A page of results could not be loaded.
    Failed,
}

/// Why the worker refused a send.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// This backend cannot send this content; retained locally.
    UnsupportedBackend,
    /// There is no WhatsApp connection.
    Offline,
    /// The message being replied to cannot be quoted, because its row or its
    /// original protobuf is missing, unreadable, or deleted. Sending anyway
    /// would deliver the reply without its quote.
    QuoteUnavailable,
    /// This view-once send cannot go: WhatsApp takes one photo, not a
    /// document or batch; a Beeper chat takes none.
    UnsupportedViewOnce,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaKind {
    Gif,
    Sticker,
}

/// The content of a refused send.
#[derive(Clone, Debug, PartialEq)]
pub enum Unsent {
    /// Composer text in wire form, with `@user` mention tokens.
    Text(String),
    /// The spot a location was to send, so the dialog can come back with it.
    Location {
        latitude: f64,
        longitude: f64,
    },
    Voice(Vec<f32>),
    Files {
        paths: Vec<PathBuf>,
        documents: bool,
        view_once: bool,
        caption: Option<String>,
    },
    Image {
        width: u32,
        height: u32,
        rgba: Vec<u8>,
        view_once: bool,
        caption: Option<String>,
    },
    Sticker,
    Gif,
}

/// Cross-thread window wake handle: repaints whichever window exists.
pub use fastframe_shell::Waker;

/// The rows of events one frame applies. A burst of history or a large
/// inventory is spread over frames instead of holding one up.
pub const FRAME_ROWS: usize = 400;

/// A long queue takes larger steps: this part of it in each frame, so the
/// frames a burst takes grow far slower than the burst.
const BACKLOG_PART: usize = 16;

impl Event {
    /// How many rows the UI goes through to apply the event; at least one.
    /// Counted rather than timed, so a frame's share is the same everywhere.
    fn weight(&self) -> usize {
        let rows = match self {
            Event::Messages { messages, .. }
            | Event::ChatHits { messages, .. }
            | Event::SearchHits { messages, .. }
            | Event::LinkedSearch { messages, .. } => messages.len(),
            Event::Chats(chats) => chats.len(),
            Event::Contacts(contacts) => contacts.len(),
            Event::Snapshot(snapshot) => snapshot
                .chats
                .iter()
                .map(|chat| 1 + chat.messages.len())
                .sum(),
            Event::ChatMedia { items, .. } => items.len(),
            Event::StarredList(starred) => starred.len(),
            _ => 1,
        };
        rows.max(1)
    }

    /// A receiver that closes before polling must release media still in transit.
    pub(crate) fn discard_owned_media(self) {
        match self {
            Event::Gifs {
                results: Ok(results),
                ..
            } => {
                for gif in results {
                    if let Some(path) = gif.still {
                        beeper::discard_temp_upload(&path);
                    }
                }
            }
            Event::PictureEdited {
                result: Ok(path), ..
            } => beeper::discard_temp_upload(&path),
            Event::PreparedMedia {
                result: Ok(path), ..
            }
            | Event::TypedMediaUncertain { path, .. } => beeper::discard_temp_upload(&path),
            _ => {}
        }
    }
}

/// UI handle to the backend runtime.
pub struct Backend {
    startup: Option<tokio::sync::oneshot::Sender<()>>,
    commands: mpsc::UnboundedSender<Command>,
    events: std::sync::mpsc::Receiver<Event>,
    /// Events taken off the channel that wait for a later frame, in order.
    backlog: std::collections::VecDeque<Event>,
    thread: Option<std::thread::JoinHandle<()>>,
    offline: bool,
    local_events: Option<(std::sync::mpsc::Sender<Event>, Waker)>,
    local_picture_dir: Option<PathBuf>,
    /// Where the wallpaper's copy and the favorite stickers are kept.
    local_state: Option<PathBuf>,
    gif_search: Option<linked_media::SearchQueue>,
    /// Stamps each command sent to the worker, for `SOLMU_PERF`.
    queued: Option<std::sync::Arc<crate::perf::QueueClock>>,
    #[cfg(any(test, feature = "demo"))]
    demo_commands: Option<std::sync::Mutex<Vec<Command>>>,
}

impl Backend {
    /// Spawns the Beeper backend.
    /// Selected via [`beeper::BeeperConfig::from_env`].
    pub fn spawn_beeper(dirs: AccountDirs, waker: Waker, cfg: beeper::BeeperConfig) -> Self {
        let (command_tx, command_rx) = mpsc::unbounded_channel();
        let (event_tx, event_rx) = std::sync::mpsc::channel();
        let local_events = Some((event_tx.clone(), waker.clone()));
        let local_picture_dir = Some(dirs.media_cache_dir());
        let local_state = Some(dirs.state.clone());
        let gif_search = linked_media::search_queue(event_tx.clone(), waker.clone());
        let queued = crate::perf::QueueClock::if_enabled();
        let worker_clock = queued.clone();
        let thread = std::thread::Builder::new()
            .name("solmu-beeper-backend".to_string())
            .spawn(move || beeper::run_timed(cfg, dirs, event_tx, command_rx, waker, worker_clock))
            .expect("unable to start the Beeper backend thread");
        Self {
            startup: None,
            commands: command_tx,
            events: event_rx,
            backlog: Default::default(),
            thread: Some(thread),
            offline: false,
            local_events,
            local_picture_dir,
            local_state,
            gif_search,
            queued,
            #[cfg(any(test, feature = "demo"))]
            demo_commands: None,
        }
    }

    /// Creates a disconnected backend and event sender for demos and tests.
    pub fn detached() -> (Self, std::sync::mpsc::Sender<Event>) {
        let (command_tx, _command_rx) = mpsc::unbounded_channel();
        let (event_tx, event_rx) = std::sync::mpsc::channel();
        (
            Self {
                startup: None,
                commands: command_tx,
                events: event_rx,
                backlog: Default::default(),
                thread: None,
                offline: true,
                local_events: None,
                local_picture_dir: None,
                local_state: None,
                gif_search: None,
                queued: None,
                #[cfg(any(test, feature = "demo"))]
                demo_commands: None,
            },
            event_tx,
        )
    }

    /// A detached backend whose startup permit the test can watch.
    #[cfg(test)]
    pub(crate) fn detached_with_startup() -> (Self, tokio::sync::oneshot::Receiver<()>) {
        let (mut backend, _) = Self::detached();
        let (startup, started) = tokio::sync::oneshot::channel();
        backend.startup = Some(startup);
        (backend, started)
    }

    /// Records commands without a runtime or network connection.
    #[cfg(test)]
    pub(crate) fn recording() -> (Self, mpsc::UnboundedReceiver<Command>) {
        let (backend, inbox, _) = Self::recording_with_events();
        (backend, inbox)
    }

    /// Records commands and lets a test deliver events.
    #[cfg(test)]
    pub(crate) fn recording_with_events() -> (
        Self,
        mpsc::UnboundedReceiver<Command>,
        std::sync::mpsc::Sender<Event>,
    ) {
        let (mut backend, events) = Self::detached();
        let (commands, inbox) = mpsc::unbounded_channel();
        backend.commands = commands;
        backend.offline = false;
        (backend, inbox, events)
    }

    /// Disables commands except shutdown.
    pub fn set_offline(&mut self, offline: bool) {
        self.offline = offline;
    }

    pub fn is_offline(&self) -> bool {
        self.offline
    }

    pub fn send(&self, command: Command) {
        if let Command::SearchGifs { query, key } = &command
            && let Some((events, waker)) = &self.local_events
        {
            if let Some(queue) = &self.gif_search {
                queue.enqueue(query.clone(), key.clone());
            } else {
                let _ = events.send(Event::Gifs {
                    query: query.clone(),
                    results: Err(crate::model::GifError {
                        message: "Could not start GIF search worker".into(),
                        bad_key: false,
                    }),
                });
                waker.wake();
            }
            return;
        }

        // Copy/save are desktop operations, not API commands. Handle them
        // even when the network worker is disconnected or has stopped.
        if local_files::handles(&command)
            && let Some((events, waker)) = &self.local_events
        {
            let events = events.clone();
            let waker = waker.clone();
            let picture_dir = self.local_picture_dir.clone();
            let state = self.local_state.clone();
            let failed_target = match &command {
                Command::InspectPicture { target, .. } => Some((*target, false)),
                Command::ApplyPictureEdit { target, .. } => Some((*target, true)),
                _ => None,
            };
            let failed_events = events.clone();
            let failed_waker = waker.clone();
            if let Err(error) = std::thread::Builder::new()
                .name("solmu-local-file".into())
                .spawn(move || {
                    if let Some(event) =
                        local_files::run(command, picture_dir.as_deref(), state.as_deref())
                    {
                        if let Err(error) = events.send(event) {
                            error.0.discard_owned_media();
                        }
                        waker.wake();
                    }
                })
            {
                let message = format!("Could not start attachment action: {error}");
                let event = match failed_target {
                    Some((target, false)) => Event::PictureInspected {
                        target,
                        result: Err(message),
                    },
                    Some((target, true)) => Event::PictureEdited {
                        target,
                        result: Err(message),
                    },
                    None => Event::Error(message),
                };
                let _ = failed_events.send(event);
                failed_waker.wake();
            }
            return;
        }
        if self.offline && !matches!(command, Command::Shutdown) {
            #[cfg(any(test, feature = "demo"))]
            if let Some(commands) = &self.demo_commands {
                commands
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .push(command);
            }
            return;
        }
        // Stamped first: the worker may take the command up at once.
        if let Some(clock) = &self.queued {
            clock.sent_at(std::time::Instant::now());
        }
        let _ = self.commands.send(command);
        // The worker idles between its timer checks. Wake it so the command
        // starts now, not at the next tick.
        if let Some(thread) = &self.thread {
            thread.thread().unpark();
        }
    }

    /// Captures real UI commands for an offline demo's local responder.
    #[cfg(any(test, feature = "demo"))]
    pub(crate) fn record_demo_commands(&mut self) {
        assert!(self.offline && self.thread.is_none());
        self.demo_commands = Some(Default::default());
    }

    #[cfg(any(test, feature = "demo"))]
    pub(crate) fn take_demo_commands(&self) -> Vec<Command> {
        self.demo_commands
            .as_ref()
            .map_or_else(Vec::new, |commands| {
                std::mem::take(&mut *commands.lock().unwrap_or_else(|p| p.into_inner()))
            })
    }

    /// The next events, in order: as many as fit in `rows`, or all of them
    /// without a limit. Always at least one, however large it is. Takes what
    /// it used off `rows`; [`Self::has_backlog`] tells whether some wait.
    pub fn poll(&mut self, rows: Option<&mut usize>) -> Vec<Event> {
        self.backlog.extend(self.events.try_iter());
        let Some(rows) = rows else {
            return self.backlog.drain(..).collect();
        };
        let waiting: usize = self.backlog.iter().map(Event::weight).sum();
        let mut left = (*rows).max(waiting / BACKLOG_PART);
        let mut taken = 0;
        while let Some(event) = self.backlog.get(taken) {
            let weight = event.weight();
            if taken > 0 && weight > left {
                break;
            }
            left = left.saturating_sub(weight);
            *rows = rows.saturating_sub(weight);
            taken += 1;
        }
        self.backlog.drain(..taken).collect()
    }

    /// Whether events wait for the next frame.
    pub fn has_backlog(&self) -> bool {
        !self.backlog.is_empty()
    }

    /// Start database migrations only after the first window frame has been
    /// acknowledged by the update helper. Dropping this permit cancels startup.
    pub fn take_startup(&mut self) -> Option<tokio::sync::oneshot::Sender<()>> {
        self.startup.take()
    }

    pub fn shutdown(&mut self) {
        self.gif_search.take();
        self.local_events.take();
        // Search has joined, so every produced thumbnail is now queued.
        // Other late workers clean their rejected event after receiver close.
        let (_, empty) = std::sync::mpsc::channel();
        let events = std::mem::replace(&mut self.events, empty);
        for event in self.backlog.drain(..).chain(events.try_iter()) {
            event.discard_owned_media();
        }
        drop(events);
        self.startup.take();
        self.send(Command::Shutdown);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
mod local_file_routing_tests {
    use super::*;

    #[test]
    fn picture_pencil_inspects_and_applies_offline_without_a_server() {
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("input.png");
        image::RgbaImage::from_pixel(8, 6, image::Rgba([30, 80, 150, 255]))
            .save(&source)
            .unwrap();
        let original = std::fs::read(&source).unwrap();
        let (mut backend, events) = Backend::detached();
        backend.local_events = Some((events, Waker::default()));
        backend.local_picture_dir = Some(root.path().join("edited"));
        backend.send(Command::InspectPicture {
            target: 7,
            path: source.clone(),
        });
        assert!(matches!(
            backend
                .events
                .recv_timeout(std::time::Duration::from_secs(5))
                .unwrap(),
            Event::PictureInspected {
                target: 7,
                result: Ok((8, 6))
            }
        ));
        backend.send(Command::ApplyPictureEdit {
            target: 7,
            source: crate::model::PictureSource::File(source.clone()),
            width: 8,
            height: 6,
            crop: crate::model::PictureCrop {
                x: 1,
                y: 1,
                width: 3,
                height: 4,
            },
            turns: 0,
        });
        let Event::PictureEdited {
            target: 7,
            result: Ok(output),
        } = backend
            .events
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap()
        else {
            panic!("crop result missing")
        };
        assert_eq!(image::image_dimensions(output).unwrap(), (3, 4));
        assert_eq!(std::fs::read(source).unwrap(), original);
        backend.send(Command::InspectPicture {
            target: 8,
            path: root.path().join("missing.png"),
        });
        assert!(matches!(
            backend
                .events
                .recv_timeout(std::time::Duration::from_secs(5))
                .unwrap(),
            Event::PictureInspected {
                target: 8,
                result: Err(_)
            }
        ));
    }

    #[test]
    fn local_copy_bypasses_the_network_even_when_offline_or_disconnected() {
        for offline in [false, true] {
            let (mut backend, events) = Backend::detached();
            backend.local_events = Some((events, Waker::default()));
            backend.set_offline(offline);
            let missing = tempfile::tempdir().unwrap().path().join("missing-image");
            backend.send(Command::PrepareClipboardImage(missing));
            // A real local worker must answer even though the command receiver
            // is closed. No server or OS clipboard is used in this test.
            let event = backend
                .events
                .recv_timeout(std::time::Duration::from_secs(5))
                .unwrap();
            assert!(matches!(event, Event::ClipboardImage(Err(_))));
        }
    }
}

#[cfg(test)]
mod worker_wake_tests {
    use super::*;
    use std::time::{Duration, Instant};

    /// A command sent by the UI must wake an idle worker at once, not at the
    /// worker's next 200 ms tick. The stand-in worker parks the way the real
    /// loop idles, and the test sends only after the worker has found its
    /// queue empty, so a command that was already waiting cannot hide a
    /// missing wake-up. The park timeout is long: only `send` can wake it
    /// within the test's deadline.
    #[test]
    fn sending_a_command_wakes_an_idle_worker() {
        let (command_tx, mut command_rx) = mpsc::unbounded_channel();
        let (_event_tx, event_rx) = std::sync::mpsc::channel();
        let (idle_tx, idle_rx) = std::sync::mpsc::channel();
        let (seen_tx, seen_rx) = std::sync::mpsc::channel();
        let worker = std::thread::spawn(move || {
            let give_up = Instant::now() + Duration::from_secs(10);
            while Instant::now() < give_up {
                if command_rx.try_recv().is_ok() {
                    let _ = seen_tx.send(());
                    return;
                }
                let _ = idle_tx.send(());
                std::thread::park_timeout(Duration::from_secs(10));
            }
        });
        let backend = Backend {
            startup: None,
            commands: command_tx,
            events: event_rx,
            backlog: Default::default(),
            thread: Some(worker),
            offline: false,
            local_events: None,
            local_picture_dir: None,
            local_state: None,
            gif_search: None,
            queued: None,
            demo_commands: None,
        };
        idle_rx
            .recv_timeout(Duration::from_secs(3))
            .expect("the worker finds its queue empty");
        backend.send(Command::Shutdown);
        assert!(
            seen_rx.recv_timeout(Duration::from_secs(3)).is_ok(),
            "an idle worker should start a command as soon as it is sent"
        );
    }
}
