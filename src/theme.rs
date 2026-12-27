//! Colors, typography, icons, and base widgets.
//!
//! The UI uses Inter's font weights and Lucide icons. [`Palette`] holds all
//! light and dark theme colors.

use egui::{Color32, CornerRadius, Response, Sense, Stroke, Vec2};

/// A local JSON palette, known by its filename in the themes directory.
pub type CustomTheme = fastframe_theme::CustomTheme<Palette>;

/// The palettes Settings offers: local files, the shared presets, and on
/// Linux the live Omarchy palette.
pub type Catalog = fastframe_theme::Catalog<Palette>;

/// What a normal launch adds to the catalogue. Demos and tests leave it out
/// and stay isolated from the desktop and its files.
pub const DESKTOP_THEMES: fastframe_theme::DesktopThemes = fastframe_theme::DesktopThemes {
    slug: "solmu",
    omarchy_template: include_str!("../contrib/omarchy/zapfast.json.tpl"),
    // Every template Solmu shipped before, so an untouched copy installed
    // by an older release is replaced with the current one.
    omarchy_previous_templates: &[include_str!(
        "../contrib/omarchy/previous/zapfast-1.json.tpl"
    )],
    presets: true,
};

/// The shared palettes, as Solmu reads them.
pub fn presets() -> impl Iterator<Item = CustomTheme> {
    fastframe_theme::presets::themes::<Palette>()
}

/// What the theme setting says under it while the catalogue loads or when
/// something went wrong.
pub fn theme_status(status: fastframe_theme::Status) -> &'static str {
    use fastframe_theme::{Problem, Status};
    match status {
        Status::Loading => "Loading local themes…",
        Status::SelectedUnavailable => {
            "The selected theme is unavailable. Keeping the last usable appearance. See the log for details."
        }
        Status::Problem(Problem::Unreadable) => {
            "The themes folder could not be read. See the log for details."
        }
        Status::Problem(Problem::TooManyEntries) => {
            "The themes folder has more than 512 entries. Keep fewer files there to list the custom palettes."
        }
        Status::Problem(Problem::TooManyThemes) => {
            "Only 128 custom palettes can be listed. Keep fewer JSON files in the themes folder to see the rest."
        }
        Status::Problem(Problem::OmarchyUnreadable) => {
            "The Omarchy palette could not be loaded. Keeping the last usable appearance. See the log for details."
        }
        Status::Problem(Problem::LoaderFailed | _) => {
            "Custom themes could not be loaded. Run solmu reload-themes to try again."
        }
    }
}

/// The voice and audio player's colours inside a message bubble, from
/// [`Palette::player_on`].
#[derive(Clone, Copy, Debug)]
pub struct PlayerColours {
    /// The play disc, played bars, seek knob, unheard dot and the active
    /// speed chip: the accent, nudged to 3:1 against the bubble.
    pub player: Color32,
    /// Icons and labels drawn on `player`, at 4.5:1 against it.
    pub on_player: Color32,
    /// The unplayed bars and the resting speed chip: the bubble washed
    /// toward `player`, with a visible edge (1.35:1) against the bubble.
    pub quiet: Color32,
    /// The resting speed chip's label, at 4.5:1 against `quiet`.
    pub on_quiet: Color32,
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Palette {
    pub dark: bool,
    pub window: Color32,
    pub panel: Color32,
    pub surface: Color32,
    pub surface_hover: Color32,
    pub surface_active: Color32,
    pub outline: Color32,
    pub text: Color32,
    pub secondary: Color32,
    pub dim: Color32,
    pub accent: Color32,
    pub accent_hover: Color32,
    pub on_accent: Color32,
    pub danger: Color32,
    pub warning: Color32,
    pub overlay: Color32,
    pub shadow: Color32,
    /// Conversation background behind message bubbles.
    pub chat: Color32,
    /// Incoming message bubble.
    pub bubble_in: Color32,
    /// Outgoing message bubble.
    pub bubble_out: Color32,
    pub link: Color32,
    /// Read-receipt blue.
    pub read: Color32,
    /// How message bubbles are shaped. Neither palette files nor the copy
    /// of a palette cached in settings can set it, so custom themes keep
    /// WhatsApp's: only the built-in Messages palettes choose another.
    #[serde(skip)]
    pub bubbles: BubbleStyle,
    /// The system asks for reduced transparency: nothing in the window is
    /// see-through or blurs what is under it. Never saved, as it is the
    /// system's choice.
    #[serde(skip)]
    pub solid: bool,
}

/// The shape of message bubbles.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BubbleStyle {
    /// Softly rounded, lifted by a shadow, with a tail at the top of a run.
    #[default]
    WhatsApp,
    /// As macOS Messages draws them: rounder, flat, with a curled tail under
    /// the last message of a run.
    Messages,
}

impl Palette {
    pub fn dark() -> Self {
        Self {
            dark: true,
            window: Color32::from_rgb(0x0b, 0x14, 0x1a),
            panel: Color32::from_rgb(0x11, 0x1b, 0x21),
            surface: Color32::from_rgb(0x20, 0x2c, 0x33),
            surface_hover: Color32::from_rgb(0x2a, 0x39, 0x42),
            surface_active: Color32::from_rgb(0x35, 0x44, 0x4d),
            outline: Color32::from_rgb(0x22, 0x2d, 0x34),
            text: Color32::from_rgb(0xe9, 0xed, 0xef),
            // Secondary and dim text reach WCAG AA (4.5:1) on the window,
            // panel, surface, and menu colours.
            secondary: Color32::from_rgb(0x97, 0xa5, 0xae),
            dim: Color32::from_rgb(0x8a, 0x98, 0x9f),
            accent: Color32::from_rgb(0x00, 0xa8, 0x84),
            accent_hover: Color32::from_rgb(0x06, 0xcf, 0x9c),
            on_accent: Color32::from_rgb(0x0b, 0x14, 0x1a),
            danger: Color32::from_rgb(0xf1, 0x5c, 0x6d),
            warning: Color32::from_rgb(0xff, 0xd2, 0x79),
            overlay: Color32::from_rgb(0x23, 0x31, 0x38),
            shadow: Color32::from_black_alpha(140),
            chat: Color32::from_rgb(0x0b, 0x14, 0x1a),
            bubble_in: Color32::from_rgb(0x20, 0x2c, 0x33),
            bubble_out: Color32::from_rgb(0x00, 0x5c, 0x4b),
            link: Color32::from_rgb(0x53, 0xbd, 0xeb),
            read: Color32::from_rgb(0x53, 0xbd, 0xeb),
            bubbles: BubbleStyle::WhatsApp,
            solid: false,
        }
    }

    /// A dark theme in the neutral greys of macOS, with bubbles shaped and
    /// coloured as a default Mac's Messages draws them: others' in its grey,
    /// yours in iMessage blue with white text, shaded down the view. The
    /// accent is the system blue, as on the Mac.
    pub fn messages() -> Self {
        Self {
            dark: true,
            window: Color32::from_rgb(0x1e, 0x1e, 0x1e),
            panel: Color32::from_rgb(0x26, 0x26, 0x27),
            surface: Color32::from_rgb(0x32, 0x32, 0x34),
            surface_hover: Color32::from_rgb(0x3a, 0x3a, 0x3c),
            surface_active: Color32::from_rgb(0x46, 0x46, 0x49),
            outline: Color32::from_rgb(0x38, 0x38, 0x3a),
            text: Color32::from_rgb(0xf5, 0xf5, 0xf7),
            secondary: Color32::from_rgb(0xae, 0xae, 0xb2),
            dim: Color32::from_rgb(0xa4, 0xa4, 0xa9),
            // `NSColor.systemBlue` in Dark Aqua, lightening on hover to
            // Messages' own lighter blue, white on it as on the Mac.
            accent: Color32::from_rgb(0x00, 0x91, 0xff),
            accent_hover: Color32::from_rgb(0x40, 0x9c, 0xff),
            on_accent: Color32::WHITE,
            danger: Color32::from_rgb(0xff, 0x45, 0x3a),
            warning: Color32::from_rgb(0xff, 0xd6, 0x0a),
            overlay: Color32::from_rgb(0x2c, 0x2c, 0x2e),
            shadow: Color32::from_black_alpha(150),
            chat: Color32::from_rgb(0x1e, 0x1e, 0x1e),
            bubble_in: MESSAGES_GRAY_DARK,
            bubble_out: MESSAGES_BLUE_DARK[0],
            link: Color32::from_rgb(0x64, 0xd2, 0xff),
            read: Color32::from_rgb(0x64, 0xd2, 0xff),
            bubbles: BubbleStyle::Messages,
            solid: false,
        }
    }

    /// The Messages theme in macOS's light greys, with Messages' light grey
    /// and its light iMessage blue, white text on it.
    pub fn messages_light() -> Self {
        Self {
            dark: false,
            window: Color32::WHITE,
            panel: Color32::from_rgb(0xf2, 0xf2, 0xf4),
            surface: Color32::from_rgb(0xe8, 0xe8, 0xea),
            surface_hover: Color32::from_rgb(0xde, 0xde, 0xe0),
            surface_active: Color32::from_rgb(0xd1, 0xd1, 0xd6),
            outline: Color32::from_rgb(0xd8, 0xd8, 0xdc),
            text: Color32::from_rgb(0x1d, 0x1d, 0x1f),
            secondary: Color32::from_rgb(0x5e, 0x5e, 0x63),
            dim: Color32::from_rgb(0x64, 0x64, 0x69),
            // `NSColor.systemBlue` in Aqua, deepening on hover to the
            // Mac's own deeper blue, `NSColor.linkColor`.
            accent: Color32::from_rgb(0x00, 0x88, 0xff),
            accent_hover: Color32::from_rgb(0x00, 0x68, 0xda),
            on_accent: Color32::WHITE,
            danger: Color32::from_rgb(0xd7, 0x00, 0x15),
            warning: Color32::from_rgb(0xa0, 0x5a, 0x00),
            overlay: Color32::WHITE,
            shadow: Color32::from_black_alpha(LIGHT_SHADOW_ALPHA),
            chat: Color32::WHITE,
            bubble_in: MESSAGES_GRAY_LIGHT,
            bubble_out: MESSAGES_BLUE_LIGHT[0],
            link: Color32::from_rgb(0x00, 0x66, 0xcc),
            read: Color32::from_rgb(0x00, 0x66, 0xcc),
            bubbles: BubbleStyle::Messages,
            solid: false,
        }
    }

    pub fn light() -> Self {
        Self {
            dark: false,
            window: Color32::from_rgb(0xf0, 0xf2, 0xf5),
            panel: Color32::from_rgb(0xff, 0xff, 0xff),
            surface: Color32::from_rgb(0xf0, 0xf2, 0xf5),
            surface_hover: Color32::from_rgb(0xe6, 0xe9, 0xec),
            surface_active: Color32::from_rgb(0xd9, 0xdd, 0xe1),
            outline: Color32::from_rgb(0xe9, 0xed, 0xef),
            text: Color32::from_rgb(0x11, 0x1b, 0x21),
            // Secondary and dim text reach WCAG AA (4.5:1) on the window,
            // panel, surface, chat, and menu colours. The accent is the green
            // WhatsApp uses in its light theme, readable as text on white and
            // under white button labels.
            secondary: Color32::from_rgb(0x51, 0x5f, 0x67),
            dim: Color32::from_rgb(0x63, 0x6b, 0x72),
            accent: Color32::from_rgb(0x00, 0x80, 0x69),
            accent_hover: Color32::from_rgb(0x00, 0x6e, 0x5a),
            on_accent: Color32::WHITE,
            danger: Color32::from_rgb(0xea, 0x00, 0x38),
            warning: Color32::from_rgb(0xa0, 0x6b, 0x00),
            overlay: Color32::from_rgb(0xff, 0xff, 0xff),
            shadow: Color32::from_black_alpha(LIGHT_SHADOW_ALPHA),
            chat: Color32::from_rgb(0xef, 0xea, 0xe2),
            bubble_in: Color32::from_rgb(0xff, 0xff, 0xff),
            bubble_out: Color32::from_rgb(0xd9, 0xfd, 0xd3),
            link: Color32::from_rgb(0x02, 0x7e, 0xb5),
            // The lighter blue vanished on the green outgoing bubble.
            read: Color32::from_rgb(0x02, 0x7e, 0xb5),
            bubbles: BubbleStyle::WhatsApp,
            solid: false,
        }
    }

    /// The two ends of the gradient your own bubbles run through in the
    /// Messages style, top of the view to bottom: ChatKit draws them with a
    /// dynamic gradient (`CKUIBehavior.shouldUseDynamicGradient`, on for the
    /// Mac). [`Palette::bubble_out`] is the top, the lighter end, against
    /// which the text on the bubble is checked. `None` elsewhere.
    pub fn bubble_out_gradient(&self) -> Option<(Color32, Color32)> {
        (self.bubbles == BubbleStyle::Messages).then(|| {
            let [_, bottom] = if self.dark {
                MESSAGES_BLUE_DARK
            } else {
                MESSAGES_BLUE_LIGHT
            };
            (self.bubble_out, bottom)
        })
    }

    /// The palette of a conversation whose account has `choice` for its theme,
    /// in a window that has this one.
    pub fn themed(self, choice: Option<crate::settings::ThemeChoice>) -> Self {
        use crate::settings::ThemeChoice;
        let palette = match choice {
            None | Some(ThemeChoice::System) => self,
            Some(ThemeChoice::Light) => Self::light(),
            Some(ThemeChoice::Dark) => Self::dark(),
            // Messages keeps the window's dark sense so the greys never clash.
            Some(ThemeChoice::Messages) if self.dark => Self::messages(),
            Some(ThemeChoice::Messages) => Self::messages_light(),
        };
        Self {
            solid: self.solid,
            ..palette
        }
    }

    /// Whether this is the Messages theme's glass: a frosted header, glass
    /// pills and tints, on every platform. Whether the desktop also shows
    /// through the window is [`crate::backdrop::active`].
    pub fn vibrant(&self) -> bool {
        self.bubbles == BubbleStyle::Messages
    }

    /// The chat list's background. Over a window's material it only darkens
    /// it a little; without one, it is the panel's own colour.
    pub fn sidebar(&self) -> Color32 {
        if self.vibrant() && crate::backdrop::active() {
            self.panel.gamma_multiply(SIDEBAR_TINT)
        } else {
            self.panel
        }
    }

    /// The navigation rail's background: the chat list's, one shade darker,
    /// so the two read as separate columns without a line between them. A
    /// translucent sidebar darkens the same way, with a little more of it
    /// opaque.
    pub fn rail(&self) -> Color32 {
        let sidebar = self.sidebar();
        let shade = if self.dark {
            DARK_RAIL_SHADE
        } else {
            RAIL_SHADE
        };
        let keep = 1.0 - shade;
        let channel = |value: u8| (f32::from(value) * keep).round() as u8;
        Color32::from_rgba_premultiplied(
            channel(sidebar.r()),
            channel(sidebar.g()),
            channel(sidebar.b()),
            (f32::from(sidebar.a()) + (255.0 - f32::from(sidebar.a())) * shade).round() as u8,
        )
    }

    /// `color` at `opacity`, or all of it where the system asks for reduced
    /// transparency.
    pub fn see_through(&self, color: Color32, opacity: f32) -> Color32 {
        if self.solid {
            color
        } else {
            color.gamma_multiply(opacity)
        }
    }

    /// The conversation's background on a vibrant theme: mostly `color`,
    /// with a little of the material behind the window showing through.
    pub fn vibrant_chat(&self, color: Color32) -> Color32 {
        self.see_through(color, CHAT_TINT)
    }

    /// The veil of a vibrant header over the frosted messages under it, a
    /// light one: its name and buttons sit on pills of their own.
    pub fn vibrant_header(&self, color: Color32) -> Color32 {
        // A light veil over dark content reads as fog where a dark one
        // reads as shade, so the light palette's is thinner.
        let opacity = if self.dark {
            HEADER_TINT
        } else {
            LIGHT_HEADER_TINT
        };
        self.see_through(color, opacity)
    }

    /// A glass pill under a vibrant header's name or buttons: much more of
    /// `color` than the veil, so text on it reads over any picture.
    pub fn vibrant_pill(&self, color: Color32) -> Color32 {
        // White glass reads as an opaque box well before dark glass does.
        let opacity = if self.dark {
            PILL_TINT
        } else {
            LIGHT_PILL_TINT
        };
        self.see_through(color, opacity)
    }

    /// A see-through tint of the text colour, for surfaces over a vibrant
    /// window's material: white in a dark palette and black in a light one,
    /// `strength` of the way to opaque, so the blur shows through.
    pub fn tint(&self, strength: f32) -> Color32 {
        let [r, g, b, _] = self.text.to_srgba_unmultiplied();
        Color32::from_rgba_unmultiplied(r, g, b, (strength * 255.0).round() as u8)
    }

    /// Glass: what floats over a vibrant conversation, such as the header's
    /// pills, the composer and the day chips.
    pub fn glass(&self) -> Color32 {
        self.vibrant_pill(self.chat)
    }

    /// The faint edge around glass.
    pub fn glass_edge(&self) -> Stroke {
        Stroke::new(1.0, self.text.gamma_multiply(0.08))
    }

    /// The palette for a message bubble's contents. Secondary and dim text,
    /// and the read ticks, move toward the text colour just far enough to
    /// stay readable on the bubble: a grey that reads on the panel can vanish
    /// on the outgoing bubble. Works for custom themes as well.
    pub fn on_bubble(&self, own: bool) -> Self {
        let fill = if own { self.bubble_out } else { self.bubble_in };
        // Buttons and icons inside a bubble tint it with the accent, which in
        // Messages is the bubble's own blue: draw them white on your own.
        let own_messages = own && self.bubbles == BubbleStyle::Messages;
        // Light Messages draws your own bubble saturated, with white on it.
        if own_messages && !self.dark {
            let soft = Color32::WHITE.lerp_to_gamma(fill, 0.2);
            return Self {
                text: Color32::WHITE,
                secondary: readable_on(fill, soft, Color32::WHITE, 4.5),
                dim: readable_on(fill, soft, Color32::WHITE, 4.5),
                link: Color32::WHITE,
                read: Color32::WHITE,
                // Cards inside the bubble wash it with the window colour,
                // and buttons tint it with the accent: darker blue and white
                // keep both visible under white text.
                window: fill.lerp_to_gamma(Color32::BLACK, 0.55),
                accent: Color32::WHITE,
                accent_hover: Color32::WHITE,
                on_accent: fill,
                ..*self
            };
        }
        let (accent, on_accent) = if own_messages {
            (Color32::WHITE, fill)
        } else {
            (self.accent, self.on_accent)
        };
        Self {
            secondary: readable_on(fill, self.secondary, self.text, 4.5),
            dim: readable_on(fill, self.dim, self.text, 4.5),
            // Icons need 3:1 (WCAG 1.4.11).
            read: readable_on(fill, self.read, self.text, 3.0),
            accent,
            accent_hover: if own_messages {
                accent
            } else {
                self.accent_hover
            },
            on_accent,
            // The palette's cyan all but vanishes on the blue; white, as in
            // the light palette and in Messages, stands out.
            link: if own_messages {
                Color32::WHITE
            } else {
                self.link
            },
            ..*self
        }
    }

    /// A mentioned name on a bubble: the accent, moved toward the text
    /// colour as far as reading it takes.
    pub fn mention_on(&self, own: bool) -> Color32 {
        let fill = if own { self.bubble_out } else { self.bubble_in };
        readable_on(fill, self.accent, self.text, 4.5)
    }

    /// The media player's colours on a bubble of `fill`. Call this on the
    /// bubble's own palette (`on_bubble`), so custom themes steer it.
    ///
    /// The accent is not always readable on a bubble: the green sits badly
    /// on your own green bubble. The player colour is the accent nudged
    /// toward the pole that contrasts the fill until icons reach 3:1 (WCAG
    /// 1.4.11); what draws on it reaches 4.5:1. The quiet track is the
    /// bubble washed 30% toward the player colour, nudged further when the
    /// edge against the bubble falls under 1.35:1, with a label that
    /// reaches 4.5:1 on it.
    pub fn player_on(&self, fill: Color32) -> PlayerColours {
        let pole = |on: Color32| {
            if contrast(Color32::WHITE, on) >= contrast(Color32::BLACK, on) {
                Color32::WHITE
            } else {
                Color32::BLACK
            }
        };
        let player = readable_on(fill, self.accent, pole(fill), 3.0);
        let on_player = readable_on(player, self.on_accent, pole(player), 4.5);
        let quiet = readable_on(fill, blend(fill, player, 0.3), player, 1.35);
        let on_quiet = readable_on(quiet, self.secondary, pole(quiet), 4.5);
        PlayerColours {
            player,
            on_player,
            quiet,
            on_quiet,
        }
    }

    /// The hairline under a message bubble or a date chip: one point down
    /// with a two-point blur, in the palette's lift colour, so custom
    /// themes steer it. Enough to part a bubble from the wallpaper, not to
    /// make it an object: the chat is flat, as Messages draws it, and lift
    /// is left to the surfaces that float over it ([`Palette::raised_shadow`]).
    pub fn bubble_shadow(&self) -> egui::epaint::Shadow {
        egui::epaint::Shadow {
            offset: [0, 1],
            blur: 2,
            spread: 0,
            color: self.lift_shadow(),
        }
    }

    /// The soft shadow that lifts the composer, the strips above it and
    /// its attachment tiles off the chat: two points down with a short
    /// blur, a little denser than the palette's own shadow colour. A shadow
    /// alone barely darkens a dark chat; [`Palette::raised_edge`] lights
    /// the top as well.
    pub fn raised_shadow(&self) -> egui::epaint::Shadow {
        egui::epaint::Shadow {
            offset: [0, 2],
            blur: 6,
            spread: 0,
            color: denser(self.lift_shadow(), SHADOW_DENSITY),
        }
    }

    /// The shadow under a surface that floats over the window for a moment:
    /// menus, toasts, the emoji picker, and egui's own popups.
    pub fn float_shadow(&self) -> egui::epaint::Shadow {
        egui::epaint::Shadow {
            offset: [0, 6],
            blur: 20,
            spread: 0,
            color: self.shadow,
        }
    }

    /// The deeper shadow under a modal surface that holds the window until
    /// it closes: dialogs, the update dialog, and the image preview.
    pub fn modal_shadow(&self) -> egui::epaint::Shadow {
        egui::epaint::Shadow {
            offset: [0, 12],
            blur: 40,
            spread: 0,
            color: self.shadow,
        }
    }

    /// The palette's shadow colour, no heavier than the light theme's: a
    /// dark palette's own shadow is meant for popups and menus, and under
    /// every bubble it weighed on an otherwise flat theme.
    pub fn lift_shadow(&self) -> Color32 {
        let [r, g, b, a] = self.shadow.to_srgba_unmultiplied();
        Color32::from_rgba_unmultiplied(r, g, b, a.min(LIGHT_SHADOW_ALPHA))
    }

    /// The label colour on the `danger` fill a destructive button takes on
    /// hover and press. White where it reaches WCAG AA, as on most themes'
    /// deep reds; otherwise the theme's own dark (the window of a dark
    /// theme, the text of a light one) or, failing both, black, which
    /// reaches AA on any colour white does not.
    pub fn on_danger(&self) -> Color32 {
        let ink = if self.dark { self.window } else { self.text };
        [Color32::WHITE, ink, Color32::BLACK]
            .into_iter()
            .find(|label| contrast(*label, self.danger) >= 4.5)
            .unwrap_or(Color32::BLACK)
    }

    /// The faint light along the top edge of a raised surface of colour
    /// `fill`. In a dark theme the fill moves a little toward the text
    /// colour, so it follows every dark palette, mid-dark ones included; in
    /// a light one, where the text is dark, it moves toward white instead,
    /// which shows on tinted surfaces and vanishes on white ones.
    pub fn raised_edge(&self, fill: Color32) -> Color32 {
        if self.dark {
            fill.lerp_to_gamma(self.text, DARK_EDGE_TINT)
        } else {
            fill.lerp_to_gamma(Color32::WHITE, LIGHT_EDGE_TINT)
        }
    }

    /// The fill of the message composer and the strips joined to it. In a
    /// dark theme it is one step lighter than an incoming bubble, moved
    /// toward the text colour as [`Palette::raised_edge`] is, so the field
    /// stands out from the bubbles and its raised edge and shadow show on a
    /// near-black chat. A light theme keeps the incoming bubble's colour,
    /// which its shadow already lifts off the tinted chat.
    /// The keyboard focus ring's colour: the accent, nudged toward the text
    /// until it keeps [`FOCUS_RING_CONTRAST`] against everything an outside
    /// ring can lie on ([`Palette::focus_grounds`]). Only the Messages light
    /// palette moves: its blue is 2.9:1 on its surface.
    pub fn focus_ring(&self) -> Color32 {
        let grounds = self.focus_grounds();
        let mut step = 0.0_f32;
        loop {
            let candidate = blend(self.accent, self.text, step);
            if step >= 1.0
                || grounds
                    .iter()
                    .all(|ground| contrast(candidate, *ground) >= FOCUS_RING_CONTRAST)
            {
                return candidate;
            }
            step = (step + 0.05).min(1.0);
        }
    }

    /// What an outside focus ring can lie on: panels, banners and headers,
    /// the window, cards and fields, menus and toasts, the chat, the
    /// composer, and the Messages theme's glass (its see-through chat,
    /// pills and header veil, here over an opaque window).
    pub fn focus_grounds(&self) -> Vec<Color32> {
        let mut grounds = vec![
            self.panel,
            self.window,
            self.surface,
            self.overlay,
            self.chat,
            self.composer_fill(),
        ];
        if self.vibrant() {
            let chat = over(self.vibrant_chat(self.chat), self.window);
            grounds.push(chat);
            grounds.push(over(self.glass(), chat));
            grounds.push(over(self.vibrant_header(self.chat), chat));
        }
        grounds
    }

    /// The green of a chat put away in the archive.
    pub fn archived(&self) -> Color32 {
        if self.dark {
            Color32::from_rgb(0x3f, 0xb9, 0x50)
        } else {
            Color32::from_rgb(0x1f, 0x8a, 0x3b)
        }
    }

    /// The colour a [`highlight_card`](crate::ui::widgets::highlight_card)
    /// of `color` shows over the chat list: `color` itself, or in the
    /// Messages theme its see-through tint over the list (over an opaque
    /// window; over the desktop it depends on what is behind).
    pub fn card_shown(&self, color: Color32) -> Color32 {
        if !self.vibrant() || (color != self.surface_active && color != self.surface_hover) {
            return color;
        }
        let strength = if color == self.surface_active {
            TINT_SELECTED
        } else {
            TINT_HOVER
        };
        over(self.tint(strength), self.panel)
    }

    pub fn composer_fill(&self) -> Color32 {
        if self.dark {
            self.bubble_in.lerp_to_gamma(self.text, DARK_COMPOSER_LIFT)
        } else {
            self.bubble_in
        }
    }

    /// Group-sender color derived from the avatar hue: lighter in a dark
    /// theme, or darker in a light one, only as far as the name needs to
    /// read on a received bubble. The hue stays the sender's.
    pub fn sender(&self, hue: f32) -> Color32 {
        let (saturation, mut lightness, step) = if self.dark {
            (0.6, 0.68, 0.02)
        } else {
            (0.65, 0.38, -0.02)
        };
        loop {
            let color = hsl(hue, saturation, lightness);
            if contrast(color, self.bubble_in) >= 4.5 || !(0.2..=0.9).contains(&lightness) {
                return color;
            }
            lightness += step;
        }
    }

    /// Avatar background derived from the chat hue.
    pub fn avatar(&self, hue: f32) -> Color32 {
        let (saturation, lightness) = if self.dark {
            (0.38, 0.42)
        } else {
            (0.45, 0.62)
        };
        hsl(hue, saturation, lightness)
    }
}

impl fastframe_theme::Palette for Palette {
    fn base(base: fastframe_theme::Base) -> Self {
        match base {
            fastframe_theme::Base::Dark => Self::dark(),
            fastframe_theme::Base::Light => Self::light(),
        }
    }

    fn set(&mut self, name: &str, color: Color32) -> bool {
        match name {
            "window" => self.window = color,
            "panel" => self.panel = color,
            "surface" => self.surface = color,
            "surface_hover" => self.surface_hover = color,
            "surface_active" => self.surface_active = color,
            "outline" => self.outline = color,
            "text" => self.text = color,
            "secondary" => self.secondary = color,
            "dim" => self.dim = color,
            "accent" => self.accent = color,
            "accent_hover" => self.accent_hover = color,
            "on_accent" => self.on_accent = color,
            "danger" => self.danger = color,
            "warning" => self.warning = color,
            "overlay" => self.overlay = color,
            "shadow" => self.shadow = color,
            "chat" => self.chat = color,
            "bubble_in" => self.bubble_in = color,
            "bubble_out" => self.bubble_out = color,
            "link" => self.link = color,
            "read" => self.read = color,
            _ => return false,
        }
        true
    }

    /// Spotifast palettes share the sixteen interface colours. Derive the
    /// chat-only colours when importing one, while keeping explicit Solmu
    /// overrides.
    fn derive(&mut self, given: &std::collections::BTreeSet<&str>) {
        if given.contains("window") && !given.contains("chat") {
            self.chat = self.window;
        }
        // Bubbles stand a little further from the chat than the interface's
        // surfaces do, keeping text on them at 4.5:1 in every shared palette.
        if given.contains("surface") && !given.contains("bubble_in") {
            self.bubble_in = self.surface.lerp_to_gamma(self.text, 0.05);
        }
        if given.contains("accent") {
            if !given.contains("bubble_out") {
                self.bubble_out = self.surface.lerp_to_gamma(self.accent, 0.24);
            }
            if !given.contains("link") {
                self.link = self.accent;
            }
            if !given.contains("read") {
                self.read = self.accent;
            }
        }
        if given.contains("panel") && !given.contains("overlay") {
            self.overlay = self.panel;
        }
    }
}

/// How strong the tint of a field over a vibrant window is, and of a row
/// under the pointer and a selected one.
pub const TINT_FIELD: f32 = 0.08;
pub const TINT_HOVER: f32 = 0.06;
pub const TINT_SELECTED: f32 = 0.12;
// Messages' balloon colours, as ChatKit's asset catalogue defines them
// (`/System/iOSSupport/System/Library/PrivateFrameworks/ChatKit.framework/
// Resources/Assets.car`, macOS 27 build 26A428, `assetutil --info`) and
// `CKUITheme` resolves them for light and dark. Others' balloons are
// `gray_balloonColors`, flat. Your own are iMessage blue, `blue_balloonColors`
// (`CKBlueBalloonColor0` to `CKBlueBalloonColor1`) in their default
// appearances, as a Mac with default settings draws them. White text on
// them is Apple's choice and falls short of WCAG AA (about 1.9:1 at the
// light top, 3.3:1 at the dark bottom); see `own_messages_bubbles_follow_apple`.
/// Messages' grey for others' balloons in the light appearance.
pub const MESSAGES_GRAY_LIGHT: Color32 = Color32::from_rgb(0xe9, 0xe9, 0xeb);
/// Messages' grey for others' balloons in the dark appearance.
pub const MESSAGES_GRAY_DARK: Color32 = Color32::from_rgb(0x3b, 0x3b, 0x3d);
/// iMessage blue, top and bottom, in the light appearance.
pub const MESSAGES_BLUE_LIGHT: [Color32; 2] = [
    Color32::from_rgb(0x5a, 0xc8, 0xfa),
    Color32::from_rgb(0x00, 0x88, 0xff),
];
/// iMessage blue, top and bottom, in the dark appearance.
pub const MESSAGES_BLUE_DARK: [Color32; 2] = [
    Color32::from_rgb(0x40, 0x9c, 0xff),
    Color32::from_rgb(0x00, 0x91, 0xff),
];

/// How opaque a vibrant theme's header is over the messages under it.
const HEADER_TINT: f32 = 0.3;
/// The same in a light palette, where a veil over dark content reads as fog.
const LIGHT_HEADER_TINT: f32 = 0.2;
/// How opaque the glass pills under a vibrant header's name and buttons are.
const PILL_TINT: f32 = 0.72;
/// The same in a light palette.
const LIGHT_PILL_TINT: f32 = 0.5;
/// How opaque a vibrant theme's conversation background is.
const CHAT_TINT: f32 = 0.82;
/// How much of the panel colour tints a vibrant sidebar.
const SIDEBAR_TINT: f32 = 0.35;
/// How much black the rail lays over the chat list's colour in a light
/// palette.
const RAIL_SHADE: f32 = 0.05;
/// The same in a dark palette, whose panel is already near black.
const DARK_RAIL_SHADE: f32 = 0.22;
/// How much denser than the palette's shadow colour a raised surface's
/// shadow is.
const SHADOW_DENSITY: f32 = 1.04;
/// How far a dark theme's raised edge moves from the surface toward the text.
const DARK_EDGE_TINT: f32 = 0.128;
/// How far a dark theme's composer moves from the incoming bubble toward
/// the text: one step, about the hover surface's distance from a bubble.
const DARK_COMPOSER_LIFT: f32 = 0.07;
/// The light palette's shadow opacity, the most a raised surface casts.
const LIGHT_SHADOW_ALPHA: u8 = 50;
/// How far a light theme's raised edge moves from the surface toward white.
const LIGHT_EDGE_TINT: f32 = 0.48;
/// How thick the raised edge is, in points.
pub const RAISED_EDGE: f32 = 1.0;

/// `color` with its opacity scaled by `factor`, up to opaque.
fn denser(color: Color32, factor: f32) -> Color32 {
    let [r, g, b, a] = color.to_srgba_unmultiplied();
    let alpha = (f32::from(a) * factor).round().clamp(0.0, 255.0) as u8;
    Color32::from_rgba_unmultiplied(r, g, b, alpha)
}

fn hsl(hue: f32, saturation: f32, lightness: f32) -> Color32 {
    let chroma = (1.0 - (2.0 * lightness - 1.0).abs()) * saturation;
    let sector = hue / 60.0;
    let x = chroma * (1.0 - (sector % 2.0 - 1.0).abs());
    let (r, g, b) = match sector as u32 {
        0 => (chroma, x, 0.0),
        1 => (x, chroma, 0.0),
        2 => (0.0, chroma, x),
        3 => (0.0, x, chroma),
        4 => (x, 0.0, chroma),
        _ => (chroma, 0.0, x),
    };
    let m = lightness - chroma / 2.0;
    let channel = |value: f32| ((value + m) * 255.0).round().clamp(0.0, 255.0) as u8;
    Color32::from_rgb(channel(r), channel(g), channel(b))
}

pub const RADIUS: u8 = 8;
pub const RADIUS_SMALL: u8 = 4;
/// The keyboard focus ring's width.
pub const FOCUS_STROKE_WIDTH: f32 = 2.0;
/// The gap between a focused control's edge and its focus ring.
pub const FOCUS_RING_OFFSET: f32 = 2.0;
/// How far past a control's edge its focus ring reaches.
pub const FOCUS_RING_REACH: f32 = FOCUS_RING_OFFSET + FOCUS_STROKE_WIDTH;
/// The contrast a focus ring keeps against what it lies on (WCAG 1.4.11).
pub const FOCUS_RING_CONTRAST: f32 = 3.0;
pub const ROW_HEIGHT: f32 = 68.0;
pub const TOP_BAR_HEIGHT: f32 = 60.0;

pub fn regular(size: f32) -> egui::FontId {
    fastframe_fonts::Weight::Regular.font_id(size)
}

pub fn medium(size: f32) -> egui::FontId {
    fastframe_fonts::Weight::Medium.font_id(size)
}

pub fn semibold(size: f32) -> egui::FontId {
    fastframe_fonts::Weight::SemiBold.font_id(size)
}

pub fn bold(size: f32) -> egui::FontId {
    fastframe_fonts::Weight::Bold.font_id(size)
}

/// The face for counting timers (recording, playback positions): Inter at
/// `weight`, whose figures are all one width, so a timer does not shift as
/// it counts. San Francisco and Segoe UI draw proportional figures.
pub fn tabular(weight: fastframe_fonts::Weight, size: f32) -> egui::FontId {
    egui::FontId::new(size, tabular_family(weight))
}

fn tabular_family(weight: fastframe_fonts::Weight) -> egui::FontFamily {
    egui::FontFamily::Name(format!("solmu-tabular-{}", weight.name()).into())
}

/// Installs fonts, icons, and base style.
/// Set by the `bars` shot page: scrollbars drawn as they are while scrolling,
/// so a still capture shows where the bar sits against the content.
pub static SHOT_BARS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Applies [`SHOT_BARS`] to `ui` and its children.
pub fn shot_bars(ui: &mut egui::Ui) {
    if SHOT_BARS.load(std::sync::atomic::Ordering::Relaxed) {
        let scroll = &mut ui.style_mut().spacing.scroll;
        scroll.dormant_handle_opacity = 0.55;
        scroll.dormant_background_opacity = 0.0;
    }
}

pub fn install(ctx: &egui::Context) {
    install_fonts(ctx);
    egui_extras::install_image_loaders(ctx);
    // After egui's own, and so asked first.
    crate::picture_loader::install(ctx);
    // Served by a loader that never forgets them, so `reduce_texture_memory`
    // below cannot leave an icon drawn at two sizes without bytes.
    fastframe_icons::install::<Icon>(ctx);
    // The drawn caption buttons' fallback glyphs.
    fastframe_titlebar::install(ctx);
    // Drop the raw bytes and the decoded pixels once a texture is on the GPU.
    // egui keeps all three copies of every image otherwise, and only ever
    // evicts the textures of SVGs.
    ctx.options_mut(|options| options.reduce_texture_memory = true);
}

/// Applies the palette to egui widgets.
pub fn apply(ctx: &egui::Context, palette: &Palette) {
    let mut style = (*ctx.global_style()).clone();
    let visuals = &mut style.visuals;
    *visuals = if palette.dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    visuals.dark_mode = palette.dark;
    // Hinting, sub-pixel positions and glyph coverage as the desktop draws
    // them. On Linux coverage stays linear in both themes, as FreeType and
    // cairo draw it; egui's dark curve (2c - c²) made text heavier than GTK's.
    text_rendering().apply_to_visuals(visuals);
    visuals.panel_fill = palette.panel;
    visuals.window_fill = palette.overlay;
    visuals.extreme_bg_color = palette.surface;
    visuals.faint_bg_color = palette.surface;
    visuals.code_bg_color = palette.surface;
    visuals.override_text_color = Some(palette.text);
    visuals.weak_text_color = Some(palette.secondary);
    visuals.hyperlink_color = palette.link;
    visuals.selection.bg_fill = palette.accent.gamma_multiply(0.35);
    // Zero wide: egui edges a focused framed text field in this stroke,
    // inside the field, while `ui::focus_ring` already rings it outside.
    // Its colour still marks selected text and selected buttons' labels.
    visuals.selection.stroke = Stroke::new(0.0, palette.accent);
    visuals.window_stroke = Stroke::new(1.0, palette.outline);
    visuals.window_corner_radius = CornerRadius::same(RADIUS + 2);
    visuals.menu_corner_radius = CornerRadius::same(RADIUS);
    visuals.window_shadow = palette.modal_shadow();
    visuals.popup_shadow = palette.float_shadow();
    let corner = CornerRadius::same(RADIUS_SMALL + 2);
    for widget in [
        &mut visuals.widgets.inactive,
        &mut visuals.widgets.hovered,
        &mut visuals.widgets.active,
        &mut visuals.widgets.open,
    ] {
        widget.corner_radius = corner;
        widget.bg_stroke = Stroke::NONE;
        widget.fg_stroke = Stroke::new(1.0, palette.text);
        widget.expansion = 0.0;
    }
    visuals.widgets.noninteractive.corner_radius = corner;
    visuals.widgets.noninteractive.bg_fill = palette.panel;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, palette.outline);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, palette.text);
    visuals.widgets.inactive.bg_fill = palette.surface;
    visuals.widgets.inactive.weak_bg_fill = palette.surface;
    visuals.widgets.hovered.bg_fill = palette.surface_hover;
    visuals.widgets.hovered.weak_bg_fill = palette.surface_hover;
    visuals.widgets.active.bg_fill = palette.surface_active;
    visuals.widgets.active.weak_bg_fill = palette.surface_active;
    visuals.widgets.open.bg_fill = palette.surface_hover;
    visuals.widgets.open.weak_bg_fill = palette.surface_hover;
    visuals.text_cursor.stroke = Stroke::new(2.0, palette.accent);
    visuals.striped = false;
    visuals.slider_trailing_fill = true;
    visuals.handle_shape = egui::style::HandleShape::Circle;

    use egui::FontFamily::{Monospace, Proportional};
    use egui::{FontId, TextStyle};
    style.text_styles = [
        (TextStyle::Small, FontId::new(11.5, Proportional)),
        (TextStyle::Body, FontId::new(14.0, Proportional)),
        (TextStyle::Button, FontId::new(14.0, Proportional)),
        (TextStyle::Heading, FontId::new(22.0, Proportional)),
        (TextStyle::Monospace, FontId::new(13.0, Monospace)),
    ]
    .into();
    style.spacing.item_spacing = Vec2::new(8.0, 6.0);
    style.spacing.button_padding = Vec2::new(12.0, 6.0);
    style.spacing.interact_size = Vec2::new(40.0, 28.0);
    style.spacing.menu_margin = egui::Margin::same(6);
    style.spacing.window_margin = egui::Margin::same(16);
    style.spacing.scroll = egui::style::ScrollStyle {
        bar_width: 8.0,
        floating_width: 6.0,
        floating_allocated_width: 0.0,
        handle_min_length: 28.0,
        bar_inner_margin: 3.0,
        bar_outer_margin: 2.0,
        dormant_background_opacity: 0.0,
        dormant_handle_opacity: 0.0,
        active_background_opacity: 0.0,
        active_handle_opacity: 0.55,
        interact_handle_opacity: 0.85,
        foreground_color: true,
        ..egui::style::ScrollStyle::floating()
    };
    style.interaction.selectable_labels = false;
    style.interaction.tooltip_delay = 0.4;
    style.animation_time = ANIMATION_TIME;
    style.url_in_tooltip = false;
    ctx.set_global_style(style);
}

/// Whether [`keep_still`] holds the window still.
pub fn kept_still(ctx: &egui::Context) -> bool {
    ctx.data(|data| data.get_temp::<bool>(egui::Id::new("kept-still")))
        .unwrap_or(false)
}

/// Turns egui's own movement off while `still`, and on again afterwards:
/// menus, switches and scrolls to a place. A style someone else has stilled
/// is left alone.
pub fn keep_still(ctx: &egui::Context, still: bool) {
    let id = egui::Id::new("kept-still");
    let kept = kept_still(ctx);
    if still {
        if !kept || ctx.global_style().animation_time > 0.0 {
            ctx.all_styles_mut(|style| {
                style.animation_time = 0.0;
                style.scroll_animation = egui::style::ScrollAnimation::none();
            });
            ctx.data_mut(|data| data.insert_temp(id, true));
        }
    } else if kept {
        ctx.all_styles_mut(|style| {
            style.animation_time = ANIMATION_TIME;
            style.scroll_animation = Default::default();
        });
        ctx.data_mut(|data| data.remove::<bool>(id));
    }
}

/// How long egui's own controls take to change.
const ANIMATION_TIME: f32 = 0.12;

/// Whether the interface is drawn in the bundled Inter instead of the
/// platform's font (Settings, Appearance, Font).
static INTER: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Chooses the interface's typeface and installs it. Call it before
/// [`install`] with the saved choice, and again when the choice changes.
pub fn set_font(ctx: &egui::Context, font: crate::settings::FontChoice) {
    let inter = font == crate::settings::FontChoice::Inter;
    if INTER.swap(inter, std::sync::atomic::Ordering::AcqRel) != inter {
        install_fonts(ctx);
    }
}

/// Whether Inter is the chosen typeface.
#[cfg(test)]
pub fn inter_chosen() -> bool {
    INTER.load(std::sync::atomic::Ordering::Acquire)
}

/// The typeface the interface is asked to draw with: the setting's, and
/// always Inter in tests, so layouts do not depend on the machine.
fn primary_font() -> fastframe_fonts::Primary {
    if cfg!(test) || INTER.load(std::sync::atomic::Ordering::Acquire) {
        fastframe_fonts::Primary::Inter
    } else {
        fastframe_fonts::Primary::System
    }
}

/// The chosen interface font at four weights (the platform's, or Inter
/// where there is none), egui's own fonts behind it, and installed fonts
/// for the scripts it lacks, hinted as the desktop asks. Inter also draws
/// the [`tabular`] timers.
fn install_fonts(ctx: &egui::Context) {
    bump_font_generation();
    let primary = primary_font();
    let mut fonts = fastframe_fonts::FontSetup::default()
        .primary(primary)
        .definitions();
    add_tabular(&mut fonts);
    text_rendering().apply_to(&mut fonts);
    ctx.set_fonts(fonts);
}

/// Registers Inter at each weight as the [`tabular`] families, each falling
/// back like the interface family of the same weight.
fn add_tabular(fonts: &mut egui::FontDefinitions) {
    use fastframe_fonts::Weight;
    for weight in Weight::ALL {
        let name = format!("solmu-tabular-{}", weight.name());
        let mut data = egui::FontData::from_static(fastframe_fonts::INTER);
        data.tweak.coords = egui::epaint::text::VariationCoords::new([(b"wght", weight.value())]);
        fonts
            .font_data
            .insert(name.clone(), std::sync::Arc::new(data));
        let mut family = vec![name];
        if let Some(behind) = fonts.families.get(&weight.family()) {
            family.extend(behind.iter().cloned());
        }
        fonts.families.insert(tabular_family(weight), family);
    }
}

/// The desktop's text rendering: read once, on the first window, and kept
/// current by [`follow_text_rendering`].
static TEXT_RENDERING: std::sync::Mutex<Option<fastframe_text::TextRendering>> =
    std::sync::Mutex::new(None);

/// Set when the desktop's text rendering changed and no window has applied
/// it yet.
static TEXT_RENDERING_CHANGED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// How the desktop draws text. The first call reads its settings, which can
/// block for about a second on Linux when the desktop portal does not answer;
/// tests use the platform's defaults, so the machine does not decide them.
pub fn text_rendering() -> fastframe_text::TextRendering {
    *TEXT_RENDERING
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .get_or_insert_with(|| {
            if cfg!(test) {
                fastframe_text::TextRendering::platform_default()
            } else {
                fastframe_text::detect()
            }
        })
}

/// Follows changes to the desktop's font settings (the desktop portal on
/// Linux) and calls `wake` so a window picks them up through
/// [`apply_text_rendering_change`]. Elsewhere, and without a portal, the
/// settings read at start stay.
pub fn follow_text_rendering(wake: impl Fn() + Send + 'static) {
    let current = text_rendering();
    let watched = fastframe_text::watch::watch(current, move |rendering| {
        *TEXT_RENDERING
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(rendering);
        TEXT_RENDERING_CHANGED.store(true, std::sync::atomic::Ordering::Release);
        wake();
    });
    if let Err(error) = watched {
        log::debug!("not following the desktop's font settings: {error}");
    }
}

/// Counts every font reinstall: width caches keyed on font metrics include
/// the generation in their epoch, so new metrics never reuse old decisions.
#[cfg(not(test))]
static FONT_GENERATION: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

// Tests run in parallel and each reinstalls fonts, so in test builds the
// generation belongs to the test's own thread: another test's reinstall
// cannot move it under a layout cache assertion.
#[cfg(test)]
thread_local! {
    static FONT_GENERATION: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// The current font generation; a font change is a new layout epoch.
pub fn font_generation() -> u32 {
    #[cfg(not(test))]
    {
        FONT_GENERATION.load(std::sync::atomic::Ordering::Acquire)
    }
    #[cfg(test)]
    {
        FONT_GENERATION.with(|generation| generation.get())
    }
}

fn bump_font_generation() {
    #[cfg(not(test))]
    FONT_GENERATION.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
    #[cfg(test)]
    FONT_GENERATION.with(|generation| generation.set(generation.get().wrapping_add(1)));
}

/// Reinstalls the fonts when the desktop's text rendering changed since the
/// last call. Returns whether it did, so the caller reapplies its visuals.
pub fn apply_text_rendering_change(ctx: &egui::Context) -> bool {
    let changed = TEXT_RENDERING_CHANGED.swap(false, std::sync::atomic::Ordering::AcqRel);
    if changed {
        install_fonts(ctx);
    }
    changed
}

fastframe_icons::icons! {
    /// Every icon the interface draws. Icons Spotifast ships too come from
    /// fastframe-icons (`lucide`); the rest are Solmu's own files.
    pub enum Icon {
        prefix: "solmu-icon-",
        directory: "../assets/icons/",
        NetworkLinkedin => "network-linkedin",
        NetworkWhatsapp => "network-whatsapp",
        NetworkSignal => "network-signal",
        NetworkTelegram => "network-telegram",
        NetworkInstagram => "network-instagram",
        NetworkMessenger => "network-messenger",
        NetworkFacebook => "network-facebook",
        NetworkSlack => "network-slack",
        NetworkDiscord => "network-discord",
        NetworkGooglemessages => "network-googlemessages",
        NetworkMatrix => "network-matrix",
        NetworkImessage => "network-imessage",
        Archive => "archive",
        ArrowLeft => lucide "arrow-left",
        Ban => "ban",
        Bell => "bell",
        Bookmark => "bookmark",
        BellOff => "bell-off",
        Calendar => "calendar",
        Check => lucide "check",
        CheckCheck => "check-check",
        ChevronDown => lucide "chevron-down",
        ChevronLeft => lucide "chevron-left",
        ChevronRight => lucide "chevron-right",
        ChevronUp => lucide "chevron-up",
        ListChecks => "list-checks",
        QueueAll => "queue-all",
        QueueUnread => "queue-unread",
        CircleAlert => lucide "circle-alert",
        CircleCheck => lucide "circle-check",
        Clock => lucide "clock",
        DeliveryTick => "delivery-tick",
        DeliveryTicks => "delivery-ticks",
        Copy => lucide "copy",
        Download => "download",
        Timer => "timer",
        Ellipsis => lucide "ellipsis",
        Eraser => "eraser",
        ExternalLink => lucide "external-link",
        Eye => lucide "eye",
        EyeOff => lucide "eye-off",
        FileText => "file-text",
        Folder => "folder",
        Forward => "forward",
        Gif => "gif",
        Heart => "heart",
        Image => "image",
        Info => lucide "info",
        Link => "link",
        LogOut => lucide "log-out",
        MapPin => "map-pin",
        Maximize => lucide "maximize-2",
        MessageCircle => "message-circle",
        Mic => lucide "mic",
        Minimize => lucide "minimize-2",
        Minus => lucide "minus",
        Music => "music",
        PanelLeft => lucide "panel-left",
        Paperclip => "paperclip",
        Pause => lucide "pause",
        Pencil => lucide "pencil",
        PhoneIncoming => "phone-incoming",
        PhoneMissed => "phone-missed",
        PhoneOff => "phone-off",
        PhoneOutgoing => "phone-outgoing",
        Pin => lucide "pin",
        Play => lucide "play",
        Plus => lucide "plus",
        Refresh => lucide "refresh-cw",
        RotateLeft => "rotate-ccw",
        RotateRight => "rotate-cw",
        Reply => "reply",
        Search => lucide "search",
        Send => "send",
        Settings => lucide "settings",
        Shield => "shield",
        SlidersHorizontal => "sliders-horizontal",
        ShieldOff => "shield-off",
        Smartphone => lucide "smartphone",
        Smile => "smile",
        Star => "star",
        StarFill => "star-fill",
        StarOff => "star-off",
        Sticker => "sticker",
        Sun => lucide "sun",
        Trash => lucide "trash-2",
        User => lucide "user",
        UserMinus => "user-minus",
        UserPlus => "user-plus",
        Users => lucide "users",
        Video => "video",
        ViewOnce => "view-once",
        Volume2 => lucide "volume-2",
        VolumeX => lucide "volume-x",
        WifiOff => "wifi-off",
        X => lucide "x",
    }
}

/// Paints a network's icon in its tint. Signal's glyph is a filled speech
/// bubble with a dotted ring and a tail: in its blue it stays identifiable at
/// badge sizes, where a white glyph on a blue disc read as a plain white disc.
pub fn paint_network_mark(ui: &egui::Ui, icon: Icon, rect: egui::Rect, size: f32, tint: Color32) {
    paint_icon(ui, icon, rect, size, tint);
}

/// The icon standing for a chat network; unknown networks get the
/// generic chat glyph rather than a wrong vendor's mark.
pub fn network_icon(network: &str) -> Icon {
    let name = network.to_lowercase().replace([' ', '-', '_'], "");
    if name.contains("whatsapp") {
        Icon::NetworkWhatsapp
    } else if name.contains("signal") {
        Icon::NetworkSignal
    } else if name.contains("telegram") {
        Icon::NetworkTelegram
    } else if name.contains("instagram") {
        Icon::NetworkInstagram
    } else if name.contains("messenger") {
        Icon::NetworkMessenger
    } else if name.contains("facebook") {
        Icon::NetworkFacebook
    } else if name.contains("slack") {
        Icon::NetworkSlack
    } else if name.contains("discord") {
        Icon::NetworkDiscord
    } else if name.contains("googlemessages") {
        Icon::NetworkGooglemessages
    } else if name.contains("matrix") {
        Icon::NetworkMatrix
    } else if name.contains("imessage") {
        Icon::NetworkImessage
    } else if name.contains("linkedin") {
        Icon::NetworkLinkedin
    } else {
        Icon::MessageCircle
    }
}

/// A subtle conversation-background hue per chat network, matched like
/// [network_icon], so the open conversation reads as its network at a
/// glance. Brand colours at a low blend keep light and dark palettes
/// readable; unknown networks leave the background untouched.
pub fn network_tint(network: &str) -> Option<Color32> {
    let name = network.to_lowercase().replace([' ', '-', '_'], "");
    let color = if name.contains("whatsapp") {
        Color32::from_rgb(37, 211, 102)
    } else if name.contains("signal") {
        Color32::from_rgb(58, 118, 240)
    } else if name.contains("telegram") {
        Color32::from_rgb(42, 171, 238)
    } else if name.contains("instagram") {
        Color32::from_rgb(225, 48, 108)
    } else if name.contains("messenger") {
        Color32::from_rgb(0, 132, 255)
    } else if name.contains("facebook") {
        Color32::from_rgb(24, 119, 242)
    } else if name.contains("slack") {
        Color32::from_rgb(74, 21, 75)
    } else if name.contains("discord") {
        Color32::from_rgb(88, 101, 242)
    } else if name.contains("googlemessages") {
        Color32::from_rgb(26, 115, 232)
    } else if name.contains("matrix") {
        Color32::from_rgb(13, 189, 139)
    } else if name.contains("imessage") {
        Color32::from_rgb(10, 132, 255)
    } else if name.contains("linkedin") {
        Color32::from_rgb(10, 102, 194)
    } else {
        return None;
    };
    Some(color)
}

/// Blend a network hue into a background at a fixed subtle strength.
pub(crate) fn tinted(base: Color32, tint: Color32) -> Color32 {
    tinted_strength(base, tint, 0.10)
}

/// Blend `tint` into `base` at the given strength.
pub(crate) fn tinted_strength(base: Color32, tint: Color32, amount: f32) -> Color32 {
    let mix = |a: u8, b: u8| (a as f32 * (1.0 - amount) + b as f32 * amount).round() as u8;
    Color32::from_rgb(
        mix(base.r(), tint.r()),
        mix(base.g(), tint.g()),
        mix(base.b(), tint.b()),
    )
}

/// A static icon.
pub fn icon(ui: &mut egui::Ui, icon: Icon, size: f32, color: Color32) -> Response {
    let response = ui.add(icon.image(color, size));
    #[cfg(test)]
    record_drawn_icon(ui.ctx(), icon, response.rect);
    response
}

/// Which icons `icon` laid out in the latest pass, and where, for tests:
/// headless tests load no icon textures, so the icons leave no shapes.
#[cfg(test)]
pub(crate) fn drawn_icons(ctx: &egui::Context) -> Vec<(Icon, egui::Rect)> {
    ctx.data(|data| {
        data.get_temp::<(u64, Vec<(Icon, egui::Rect)>)>(drawn_icons_id())
            .map(|(_, icons)| icons)
            .unwrap_or_default()
    })
}

#[cfg(test)]
fn drawn_icons_id() -> egui::Id {
    egui::Id::new("test-drawn-icons")
}

#[cfg(test)]
fn record_drawn_icon(ctx: &egui::Context, icon: Icon, rect: egui::Rect) {
    let pass = ctx.cumulative_pass_nr();
    ctx.data_mut(|data| {
        let drawn =
            data.get_temp_mut_or_default::<(u64, Vec<(Icon, egui::Rect)>)>(drawn_icons_id());
        if drawn.0 != pass {
            *drawn = (pass, Vec::new());
        }
        drawn.1.push((icon, rect));
    });
}

/// Paints a centered icon in `rect` without allocating space.
pub fn paint_icon(ui: &egui::Ui, icon: Icon, rect: egui::Rect, size: f32, color: Color32) {
    let icon_rect = egui::Rect::from_center_size(rect.center(), Vec2::splat(size));
    icon.image(color, size).paint_at(ui, icon_rect);
    #[cfg(test)]
    record_painted_icon(ui.ctx(), icon_rect);
}

/// Where icons were painted in the latest pass, for layout tests: headless
/// tests load no icon textures, so the icons leave no shapes to measure.
#[cfg(test)]
pub(crate) fn painted_icons_id() -> egui::Id {
    egui::Id::new("test-painted-icons")
}

#[cfg(test)]
fn record_painted_icon(ctx: &egui::Context, rect: egui::Rect) {
    let pass = ctx.cumulative_pass_nr();
    ctx.data_mut(|data| {
        let painted = data.get_temp_mut_or_default::<(u64, Vec<egui::Rect>)>(painted_icons_id());
        if painted.0 != pass {
            *painted = (pass, Vec::new());
        }
        painted.1.push(rect);
    });
}

/// The room an icon button keeps around its icon: one is this much wider
/// than its icon.
pub const ICON_BUTTON_PAD: f32 = 12.0;

/// Frameless icon button with hover color.
pub fn icon_button(
    ui: &mut egui::Ui,
    icon: Icon,
    size: f32,
    color: Color32,
    hover: Color32,
    tooltip: &str,
) -> Response {
    let response = icon_button_named(ui, icon, size, color, hover, tooltip);
    if tooltip.is_empty() {
        response
    } else {
        response.on_hover_text(tooltip)
    }
}

/// [`icon_button`] named `tooltip` for screen readers, with no hover text:
/// the caller places that itself, as the composer does above it.
pub fn icon_button_named(
    ui: &mut egui::Ui,
    icon: Icon,
    size: f32,
    color: Color32,
    hover: Color32,
    tooltip: &str,
) -> Response {
    let edge = size + ICON_BUTTON_PAD;
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(edge), Sense::click());
    reveal_focus(&response);
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), tooltip)
    });
    if ui.is_rect_visible(rect) {
        let tint = if response.hovered() || response.has_focus() {
            hover
        } else {
            color
        };
        let scale = if response.is_pointer_button_down_on() {
            0.92
        } else {
            1.0
        };
        paint_icon(ui, icon, rect, size * scale, tint);
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Round filled icon button.
pub fn circle_button(
    ui: &mut egui::Ui,
    icon: Icon,
    diameter: f32,
    fill: Color32,
    fill_hover: Color32,
    icon_color: Color32,
    tooltip: &str,
) -> Response {
    let response = circle_button_named(ui, icon, diameter, fill, fill_hover, icon_color, tooltip);
    if tooltip.is_empty() {
        response
    } else {
        response.on_hover_text(tooltip)
    }
}

/// [`circle_button`] named `tooltip` for screen readers, with no hover
/// text: the caller places that itself.
pub fn circle_button_named(
    ui: &mut egui::Ui,
    icon: Icon,
    diameter: f32,
    fill: Color32,
    fill_hover: Color32,
    icon_color: Color32,
    tooltip: &str,
) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(diameter), Sense::click());
    reveal_focus(&response);
    focus_outline_on_fill(ui, response.id, rect, diameter / 2.0, fill);
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), tooltip)
    });
    if ui.is_rect_visible(rect) {
        let hovered = response.hovered();
        let grow = if hovered { 1.05 } else { 1.0 };
        let radius = diameter / 2.0 * grow;
        let fill = if hovered { fill_hover } else { fill };
        ui.painter().circle_filled(rect.center(), radius, fill);
        let icon_size = diameter * 0.46;
        let icon_rect = egui::Rect::from_center_size(rect.center(), Vec2::splat(icon_size));
        icon.image(icon_color, icon_size).paint_at(ui, icon_rect);
        #[cfg(test)]
        record_painted_icon(ui.ctx(), icon_rect);
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Draws the app's mark as it ships: the lit disc and the ink bubble of
/// `packaging/icons/zapfast.svg`, rendered once per pixel size.
pub fn mark(ui: &egui::Ui, center: egui::Pos2, diameter: f32) {
    let ctx = ui.ctx();
    let pixels = (diameter * ctx.pixels_per_point()).round().max(1.0) as usize;
    let id = egui::Id::new(("solmu-mark", pixels));
    let texture = match ctx.data_mut(|data| data.get_temp::<egui::TextureHandle>(id)) {
        Some(texture) => texture,
        None => {
            let rgba = crate::util::app_icon_rgba(pixels);
            let image = egui::ColorImage::from_rgba_unmultiplied([pixels, pixels], &rgba);
            let texture = ctx.load_texture(
                format!("solmu-mark-{pixels}"),
                image,
                egui::TextureOptions::LINEAR,
            );
            ctx.data_mut(|data| data.insert_temp(id, texture.clone()));
            texture
        }
    };
    let rect = egui::Rect::from_center_size(center, Vec2::splat(diameter));
    let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
    ui.painter().image(texture.id(), rect, uv, Color32::WHITE);
}

/// Draws the logo's shape in two flat colours, for the empty conversation's
/// faint watermark.
pub fn logo(ui: &egui::Ui, center: egui::Pos2, diameter: f32, disc: Color32, glyph: Color32) {
    ui.painter().circle_filled(center, diameter / 2.0, disc);
    // Match `packaging/icons/zapfast-small.svg`: the bubble sits a little
    // right of and above the centre, where its tail balances it.
    let icon_size = diameter * 0.674;
    let icon_rect = egui::Rect::from_center_size(
        center + Vec2::new(diameter * 0.009, -diameter * 0.009),
        Vec2::splat(icon_size),
    );
    Icon::MessageCircle
        .image(glyph, icon_size)
        .paint_at(ui, icon_rect);
}

/// A pill-shaped text button: filled for the primary action, outlined otherwise.
pub fn pill_button(ui: &mut egui::Ui, palette: &Palette, label: &str, primary: bool) -> Response {
    let font = semibold(13.0);
    let color = if primary {
        palette.on_accent
    } else {
        palette.text
    };
    let galley = ui.painter().layout_no_wrap(label.to_string(), font, color);
    let padding = Vec2::new(18.0, 8.0);
    let size = galley.size() + padding * 2.0;
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    reveal_focus(&response);
    focus_outline_on_fill(
        ui,
        response.id,
        rect,
        rect.height() / 2.0,
        if primary {
            palette.accent
        } else {
            Color32::TRANSPARENT
        },
    );
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), label)
    });
    // A disabled Ui already fades the painter; it must not react to hover.
    let enabled = ui.is_enabled();
    if ui.is_rect_visible(rect) {
        let hovered = enabled && response.hovered();
        let radius = rect.height() / 2.0;
        if primary {
            let fill = if hovered {
                palette.accent_hover
            } else {
                palette.accent
            };
            ui.painter().rect_filled(rect, radius, fill);
        } else {
            ui.painter().rect_stroke(
                rect,
                radius,
                secondary_outline(palette, hovered),
                egui::StrokeKind::Inside,
            );
        }
        let pos = rect.center() - galley.size() / 2.0;
        ui.painter().galley(pos, galley, color);
    }
    if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    }
}

/// The outline of a secondary [`pill_button`], drawn inside its rect: dim
/// at rest, the text colour under the pointer. A destructive button at
/// rest wears the same one.
pub fn secondary_outline(palette: &Palette, hovered: bool) -> Stroke {
    Stroke::new(1.0, if hovered { palette.text } else { palette.dim })
}

/// Subtle button with an optional icon and label.
pub fn soft_button(
    ui: &mut egui::Ui,
    palette: &Palette,
    icon: Option<Icon>,
    label: &str,
    active: bool,
) -> Response {
    let font = medium(13.0);
    let color = if active { palette.accent } else { palette.text };
    let galley = ui.painter().layout_no_wrap(label.to_string(), font, color);
    let icon_size = 15.0;
    let icon_width = if icon.is_some() { icon_size + 6.0 } else { 0.0 };
    let padding = Vec2::new(12.0, 7.0);
    let size = Vec2::new(galley.size().x + icon_width, galley.size().y) + padding * 2.0;
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    reveal_focus(&response);
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Button, ui.is_enabled(), active, label)
    });
    focus_outline(ui, response.id, rect, rect.height() / 2.0);
    if ui.is_rect_visible(rect) {
        let hovered = response.hovered();
        // Active as a selected filter chip is: a tint of the accent.
        let fill = if active {
            palette.accent.gamma_multiply(0.18)
        } else if hovered {
            palette.surface_hover
        } else {
            palette.surface
        };
        ui.painter().rect_filled(rect, rect.height() / 2.0, fill);
        let mut x = rect.left() + padding.x;
        if let Some(icon) = icon {
            let icon_rect = egui::Rect::from_center_size(
                egui::pos2(x + icon_size / 2.0, rect.center().y),
                Vec2::splat(icon_size),
            );
            icon.image(color, icon_size).paint_at(ui, icon_rect);
            x += icon_width;
        }
        let pos = egui::pos2(x, rect.center().y - galley.size().y / 2.0);
        ui.painter().galley(pos, galley, color);
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Calculates [`soft_button`] width before layout.
pub fn soft_button_width(ui: &egui::Ui, label: &str, icon: bool) -> f32 {
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), medium(13.0), Color32::WHITE);
    let icon_width = if icon { 15.0 + 6.0 } else { 0.0 };
    galley.size().x + icon_width + 24.0
}

/// Whether focus last moved by keyboard, like the web's `:focus-visible`.
pub fn keyboard_focus_id() -> egui::Id {
    egui::Id::new("keyboard-focus")
}

/// The pass (`cumulative_frame_nr`) in which Tab or Shift+Tab was last
/// pressed, so a field can tell focus the user tabbed to from focus the
/// app handed it.
pub fn tab_frame_id() -> egui::Id {
    egui::Id::new("tab-frame")
}

/// The visible control may be larger than its text editor, or circular rather
/// than rectangular. Keep its outline geometry with the current frame only.
#[derive(Clone, Copy, Debug)]
pub struct FocusOutline {
    pub rect: egui::Rect,
    pub radius: f32,
    pub clip: egui::Rect,
    pub frame: u64,
    pub fill: Color32,
    /// Ring inside `rect` rather than outside: a full-width list row, whose
    /// neighbours touch it (see [`focus_outline_inset`]).
    pub inset: bool,
}

/// Paints the keyboard-focus ring, as `ui::focus_ring` draws it around the
/// focused control. A bubble being replied to borrows the same look while
/// focus stays in the composer.
///
/// The ring is [`FOCUS_STROKE_WIDTH`] wide and [`FOCUS_RING_OFFSET`] outside
/// `rect`, its corners `radius` plus that gap, so it follows the control's
/// own corners at an even distance.
pub fn paint_focus_ring(painter: &egui::Painter, rect: egui::Rect, radius: f32, color: Color32) {
    painter.rect_stroke(
        rect.expand(FOCUS_RING_OFFSET),
        radius + FOCUS_RING_OFFSET,
        egui::Stroke::new(FOCUS_STROKE_WIDTH, color),
        egui::StrokeKind::Outside,
    );
}

/// The focus ring of a full-width list row: inside `rect`, as wide as the
/// outside ring, where an outside ring would lie over the rows around it.
pub fn paint_inset_focus_ring(
    painter: &egui::Painter,
    rect: egui::Rect,
    radius: f32,
    color: Color32,
) {
    painter.rect_stroke(
        rect,
        radius,
        egui::Stroke::new(FOCUS_STROKE_WIDTH, color),
        egui::StrokeKind::Inside,
    );
}

/// The clip for a focus ring around `rect`, drawn under `clip`: widened by
/// [`FOCUS_RING_REACH`] on each side where `rect` lies within `clip`, so
/// the ring of a control in full view is never cut by its scroll area,
/// bar or row, while a side scrolled out of view stays cut at the edge.
pub fn focus_ring_clip(clip: egui::Rect, rect: egui::Rect) -> egui::Rect {
    const SLACK: f32 = 0.5;
    let mut out = clip;
    if rect.left() >= clip.left() - SLACK {
        out.min.x = out.min.x.min(rect.left() - FOCUS_RING_REACH);
    }
    if rect.top() >= clip.top() - SLACK {
        out.min.y = out.min.y.min(rect.top() - FOCUS_RING_REACH);
    }
    if rect.right() <= clip.right() + SLACK {
        out.max.x = out.max.x.max(rect.right() + FOCUS_RING_REACH);
    }
    if rect.bottom() <= clip.bottom() + SLACK {
        out.max.y = out.max.y.max(rect.bottom() + FOCUS_RING_REACH);
    }
    out
}

pub fn focus_outline(ui: &egui::Ui, id: egui::Id, rect: egui::Rect, radius: f32) {
    focus_outline_on_fill(ui, id, rect, radius, Color32::TRANSPARENT);
}

/// [`focus_outline`] for a full-width list row: the ring goes inside
/// `rect`, the row's card, drawn on `fill`, the card's colour.
pub fn focus_outline_inset(
    ui: &egui::Ui,
    id: egui::Id,
    rect: egui::Rect,
    radius: f32,
    fill: Color32,
) {
    register_focus_outline(ui, id, rect, radius, fill, true);
}

/// Marks `id`'s focus this frame as given by the app rather than the user:
/// `ui::focus_ring` draws no ring around it (a text field the app focused
/// keeps its neutral edge until the user acts on it).
pub fn no_focus_ring(ui: &egui::Ui, id: egui::Id) {
    let frame = ui.ctx().cumulative_frame_nr();
    ui.ctx()
        .data_mut(|data| data.insert_temp(no_focus_ring_id(id), frame));
}

/// Whether [`no_focus_ring`] marked `id` this frame.
pub fn has_no_focus_ring(ctx: &egui::Context, id: egui::Id) -> bool {
    ctx.data(|data| data.get_temp::<u64>(no_focus_ring_id(id))) == Some(ctx.cumulative_frame_nr())
}

fn no_focus_ring_id(id: egui::Id) -> egui::Id {
    id.with("no-focus-ring")
}

fn focus_outline_on_fill(
    ui: &egui::Ui,
    id: egui::Id,
    rect: egui::Rect,
    radius: f32,
    fill: Color32,
) {
    register_focus_outline(ui, id, rect, radius, fill, false);
}

fn register_focus_outline(
    ui: &egui::Ui,
    id: egui::Id,
    rect: egui::Rect,
    radius: f32,
    fill: Color32,
    inset: bool,
) {
    let outline = FocusOutline {
        rect,
        radius,
        clip: ui.clip_rect(),
        frame: ui.ctx().cumulative_frame_nr(),
        fill,
        inset,
    };
    ui.ctx()
        .data_mut(|data| data.insert_temp(id.with("focus-outline"), outline));
}

/// Scrolls a widget that keyboard focus reached into view. egui does not do
/// this itself, and a scroll target only counts when set while the widget's
/// scroll area is being laid out, so each focusable widget calls this.
pub fn reveal_focus(response: &Response) {
    reveal_focus_aligned(response, None);
}

/// [`reveal_focus`] for a widget in `ui`'s scroll area that may be too short
/// for the margin egui keeps around a scroll target (ours, and the item
/// spacing at each end): there egui would line the margin up with the top
/// and leave the widget's foot cut off, so the widget is centred instead.
pub fn reveal_focus_in(ui: &egui::Ui, response: &Response) {
    let margin = 2.0 * (FOCUS_SCROLL_MARGIN + ui.spacing().item_spacing.y);
    let short = response.rect.height() + margin > ui.clip_rect().height();
    reveal_focus_aligned(response, short.then_some(egui::Align::Center));
}

/// Room kept around a widget [`reveal_focus`] scrolls into view.
const FOCUS_SCROLL_MARGIN: f32 = 4.0;

fn reveal_focus_aligned(response: &Response, align: Option<egui::Align>) {
    let keyboard = response
        .ctx
        .data(|data| data.get_temp::<bool>(keyboard_focus_id()).unwrap_or(false));
    // Once per focus change: scrolling again before the first scroll lands
    // would overshoot.
    if keyboard && response.gained_focus() && response.interact_rect != response.rect {
        // Jump rather than glide: the focus should be visible at once.
        // A small margin avoids subpixel clipping when scroll offsets round to
        // device pixels, and leaves room for the focus stroke.
        let mut target = response.clone();
        target.rect = target.rect.expand(FOCUS_SCROLL_MARGIN);
        target.scroll_to_me_animation(align, egui::style::ScrollAnimation::none());
    }
}

/// Animated busy indicator with timer-based repainting.
pub fn spinner(ui: &mut egui::Ui, size: f32, color: Color32) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    if ui.is_rect_visible(rect) {
        paint_spinner(ui, rect, size, color);
    }
    response
}

/// Paints a centered spinner without allocating space.
pub fn paint_spinner(ui: &egui::Ui, rect: egui::Rect, size: f32, color: Color32) {
    if !ui.is_rect_visible(rect) {
        return;
    }
    crate::motion::request_frame_after(ui.ctx(), std::time::Duration::from_millis(33));
    let radius = size / 2.0 - 2.0;
    let start = ui.input(|input| input.time) * std::f64::consts::TAU * 1.2;
    let sweep = 250_f64.to_radians();
    let points = (0..20)
        .map(|index| {
            let angle = start + sweep * f64::from(index) / 19.0;
            let (sin, cos) = angle.sin_cos();
            rect.center() + radius * egui::vec2(cos as f32, sin as f32)
        })
        .collect();
    ui.painter()
        .add(egui::Shape::line(points, Stroke::new(2.0, color)));
}

/// Truncated single-line text.
pub fn text(
    ui: &mut egui::Ui,
    text: impl Into<String>,
    font: egui::FontId,
    color: Color32,
) -> Response {
    ui.add(
        egui::Label::new(egui::RichText::new(text).font(font).color(color))
            .truncate()
            .selectable(false),
    )
}

/// Selectable text label.
pub fn selectable_text(
    ui: &mut egui::Ui,
    text: impl Into<String>,
    font: egui::FontId,
    color: Color32,
) -> Response {
    ui.add(egui::Label::new(egui::RichText::new(text).font(font).color(color)).selectable(true))
}

/// Wrapping text label.
pub fn paragraph(
    ui: &mut egui::Ui,
    text: impl Into<String>,
    font: egui::FontId,
    color: Color32,
) -> Response {
    ui.add(
        egui::Label::new(egui::RichText::new(text).font(font).color(color))
            .wrap()
            .selectable(false),
    )
}

/// Clickable single-line text with a hover underline.
pub fn link(
    ui: &mut egui::Ui,
    text: impl Into<String>,
    font: egui::FontId,
    color: Color32,
) -> Response {
    let response = ui.add(
        egui::Label::new(egui::RichText::new(text).font(font).color(color))
            .truncate()
            .selectable(false)
            .sense(Sense::click()),
    );
    if response.hovered() {
        let rect = response.rect;
        ui.painter()
            .hline(rect.x_range(), rect.bottom() - 1.0, Stroke::new(1.0, color));
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Mixes two colors; `t = 1` returns `b`.
pub fn blend(a: Color32, b: Color32, t: f32) -> Color32 {
    let mix = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
    Color32::from_rgba_unmultiplied(
        mix(a.r(), b.r()),
        mix(a.g(), b.g()),
        mix(a.b(), b.b()),
        mix(a.a(), b.a()),
    )
}

/// `top`, which may be see-through (premultiplied, as [`Color32`] is),
/// laid over the opaque `base`.
pub fn over(top: Color32, base: Color32) -> Color32 {
    let keep = 1.0 - f32::from(top.a()) / 255.0;
    let mix = |t: u8, b: u8| (f32::from(t) + f32::from(b) * keep).round().min(255.0) as u8;
    Color32::from_rgb(
        mix(top.r(), base.r()),
        mix(top.g(), base.g()),
        mix(top.b(), base.b()),
    )
}

/// WCAG contrast ratio between two opaque colours, from 1 to 21.
pub fn contrast(a: Color32, b: Color32) -> f32 {
    fn luminance(color: Color32) -> f32 {
        let channel = |value: u8| {
            let value = f32::from(value) / 255.0;
            if value <= 0.040_45 {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * channel(color.r()) + 0.7152 * channel(color.g()) + 0.0722 * channel(color.b())
    }
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// `color`, blended toward `toward` only as far as needed to reach `target`
/// contrast on `background`.
pub fn readable_on(background: Color32, color: Color32, toward: Color32, target: f32) -> Color32 {
    let mut step = 0.0;
    loop {
        let candidate = blend(color, toward, step);
        if step >= 1.0 || contrast(candidate, background) >= target {
            return candidate;
        }
        step = (step + 0.05_f32).min(1.0);
    }
}

/// Native macOS layout, also selectable in offline layout previews.
pub fn macos_chrome(ctx: &egui::Context) -> bool {
    #[cfg(any(test, feature = "demo"))]
    if ctx.data(|data| {
        data.get_temp::<bool>(egui::Id::new("macos-preview"))
            .unwrap_or(false)
    }) {
        return true;
    }
    let _ = ctx;
    cfg!(target_os = "macos")
}

#[cfg(any(test, feature = "demo"))]
pub fn preview_macos(ctx: &egui::Context) {
    ctx.data_mut(|data| data.insert_temp(egui::Id::new("macos-preview"), true));
}

/// Horizontal clearance for the window's buttons at the left of its top
/// edge: the traffic lights on macOS, which do not scale with UI zoom, or the
/// caption buttons Solmu draws where the desktop puts them on the left.
pub fn traffic_light_inset(ctx: &egui::Context) -> f32 {
    if cfg!(target_os = "macos") {
        fastframe_titlebar::footprint(ctx, TOP_BAR_HEIGHT).left
    } else if macos_chrome(ctx) && !ctx.input(|input| input.viewport().fullscreen.unwrap_or(false))
    {
        // The demo's preview of the macOS layout on other platforms.
        fastframe_titlebar::TRAFFIC_LIGHTS_WIDTH / ctx.zoom_factor()
    } else {
        caption_footprint(ctx).left
    }
}

/// Whether Solmu draws the window's title bar itself: on Windows and
/// Linux when Settings > Appearance > Custom title bar is on
/// (fastframe-titlebar), or in a layout test's preview of it.
pub fn drawn_titlebar(ctx: &egui::Context) -> bool {
    #[cfg(any(test, feature = "demo"))]
    if ctx.data(|data| {
        data.get_temp::<fastframe_titlebar::Footprint>(titlebar_preview_id())
            .is_some()
    }) {
        return true;
    }
    let _ = ctx;
    fastframe_titlebar::enabled()
}

/// Whether the headers run to the window's top edge and share it with the
/// window's buttons: macOS's hidden title bar, or the one Solmu draws.
/// Status banners then go under the open chat's header, not across the top.
pub fn chrome_in_headers(ctx: &egui::Context) -> bool {
    macos_chrome(ctx) || drawn_titlebar(ctx)
}

/// The room the caption buttons Solmu draws take at each end of the top
/// edge, beside a header [`TOP_BAR_HEIGHT`] tall. Zero on macOS (the traffic
/// lights are [`traffic_light_inset`]), under the desktop's own title bar,
/// and in full screen.
pub fn caption_footprint(ctx: &egui::Context) -> fastframe_titlebar::Footprint {
    #[cfg(any(test, feature = "demo"))]
    if let Some(preview) =
        ctx.data(|data| data.get_temp::<fastframe_titlebar::Footprint>(titlebar_preview_id()))
    {
        let fullscreen = ctx.input(|input| input.viewport().fullscreen.unwrap_or(false));
        return if fullscreen {
            fastframe_titlebar::Footprint::default()
        } else {
            preview
        };
    }
    if cfg!(target_os = "macos") {
        return fastframe_titlebar::Footprint::default();
    }
    fastframe_titlebar::footprint(ctx, TOP_BAR_HEIGHT)
}

#[cfg(any(test, feature = "demo"))]
fn titlebar_preview_id() -> egui::Id {
    egui::Id::new("titlebar-preview")
}

/// Lays the window out around drawn caption buttons taking `footprint`, for
/// layout tests. The buttons themselves follow the process-wide choice
/// (`fastframe_titlebar::set_enabled`), which tests running side by side
/// must not change, so only the room they take is previewed here; the demo
/// binary's `--demo-titlebar` makes the choice for real.
#[cfg(any(test, feature = "demo"))]
#[cfg(test)]
pub fn preview_titlebar(ctx: &egui::Context, footprint: fastframe_titlebar::Footprint) {
    ctx.data_mut(|data| data.insert_temp(titlebar_preview_id(), footprint));
}

/// Traffic-light strip used only while linking, before the chat header exists.
pub fn titlebar_inset(ctx: &egui::Context) -> f32 {
    if macos_chrome(ctx) && !ctx.input(|input| input.viewport().fullscreen.unwrap_or(false)) {
        28.0 / ctx.zoom_factor()
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_font_reinstall_on_another_test_thread_leaves_this_generation_alone() {
        let ctx = egui::Context::default();
        super::install_fonts(&ctx);
        let before = super::font_generation();
        std::thread::spawn(|| {
            super::install_fonts(&egui::Context::default());
        })
        .join()
        .unwrap();
        assert_eq!(
            super::font_generation(),
            before,
            "tests run in parallel, so one test's reinstall must not change another's generation"
        );
        // Positive control: a reinstall on this thread does move it.
        super::install_fonts(&ctx);
        assert!(super::font_generation() > before);
    }

    #[test]
    fn reinstalling_fonts_bumps_the_generation() {
        let ctx = egui::Context::default();
        let before = super::font_generation();
        super::install_fonts(&ctx);
        // Other tests reinstall fonts too, so only the bump itself is pinned.
        assert!(super::font_generation() > before);
    }

    use super::*;

    /// Timers count in Inter's tabular figures whatever face draws the
    /// rest, and fall back like the interface text of their weight.
    #[test]
    fn timers_count_in_figures_of_one_width() {
        use fastframe_fonts::Weight;
        let mut fonts = fastframe_fonts::FontSetup::default().definitions();
        add_tabular(&mut fonts);
        for weight in Weight::ALL {
            let family = &fonts.families[&tabular_family(weight)];
            assert_eq!(family[0], format!("solmu-tabular-{}", weight.name()));
            assert_eq!(family[1..], fonts.families[&weight.family()][..]);
        }
        let ctx = egui::Context::default();
        ctx.set_fonts(fonts);
        let mut output = ctx.run_ui(egui::RawInput::default(), |_| {});
        output.textures_delta.clear();
        let widths: Vec<f32> = ["0:00", "1:11", "8:48"]
            .into_iter()
            .map(|time| {
                ctx.fonts_mut(|fonts| {
                    fonts
                        .layout_no_wrap(
                            time.into(),
                            tabular(Weight::Medium, 14.0),
                            egui::Color32::WHITE,
                        )
                        .size()
                        .x
                })
            })
            .collect();
        ctx.tex_manager().write().take_delta().clear();
        assert!(
            widths.iter().all(|width| (width - widths[0]).abs() < 0.01),
            "{widths:?}"
        );
    }

    #[test]
    fn raised_surfaces_get_a_lit_edge_and_a_denser_shadow() {
        let preset = |name: &str| {
            crate::theme::presets()
                .find(|theme| theme.filename == name)
                .unwrap()
                .palette
        };
        // A mid-dark custom palette follows too.
        let mut mid = Palette::dark();
        mid.chat = Color32::from_rgb(0x3a, 0x3f, 0x4b);
        mid.bubble_in = Color32::from_rgb(0x4c, 0x52, 0x60);
        let palettes = [
            Palette::dark(),
            preset("Catppuccin.json"),
            mid,
            Palette::light(),
            preset("Catppuccin Latte.json"),
        ];
        let luminance = |color: Color32| contrast(color, Color32::BLACK);
        for palette in palettes {
            for fill in [palette.bubble_in, palette.bubble_out, palette.panel] {
                let edge = palette.raised_edge(fill);
                // Lighter than the surface, or the same where it is white.
                assert!(
                    luminance(edge) > luminance(fill) || fill == Color32::WHITE,
                    "{fill:?} -> {edge:?}"
                );
                if palette.dark {
                    // Close to a bubble: a hint, not an outline.
                    if fill != palette.panel {
                        let lift = contrast(edge, palette.chat) / contrast(fill, palette.chat);
                        assert!(lift > 1.05 && lift < 1.6, "{fill:?} -> {edge:?}: {lift}");
                    }
                } else {
                    // Toward white, never toward the dark text.
                    assert_eq!(edge, fill.lerp_to_gamma(Color32::WHITE, LIGHT_EDGE_TINT));
                }
            }
        }
    }

    /// Owner (2026-12-09): message bubbles lie flat on the chat, as macOS
    /// Messages draws them, with only a hairline under them to part them
    /// from the wallpaper: one point down, a blur of at most two, no
    /// spread, no heavier than the light theme's shadow, and the same in
    /// every theme. Lift stays with the surfaces that float: menus and
    /// popups, and modals, keep their shadows.
    #[test]
    fn a_bubble_casts_only_a_hairline_and_floating_surfaces_keep_their_lift() {
        let preset = |name: &str| {
            crate::theme::presets()
                .find(|theme| theme.filename == name)
                .unwrap()
                .palette
        };
        for palette in [
            Palette::dark(),
            preset("Catppuccin.json"),
            Palette::light(),
            preset("Catppuccin Latte.json"),
        ] {
            let hairline = palette.bubble_shadow();
            assert_eq!(
                (hairline.offset, hairline.spread),
                ([0, 1], 0),
                "{:?}",
                palette.shadow
            );
            assert!(
                (1..=2).contains(&hairline.blur),
                "blur {} {:?}",
                hairline.blur,
                palette.shadow
            );
            assert!(
                hairline.color.a() <= LIGHT_SHADOW_ALPHA,
                "{:?}",
                hairline.color
            );
            assert_eq!(
                hairline.color,
                Palette::light().bubble_shadow().color,
                "{:?}",
                palette.shadow
            );
            assert_eq!(
                palette.float_shadow(),
                egui::epaint::Shadow {
                    offset: [0, 6],
                    blur: 20,
                    spread: 0,
                    color: palette.shadow,
                }
            );
            assert_eq!(
                palette.modal_shadow(),
                egui::epaint::Shadow {
                    offset: [0, 12],
                    blur: 40,
                    spread: 0,
                    color: palette.shadow,
                }
            );
        }
    }

    /// The palette decides the theme, and the desktop's rendering its text
    /// options: linear coverage in both themes on Linux, as GTK draws it.
    #[test]
    fn text_follows_the_desktop_rendering_in_both_themes() {
        let rendering = text_rendering();
        for palette in [Palette::dark(), Palette::light()] {
            let ctx = egui::Context::default();
            apply(&ctx, &palette);
            let options = ctx.global_style().visuals.text_options;
            assert_eq!(
                options.color_transfer_function,
                rendering.color_transfer_function(palette.dark),
                "dark: {}",
                palette.dark
            );
            assert_eq!(options.subpixel_binning, rendering.subpixel_positioning);
            #[cfg(target_os = "linux")]
            assert_eq!(
                options.color_transfer_function,
                egui::epaint::FontColorTransferFunction::Off
            );
        }
    }

    fn assert_readable(name: &str, pairs: &[(&str, Color32, Color32)], target: f32) {
        for (what, color, background) in pairs {
            let ratio = contrast(*color, *background);
            assert!(
                ratio >= target,
                "{name}: {what} is {ratio:.2}:1, needs {target}:1"
            );
        }
    }

    /// Secondary and dim carry real content: previews, times, numbers,
    /// hints. They must reach WCAG AA wherever the built-in themes put them.
    #[test]
    fn built_in_text_colours_reach_aa() {
        for (name, p) in [
            ("dark", Palette::dark()),
            ("light", Palette::light()),
            ("messages", Palette::messages()),
            ("messages light", Palette::messages_light()),
        ] {
            let mut pairs = Vec::new();
            for (surface, background) in [
                ("window", p.window),
                ("panel", p.panel),
                ("surface", p.surface),
                ("menu", p.overlay),
            ] {
                pairs.push((
                    "secondary on ".to_owned() + surface,
                    p.secondary,
                    background,
                ));
                pairs.push(("dim on ".to_owned() + surface, p.dim, background));
            }
            // The Messages palettes take the Mac's system blue as their
            // accent, with white labels on it, exactly as macOS draws its
            // own controls; Apple accepts under 4.5:1 there, so they are
            // checked against Apple's colours in `messages_accent_is_apples`
            // instead. Their text colours above still reach AA.
            if p.bubbles != BubbleStyle::Messages {
                pairs.push(("accent text on panel".into(), p.accent, p.panel));
                pairs.push(("button label on accent".into(), p.on_accent, p.accent));
            }
            // A destructive button takes the danger fill on hover and press,
            // in every theme, the Messages ones included.
            pairs.push(("button label on danger".into(), p.on_danger(), p.danger));
            let pairs: Vec<_> = pairs
                .iter()
                .map(|(what, color, background)| (what.as_str(), *color, *background))
                .collect();
            assert_readable(name, &pairs, 4.5);
        }
        let light = Palette::light();
        assert_readable(
            "light",
            &[
                ("secondary on chat", light.secondary, light.chat),
                ("dim on chat", light.dim, light.chat),
            ],
            4.5,
        );
    }

    /// The keyboard focus ring is drawn in the accent just outside the
    /// focused control, so it lies on whatever the control sits on: a
    /// panel, the window, the chat, a menu. WCAG 1.4.11 asks 3:1 of it
    /// against each, in every built-in theme.
    #[test]
    fn the_focus_ring_reaches_three_to_one_on_every_built_in_surface() {
        for (name, p) in [
            ("dark", Palette::dark()),
            ("light", Palette::light()),
            ("messages", Palette::messages()),
            ("messages light", Palette::messages_light()),
        ] {
            assert_readable(
                name,
                &[
                    ("focus ring on panel", p.accent, p.panel),
                    ("focus ring on window", p.accent, p.window),
                    ("focus ring on chat", p.accent, p.chat),
                    ("focus ring on menu", p.accent, p.overlay),
                ],
                3.0,
            );
        }
    }

    /// egui's selection stroke also colours selected text and the labels of
    /// selected buttons. Whatever the focus ring does with its width, they
    /// still draw in the accent on the selection's wash, the colours they
    /// had before the ring changed, so their contrast is what it was: a
    /// toggled button, a selected label, and text selected in a field.
    #[test]
    fn selected_text_and_buttons_keep_the_accent_on_the_selection_wash() {
        for palette in [
            Palette::dark(),
            Palette::light(),
            Palette::messages(),
            Palette::messages_light(),
        ] {
            let ctx = egui::Context::default();
            apply(&ctx, &palette);
            let what = format!("dark {} vibrant {}", palette.dark, palette.vibrant());
            let wash = palette.accent.gamma_multiply(0.35);
            let style = ctx.global_style();
            assert_eq!(style.visuals.selection.bg_fill, wash, "{what}: the wash");
            assert_eq!(
                style.visuals.selection.stroke.color, palette.accent,
                "{what}: selected text's colour"
            );
            let field = egui::Id::new("selection-field");
            let mut text = "Selected words".to_owned();
            let run = |text: &mut String| {
                let mut output = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(400.0, 300.0),
                        )),
                        ..Default::default()
                    },
                    |ui| {
                        ui.add(egui::Button::new("Toggled").selected(true));
                        let _ = ui.selectable_label(true, "Chosen");
                        ui.add(egui::TextEdit::singleline(text).id(field));
                    },
                );
                // Headless: the font atlas is not uploaded anywhere.
                output.textures_delta.clear();
                output.shapes
            };
            run(&mut text);
            ctx.memory_mut(|memory| memory.request_focus(field));
            let mut state = egui::TextEdit::load_state(&ctx, field).unwrap_or_default();
            state
                .cursor
                .set_char_range(Some(egui::text::CCursorRange::two(
                    egui::text::CCursor::new(0),
                    egui::text::CCursor::new(8),
                )));
            egui::TextEdit::store_state(&ctx, field, state);
            run(&mut text);
            let shapes = run(&mut text);
            let mut labels = Vec::new();
            let mut washes = Vec::new();
            let mut field_colours = Vec::new();
            fn walk(
                shape: &egui::Shape,
                labels: &mut Vec<(String, Color32)>,
                washes: &mut Vec<egui::Rect>,
                field_colours: &mut Vec<Color32>,
                wash: Color32,
            ) {
                match shape {
                    egui::Shape::Text(text) => {
                        if text.galley.text() == "Selected words" {
                            for row in &text.galley.rows {
                                field_colours
                                    .extend(row.visuals.mesh.vertices.iter().map(|v| v.color));
                            }
                        } else {
                            let color = text.override_text_color.unwrap_or(text.fallback_color);
                            labels.push((text.galley.text().to_owned(), color));
                        }
                    }
                    egui::Shape::Rect(rect) if rect.fill == wash => washes.push(rect.rect),
                    egui::Shape::Vec(shapes) => shapes
                        .iter()
                        .for_each(|shape| walk(shape, labels, washes, field_colours, wash)),
                    _ => {}
                }
            }
            for clipped in &shapes {
                walk(
                    &clipped.shape,
                    &mut labels,
                    &mut washes,
                    &mut field_colours,
                    wash,
                );
            }
            for label in ["Toggled", "Chosen"] {
                let color = labels
                    .iter()
                    .find(|(text, _)| text == label)
                    .map(|(_, color)| *color)
                    .unwrap_or_else(|| panic!("{what}: {label} is drawn"));
                assert_eq!(color, palette.accent, "{what}: {label} in the accent");
            }
            assert!(
                washes.len() >= 2,
                "{what}: both selected buttons sit on the wash: {washes:?}"
            );
            assert!(
                field_colours.contains(&wash),
                "{what}: the selected words sit on the wash"
            );
            assert!(
                field_colours.contains(&palette.accent),
                "{what}: the selected words are drawn in the accent"
            );
        }
    }

    /// Links in others' Messages bubbles reach WCAG AA, as does their
    /// secondary text.
    #[test]
    fn links_read_on_messages_bubbles() {
        for palette in [Palette::messages(), Palette::messages_light()] {
            let fill = palette.bubble_in;
            let inside = palette.on_bubble(false);
            for (what, color) in [("link", inside.link), ("secondary", inside.secondary)] {
                let ratio = contrast(color, fill);
                assert!(ratio >= 4.5, "dark {}, {what}: {ratio:.2}:1", palette.dark);
            }
        }
    }

    /// The Messages palettes' accent is the Mac's system blue
    /// (`NSColor.systemBlue`, macOS 27: `#0088FF` in Aqua, `#0091FF` in
    /// Dark Aqua), with white on it, as macOS draws its controls.
    #[test]
    fn messages_accent_is_apples() {
        let light = Palette::messages_light();
        assert_eq!(light.accent, Color32::from_rgb(0x00, 0x88, 0xff));
        assert_eq!(light.on_accent, Color32::WHITE);
        let dark = Palette::messages();
        assert_eq!(dark.accent, Color32::from_rgb(0x00, 0x91, 0xff));
        assert_eq!(dark.on_accent, Color32::WHITE);
    }

    /// Your own Messages bubbles follow a default Mac exactly rather than
    /// WCAG: iMessage blue with white text, links and ticks on it, which
    /// Apple accepts at under 4.5:1 (about 1.9:1 at the light gradient's
    /// cyan top). Their colours are Apple's, and everything on them is
    /// white, the most any colour reaches on that blue.
    #[test]
    fn own_messages_bubbles_follow_apple() {
        for (palette, blue) in [
            (Palette::messages(), MESSAGES_BLUE_DARK),
            (Palette::messages_light(), MESSAGES_BLUE_LIGHT),
        ] {
            assert_eq!(palette.bubble_out_gradient(), Some((blue[0], blue[1])));
            let inside = palette.on_bubble(true);
            let white = |c: Color32| {
                contrast(c, palette.bubble_out)
                    >= contrast(Color32::WHITE, palette.bubble_out) * 0.9
            };
            assert!(white(inside.text), "dark {}: text", palette.dark);
            assert!(white(inside.link), "dark {}: link", palette.dark);
            assert_eq!(inside.accent, Color32::WHITE);
        }
    }

    /// The bubble style never comes from a stored palette, so a cached or
    /// edited one cannot turn a custom theme into the Messages style.
    #[test]
    fn stored_palettes_keep_whatsapp_bubbles() {
        let mut stored = serde_json::to_value(Palette::messages()).unwrap();
        stored["bubbles"] = "messages".into();
        let palette: Palette = serde_json::from_value(stored).unwrap();
        assert_eq!(palette.bubbles, BubbleStyle::WhatsApp);
    }

    /// The media player reads on every bubble, custom themes included: the
    /// disc, played bars, knob, dot and active chip at 3:1 (WCAG 1.4.11),
    /// what draws on them at 4.5:1, the quiet track with a visible edge
    /// against the bubble, and its label at 4.5:1.
    #[test]
    fn player_colours_read_on_every_bubble() {
        let palettes = [
            ("dark", Palette::dark()),
            ("light", Palette::light()),
            ("messages", Palette::messages()),
            ("messages light", Palette::messages_light()),
        ]
        .into_iter()
        .map(|(name, palette)| (name.to_owned(), palette))
        .chain(presets().map(|theme| (theme.filename.clone(), theme.palette)));
        for (name, palette) in palettes {
            for own in [false, true] {
                let fill = if own {
                    palette.bubble_out
                } else {
                    palette.bubble_in
                };
                let colours = palette.on_bubble(own).player_on(fill);
                let name = format!("{name}, {} bubble", if own { "own" } else { "their" });
                assert_readable(&name, &[("player", colours.player, fill)], 3.0);
                assert_readable(
                    &name,
                    &[("on player", colours.on_player, colours.player)],
                    4.5,
                );
                assert_readable(&name, &[("quiet track", colours.quiet, fill)], 1.35);
                assert_readable(&name, &[("on quiet", colours.on_quiet, colours.quiet)], 4.5);
            }
        }
    }

    /// Bubble contents stay readable for every palette, custom ones included.
    #[test]
    fn bubble_text_is_readable_in_every_palette() {
        let palettes = [
            ("dark", Palette::dark()),
            ("light", Palette::light()),
            ("messages", Palette::messages()),
            ("messages light", Palette::messages_light()),
        ]
        .into_iter()
        .map(|(name, palette)| (name.to_owned(), palette))
        .chain(presets().map(|theme| (theme.filename.clone(), theme.palette)));
        for (name, palette) in palettes {
            for own in [false, true] {
                // Your own Messages bubbles are Apple's white on iMessage
                // blue: see `own_messages_bubbles_follow_apple`.
                if own && palette.bubbles == BubbleStyle::Messages {
                    continue;
                }
                let fill = if own {
                    palette.bubble_out
                } else {
                    palette.bubble_in
                };
                let bubble = palette.on_bubble(own);
                let name = format!("{name}, {} bubble", if own { "own" } else { "their" });
                assert_readable(
                    &name,
                    &[
                        ("text", bubble.text, fill),
                        ("secondary", bubble.secondary, fill),
                        ("dim", bubble.dim, fill),
                    ],
                    4.5,
                );
                assert_readable(&name, &[("read ticks", bubble.read, fill)], 3.0);
            }
        }
    }

    /// WCAG contrast ratio between two opaque colours.
    fn contrast(a: Color32, b: Color32) -> f32 {
        let luminance = |color: Color32| {
            let linear = egui::Rgba::from(color);
            0.2126 * linear.r() + 0.7152 * linear.g() + 0.0722 * linear.b()
        };
        let (light, dark) = {
            let (a, b) = (luminance(a), luminance(b));
            (a.max(b), a.min(b))
        };
        (light + 0.05) / (dark + 0.05)
    }

    #[test]
    fn spotifast_palettes_also_colour_the_conversation() {
        let themes: Vec<_> = presets().collect();
        assert_eq!(themes.len(), 8);
        for theme in themes {
            let palette = theme.palette;
            assert_eq!(palette.chat, palette.window);
            assert_eq!(
                palette.bubble_in,
                palette.surface.lerp_to_gamma(palette.text, 0.05)
            );
            assert_ne!(palette.bubble_out, palette.bubble_in);
            assert_eq!(palette.link, palette.accent);
            // Bubbles stand out from the chat more than surfaces do, and
            // their text stays readable.
            let name = &theme.filename;
            assert!(
                contrast(palette.bubble_in, palette.chat) > contrast(palette.surface, palette.chat),
                "{name}: incoming bubbles stand out"
            );
            assert!(
                contrast(palette.bubble_out, palette.chat) > 1.35,
                "{name}: outgoing bubbles stand out"
            );
            for bubble in [palette.bubble_in, palette.bubble_out] {
                assert!(
                    contrast(palette.text, bubble) >= 4.5,
                    "{name}: text on {bubble:?} is readable"
                );
            }
            assert_eq!(
                palette.dark,
                !matches!(
                    theme.filename.as_str(),
                    "Catppuccin Latte.json" | "Rose Pine Dawn.json"
                )
            );
        }
    }

    /// The bundled palettes' destructive buttons keep a readable label on
    /// the danger fill too.
    #[test]
    fn preset_danger_fills_keep_readable_labels() {
        for theme in presets() {
            let palette = theme.palette;
            let ratio = contrast(palette.on_danger(), palette.danger);
            assert!(
                ratio >= 4.5,
                "{}: label on danger is {ratio:.2}:1",
                theme.filename
            );
        }
    }

    #[test]
    fn rose_pine_dawn_hovered_primary_buttons_keep_readable_content() {
        let palette = presets()
            .find(|theme| theme.filename == "Rose Pine Dawn.json")
            .unwrap()
            .palette;
        let ratio = contrast(palette.on_accent, palette.accent_hover);
        assert!(ratio >= 4.5, "hover contrast is only {ratio:.2}:1");
    }

    /// Every colour Solmu has can be set by name, including the chat
    /// colours Spotifast's palettes lack; explicit ones win over derived ones.
    #[test]
    fn palette_files_set_every_colour_and_keep_explicit_chat_colours() {
        let palette: Palette = fastframe_theme::parse_palette(
            r##"{"base":"light","colors":{"window":"#101010","accent":"#203040","chat":"#010203","bubble_out":"#040506","shadow":"#00000080"}}"##,
        )
        .unwrap();
        assert!(!palette.dark);
        assert_eq!(palette.chat, Color32::from_rgb(1, 2, 3));
        assert_eq!(palette.bubble_out, Color32::from_rgb(4, 5, 6));
        assert_eq!(palette.link, Color32::from_rgb(0x20, 0x30, 0x40));
        assert_eq!(palette.shadow, Color32::from_black_alpha(128));
        assert_eq!(palette.panel, Palette::light().panel);
        for name in [
            "window",
            "panel",
            "surface",
            "surface_hover",
            "surface_active",
            "outline",
            "text",
            "secondary",
            "dim",
            "accent",
            "accent_hover",
            "on_accent",
            "danger",
            "warning",
            "overlay",
            "shadow",
            "chat",
            "bubble_in",
            "bubble_out",
            "link",
            "read",
        ] {
            let mut palette = Palette::dark();
            assert!(
                fastframe_theme::Palette::set(&mut palette, name, Color32::RED),
                "{name}"
            );
        }
        assert!(
            fastframe_theme::parse_palette::<Palette>(r##"{"colors":{"typo":"#ffffff"}}"##)
                .is_err()
        );
    }

    /// Solmu's Omarchy template adds the chat colours to the base ones and
    /// renders as Omarchy's own renderer does.
    #[test]
    fn the_omarchy_template_renders_like_omarchy_in_light_and_dark_themes() {
        const TEMPLATE: &str = include_str!("../contrib/omarchy/zapfast.json.tpl");
        for (colors, expected) in [
            (
                include_str!("../tests/fixtures/omarchy/catppuccin.tsv"),
                include_str!("../tests/fixtures/omarchy/catppuccin.json"),
            ),
            (
                include_str!("../tests/fixtures/omarchy/catppuccin-latte.tsv"),
                include_str!("../tests/fixtures/omarchy/catppuccin-latte.json"),
            ),
        ] {
            let actual =
                fastframe_theme::omarchy::render_seed::<Palette>(TEMPLATE, colors).unwrap();
            assert_eq!(
                serde_json::from_str::<serde_json::Value>(&actual).unwrap(),
                serde_json::from_str::<serde_json::Value>(expected).unwrap()
            );
        }
        assert_eq!(DESKTOP_THEMES.omarchy_template, TEMPLATE);
        // A copy of the current template is never taken for an outdated one.
        assert!(
            !DESKTOP_THEMES
                .omarchy_previous_templates
                .contains(&TEMPLATE)
        );
    }

    /// The hook packages install must be the one fastframe-theme describes.
    /// A Windows checkout may turn its line endings into CRLF.
    /// The shipped hook stays zapfast-branded because the Linux packaging
    /// check is coupled to upstream fixtures; Solmu branding there is a
    /// follow-up once the packaging check decouples.
    #[test]
    fn the_shipped_omarchy_hook_has_not_drifted() {
        assert_eq!(
            include_str!("../contrib/omarchy/zapfast-theme").replace("\r\n", "\n"),
            fastframe_theme::omarchy::hook_script("zapfast")
        );
    }

    #[test]
    fn readable_on_leaves_a_readable_colour_alone() {
        let light = Palette::light();
        assert_eq!(
            readable_on(light.bubble_in, light.secondary, light.text, 4.5),
            light.secondary
        );
    }

    #[test]
    fn every_senders_name_reads_on_their_bubble_in_their_own_hue() {
        let palettes = crate::theme::presets()
            .map(|theme| (theme.filename, theme.palette))
            .chain([
                ("dark".to_owned(), Palette::dark()),
                ("light".to_owned(), Palette::light()),
            ]);
        for (theme, palette) in palettes {
            for hue in 0..360 {
                let name = palette.sender(hue as f32);
                let ratio = contrast(name, palette.bubble_in);
                assert!(ratio >= 4.5, "{theme}: hue {hue} is {ratio:.2}:1");
                let channels = [name.r(), name.g(), name.b()];
                assert!(
                    channels.iter().max().unwrap() - channels.iter().min().unwrap() >= 40,
                    "{theme}: hue {hue} is no longer a colour: {name:?}"
                );
            }
        }
    }

    #[test]
    fn hsl_hits_the_primaries() {
        assert_eq!(hsl(0.0, 1.0, 0.5), Color32::from_rgb(255, 0, 0));
        assert_eq!(hsl(120.0, 1.0, 0.5), Color32::from_rgb(0, 255, 0));
        assert_eq!(hsl(240.0, 1.0, 0.5), Color32::from_rgb(0, 0, 255));
    }
}
