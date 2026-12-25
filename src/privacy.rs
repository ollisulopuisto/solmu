//! WhatsApp account privacy: last seen, online, profile photo, About, groups,
//! read receipts, and calls. The values live on the phone, not in
//! `settings.json`.

use std::borrow::Cow;

use crate::i18n::{Locale, gettext, pgettext};

/// Account privacy category shown in Settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PrivacyKind {
    LastSeen,
    Online,
    Profile,
    About,
    GroupAdd,
    ReadReceipts,
    CallAdd,
}

impl PrivacyKind {
    /// Every category, in the phone's order.
    pub const ALL: [Self; 7] = [
        Self::LastSeen,
        Self::Online,
        Self::Profile,
        Self::About,
        Self::GroupAdd,
        Self::ReadReceipts,
        Self::CallAdd,
    ];

    pub fn label(self, locale: Locale) -> Cow<'static, str> {
        match self {
            Self::LastSeen => pgettext(locale, "privacy", "Last seen"),
            Self::Online => pgettext(locale, "privacy", "Online"),
            Self::Profile => pgettext(locale, "privacy", "Profile photo"),
            Self::About => pgettext(locale, "privacy", "About"),
            Self::GroupAdd => pgettext(locale, "privacy", "Groups"),
            Self::ReadReceipts => pgettext(locale, "privacy", "Read receipts"),
            Self::CallAdd => pgettext(locale, "privacy", "Calls"),
        }
    }

    pub fn hint(self, locale: Locale) -> Cow<'static, str> {
        match self {
            // The label and the choices say the rest.
            Self::LastSeen | Self::Online | Self::Profile | Self::About | Self::CallAdd => {
                Cow::Borrowed("")
            }
            Self::GroupAdd => gettext(locale, "Who can add you to groups."),
            Self::ReadReceipts => {
                gettext(locale, "For your whole account. Groups always send them.")
            }
        }
    }
}

/// One account privacy value. Not every value is valid for every category.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PrivacyChoice {
    Everyone,
    Contacts,
    /// My contacts except a list the phone edits.
    Except,
    Nobody,
    SameAsLastSeen,
    /// Calls: only known callers ring.
    Known,
}

impl PrivacyChoice {
    pub fn label(self, locale: Locale) -> Cow<'static, str> {
        match self {
            Self::Everyone => pgettext(locale, "privacy", "Everyone"),
            Self::Contacts => pgettext(locale, "privacy", "My contacts"),
            Self::Except => pgettext(locale, "privacy", "My contacts except…"),
            Self::Nobody => pgettext(locale, "privacy", "Nobody"),
            Self::SameAsLastSeen => pgettext(locale, "privacy", "Same as last seen"),
            Self::Known => pgettext(locale, "privacy", "Silence unknown callers"),
        }
    }
}
