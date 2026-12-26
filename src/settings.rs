//! User preferences stored in JSON.

use std::collections::{BTreeMap, HashSet};
use std::path::Path;

use serde::{Deserialize, Serialize};

/// Verifying the locked-chat code costs about 20 ms, paid once per distinct
/// typed string. ponytail: fixed cost, revisit if it lags the search field.
const CHAT_LOCK_ROUNDS: std::num::NonZeroU32 = std::num::NonZeroU32::new(200_000).unwrap();

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub(crate) fn unhex(value: &str) -> Option<Vec<u8>> {
    (value.is_ascii() && value.len().is_multiple_of(2))
        .then(|| {
            (0..value.len())
                .step_by(2)
                .map(|at| u8::from_str_radix(&value[at..at + 2], 16).ok())
                .collect()
        })
        .flatten()
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeChoice {
    Dark,
    Light,
    #[default]
    System,
    /// macOS's greys, light or dark as the system is, with bubbles shaped as
    /// Messages draws them.
    Messages,
}

impl ThemeChoice {
    /// The choices Settings offers, on every platform. Messages shows the
    /// desktop through its window where the platform can, and is opaque in
    /// its own colours elsewhere (see [`crate::backdrop`]).
    pub const ALL: &[ThemeChoice] = &[Self::System, Self::Light, Self::Dark, Self::Messages];

    pub fn label(self) -> &'static str {
        match self {
            Self::Dark => "Dark",
            Self::Light => "Light",
            Self::System => "Follow system",
            Self::Messages => "Messages",
        }
    }
}

/// A pane of Settings, in toolbar order. Settings reopens on the one shown
/// last.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SettingsPane {
    #[default]
    General,
    Appearance,
    Chats,
    Notifications,
    Privacy,
    Accounts,
    Advanced,
}

impl SettingsPane {
    /// Every pane, left to right.
    pub const ALL: [Self; 7] = [
        Self::General,
        Self::Appearance,
        Self::Chats,
        Self::Notifications,
        Self::Privacy,
        Self::Accounts,
        Self::Advanced,
    ];

    /// The pane's English name, translated where it is shown.
    pub fn name(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::Appearance => "Appearance",
            Self::Chats => "Chats",
            Self::Notifications => "Notifications",
            Self::Privacy => "Privacy",
            Self::Accounts => "Accounts",
            Self::Advanced => "Advanced",
        }
    }
}

/// The typeface the interface is drawn with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FontChoice {
    /// The platform's own interface font.
    #[default]
    System,
    /// The bundled Inter, the same on every machine.
    Inter,
}

impl FontChoice {
    pub const ALL: [FontChoice; 2] = [Self::System, Self::Inter];

    pub fn label(self) -> &'static str {
        match self {
            Self::System => "System",
            Self::Inter => "Inter",
        }
    }
}

/// Background colours offered by WhatsApp's wallpaper picker, after the
/// active theme's own chat colour.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WallpaperColor {
    /// The active palette's `chat` colour, so a custom theme sets the wallpaper.
    #[default]
    Theme,
    Beige,
    Cruise,
    Scandal,
    MonteCarlo,
    HawkesBlue,
    Downy,
    Seagull,
    Quartz,
    VeryLightGrey,
    Orinoco,
    Tusk,
    CapeHoney,
    Caramel,
    RoseBud,
    Bittersweet,
    RadicalRed,
    MandarinOrange,
    Flamingo,
    Buccaneer,
    BreakerBay,
    Pelorous,
    ToryBlue,
    Fiord,
    Cinder,
    Tolopea,
    Solitude,
    Canary,
    WillowBrook,
    Black,
    Nordic,
    CardinGreen,
    Tangaroa,
    Tiber,
    BlackRussian,
    Nero,
    Marshland,
    Maire,
    BlackMagic,
    CocoaBrown,
    WoodBark,
    SealBrown,
    SealBrownDarker,
    SealBrownLight,
    Cyprus,
    BlueWhale,
    BlackPearl,
    DarkTolopea,
    Woodsmoke,
    MaireTwo,
}

impl WallpaperColor {
    pub const LIGHT: [Self; 29] = [
        Self::Theme,
        Self::Beige,
        Self::Cruise,
        Self::Scandal,
        Self::MonteCarlo,
        Self::HawkesBlue,
        Self::Downy,
        Self::Seagull,
        Self::Quartz,
        Self::VeryLightGrey,
        Self::Orinoco,
        Self::Tusk,
        Self::CapeHoney,
        Self::Caramel,
        Self::RoseBud,
        Self::Bittersweet,
        Self::RadicalRed,
        Self::MandarinOrange,
        Self::Flamingo,
        Self::Buccaneer,
        Self::BreakerBay,
        Self::Pelorous,
        Self::ToryBlue,
        Self::Fiord,
        Self::Cinder,
        Self::Tolopea,
        Self::Solitude,
        Self::Canary,
        Self::WillowBrook,
    ];

    pub const DARK: [Self; 22] = [
        Self::Theme,
        Self::Black,
        Self::Nordic,
        Self::CardinGreen,
        Self::Tangaroa,
        Self::Tiber,
        Self::BlackRussian,
        Self::Nero,
        Self::Marshland,
        Self::Maire,
        Self::BlackMagic,
        Self::CocoaBrown,
        Self::WoodBark,
        Self::SealBrown,
        Self::SealBrownDarker,
        Self::SealBrownLight,
        Self::Cyprus,
        Self::BlueWhale,
        Self::BlackPearl,
        Self::DarkTolopea,
        Self::Woodsmoke,
        Self::MaireTwo,
    ];

    pub fn choices(dark: bool) -> &'static [Self] {
        if dark { &Self::DARK } else { &Self::LIGHT }
    }

    /// The colour's English name. The interface translates [`Self::Theme`]'s.
    pub fn label(self) -> &'static str {
        match self {
            Self::Theme => "Theme",
            Self::Beige => "Beige",
            Self::Cruise => "Cruise",
            Self::Scandal => "Scandal",
            Self::MonteCarlo => "Monte Carlo",
            Self::HawkesBlue => "Hawkes Blue",
            Self::Downy => "Downy",
            Self::Seagull => "Seagull",
            Self::Quartz => "Quartz",
            Self::VeryLightGrey => "Very light grey",
            Self::Orinoco => "Orinoco",
            Self::Tusk => "Tusk",
            Self::CapeHoney => "Cape honey",
            Self::Caramel => "Caramel",
            Self::RoseBud => "Rose bud",
            Self::Bittersweet => "Bittersweet",
            Self::RadicalRed => "Radical red",
            Self::MandarinOrange => "Mandarin Orange",
            Self::Flamingo => "Flamingo",
            Self::Buccaneer => "Buccaneer",
            Self::BreakerBay => "Breaker Bay",
            Self::Pelorous => "Pelorous",
            Self::ToryBlue => "Tory Blue",
            Self::Fiord => "Fiord",
            Self::Cinder => "Cinder",
            Self::Tolopea => "Tolopea",
            Self::Solitude => "Solitude",
            Self::Canary => "Canary",
            Self::WillowBrook => "Willow Brook",
            Self::Black => "Black",
            Self::Nordic => "Nordic",
            Self::CardinGreen => "Cardin Green",
            Self::Tangaroa => "Tangaroa",
            Self::Tiber => "Tiber",
            Self::BlackRussian => "Black Russian",
            Self::Nero => "Nero",
            Self::Marshland => "Marshland",
            Self::Maire => "Maire",
            Self::BlackMagic => "Black Magic",
            Self::CocoaBrown => "Cocoa Brown",
            Self::WoodBark => "Wood Bark",
            Self::SealBrown => "Seal Brown",
            Self::SealBrownDarker => "Seal Brown Darker",
            Self::SealBrownLight => "Seal Brown Light",
            Self::Cyprus => "Cyprus",
            Self::BlueWhale => "Blue Whale",
            Self::BlackPearl => "Black Pearl",
            Self::DarkTolopea => "Tolopea",
            Self::Woodsmoke => "Woodsmoke",
            Self::MaireTwo => "Maire 2",
        }
    }

    /// A fixed colour's value; `None` for [`Self::Theme`], which follows the
    /// palette.
    pub fn rgb(self) -> Option<[u8; 3]> {
        Some(match self {
            Self::Theme => return None,
            Self::Beige => [245, 241, 235],
            Self::Cruise => [187, 228, 229],
            Self::Scandal => [174, 216, 199],
            Self::MonteCarlo => [122, 203, 165],
            Self::HawkesBlue => [203, 218, 236],
            Self::Downy => [102, 210, 213],
            Self::Seagull => [99, 189, 207],
            Self::Quartz => [214, 208, 240],
            Self::VeryLightGrey => [206, 206, 206],
            Self::Orinoco => [209, 218, 190],
            Self::Tusk => [230, 225, 177],
            Self::CapeHoney => [254, 239, 169],
            Self::Caramel => [254, 210, 151],
            Self::RoseBud => [253, 154, 155],
            Self::Bittersweet => [253, 103, 105],
            Self::RadicalRed => [251, 70, 104],
            Self::MandarinOrange => [146, 32, 64],
            Self::Flamingo => [220, 110, 79],
            Self::Buccaneer => [100, 77, 82],
            Self::BreakerBay => [81, 126, 126],
            Self::Pelorous => [49, 144, 187],
            Self::ToryBlue => [53, 85, 138],
            Self::Fiord => [85, 98, 111],
            Self::Cinder => [29, 35, 38],
            Self::Tolopea => [48, 30, 52],
            Self::Solitude => [236, 240, 241],
            Self::Canary => [255, 254, 162],
            Self::WillowBrook => [231, 232, 210],
            Self::Black => [22, 23, 23],
            Self::Nordic => [15, 36, 36],
            Self::CardinGreen => [18, 38, 31],
            Self::Tangaroa => [17, 30, 39],
            Self::Tiber => [14, 33, 37],
            Self::BlackRussian => [31, 29, 37],
            Self::Nero => [33, 33, 33],
            Self::Marshland => [31, 33, 28],
            Self::Maire => [35, 35, 27],
            Self::BlackMagic => [38, 36, 25],
            Self::CocoaBrown => [38, 31, 23],
            Self::WoodBark => [38, 23, 23],
            Self::SealBrown => [38, 15, 16],
            Self::SealBrownDarker => [25, 5, 11],
            Self::SealBrownLight => [33, 16, 12],
            Self::Cyprus => [10, 29, 37],
            Self::BlueWhale => [13, 21, 35],
            Self::BlackPearl => [13, 15, 17],
            Self::DarkTolopea => [17, 11, 18],
            Self::Woodsmoke => [30, 31, 31],
            Self::MaireTwo => [35, 35, 31],
        })
    }

    /// The colour drawn under `palette`: [`Self::Theme`] is its chat colour,
    /// read at draw time so a theme switch or Omarchy reload shows at once.
    pub fn color32(self, palette: &crate::theme::Palette) -> egui::Color32 {
        match self.rgb() {
            Some([r, g, b]) => egui::Color32::from_rgb(r, g, b),
            None => palette.chat,
        }
    }
}

/// How long Solmu may go without input before the app lock locks it:
/// WhatsApp Web's three choices.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AutoLock {
    OneMinute,
    #[default]
    FifteenMinutes,
    OneHour,
}

impl AutoLock {
    pub const ALL: [AutoLock; 3] = [Self::OneMinute, Self::FifteenMinutes, Self::OneHour];

    pub fn duration(self) -> std::time::Duration {
        std::time::Duration::from_secs(match self {
            Self::OneMinute => 60,
            Self::FifteenMinutes => 15 * 60,
            Self::OneHour => 60 * 60,
        })
    }

    pub fn label(self, locale: crate::i18n::Locale) -> std::borrow::Cow<'static, str> {
        match self {
            Self::OneMinute => crate::i18n::gettext(locale, "After 1 minute"),
            Self::FifteenMinutes => crate::i18n::gettext(locale, "After 15 minutes"),
            Self::OneHour => crate::i18n::gettext(locale, "After 1 hour"),
        }
    }
}

/// Which chats show one notification, then stay quiet for ten minutes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotificationLimit {
    #[default]
    Off,
    Direct,
    Group,
    Both,
}

impl NotificationLimit {
    pub const ALL: [NotificationLimit; 4] = [Self::Off, Self::Direct, Self::Group, Self::Both];

    /// Whether a chat of this kind is limited.
    pub fn applies(self, is_group: bool) -> bool {
        match self {
            Self::Off => false,
            Self::Direct => !is_group,
            Self::Group => is_group,
            Self::Both => true,
        }
    }

    pub fn label(self, locale: crate::i18n::Locale) -> std::borrow::Cow<'static, str> {
        match self {
            Self::Off => crate::i18n::gettext(locale, "Off"),
            Self::Direct => crate::i18n::gettext(locale, "Direct messages"),
            Self::Group => crate::i18n::gettext(locale, "Groups"),
            Self::Both => crate::i18n::gettext(locale, "Direct messages and groups"),
        }
    }
}

/// The sound a new-message notification makes.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotificationSound {
    /// Pidgin's message sound, the default for new messages.
    #[default]
    #[serde(alias = "chime")]
    Receive,
    /// Pidgin's alert sound, the default for mentions and replies to us.
    #[serde(alias = "ripple")]
    Alert,
    /// Whatever the operating system plays for notifications.
    System,
    /// No sound.
    None,
    /// An audio file Solmu plays itself.
    Custom(std::path::PathBuf),
}

/// One Beeper chat's local Silence promise: the halves of "Hide and mute
/// indefinitely" that Solmu keeps itself when the bridge does not
/// persist them. Unarchive and Unmute each clear their own half.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Silence {
    /// The chat stays out of the list whatever the sync reports.
    #[serde(default)]
    pub hidden: bool,
    /// The chat stays muted: `Some(0)` forever, `Some(unix)` until then.
    #[serde(default)]
    pub muted_until: Option<i64>,
}

/// What was chosen here for one chat instead of the choice in Settings. The
/// chat service knows neither, so its chat list never carries them.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChatChoice {
    pub sound: Option<NotificationSound>,
    pub voice_speed: Option<f32>,
}

/// Explicit engine choice. Missing settings preserve an existing Wyoming setup.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TranscriptionEngine {
    Off,
    Local,
    Wyoming,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Minimum characters for cleared-composer recovery; multiline text also qualifies.
    #[serde(default)]
    pub ffmpeg_path: Option<std::path::PathBuf>,
    #[serde(default)]
    pub media_tools_onboarding_done: bool,
    /// Local-only avatar presentation; never sent through a backend.
    #[serde(default)]
    pub local_avatars: Vec<crate::local_avatars::Entry>,
    /// [`SETTINGS_VERSION`] when written; missing, and so 0, in older files.
    #[serde(default)]
    pub version: u32,
    /// Where the solmu-scheduler companion service answers. Localhost by
    /// default; a remote scheduler is reached through an SSH tunnel, so the
    /// value stays a loopback URL.
    #[serde(default = "default_scheduler_url")]
    pub scheduler_url: String,
    /// Wyoming Whisper address (host:port) for voice-note transcription;
    /// empty disables transcription. Local services only, never cloud.
    #[serde(default)]
    pub transcription_wyoming: String,
    /// None is a migration marker, not an automatic engine fallback.
    pub transcription_engine: Option<TranscriptionEngine>,
    /// Global transcription language ("fi", "en", ...); empty = auto-detect.
    #[serde(default)]
    pub transcription_language: String,
    /// Per-message transcription language overrides, keyed by
    /// [transcription_language_key]; a missing key uses the global language.
    #[serde(default)]
    pub transcription_language_overrides: std::collections::BTreeMap<String, String>,
    pub theme: ThemeChoice,
    /// Whether a `"system"` theme is really Messages. The file says
    /// `"system"` for Messages, which releases before it read as Follow
    /// system instead of rejecting the whole file; this marks the rest.
    #[serde(skip_serializing)]
    pub(crate) messages_theme: bool,
    /// The interface's typeface.
    pub font: FontChoice,
    /// Windows and Linux: draw Solmu's own title bar and window buttons
    /// instead of the desktop's. Off by default: on some Intel graphics
    /// drivers a frameless window shows a black band at the top and its
    /// clicks land below where they are drawn (Spotifast #348, #554).
    pub custom_titlebar: bool,
    /// Interface language. `None` follows the operating system's locale.
    pub interface_language: Option<crate::i18n::Locale>,
    /// The version whose release notes the user last saw; `None` before
    /// the What's New dialog has ever been acknowledged.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_changelog_version: Option<String>,
    /// Filename of the selected local JSON palette.
    pub custom_theme: Option<String>,
    #[serde(
        default,
        deserialize_with = "fastframe_theme::read_cached_theme",
        skip_serializing_if = "Option::is_none"
    )]
    pub custom_theme_cache: Option<crate::theme::CustomTheme>,
    #[serde(
        default,
        deserialize_with = "fastframe_theme::read_cached_theme",
        skip_serializing_if = "Option::is_none"
    )]
    pub system_theme_cache: Option<crate::theme::CustomTheme>,
    /// egui zoom factor.
    pub zoom: f32,
    #[serde(default)]
    pub beeper: BeeperPreferences,
    /// Beeper chats with a local Silence promise, keyed by chat id.
    #[serde(default)]
    pub silenced: BTreeMap<String, Silence>,
    /// Chats with a sound or voice message speed of their own, by chat id.
    pub chat_choices: BTreeMap<String, ChatChoice>,
    pub flat_groups: crate::flat_groups::Groups,
    /// Local-only, short-lived recipient groups for separate sends.
    pub ghost_groups: crate::ghost_groups::Ghosts,
    /// Width of the chat list beside the rail, as last dragged.
    pub sidebar_width: f32,
    /// Width of the search pane beside the open chat.
    pub search_pane_width: f32,
    /// Width of the info panel beside the open chat.
    pub info_pane_width: f32,
    /// Whether Enter sends. Off, Enter adds a line and Ctrl+Enter (Cmd+Enter
    /// on macOS) sends.
    pub enter_sends: bool,
    /// Check Finnish spelling and grammar in the composer with an
    /// installed Punakynä. Off by default.
    pub proofreading: bool,
    /// Send read receipts, subject to the account privacy setting.
    pub send_read_receipts: bool,
    /// Send typing state while composing.
    pub send_typing: bool,
    /// Download attachments when they enter view instead of on click.
    #[serde(alias = "auto_download_images")]
    pub auto_download: bool,
    /// Local website requests are opt-in, separate from supplied message cards.
    pub auto_link_previews: bool,
    /// Applies only to explicit link actions, never stored messages.
    pub remove_link_tracking: bool,
    /// Show the default doodle wallpaper behind conversations.
    pub show_wallpaper: bool,
    /// Colour selected in the wallpaper picker.
    pub wallpaper_color: WallpaperColor,
    /// Colour selected for the dark wallpaper picker.
    pub dark_wallpaper_color: WallpaperColor,
    /// Solmu's own copy of the chosen wallpaper image, drawn in place of the
    /// colour and doodles in light and dark mode alike.
    pub wallpaper_image: Option<std::path::PathBuf>,
    /// Last open chat, restored at startup.
    pub last_chat: Option<String>,
    /// The hint bar under the composer, hidden with its × and shown again
    /// from the Keyboard shortcuts dialog.
    pub show_shortcut_hints: bool,
    /// The first message sent from Solmu went through; the message box no
    /// longer shows its keys on hover.
    #[serde(default)]
    pub composer_hint_done: bool,
    /// Skip decorative bubble reflow transitions.
    #[serde(default)]
    pub reduce_motion: bool,
    /// Recently used emoji, newest first.
    pub recent_emoji: Vec<String>,
    /// Emoji reaction usage on this device, most-used first (recent breaks ties).
    pub reaction_emoji: Vec<(String, u32)>,
    /// Emoji the user pinned to the six quick-reaction slots, by position.
    /// An empty entry, or a slot past the end, stays automatic and is filled
    /// from `reaction_emoji`.
    #[serde(default)]
    pub pinned_reactions: Vec<String>,
    /// User GIPHY API key. Empty uses the optional built-in key.
    pub giphy_key: String,
    /// Keep the app linked in the tray when the window closes.
    pub keep_running_in_background: bool,
    /// Desktop notifications while away from the chat.
    pub notifications: bool,
    /// Notifications name the chat and sender and show the message. Off,
    /// every one says only "New message", as behind the app lock.
    pub notification_content: bool,
    /// Sound for new messages, in one-to-one chats and groups alike.
    pub message_sound: NotificationSound,
    /// Sound for group messages that mention us or reply to one of ours, as
    /// Pidgin alerts when someone says your name in a chat.
    pub mention_sound: NotificationSound,
    /// Play the message sound for ordinary group messages. Mentions and
    /// replies to us sound either way.
    pub group_sounds: bool,
    /// Folder for new downloads. `None` keeps them in the cache. Files
    /// already downloaded stay where they are when this changes.
    pub download_folder: Option<std::path::PathBuf>,
    /// Archived chats stay archived when a message arrives or is sent, as
    /// with the phone's "Keep chats archived". Off, a new message brings the
    /// chat back to the list.
    pub keep_chats_archived: bool,
    /// The Settings pane shown last, so Settings reopens on it.
    pub settings_pane: SettingsPane,
    /// Proxy for media and update downloads, such as
    /// `socks5h://127.0.0.1:9050`. Empty follows `ALL_PROXY` / `HTTPS_PROXY`.
    pub proxy: String,
    /// The app that opened WhatsApp links before Solmu did, to give them back
    /// to. Only set while Solmu opens them.
    pub whatsapp_links_before: Option<crate::link_handler::Handler>,
    /// Ask GitHub once a day whether a newer release exists.
    pub check_for_updates: bool,
    /// Download verified updates in the background; restarting remains explicit.
    pub download_updates_automatically: bool,
    /// Voice and audio playback speed multiplier.
    pub voice_speed: f32,
    /// Pause other apps' media while recording, or while a voice message,
    /// audio, or video plays with sound.
    pub pause_other_media: bool,
    /// The two switches `pause_other_media` replaced, read once and folded
    /// into it by [`Settings::load`].
    #[serde(skip_serializing)]
    pub pause_media_while_recording: Option<bool>,
    #[serde(skip_serializing)]
    pub pause_media_while_playing: Option<bool>,
    /// The last choice of the new-contact dialog's "Save to phone" box, which
    /// starts the next one and applies when a contact is renamed.
    pub save_contacts_to_phone: bool,
    /// Legacy plaintext code, accepted once and rewritten as a verifier.
    #[serde(skip_serializing)]
    pub chat_lock_code: Option<String>,
    /// Salted PBKDF2 verifier for the local locked-chats code, `salt$hash`.
    pub chat_lock_code_hash: Option<String>,
    /// Salted, slow verifier of the app lock password
    /// ([`crate::app_lock::verifier`]); `None` leaves the app lock off.
    pub app_lock_hash: Option<String>,
    /// How long Solmu may go unused before the app lock locks it.
    pub app_lock_after: AutoLock,
    /// Offer Touch ID on the lock screen. After the next successful
    /// password unlock, the password is kept in the OS keychain for it.
    pub app_lock_touch_id: bool,
    /// Let macOS put Solmu into App Nap at any time. Off, Solmu holds a power
    /// assertion only while a window is shown; hidden or minimized, macOS may
    /// pause it.
    pub allow_app_nap: bool,
    /// Last window width in logical pixels (points at zoom 1), remembered
    /// across restarts; see [`fastframe_shell::window::Geometry`]. `None`
    /// uses the default size.
    pub window_width: Option<f32>,
    /// Last window height in logical pixels. See [`Self::window_width`].
    pub window_height: Option<f32>,
    /// Last window position in logical pixels, as
    /// `ViewportBuilder::with_position` takes it. `None` lets the window
    /// manager place the window, which is also the case on Wayland where the
    /// position is not known.
    pub window_x: Option<f32>,
    /// Last window vertical position. See [`Self::window_x`].
    pub window_y: Option<f32>,
    /// Whether the window was maximized when it last closed.
    pub window_maximized: bool,
    /// Set at start when these are the default settings because the settings
    /// file could not be read.
    #[serde(skip)]
    pub unreadable: Option<crate::settings_start::Unreadable>,
}

/// The per-message override key: account, chat, and message, tab-joined so
/// no id can smuggle a boundary between them.
pub fn transcription_language_key(account: &str, chat: &str, message: &str) -> String {
    format!("{account}\t{chat}\t{message}")
}

impl Settings {
    pub fn transcription_engine(&self) -> TranscriptionEngine {
        self.transcription_engine.unwrap_or_else(|| {
            if self.transcription_wyoming.trim().is_empty() {
                TranscriptionEngine::Off
            } else {
                TranscriptionEngine::Wyoming
            }
        })
    }
    pub fn transcription_worker_key(&self) -> String {
        match self.transcription_engine() {
            TranscriptionEngine::Off => "off".to_string(),
            TranscriptionEngine::Local => "local".to_string(),
            TranscriptionEngine::Wyoming => {
                format!("wyoming:{}", self.transcription_wyoming.trim())
            }
        }
    }
}

#[cfg(test)]
mod transcription_engine_migration_tests {
    use super::*;
    #[test]
    fn legacy_draft_recovery_threshold_is_ignored_and_not_saved() {
        let settings: Settings =
            serde_json::from_str(r#"{"draft_recovery_min_chars":45}"#).unwrap();
        let saved = serde_json::to_value(settings).unwrap();
        assert!(saved.get("draft_recovery_min_chars").is_none());
    }
    #[test]
    fn existing_wyoming_users_are_preserved_but_explicit_choices_always_win() {
        let mut settings: Settings =
            serde_json::from_str(r#"{"transcription_wyoming":"127.0.0.1:10300"}"#).unwrap();
        assert_eq!(
            settings.transcription_engine(),
            TranscriptionEngine::Wyoming
        );
        settings.transcription_engine = Some(TranscriptionEngine::Local);
        assert_eq!(settings.transcription_engine(), TranscriptionEngine::Local);
        settings.transcription_engine = Some(TranscriptionEngine::Off);
        assert_eq!(settings.transcription_engine(), TranscriptionEngine::Off);
        let roundtrip: Settings =
            serde_json::from_str(&serde_json::to_string(&settings).unwrap()).unwrap();
        assert_eq!(roundtrip.transcription_engine(), TranscriptionEngine::Off);
        assert_eq!(
            Settings::default().transcription_engine(),
            TranscriptionEngine::Off
        );
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            ffmpeg_path: None,
            media_tools_onboarding_done: false,
            local_avatars: Vec::new(),
            version: SETTINGS_VERSION,
            scheduler_url: default_scheduler_url(),
            transcription_wyoming: String::new(),
            transcription_engine: None,
            transcription_language: String::new(),
            transcription_language_overrides: std::collections::BTreeMap::new(),
            theme: ThemeChoice::System,
            messages_theme: false,
            font: FontChoice::System,
            custom_titlebar: false,
            interface_language: None,
            last_changelog_version: None,
            custom_theme: None,
            custom_theme_cache: None,
            system_theme_cache: None,
            zoom: 1.0,
            beeper: BeeperPreferences::default(),
            flat_groups: Default::default(),
            ghost_groups: Default::default(),
            sidebar_width: DEFAULT_SIDEBAR_WIDTH,
            search_pane_width: 380.0,
            info_pane_width: 380.0,
            enter_sends: true,
            proofreading: false,
            send_read_receipts: true,
            send_typing: true,
            auto_download: true,
            auto_link_previews: false,
            remove_link_tracking: false,
            show_wallpaper: true,
            wallpaper_color: WallpaperColor::Theme,
            dark_wallpaper_color: WallpaperColor::Theme,
            wallpaper_image: None,
            last_chat: None,
            show_shortcut_hints: true,
            composer_hint_done: false,
            reduce_motion: false,
            recent_emoji: Vec::new(),
            reaction_emoji: Vec::new(),
            pinned_reactions: Vec::new(),
            giphy_key: String::new(),
            keep_running_in_background: true,
            notifications: true,
            notification_content: true,
            message_sound: NotificationSound::Receive,
            mention_sound: NotificationSound::Alert,
            group_sounds: true,
            download_folder: None,
            keep_chats_archived: true,
            settings_pane: SettingsPane::General,
            proxy: String::new(),
            whatsapp_links_before: None,
            check_for_updates: true,
            download_updates_automatically: false,
            save_contacts_to_phone: true,
            voice_speed: 1.0,
            pause_other_media: true,
            pause_media_while_recording: None,
            pause_media_while_playing: None,
            chat_lock_code: None,
            chat_lock_code_hash: None,
            app_lock_hash: None,
            app_lock_after: AutoLock::default(),
            app_lock_touch_id: false,
            allow_app_nap: false,
            window_width: None,
            window_height: None,
            window_x: None,
            window_y: None,
            silenced: Default::default(),
            chat_choices: Default::default(),
            window_maximized: false,
            unreadable: None,
        }
    }
}

/// The settings file's format. Files without a version predate it and are
/// migrated once by [`Settings::load`]:
///
/// 1. The wallpaper colours that were the defaults (Beige, and Black in dark
///    mode) become [`WallpaperColor::Theme`], the new default.
pub const SETTINGS_VERSION: u32 = 2;

/// The chat list's width until the user drags its edge.
pub const DEFAULT_SIDEBAR_WIDTH: f32 = 300.0;

/// Optional build-time GIPHY key from `SOLMU_GIPHY_KEY`.
/// The pre-rename names remain accepted for existing build setups.
pub const BUILT_IN_GIPHY_KEY: Option<&str> = match option_env!("SOLMU_GIPHY_KEY") {
    Some(key) if !key.is_empty() => Some(key),
    _ => match option_env!("ZAPFAST_GIPHY_KEY") {
        Some(key) if !key.is_empty() => Some(key),
        _ => option_env!("FASTSAPP_GIPHY_KEY"),
    },
};

impl Settings {
    /// Number of quick-reaction slots.
    pub const QUICK_REACTION_SLOTS: usize = 6;

    /// Pins an emoji to a quick-reaction slot, or frees the slot when `emoji`
    /// is empty. An emoji lives in one slot, so pinning it again moves it.
    pub fn pin_quick_reaction(&mut self, slot: usize, emoji: &str) {
        if slot >= Self::QUICK_REACTION_SLOTS {
            return;
        }
        if !emoji.is_empty() && emojis::get(emoji).is_none() {
            return;
        }
        self.pinned_reactions
            .resize(Self::QUICK_REACTION_SLOTS, String::new());
        if !emoji.is_empty() {
            for other in &mut self.pinned_reactions {
                if other == emoji {
                    other.clear();
                }
            }
        }
        self.pinned_reactions[slot] = emoji.to_owned();
        self.trim_pinned_reactions();
    }

    /// Swaps a quick-reaction slot with the one above or below it.
    pub fn move_quick_reaction(&mut self, slot: usize, down: bool) {
        if slot >= Self::QUICK_REACTION_SLOTS {
            return;
        }
        let target = if down { slot + 1 } else { slot.wrapping_sub(1) };
        if target >= Self::QUICK_REACTION_SLOTS {
            return;
        }
        self.pinned_reactions
            .resize(Self::QUICK_REACTION_SLOTS, String::new());
        self.pinned_reactions.swap(slot, target);
        self.trim_pinned_reactions();
    }

    fn trim_pinned_reactions(&mut self) {
        while self.pinned_reactions.last().is_some_and(String::is_empty) {
            self.pinned_reactions.pop();
        }
    }

    pub fn wallpaper_color_for(&self, dark: bool) -> WallpaperColor {
        if dark {
            self.dark_wallpaper_color
        } else {
            self.wallpaper_color
        }
    }

    /// The wallpaper colour for `palette`, with Theme resolved against it.
    pub fn wallpaper_background(&self, palette: &crate::theme::Palette) -> egui::Color32 {
        self.wallpaper_color_for(palette.dark).color32(palette)
    }

    pub(crate) fn cached_palette(&self) -> Option<crate::theme::Palette> {
        let theme = if self.custom_theme.is_some() {
            self.custom_theme_cache.as_ref()
        } else if self.theme == ThemeChoice::System {
            self.system_theme_cache.as_ref()
        } else {
            None
        };
        theme.map(|theme| theme.palette)
    }

    /// Returns the user key, built-in key, or `None`.
    pub fn effective_giphy_key(&self) -> Option<String> {
        let own = self.giphy_key.trim();
        if !own.is_empty() {
            return Some(own.to_owned());
        }
        BUILT_IN_GIPHY_KEY
            .map(str::trim)
            .filter(|key| !key.is_empty())
            .map(str::to_owned)
    }

    /// The remembered window geometry for the next window. A size or
    /// position counts only when both of its values are there.
    pub fn window_geometry(&self) -> fastframe_shell::window::Geometry {
        fastframe_shell::window::Geometry {
            size: self
                .window_width
                .zip(self.window_height)
                .map(<[f32; 2]>::from),
            position: self.window_x.zip(self.window_y).map(<[f32; 2]>::from),
            maximized: self.window_maximized,
        }
    }

    /// Stores the window geometry in the settings' own fields.
    pub fn set_window_geometry(&mut self, geometry: fastframe_shell::window::Geometry) {
        (self.window_width, self.window_height) = geometry.size.map(|[w, h]| (w, h)).unzip();
        (self.window_x, self.window_y) = geometry.position.map(|[x, y]| (x, y)).unzip();
        self.window_maximized = geometry.maximized;
    }

    /// The settings in `path`, or the default ones without a readable file.
    /// The app starts with [`crate::settings_start::load`] instead, which
    /// keeps the app lock on when the file is damaged.
    pub fn load(path: &Path) -> Self {
        Self::read(path).unwrap_or_default()
    }

    /// The settings in `path`. A file whose contents are damaged is
    /// [`std::io::ErrorKind::InvalidData`]; the error never quotes them.
    pub fn read(path: &Path) -> std::io::Result<Self> {
        Self::read_known(path).map(|(settings, _)| settings)
    }

    /// The settings in `path`, and whether this version knew every value in
    /// it. The unknown ones are the default ones. The values that guard chats
    /// must be known, or the file counts as damaged.
    pub fn read_known(path: &Path) -> std::io::Result<(Self, bool)> {
        let contents = std::fs::read_to_string(path)?;
        let damaged = || std::io::Error::from(std::io::ErrorKind::InvalidData);
        let (mut settings, whole): (Self, bool) =
            crate::settings_start::read_known(&contents).ok_or_else(damaged)?;
        if !whole {
            #[derive(Deserialize)]
            struct Guards {
                #[serde(default, rename = "chat_lock_code")]
                _code: Option<String>,
                #[serde(default, rename = "chat_lock_code_hash")]
                _code_check: Option<String>,
                #[serde(default, rename = "app_lock_hash")]
                _password_check: Option<String>,
            }
            serde_json::from_str::<Guards>(&contents).map_err(|_| damaged())?;
        }
        settings.migrate();
        settings.fold_legacy_media_pause();
        if let Some(code) = settings.chat_lock_code.take() {
            settings.set_chat_lock_code(Some(&code));
            if let Err(error) = settings.save(path) {
                log::warn!("could not replace the legacy locked-chat code: {error}");
            }
        }
        Ok((settings, whole))
    }

    /// Replaces the settings file whole, never leaving it half written.
    /// Waits for the disk, so never on the thread that draws the window:
    /// there, [`Self::save_to`].
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        fastframe_file::write_private(path, self.contents()?)
    }

    /// Hands the settings file to `files`, which replaces it off this thread.
    pub fn save_to(&self, files: &fastframe_file::Writer, path: &Path) -> std::io::Result<()> {
        files.write(path, self.contents()?, fastframe_file::Access::Private);
        Ok(())
    }

    fn contents(&self) -> std::io::Result<String> {
        serde_json::to_string_pretty(&self.to_file()?).map_err(std::io::Error::other)
    }

    /// The settings as the file stores them: Messages is written as Follow
    /// system plus a mark, so older releases still read the file.
    fn to_file(&self) -> std::io::Result<serde_json::Value> {
        let mut value = serde_json::to_value(self).map_err(std::io::Error::other)?;
        if self.theme == ThemeChoice::Messages
            && let Some(fields) = value.as_object_mut()
        {
            fields.insert("theme".into(), serde_json::to_value(ThemeChoice::System)?);
            fields.insert("messages_theme".into(), true.into());
        }
        Ok(value)
    }

    /// Brings a file written before [`SETTINGS_VERSION`] up to date. Each
    /// step runs once: the next save records the version, so a colour chosen
    /// again afterwards is kept.
    fn migrate(&mut self) {
        if std::mem::take(&mut self.messages_theme) && self.theme == ThemeChoice::System {
            self.theme = ThemeChoice::Messages;
        }
        if self.version < 2 {
            // Later marks were keyed by a linked person: one saved member
            // flagged every chat of that person. They are per chat now, so
            // each saved member expands to its person's chats once. A
            // member in no person stays its own mark. Nothing is lost.
            let people = std::mem::take(&mut self.beeper.people);
            for list in [&mut self.beeper.reply_later, &mut self.beeper.read_later] {
                let mut expanded: Vec<crate::merged::Member> = Vec::new();
                for member in list.drain(..) {
                    let members = people
                        .iter()
                        .find(|person| person.members.contains(&member))
                        .map(|person| person.members.clone())
                        .unwrap_or_else(|| vec![member]);
                    for member in members {
                        if !expanded.contains(&member) {
                            expanded.push(member);
                        }
                    }
                }
                *list = expanded;
            }
            self.beeper.people = people;
        }
        if self.version < 1 {
            // Old files store every field, so a default colour cannot be told
            // from a chosen one; the old defaults move to the new one.
            if self.wallpaper_color == WallpaperColor::Beige {
                self.wallpaper_color = WallpaperColor::Theme;
            }
            if self.dark_wallpaper_color == WallpaperColor::Black {
                self.dark_wallpaper_color = WallpaperColor::Theme;
            }
        }
        self.version = self.version.max(SETTINGS_VERSION);
    }

    /// Folds the former recording and playback switches into
    /// `pause_other_media`. A file that still has them was last written by a
    /// version without the merged switch, so they win: media keeps pausing
    /// only if neither was turned off, which never pauses music for someone
    /// who asked it not to be. The next save drops them.
    fn fold_legacy_media_pause(&mut self) {
        let recording = self.pause_media_while_recording.take();
        let playing = self.pause_media_while_playing.take();
        if recording.is_some() || playing.is_some() {
            self.pause_other_media = recording.unwrap_or(true) && playing.unwrap_or(true);
        }
    }

    pub fn set_chat_lock_code(&mut self, code: Option<&str>) {
        self.chat_lock_code = None;
        self.chat_lock_code_hash = code
            .map(str::trim)
            .filter(|code| !code.is_empty())
            .map(Self::chat_lock_verifier);
    }

    /// Checking is deliberately slow, so callers memoize the answer.
    pub fn verifies_chat_lock_code(&self, code: &str) -> bool {
        let Some((salt, expected)) = self
            .chat_lock_code_hash
            .as_deref()
            .and_then(|stored| stored.split_once('$'))
        else {
            return false;
        };
        let (Some(salt), Some(expected)) = (unhex(salt), unhex(expected)) else {
            return false;
        };
        ring::pbkdf2::verify(
            ring::pbkdf2::PBKDF2_HMAC_SHA256,
            CHAT_LOCK_ROUNDS,
            &salt,
            code.trim().as_bytes(),
            &expected,
        )
        .is_ok()
    }

    /// `salt$hash`, both hex. Codes are short enough to be guessed offline,
    /// so the stored form is salted and slow rather than a bare digest.
    fn chat_lock_verifier(code: &str) -> String {
        let salt: [u8; 16] = ring::rand::generate(&ring::rand::SystemRandom::new())
            .expect("the system random generator is unavailable")
            .expose();
        let mut hash = [0u8; 32];
        ring::pbkdf2::derive(
            ring::pbkdf2::PBKDF2_HMAC_SHA256,
            CHAT_LOCK_ROUNDS,
            &salt,
            code.as_bytes(),
            &mut hash,
        );
        format!("{}${}", hex(&salt), hex(&hash))
    }
}

/// Preferences that belong to one WhatsApp account.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AccountSettings {
    pub send_read_receipts: bool,
    pub send_typing: bool,
    #[serde(alias = "auto_download_images")]
    pub auto_download: bool,

    pub last_chat: Option<String>,
    /// Recently opened chats, most recent last; `last_chat` is the open
    /// one. The field name stays for file compatibility: it was the tab
    /// strip's order, and the strip is gone.
    pub open_tabs: Vec<String>,
    pub notifications: bool,
    /// Which chats notify once, then stay quiet for ten minutes.
    pub limit_notifications: NotificationLimit,
    pub save_contacts_to_phone: bool,
    /// This account's copy of the chosen chat wallpaper image.
    pub wallpaper_image: Option<std::path::PathBuf>,
    /// Whether this account's phone is asked for older history in the
    /// background. Off by default: it asks the phone for history nobody
    /// scrolled to, so an account that has never turned it on does not.
    pub history_prefetch: bool,
    /// The chip the chat list last showed, as
    /// [`crate::model::ChatFilter::key`] writes it; `None` shows every chat.
    /// Older versions also wrote `label:` and an id here, which reads as `None`.
    pub list_filter: Option<String>,
    /// Additional scope composed with the queue above the chat list.
    pub chat_category: Option<crate::model::ChatFilter>,
    pub favorites_only: bool,
    pub chat_queue: Option<crate::model::ChatFilter>,
    /// The chat list's mode (All, Unread or Needs me); `None` is All.
    pub list_mode: Option<crate::model::ListMode>,
    /// Whether each list mode shows one flat list (true) or the group
    /// sections (false), by [`crate::model::ListMode::key`]. A mode with no
    /// entry shows the sections, as every mode always has.
    pub flat_list: std::collections::BTreeMap<String, bool>,
    /// The chip the Calls page last showed, kept only so older settings
    /// files still load; the native Calls page is gone.
    pub call_filter: Option<String>,
    /// What was read here without telling Beeper, which still counts it.
    pub read_here: std::collections::BTreeMap<String, ReadHere>,
    /// The file could not be read at this start.
    #[serde(skip)]
    pub unreadable: bool,
}

/// How much of what Beeper counts as unread in a chat was read here, with
/// "Send read receipts" off.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ReadHere {
    pub messages: u32,
    pub mentions: u32,
    /// Whether that includes a mark made by hand.
    pub marked: bool,
    /// The chat's last activity when it was read, in Unix seconds.
    pub until: i64,
}

impl Default for AccountSettings {
    fn default() -> Self {
        Self {
            send_read_receipts: true,
            send_typing: true,
            auto_download: true,

            last_chat: None,
            open_tabs: Vec::new(),
            notifications: true,
            limit_notifications: NotificationLimit::Off,
            save_contacts_to_phone: true,
            wallpaper_image: None,
            history_prefetch: false,
            list_filter: None,
            chat_category: None,
            favorites_only: false,
            chat_queue: None,
            list_mode: None,
            flat_list: std::collections::BTreeMap::new(),
            call_filter: None,
            read_here: Default::default(),
            unreadable: false,
        }
    }
}

impl AccountSettings {
    pub fn from_legacy(settings: &Settings) -> Self {
        Self {
            send_read_receipts: settings.send_read_receipts,
            send_typing: settings.send_typing,
            auto_download: settings.auto_download,
            last_chat: settings.last_chat.clone(),
            open_tabs: Vec::new(),
            notifications: settings.notifications,
            limit_notifications: NotificationLimit::Off,
            save_contacts_to_phone: settings.save_contacts_to_phone,
            wallpaper_image: settings.wallpaper_image.clone(),
            history_prefetch: false,
            list_filter: None,
            chat_category: None,
            favorites_only: false,
            chat_queue: None,
            list_mode: None,
            flat_list: std::collections::BTreeMap::new(),
            call_filter: None,
            read_here: Default::default(),
            unreadable: false,
        }
    }

    /// The settings in `path`. Values this version does not know are the
    /// default ones. A damaged file is kept under another name, and as nobody
    /// can tell what it said, others are not told what the user reads and
    /// types until the user says so again.
    pub fn load(path: &Path) -> Self {
        let contents = match std::fs::read_to_string(path) {
            Ok(contents) => contents,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Self::default(),
            Err(_) => String::new(),
        };
        if let Some((settings, whole)) = crate::settings_start::read_known(&contents) {
            if !whole {
                log::warn!("some account settings are not known to this version");
            }
            return settings;
        }
        log::warn!("the account settings cannot be read");
        let quiet = Self {
            send_read_receipts: false,
            send_typing: false,
            unreadable: true,
            ..Self::default()
        };
        // Saved at once: with no file, the next start would tell others again.
        if let Err(error) = crate::settings_start::move_aside(path).and_then(|_| quiet.save(path)) {
            log::warn!("could not keep the damaged account settings: {error}");
        }
        quiet
    }

    /// Replaces the file whole, waiting for the disk: only before the
    /// window's thread is running (the first account's migration).
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let contents = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        fastframe_file::write_private(path, contents)
    }

    /// Hands the file to `files`, which replaces it off this thread.
    pub fn save_to(&self, files: &fastframe_file::Writer, path: &Path) -> std::io::Result<()> {
        let contents = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        files.write(path, contents, fastframe_file::Access::Private);
        Ok(())
    }
}

/// Which accounts exist on this computer.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AccountRoster {
    pub next_id: u32,
    pub active: String,
    pub order: Vec<String>,
}

impl Default for AccountRoster {
    fn default() -> Self {
        Self {
            next_id: 2,
            active: "1".into(),
            order: vec!["1".into()],
        }
    }
}

impl AccountRoster {
    pub fn load(path: &Path) -> std::io::Result<Self> {
        let mut roster = match std::fs::read_to_string(path) {
            Ok(contents) => serde_json::from_str(&contents).map_err(std::io::Error::other)?,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Self::default(),
            Err(error) => return Err(error),
        };
        roster.sanitize();
        Ok(roster)
    }

    /// Drops ids that cannot be folder names, so a hand-edited file cannot
    /// point state or a later delete at an arbitrary path. Keeps the first
    /// spelling of a repeated id so two workers never share one archive.
    pub fn sanitize(&mut self) {
        let mut seen = HashSet::new();
        self.order
            .retain(|id| crate::model::AccountId::is_safe(id) && seen.insert(id.clone()));
        if !self.order.iter().any(|id| id == &self.active) {
            self.active = self.order.first().cloned().unwrap_or_else(|| "1".into());
        }
        let highest = self
            .order
            .iter()
            .filter_map(|id| id.parse::<u32>().ok())
            .max()
            .unwrap_or(1);
        self.next_id = self.next_id.max(highest + 1).max(2);
    }

    /// Hands the file to `files`, which replaces it off this thread.
    pub fn save_to(&self, files: &fastframe_file::Writer, path: &Path) -> std::io::Result<()> {
        let contents = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        files.write(path, contents, fastframe_file::Access::Private);
        Ok(())
    }

    pub fn allocate(&mut self) -> crate::model::AccountId {
        let id = crate::model::AccountId(self.next_id.to_string());
        self.next_id += 1;
        self.order.push(id.0.clone());
        self.active = id.0.clone();
        id
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pinned_quick_reactions_keep_one_slot_per_emoji_and_reorder() {
        let mut settings = Settings::default();
        settings.pin_quick_reaction(2, "🦀");
        settings.pin_quick_reaction(0, "🎉");
        assert_eq!(settings.pinned_reactions, ["🎉", "", "🦀"]);
        // Pinning the same emoji again moves it instead of repeating it.
        settings.pin_quick_reaction(5, "🎉");
        assert_eq!(settings.pinned_reactions, ["", "", "🦀", "", "", "🎉"]);
        settings.move_quick_reaction(2, false);
        assert_eq!(settings.pinned_reactions, ["", "🦀", "", "", "", "🎉"]);
        settings.move_quick_reaction(5, true);
        settings.move_quick_reaction(0, false);
        assert_eq!(settings.pinned_reactions, ["", "🦀", "", "", "", "🎉"]);
        // Non-emoji text and out-of-range slots change nothing.
        settings.pin_quick_reaction(3, "not an emoji");
        settings.pin_quick_reaction(6, "🔥");
        assert_eq!(settings.pinned_reactions, ["", "🦀", "", "", "", "🎉"]);
        settings.pin_quick_reaction(5, "");
        settings.pin_quick_reaction(1, "");
        assert!(settings.pinned_reactions.is_empty());
    }

    #[test]
    fn old_settings_without_pinned_reactions_load_automatic() {
        let loaded: Settings = serde_json::from_str("{}").unwrap();
        assert!(loaded.pinned_reactions.is_empty());
    }

    #[test]
    fn beeper_preferences_are_durable_and_accounts_are_isolated() {
        let mut settings: Settings = serde_json::from_str("{}").unwrap();
        assert!(settings.beeper.show_previews);
        settings.beeper.incognito = true;
        settings.beeper.compact_list = true;
        settings
            .beeper
            .accounts
            .entry("account-one".into())
            .or_default()
            .previews = false;
        settings
            .beeper
            .accounts
            .entry("account-one".into())
            .or_default()
            .notifications = false;
        let loaded: Settings =
            serde_json::from_str(&serde_json::to_string(&settings).unwrap()).unwrap();
        assert!(loaded.beeper.incognito && loaded.beeper.compact_list);
        assert!(!loaded.beeper.account(Some("account-one")).notifications);
        assert!(!loaded.beeper.account(Some("account-one")).previews);
        assert!(loaded.beeper.account(Some("account-two")).notifications);
        assert!(loaded.beeper.account(Some("account-two")).previews);
    }

    #[test]
    fn theme_defaults_to_follow_system_for_new_and_missing_settings() {
        assert_eq!(ThemeChoice::default(), ThemeChoice::System);
        assert_eq!(Settings::default().theme, ThemeChoice::System);

        let dir = tempfile::tempdir().unwrap();
        let missing_path = dir.path().join("missing-settings.json");
        assert_eq!(Settings::load(&missing_path).theme, ThemeChoice::System);

        let path = dir.path().join("settings.json");
        std::fs::write(&path, "{}").unwrap();
        assert_eq!(Settings::load(&path).theme, ThemeChoice::System);
    }

    #[test]
    fn explicitly_saved_themes_survive_load_and_save() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");

        for theme in [
            ThemeChoice::Dark,
            ThemeChoice::Light,
            ThemeChoice::System,
            ThemeChoice::Messages,
        ] {
            let settings = Settings {
                theme,
                ..Settings::default()
            };
            settings.save(&path).unwrap();
            assert_eq!(Settings::load(&path).theme, theme);
        }
    }

    #[test]
    fn earlier_bundled_sound_names_still_load() {
        let settings: Settings =
            serde_json::from_str(r#"{"message_sound":"chime","mention_sound":"ripple"}"#).unwrap();
        assert_eq!(settings.message_sound, NotificationSound::Receive);
        assert_eq!(settings.mention_sound, NotificationSound::Alert);
    }

    #[test]
    fn the_former_group_sound_gives_way_to_mentions_and_quiet_groups() {
        // Group sound used to play for every group message; it is dropped,
        // and groups follow the message sound until they are silenced.
        let settings: Settings =
            serde_json::from_str(r#"{"message_sound":"system","group_sound":"none"}"#).unwrap();
        assert_eq!(settings.message_sound, NotificationSound::System);
        assert_eq!(settings.mention_sound, NotificationSound::Alert);
        assert!(settings.group_sounds);
    }

    /// Settings written before the font could be chosen draw with the
    /// platform's; the choice is saved by name.
    #[test]
    fn the_font_defaults_to_the_platform_and_is_saved_by_name() {
        let older: Settings = serde_json::from_str(r#"{"theme":"light"}"#).unwrap();
        assert_eq!(older.font, FontChoice::System);
        let chosen: Settings = serde_json::from_str(r#"{"font":"inter"}"#).unwrap();
        assert_eq!(chosen.font, FontChoice::Inter);
        let saved = serde_json::to_value(&chosen).unwrap();
        assert_eq!(saved["font"], "inter");
    }

    /// The Messages theme is saved by name, and palettes cached before
    /// bubble styles existed keep WhatsApp's bubbles.
    #[test]
    fn messages_theme_round_trips_and_old_palettes_keep_whatsapp_bubbles() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let settings = Settings {
            theme: ThemeChoice::Messages,
            ..Settings::default()
        };
        settings.save(&path).unwrap();
        // Releases before Messages read the file, and see Follow system.
        let written: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(written["theme"], "system");
        assert_eq!(written["messages_theme"], true);
        assert_eq!(Settings::load(&path).theme, ThemeChoice::Messages);
        // Follow system stays Follow system, without the mark.
        let system = Settings {
            theme: ThemeChoice::System,
            ..Settings::default()
        };
        system.save(&path).unwrap();
        assert!(
            !std::fs::read_to_string(&path)
                .unwrap()
                .contains("messages_theme")
        );
        assert_eq!(Settings::load(&path).theme, ThemeChoice::System);
        // Files written by development builds before this still load.
        let parsed: Settings = serde_json::from_str(r#"{"theme":"messages"}"#).expect("parses");
        assert_eq!(parsed.theme, ThemeChoice::Messages);
        let mut cached = serde_json::to_value(crate::theme::Palette::dark()).unwrap();
        cached.as_object_mut().unwrap().remove("bubbles");
        let cached: crate::theme::Palette = serde_json::from_value(cached).unwrap();
        assert_eq!(cached.bubbles, crate::theme::BubbleStyle::WhatsApp);
    }

    #[test]
    fn unknown_and_missing_fields_are_tolerated() {
        let parsed: Settings =
            serde_json::from_str(r#"{"theme":"light","future_field":1}"#).expect("parses");
        assert_eq!(parsed.theme, ThemeChoice::Light);
        assert!(parsed.enter_sends);
        assert!(parsed.check_for_updates);
        assert!(!parsed.download_updates_automatically);
        assert!(parsed.show_wallpaper);
        assert_eq!(parsed.wallpaper_color, WallpaperColor::Theme);
        assert!(parsed.pause_other_media);
        assert_eq!(parsed.window_width, None);
        assert_eq!(parsed.window_height, None);
        assert_eq!(parsed.window_x, None);
        assert_eq!(parsed.window_y, None);
        assert!(!parsed.window_maximized);
    }

    #[test]
    fn the_window_geometry_defaults_to_unset() {
        // Files written before the window was remembered open with the
        // default size.
        let settings = Settings::default();
        assert_eq!(
            settings.window_geometry(),
            fastframe_shell::window::Geometry::default()
        );
        let older: Settings = serde_json::from_str(r#"{"zoom":1.25}"#).unwrap();
        assert_eq!(
            older.window_geometry(),
            fastframe_shell::window::Geometry::default()
        );
        // Half a size or position is no size or position.
        let half = Settings {
            window_width: Some(1280.0),
            window_x: Some(100.0),
            ..Settings::default()
        };
        assert_eq!(
            half.window_geometry(),
            fastframe_shell::window::Geometry::default()
        );
    }

    /// The geometry fastframe-shell remembers lands in the settings' own
    /// fields and comes back from a saved file unchanged.
    #[test]
    fn the_window_geometry_round_trips_through_the_settings_file() {
        let geometry = fastframe_shell::window::Geometry {
            size: Some([1280.0, 800.0]),
            position: Some([100.0, 50.0]),
            maximized: true,
        };
        let mut remembered = Settings {
            zoom: 1.25,
            ..Settings::default()
        };
        remembered.set_window_geometry(geometry);
        assert_eq!(
            (
                remembered.window_width,
                remembered.window_height,
                remembered.window_x,
                remembered.window_y,
                remembered.window_maximized
            ),
            (Some(1280.0), Some(800.0), Some(100.0), Some(50.0), true)
        );
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        remembered.save(&path).unwrap();
        let loaded = Settings::load(&path);
        assert_eq!(loaded, remembered);
        assert_eq!(loaded.window_geometry(), geometry);

        // Without a position (Wayland) none is stored.
        remembered.set_window_geometry(fastframe_shell::window::Geometry {
            position: None,
            ..geometry
        });
        assert_eq!((remembered.window_x, remembered.window_y), (None, None));
    }

    fn load_from(contents: &str) -> (Settings, serde_json::Value) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        std::fs::write(&path, contents).unwrap();
        let settings = Settings::load(&path);
        settings.save(&path).unwrap();
        let stored = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        (settings, stored)
    }

    #[test]
    fn removed_settings_are_ignored_and_dropped_on_save() {
        let (settings, stored) = load_from(
            r#"{"enter_sends":false,"label_chips":true,"show_sender_pictures":true,
                "names_from_contacts":false,"collapse_chat_list":false,
                "save_contacts_to_phone":false,"keep_chat_list_position":true}"#,
        );
        assert!(!settings.enter_sends, "the rest of the file still loads");
        assert!(
            !settings.save_contacts_to_phone,
            "the old switch starts the new-contact box"
        );
        for key in [
            "label_chips",
            "show_sender_pictures",
            "names_from_contacts",
            "collapse_chat_list",
            "pause_media_while_recording",
            "pause_media_while_playing",
            "keep_chat_list_position",
        ] {
            assert!(stored.get(key).is_none(), "{key} is dropped on save");
        }
        assert_eq!(stored["pause_other_media"], true);
    }

    #[test]
    fn the_two_media_pause_switches_merge_into_one() {
        let merged = |contents: &str| {
            let (settings, stored) = load_from(contents);
            assert!(stored.get("pause_media_while_recording").is_none());
            assert!(stored.get("pause_media_while_playing").is_none());
            settings.pause_other_media
        };
        assert!(merged(
            r#"{"pause_media_while_recording":true,"pause_media_while_playing":true}"#
        ));
        assert!(!merged(
            r#"{"pause_media_while_recording":false,"pause_media_while_playing":true}"#
        ));
        assert!(!merged(
            r#"{"pause_media_while_recording":true,"pause_media_while_playing":false}"#
        ));
        assert!(!merged(r#"{"pause_media_while_playing":false}"#));
        assert!(merged(r#"{"pause_media_while_recording":true}"#));
        assert!(merged("{}"), "on by default");
        assert!(!merged(r#"{"pause_other_media":false}"#));
    }

    #[test]
    fn damaged_theme_cache_does_not_discard_other_settings() {
        let settings: Settings = serde_json::from_str(r#"{"custom_theme":"mine.json","custom_theme_cache":{"damaged":true},"enter_sends":false}"#).unwrap();
        assert!(!settings.enter_sends);
        assert!(settings.custom_theme_cache.is_none());
        assert_eq!(settings.custom_theme.as_deref(), Some("mine.json"));
    }

    /// An account's settings with receipts and typing off, as the file has them.
    fn quiet_account() -> serde_json::Value {
        serde_json::to_value(AccountSettings {
            send_read_receipts: false,
            send_typing: false,
            notifications: false,
            last_chat: Some("a".into()),
            ..AccountSettings::default()
        })
        .unwrap()
    }

    #[test]
    fn an_unknown_value_leaves_an_accounts_other_settings_alone() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("settings.json");
        let mut newer = quiet_account();
        newer["list_mode"] = "aurora".into();
        newer["chat_queue"] = "aurora".into();
        std::fs::write(&path, newer.to_string()).unwrap();
        let read = AccountSettings::load(&path);
        assert!(!read.send_read_receipts);
        assert!(!read.send_typing);
        assert!(!read.notifications);
        assert_eq!(read.last_chat.as_deref(), Some("a"));
        assert_eq!(read.chat_queue, None);
    }

    #[test]
    fn a_damaged_account_file_sends_no_receipts_and_is_kept() {
        let whole = quiet_account().to_string();
        for damaged in [&whole[..whole.len() / 2], "", "null"] {
            let root = tempfile::tempdir().unwrap();
            let path = root.path().join("settings.json");
            std::fs::write(&path, damaged).unwrap();
            let read = AccountSettings::load(&path);
            assert!(!read.send_read_receipts, "after {damaged:?}");
            assert!(!read.send_typing, "after {damaged:?}");
            // The next start does not tell others either.
            assert!(!AccountSettings::load(&path).send_read_receipts);
            let kept = std::fs::read_dir(root.path()).unwrap().any(|entry| {
                std::fs::read_to_string(entry.unwrap().path()).is_ok_and(|text| text == damaged)
            });
            assert!(kept, "{damaged:?} is still there");
        }
        // Nothing to read is no damage.
        let root = tempfile::tempdir().unwrap();
        let fresh = AccountSettings::load(&root.path().join("settings.json"));
        assert_eq!(fresh, AccountSettings::default());
    }

    #[test]
    fn round_trips_through_disk() {
        let dir = std::env::temp_dir().join(format!("solmu-settings-{}", std::process::id()));
        let path = dir.join("settings.json");
        let settings = Settings {
            zoom: 1.25,
            enter_sends: false,
            voice_speed: 1.5,
            pause_other_media: false,
            interface_language: Some(crate::i18n::Locale::German),
            message_sound: NotificationSound::None,
            mention_sound: NotificationSound::Custom("/sounds/ding.wav".into()),
            group_sounds: false,
            ..Settings::default()
        };
        settings.save(&path).expect("saves");
        assert_eq!(Settings::load(&path), settings);
        assert!(
            std::fs::read_to_string(&path)
                .expect("reads")
                .contains(r#""interface_language": "de""#),
            "the language keeps its stable serde name"
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_locked_chat_verifier_is_salted_and_rejects_other_codes() {
        let mut settings = Settings::default();
        settings.set_chat_lock_code(Some(" 1234 "));
        assert!(settings.verifies_chat_lock_code("1234"));
        assert!(!settings.verifies_chat_lock_code("1235"));
        assert!(!settings.verifies_chat_lock_code(""));
        let first = settings.chat_lock_code_hash.clone();
        settings.set_chat_lock_code(Some("1234"));
        // A fresh salt every time, so the same code never stores the same value.
        assert_ne!(first, settings.chat_lock_code_hash);
        assert!(settings.verifies_chat_lock_code("1234"));
        settings.set_chat_lock_code(None);
        assert!(!settings.verifies_chat_lock_code("1234"));
    }

    #[test]
    fn legacy_locked_chat_code_is_rewritten_as_a_verifier() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        std::fs::write(&path, r#"{"chat_lock_code":"1234"}"#).unwrap();
        let settings = Settings::load(&path);
        assert!(settings.verifies_chat_lock_code("1234"));
        // The random hex verifier may contain "1234" by chance, so check
        // fields rather than searching the file for the digits.
        let stored: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        assert!(stored.get("chat_lock_code").is_none());
        let verifier = stored["chat_lock_code_hash"].as_str().unwrap();
        assert_ne!(verifier.trim(), "1234");
        assert!(verifier.contains('$'));
    }

    #[test]
    fn wallpaper_palette_contains_the_official_colours() {
        // WhatsApp's 28 light and 21 dark colours, after the theme's own.
        assert_eq!(WallpaperColor::LIGHT.len(), 29);
        assert_eq!(WallpaperColor::DARK.len(), 22);
        assert_eq!(WallpaperColor::LIGHT[0], WallpaperColor::Theme);
        assert_eq!(WallpaperColor::DARK[0], WallpaperColor::Theme);
        assert_eq!(WallpaperColor::Beige.rgb(), Some([245, 241, 235]));
        assert_eq!(WallpaperColor::Black.rgb(), Some([22, 23, 23]));
        assert_eq!(WallpaperColor::WillowBrook.label(), "Willow Brook");
    }

    #[test]
    fn the_theme_wallpaper_is_the_palettes_chat_colour() {
        use crate::theme::Palette;
        let settings = Settings::default();
        assert_eq!(settings.wallpaper_color, WallpaperColor::Theme);
        assert_eq!(settings.dark_wallpaper_color, WallpaperColor::Theme);
        let light = Palette::light();
        let dark = Palette::dark();
        assert_eq!(settings.wallpaper_background(&light), light.chat);
        assert_eq!(settings.wallpaper_background(&dark), dark.chat);
        let mut custom = Palette::dark();
        custom.chat = egui::Color32::from_rgb(30, 30, 46);
        assert_eq!(settings.wallpaper_background(&custom), custom.chat);
        // A fixed colour ignores the palette.
        let chosen = Settings {
            dark_wallpaper_color: WallpaperColor::Nordic,
            ..Settings::default()
        };
        assert_eq!(
            chosen.wallpaper_background(&custom),
            egui::Color32::from_rgb(15, 36, 36)
        );
        assert_eq!(chosen.wallpaper_background(&light), light.chat);
    }

    /// Saves handed to the file writer write the same files `save` does,
    /// once the writer is flushed.
    #[test]
    fn saves_through_the_writer_land_after_a_flush() {
        let dir = tempfile::tempdir().unwrap();
        let files = fastframe_file::Writer::new();
        let settings = Settings {
            theme: ThemeChoice::Messages,
            check_for_updates: false,
            ..Settings::default()
        };
        let settings_path = dir.path().join("settings.json");
        settings.save_to(&files, &settings_path).unwrap();
        let account = AccountSettings {
            history_prefetch: true,
            ..AccountSettings::default()
        };
        let account_path = dir.path().join("accounts").join("2").join("settings.json");
        account.save_to(&files, &account_path).unwrap();
        let mut roster = AccountRoster::default();
        roster.allocate();
        let roster_path = dir.path().join("accounts.json");
        roster.save_to(&files, &roster_path).unwrap();

        assert!(files.flush(std::time::Duration::from_secs(10)));
        assert_eq!(Settings::load(&settings_path), settings);
        assert_eq!(AccountSettings::load(&account_path), account);
        assert_eq!(AccountRoster::load(&roster_path).unwrap(), roster);
    }

    /// The proxy's password is among the settings.
    #[cfg(unix)]
    #[test]
    fn every_settings_file_is_saved_for_this_user_only() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let files = fastframe_file::Writer::new();
        let paths = ["a", "b", "c", "d", "e"].map(|name| dir.path().join(name));
        for path in &paths {
            std::fs::write(path, "from an earlier version").unwrap();
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o644)).unwrap();
        }
        Settings::default().save(&paths[0]).unwrap();
        Settings::default().save_to(&files, &paths[1]).unwrap();
        AccountSettings::default().save(&paths[2]).unwrap();
        AccountSettings::default()
            .save_to(&files, &paths[3])
            .unwrap();
        AccountRoster::default().save_to(&files, &paths[4]).unwrap();
        assert!(files.flush(std::time::Duration::from_secs(10)));
        let modes = paths.map(|path| {
            let mode = std::fs::metadata(path).unwrap().permissions().mode();
            mode & 0o777
        });
        assert_eq!(modes, [0o600; 5]);
    }

    #[test]
    fn the_old_default_wallpaper_colours_become_the_theme_once() {
        let (settings, stored) =
            load_from(r#"{"wallpaper_color":"beige","dark_wallpaper_color":"black"}"#);
        assert_eq!(settings.wallpaper_color, WallpaperColor::Theme);
        assert_eq!(settings.dark_wallpaper_color, WallpaperColor::Theme);
        assert_eq!(stored["version"], SETTINGS_VERSION);
        assert_eq!(stored["wallpaper_color"], "theme");

        // Chosen colours survive the migration.
        let (settings, _) =
            load_from(r#"{"wallpaper_color":"cruise","dark_wallpaper_color":"nordic"}"#);
        assert_eq!(settings.wallpaper_color, WallpaperColor::Cruise);
        assert_eq!(settings.dark_wallpaper_color, WallpaperColor::Nordic);
        let (settings, _) =
            load_from(r#"{"wallpaper_color":"beige","dark_wallpaper_color":"tiber"}"#);
        assert_eq!(settings.wallpaper_color, WallpaperColor::Theme);
        assert_eq!(settings.dark_wallpaper_color, WallpaperColor::Tiber);

        // Once migrated, choosing Beige or Black again sticks.
        let (settings, _) =
            load_from(r#"{"version":1,"wallpaper_color":"beige","dark_wallpaper_color":"black"}"#);
        assert_eq!(settings.wallpaper_color, WallpaperColor::Beige);
        assert_eq!(settings.dark_wallpaper_color, WallpaperColor::Black);

        // A current file round-trips unchanged, image path included.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let chosen = Settings {
            wallpaper_color: WallpaperColor::Beige,
            dark_wallpaper_color: WallpaperColor::Black,
            wallpaper_image: Some(dir.path().join("wallpaper.png")),
            ..Settings::default()
        };
        chosen.save(&path).unwrap();
        assert_eq!(Settings::load(&path), chosen);
        assert_eq!(
            Settings::load(&path),
            chosen,
            "loading again changes nothing"
        );
    }

    #[test]
    fn a_hand_edited_account_id_cannot_leave_the_accounts_folder() {
        use crate::model::AccountId;
        assert!(AccountId::is_safe("1"));
        assert!(AccountId::is_safe("12"));
        assert!(!AccountId::is_safe(""));
        assert!(!AccountId::is_safe("0"));
        assert!(!AccountId::is_safe("01"));
        assert!(!AccountId::is_safe(".."));
        assert!(!AccountId::is_safe("/tmp"));
        assert!(!AccountId::is_safe("1/../etc"));
    }

    #[test]
    fn a_roster_drops_unsafe_ids() {
        let mut roster = AccountRoster {
            next_id: 4,
            active: "../etc".into(),
            order: vec!["1".into(), "..".into(), "/tmp".into()],
        };
        roster.sanitize();
        assert_eq!(roster.order, ["1".to_string()]);
        assert_eq!(roster.active, "1");
        assert!(roster.next_id > 1);
    }

    #[test]
    fn a_roster_keeps_the_first_copy_of_a_repeated_id() {
        let mut roster = AccountRoster {
            next_id: 3,
            active: "1".into(),
            order: vec!["1".into(), "1".into(), "2".into()],
        };
        roster.sanitize();
        assert_eq!(roster.order, ["1".to_string(), "2".to_string()]);
    }

    #[test]
    fn a_broken_roster_file_does_not_become_the_default() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("accounts.json");
        std::fs::write(&path, "{").unwrap();
        assert!(AccountRoster::load(&path).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{");
    }

    #[test]
    fn allocating_an_account_advances_the_roster() {
        let mut roster = AccountRoster::default();
        assert_eq!(roster.order, ["1".to_string()]);
        let second = roster.allocate();
        assert_eq!(second.as_str(), "2");
        assert_eq!(roster.next_id, 3);
        assert_eq!(roster.active, "2");
        assert_eq!(roster.order, ["1".to_string(), "2".to_string()]);
    }

    #[test]
    fn a_missing_roster_file_starts_with_the_first_account() {
        let dir = tempfile::tempdir().unwrap();
        let roster = AccountRoster::load(&dir.path().join("accounts.json")).unwrap();
        assert_eq!(roster, AccountRoster::default());
    }

    #[test]
    fn touch_id_and_app_nap_default_off_and_survive_save() {
        let mut settings: Settings = serde_json::from_str("{}").unwrap();
        assert!(!settings.app_lock_touch_id && !settings.allow_app_nap);
        settings.app_lock_touch_id = true;
        settings.allow_app_nap = true;
        let loaded: Settings =
            serde_json::from_str(&serde_json::to_string(&settings).unwrap()).unwrap();
        assert!(loaded.app_lock_touch_id && loaded.allow_app_nap);
    }
}

#[cfg(test)]
mod giphy_tests {
    use super::*;

    #[test]
    fn the_users_key_wins_and_is_trimmed() {
        let settings = Settings {
            giphy_key: "  abc  ".into(),
            ..Settings::default()
        };
        assert_eq!(settings.effective_giphy_key().as_deref(), Some("abc"));
    }

    #[test]
    fn without_a_key_of_their_own_the_built_in_one_is_used() {
        let settings = Settings {
            giphy_key: "   ".into(),
            ..Settings::default()
        };
        let expected = BUILT_IN_GIPHY_KEY
            .map(str::trim)
            .filter(|key| !key.is_empty())
            .map(str::to_owned);
        assert_eq!(settings.effective_giphy_key(), expected);
    }

    #[test]
    fn notification_limits_are_off_unless_saved() {
        let settings: AccountSettings = serde_json::from_str(r#"{"notifications":true}"#).unwrap();
        assert_eq!(settings.limit_notifications, NotificationLimit::Off);
        let saved = AccountSettings {
            limit_notifications: NotificationLimit::Group,
            ..AccountSettings::default()
        };
        let again: AccountSettings =
            serde_json::from_str(&serde_json::to_string(&saved).unwrap()).unwrap();
        assert_eq!(again, saved);
    }

    #[test]
    fn person_keyed_later_marks_expand_to_each_chat() {
        let member = |chat: &str| crate::merged::Member {
            origin: "local".to_owned(),
            account: "account".to_owned(),
            chat: chat.to_owned(),
        };
        let root = std::env::temp_dir().join(format!("solmu-migrate-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join("settings.json");
        // A legacy file: one saved member flagged the person's every chat.
        let settings = Settings {
            version: 1,
            beeper: BeeperPreferences {
                people: vec![crate::merged::Person {
                    name: "Ada".to_owned(),
                    members: vec![member("chat-1"), member("chat-2")],
                    primary: None,
                    other_names: Vec::new(),
                }],
                reply_later: vec![member("chat-1")],
                read_later: vec![member("chat-3")],
                ..BeeperPreferences::default()
            },
            ..Settings::default()
        };
        settings.save(&path).unwrap();
        let loaded = Settings::load(&path);
        assert_eq!(loaded.version, SETTINGS_VERSION);
        assert_eq!(
            loaded.beeper.reply_later,
            vec![member("chat-1"), member("chat-2")],
            "the person's chats each keep the mark they showed"
        );
        assert_eq!(
            loaded.beeper.read_later,
            vec![member("chat-3")],
            "a member in no person stays its own mark"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn queue_count_preference_defaults_on_and_round_trips_off() {
        let old: BeeperPreferences = serde_json::from_str("{}").unwrap();
        assert!(old.show_queue_counts);
        let mut preferences = old;
        preferences.show_queue_counts = false;
        let json = serde_json::to_string(&preferences).unwrap();
        let restored: BeeperPreferences = serde_json::from_str(&json).unwrap();
        assert!(!restored.show_queue_counts);
        assert!(restored.show_unread_counts, "independent preferences");
    }

    #[test]
    fn a_notification_limit_names_the_chats_it_applies_to() {
        for (limit, direct, group) in [
            (NotificationLimit::Off, false, false),
            (NotificationLimit::Direct, true, false),
            (NotificationLimit::Group, false, true),
            (NotificationLimit::Both, true, true),
        ] {
            assert_eq!(limit.applies(false), direct, "{limit:?} for direct chats");
            assert_eq!(limit.applies(true), group, "{limit:?} for groups");
        }
    }
}

/// Local provenance only. Never sent as a bridge-native forwarding claim.
pub use crate::composed_forward::ForwardedMessage;

/// Local preferences for the native Beeper view. Never written to remote accounts.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BeeperPreferences {
    pub people: Vec<crate::merged::Person>,
    pub forwarded_messages: Vec<ForwardedMessage>,
    /// Pairs the user said are not the same person; never suggested again.
    pub dismissed_links: Vec<crate::suggest::LinkPair>,
    /// The user's own name for a chat ("Name in Solmu"), by chat id. It
    /// replaces the chat's real name on this computer only; a server rename
    /// never touches it. Never sent anywhere.
    pub chat_names: std::collections::HashMap<String, String>,
    /// More names to find a chat by ("Also find by"), by chat id, in the
    /// order they were added. Search only: never shown as the title, never
    /// sent anywhere.
    pub chat_other_names: std::collections::HashMap<String, Vec<String>>,
    pub reply_later: Vec<crate::merged::Member>,
    /// Flagged to read later, same local per-chat shape as reply_later.
    pub read_later: Vec<crate::merged::Member>,
    /// Chats the user moved out of their automatic category; the rules never
    /// re-sort them. Local only, same per-chat key as the later marks.
    pub category_overrides: Vec<(crate::merged::Member, crate::categories::AutoCategory)>,
    /// Per-message bookmarks, local only: identity plus the text shown when
    /// the message was saved. Never written to remote accounts.
    pub saved: Vec<crate::saved::SavedMessage>,
    /// Local display masks, never sent to the bridge.
    pub hidden_messages: Vec<crate::hidden_messages::HiddenMessage>,
    /// Never-sent messages the user discarded. The bridge keeps its failed
    /// copy and lists it again; while it is still failed it stays out.
    pub discarded_unsent: Vec<crate::hidden_messages::HiddenMessage>,
    pub incognito: bool,
    /// Show action results and failures above the chat list. Off by default:
    /// failures stay in the log, out of the interface.
    pub debug_mode: bool,
    pub compact_list: bool,
    pub show_previews: bool,
    pub show_unread_counts: bool,
    /// Four-way queue badges count chats, independently of unread message badges.
    pub show_queue_counts: bool,
    pub show_network_labels: bool,
    pub notify_focused_chat: bool,
    pub notify_group_messages: bool,
    pub local_ai_endpoint: String,
    pub local_ai_model: String,
    pub local_ai_language: String,
    pub local_ai_allow_lan: bool,
    pub accounts: std::collections::HashMap<String, BeeperAccountPreferences>,
}
impl Default for BeeperPreferences {
    fn default() -> Self {
        Self {
            people: Vec::new(),
            forwarded_messages: Vec::new(),
            dismissed_links: Vec::new(),
            chat_names: std::collections::HashMap::new(),
            chat_other_names: std::collections::HashMap::new(),
            reply_later: Vec::new(),
            read_later: Vec::new(),
            category_overrides: Vec::new(),
            saved: Vec::new(),
            hidden_messages: Vec::new(),
            discarded_unsent: Vec::new(),
            incognito: false,
            debug_mode: false,
            compact_list: false,
            show_previews: true,
            show_unread_counts: true,
            show_queue_counts: true,
            show_network_labels: true,
            notify_focused_chat: false,
            notify_group_messages: true,
            local_ai_endpoint: "http://127.0.0.1:8080".into(),
            local_ai_model: String::new(),
            local_ai_language: "Finnish".into(),
            local_ai_allow_lan: false,
            accounts: Default::default(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BeeperAccountPreferences {
    pub inbox: BeeperInbox,
    pub notifications: bool,
    pub previews: bool,
    pub sound: Option<NotificationSound>,
    /// Chat background override under light palettes; None follows the global pick.
    pub background: Option<WallpaperColor>,
    /// Chat background override under dark palettes; None follows the global pick.
    pub dark_background: Option<WallpaperColor>,
    /// Conversation theme override; None follows the global theme. Applies to
    /// the open conversation only, never to the window chrome.
    pub theme: Option<ThemeChoice>,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BeeperInbox {
    #[default]
    All,
    Unread,
    None,
}
impl Default for BeeperAccountPreferences {
    fn default() -> Self {
        Self {
            inbox: BeeperInbox::All,
            notifications: true,
            previews: true,
            sound: None,
            background: None,
            dark_background: None,
            theme: None,
        }
    }
}
impl BeeperPreferences {
    pub fn account(&self, id: Option<&str>) -> BeeperAccountPreferences {
        id.and_then(|id| self.accounts.get(id))
            .cloned()
            .unwrap_or_default()
    }
}

fn default_scheduler_url() -> String {
    "http://127.0.0.1:23376".into()
}

#[cfg(test)]
mod media_tool_preferences_tests {
    #[test]
    fn selected_media_path_and_onboarding_round_trip() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("settings.json");
        let settings = super::Settings {
            ffmpeg_path: Some(root.path().join("my-ffmpeg")),
            media_tools_onboarding_done: true,
            ..Default::default()
        };
        settings.save(&path).unwrap();
        let loaded = super::Settings::load(&path);
        assert_eq!(loaded.ffmpeg_path, settings.ffmpeg_path);
        assert!(loaded.media_tools_onboarding_done);
        let mut value = serde_json::to_value(super::Settings::default()).unwrap();
        value.as_object_mut().unwrap().remove("ffmpeg_path");
        value
            .as_object_mut()
            .unwrap()
            .remove("media_tools_onboarding_done");
        let old: super::Settings = serde_json::from_value(value).unwrap();
        assert!(old.ffmpeg_path.is_none());
    }

    #[test]
    fn the_composer_hint_flag_defaults_off_and_round_trips() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("settings.json");
        assert!(!super::Settings::default().composer_hint_done);
        let settings = super::Settings {
            composer_hint_done: true,
            ..Default::default()
        };
        settings.save(&path).unwrap();
        assert!(super::Settings::load(&path).composer_hint_done);
        // A file from before the flag existed: the hint still shows.
        let mut value = serde_json::to_value(super::Settings::default()).unwrap();
        value.as_object_mut().unwrap().remove("composer_hint_done");
        let old: super::Settings = serde_json::from_value(value).unwrap();
        assert!(!old.composer_hint_done);
    }

    #[test]
    fn debug_mode_defaults_off_and_round_trips() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("settings.json");
        let mut settings = super::Settings::default();
        assert!(!settings.beeper.debug_mode);
        settings.beeper.debug_mode = true;
        settings.save(&path).unwrap();
        assert!(super::Settings::load(&path).beeper.debug_mode);
        let mut value = serde_json::to_value(super::Settings::default()).unwrap();
        value
            .as_object_mut()
            .unwrap()
            .get_mut("beeper")
            .unwrap()
            .as_object_mut()
            .unwrap()
            .remove("debug_mode");
        let old: super::Settings = serde_json::from_value(value).unwrap();
        assert!(
            !old.beeper.debug_mode,
            "older settings files without the field read as off"
        );
    }
}
