use crate::scroll::Motion;
use crate::storage::{atomic_write, read_limited};
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug)]
pub enum IdFormat {
    #[default]
    Hidden,
    Telegram,
    BotApi,
}
impl IdFormat {
    pub fn format(self, id: i64) -> Option<String> {
        match self {
            Self::Hidden => None,
            Self::Telegram => {
                let n = if id < -1_000_000_000_000 {
                    id.unsigned_abs() - 1_000_000_000_000
                } else {
                    id.unsigned_abs()
                };
                Some(n.to_string())
            }
            Self::BotApi => Some(id.to_string()),
        }
    }
}

#[derive(Default, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Debug)]
pub enum ReplyStyle {
    Simple,
    Classic,
    #[default]
    Colorful,
}

#[derive(Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug)]
pub enum PeekMode {
    Off,
    #[default]
    Hold,
    Alt,
}

#[derive(Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug)]
pub enum Visibility {
    Never,
    Shift,
    #[default]
    Always,
}
impl Visibility {
    pub fn shows(self, shift: bool) -> bool {
        self == Self::Always || self == Self::Shift && shift
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Debug)]
pub enum Background {
    #[default]
    Soft,
    Plain,
    Pattern,
    Mountains,
    Tides,
    Photo,
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Debug, Hash)]
pub enum Palette {
    #[default]
    Classic,
    Stone,
    Fjord,
    Pine,
    Iris,
    Clay,
}

impl Palette {
    pub const ALL: [(Self, &'static str, usize); 6] = [
        (Self::Classic, "Классика", 0),
        (Self::Stone, "Графит", 0),
        (Self::Fjord, "Фьорд", 5),
        (Self::Pine, "Хвоя", 2),
        (Self::Iris, "Ирис", 1),
        (Self::Clay, "Терракота", 4),
    ];
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug)]
#[serde(default)]
pub struct ChatStyle {
    pub palette: Palette,
    pub accent: usize,
    pub tint: Option<[u8; 3]>,
    pub background: Background,
    pub strength: u8,
    pub blur_photo: bool,
}
impl Default for ChatStyle {
    fn default() -> Self {
        Self {
            palette: Palette::Classic,
            accent: 0,
            tint: None,
            background: Background::Soft,
            strength: 50,
            blur_photo: false,
        }
    }
}
impl ChatStyle {
    pub fn sanitize(mut self) -> Self {
        self.accent = self.accent.min(5);
        self.strength = self.strength.min(100);
        self
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Debug)]
pub enum ChannelButton {
    Hidden,
    Mute,
    #[default]
    Discuss,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(default)]
pub struct FamilyNames {
    pub body: String,
    pub code: String,
}
impl FamilyNames {
    pub fn valid(s: &str) -> bool {
        s.len() <= 160
            && !s
                .chars()
                .any(|c| c.is_control() || matches!(c, '/' | '\\' | ':' | '\u{202e}'))
    }
    pub fn standard(&self) -> bool {
        self.body.is_empty() && self.code.is_empty()
    }
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(default)]
pub struct Lettering {
    pub families: FamilyNames,
    pub leading: u16,
    pub spacing: i8,
    pub heavier: bool,
}
impl Default for Lettering {
    fn default() -> Self {
        Self {
            families: FamilyNames::default(),
            leading: 134,
            spacing: 0,
            heavier: false,
        }
    }
}
impl Lettering {
    pub fn sanitize(&mut self) {
        for name in [&mut self.families.body, &mut self.families.code] {
            if !FamilyNames::valid(name) {
                name.clear();
            }
        }
        self.leading = self.leading.clamp(120, 180);
        self.spacing = self.spacing.clamp(-3, 15);
    }
    pub fn height(&self, size: f32) -> f32 {
        size * f32::from(self.leading.clamp(120, 180)) / 100.
    }
    pub fn tracking(&self) -> f32 {
        f32::from(self.spacing.clamp(-3, 15)) * 0.1
    }
}

#[derive(Clone, PartialEq, Serialize, Deserialize, Debug)]
#[serde(default)]
pub struct Prefs {
    pub buttons: Buttons,
    pub dark: bool,
    pub follow_system: bool,
    pub palette: Palette,
    pub tint: Option<[u8; 3]>,
    pub strength: u8,
    pub blur_photo: bool,
    pub accent: usize,
    pub background: Background,
    pub smooth: bool,
    pub hotkeys: Hotkeys,
    pub peek: PeekMode,
    pub peek_delay_ms: f32,
    pub peek_react: bool,
    pub response_ms: f32,
    pub wheel_scale: f32,
    pub font_size: f32,
    pub lettering: Lettering,
    pub row_height: f32,
    pub sidebar_width: f32,
    /// Until the first drag, forums follow the main list's saved width.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub topic_width: Option<f32>,
    pub avatars_only: bool,
    pub max_width: f32,
    pub bubble_radius: u8,
    pub tail: bool,
    pub same_corners: bool,
    pub reply_style: ReplyStyle,
    pub info_icons: bool,
    pub avatar_rounding: f32,
    pub compact: bool,
    pub seconds: bool,
    pub edited_mark: String,
    pub peer_id: IdFormat,
    pub show_previews: bool,
    pub shared_themes: bool,
    pub show_status_emoji: bool,
    pub large_emoji: bool,
    pub system_emoji: bool,
    pub fade_deleted: bool,
    pub deleted_opacity: u8,
    pub deleted_mark: String,
    pub counters: bool,
    pub unread_badge: bool,
    pub streamer: bool,
    pub incoming_calls: bool,
    pub join_muted: bool,
    pub tray: bool,
    pub tray_alerts: bool,
    pub alert_text: bool,
    pub alert_sound: bool,
    pub close_to_tray: bool,
    pub auto_lock_minutes: u16,
    pub filters_enabled: bool,
    pub filter_private: bool,
    pub filter_zalgo: bool,
    pub channel_button: ChannelButton,
    pub show_attach: bool,
    pub show_emojis: bool,
    pub hover_picker: bool,
    pub only_added_sets: bool,
    pub confirm_stickers: bool,
    pub confirm_gifs: bool,
    pub confirm_quick_media: bool,
    pub media_search_as_you_type: bool,
    pub sticker_hints: bool,
    pub voice_speed: u32,
    pub music_speed: u32,
    pub player_volume: u32,
    pub show_reactions: [bool; 3],
    pub show_details: Visibility,
    pub show_repeat: Visibility,
    pub show_hide: Visibility,
    pub show_filter: Visibility,
    pub send_enter: bool,
    pub silent: bool,
    pub link_preview: bool,
    pub send_markdown: bool,
    pub format_bar: bool,
    pub suggest: bool,
    pub notify: bool,
    pub animate: bool,
    pub animate_effects: bool,
    pub animate_stickers: bool,
    pub auto_photos: bool,
    pub play_gifs: bool,
    pub play_videos: bool,
    pub play_rounds: bool,
    pub hover_clips: bool,
    pub stories: bool,
    pub auto_avatars: bool,
    pub quick_reaction: String,
    pub show_fps: bool,
    pub profile: u8,
}
mod buttons;
pub mod shortcuts;
pub use buttons::{Buttons, Shortcut};
pub use shortcuts::{Chord, Hotkey, Hotkeys};

impl Default for Prefs {
    fn default() -> Self {
        Self {
            buttons: Buttons::default(),
            dark: true,
            follow_system: false,
            palette: Palette::Classic,
            tint: None,
            strength: 50,
            blur_photo: false,
            accent: 0,
            background: Background::Soft,
            smooth: true,
            hotkeys: Hotkeys::default(),
            peek: PeekMode::Hold,
            peek_delay_ms: 320.,
            peek_react: true,
            response_ms: 145.,
            wheel_scale: 1.,
            font_size: 15.,
            lettering: Lettering::default(),
            row_height: 72.,
            sidebar_width: 330.,
            topic_width: None,
            avatars_only: false,
            max_width: 0.76,
            bubble_radius: 17,
            tail: false,
            same_corners: false,
            reply_style: ReplyStyle::Colorful,
            info_icons: false,
            avatar_rounding: 1.,
            compact: false,
            seconds: false,
            edited_mark: "изм.".into(),
            peer_id: IdFormat::Hidden,
            show_previews: true,
            shared_themes: true,
            show_status_emoji: true,
            large_emoji: true,
            system_emoji: false,
            fade_deleted: true,
            deleted_opacity: 70,
            deleted_mark: String::new(),
            counters: true,
            unread_badge: true,
            streamer: false,
            incoming_calls: false,
            join_muted: false,
            tray: false,
            tray_alerts: false,
            alert_text: false,
            alert_sound: false,
            close_to_tray: false,
            auto_lock_minutes: 5,
            filters_enabled: true,
            filter_private: false,
            filter_zalgo: true,
            channel_button: ChannelButton::default(),
            show_attach: true,
            show_emojis: true,
            hover_picker: true,
            only_added_sets: false,
            confirm_stickers: true,
            confirm_gifs: true,
            confirm_quick_media: false,
            media_search_as_you_type: false,
            sticker_hints: true,
            voice_speed: 100,
            music_speed: 100,
            player_volume: 80,
            show_reactions: [true; 3],
            show_details: Visibility::Always,
            show_repeat: Visibility::Shift,
            show_hide: Visibility::Always,
            show_filter: Visibility::Shift,
            send_enter: true,
            silent: false,
            link_preview: true,
            send_markdown: false,
            format_bar: true,
            suggest: true,
            notify: true,
            animate: true,
            animate_effects: true,
            animate_stickers: true,
            auto_photos: true,
            play_gifs: false,
            play_videos: false,
            play_rounds: false,
            hover_clips: false,
            stories: true,
            auto_avatars: true,
            quick_reaction: "❤".into(),
            show_fps: false,
            profile: 0,
        }
    }
}

impl Prefs {
    pub fn load(root: &Path) -> Result<Self> {
        let mut p = match read_limited(&root.join("preferences.json"), 128 * 1024)? {
            None => Self::default(),
            Some(b) => serde_json::from_slice(&b)?,
        };
        p.normalize();
        Ok(p)
    }
    pub fn save(&self, root: &Path) -> Result<()> {
        atomic_write(
            &root.join("preferences.json"),
            &serde_json::to_vec_pretty(self)?,
        )
    }
    pub fn style(&self) -> ChatStyle {
        ChatStyle {
            palette: self.palette,
            accent: self.accent,
            tint: self.tint,
            background: self.background,
            strength: self.strength,
            blur_photo: self.blur_photo,
        }
        .sanitize()
    }
    pub fn set_style(&mut self, style: ChatStyle) {
        let v = style.sanitize();
        self.palette = v.palette;
        self.accent = v.accent;
        self.tint = v.tint;
        self.background = v.background;
        self.strength = v.strength;
        self.blur_photo = v.blur_photo;
    }
    pub fn flip_dark(&mut self) {
        self.follow_system = false;
        self.dark = !self.dark;
    }
    pub fn copy_opacity(&self) -> f32 {
        if self.fade_deleted {
            f32::from(self.deleted_opacity.clamp(35, 95)) / 100.
        } else {
            1.
        }
    }
    pub(crate) fn limit_deleted_mark(&mut self) {
        use unicode_segmentation::UnicodeSegmentation;
        // Keep emoji sequences and flags intact. Bound the size of an
        // individual cluster as well as the number of visible characters.
        let clean: String = self
            .deleted_mark
            .chars()
            .take(256)
            .filter(|c| {
                !c.is_control()
                    && !matches!(c, '\u{061c}' | '\u{200b}' | '\u{200e}' | '\u{200f}' |
                '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
            })
            .collect();
        self.deleted_mark = clean
            .graphemes(true)
            .filter(|g| {
                g.len() <= 64
                    && g.chars()
                        .any(|c| !matches!(c, '\u{200c}' | '\u{200d}' | '\u{fe00}'..='\u{fe0f}'))
            })
            .take(8)
            .collect();
    }
    pub fn normalize(&mut self) {
        self.limit_deleted_mark();
        self.deleted_opacity = self.deleted_opacity.clamp(35, 95);
        self.buttons.normalize();
        self.set_style(self.style());
        self.response_ms = bound(self.response_ms, 60., 320., 145.);
        self.peek_delay_ms = bound(self.peek_delay_ms, 180., 750., 320.);
        self.wheel_scale = bound(self.wheel_scale, 0.3, 3., 1.);
        self.font_size = bound(self.font_size, 12., 24., 15.);
        self.lettering.sanitize();
        self.row_height = bound(self.row_height, 52., 96., 72.);
        self.sidebar_width = bound(self.sidebar_width, 245., 530., 330.);
        self.topic_width = self
            .topic_width
            .filter(|x| x.is_finite())
            .map(|v| v.clamp(228., 530.));
        self.max_width = bound(self.max_width, 0.5, 0.96, 0.76);
        self.avatar_rounding = bound(self.avatar_rounding, 0., 1., 1.);
        self.bubble_radius = self.bubble_radius.min(28);
        self.player_volume = self.player_volume.min(100);
        for speed in [&mut self.voice_speed, &mut self.music_speed] {
            *speed = (*speed).clamp(50, 200).div_ceil(5) * 5;
        }
        if !matches!(self.auto_lock_minutes, 0 | 1 | 5 | 15 | 60) {
            self.auto_lock_minutes = 5;
        }
        self.profile = self.profile.min(crate::storage::MAX_PROFILES - 1);
        self.edited_mark = self.edited_mark.chars().take(18).collect();
        if self.quick_reaction.trim().is_empty() || self.quick_reaction.len() > 40 {
            self.quick_reaction = "❤".into();
        }
    }
    pub fn motion(&self) -> Motion {
        Motion {
            smooth: self.smooth,
            response_ms: self.response_ms,
            wheel_scale: self.wheel_scale,
        }
    }
}
fn bound(value: f32, min: f32, max: f32, fallback: f32) -> f32 {
    if value.is_finite() {
        value.clamp(min, max)
    } else {
        fallback
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn deleted_mark_preserves_full_flags_families_and_tones_and_bounds_pasted_text() {
        let mut p: Prefs = serde_json::from_str("{}").unwrap();
        assert!(p.deleted_mark.is_empty());
        p.deleted_mark = "🇰🇿👨‍👩‍👧‍👦🧹💪🏽👋🏻🎂📦🫱🏽‍🫲🏻1234".into();
        p.normalize();
        assert_eq!(p.deleted_mark, "🇰🇿👨‍👩‍👧‍👦🧹💪🏽👋🏻🎂📦🫱🏽‍🫲🏻");
        let encoded = serde_json::to_string(&p).unwrap();
        let restored: Prefs = serde_json::from_str(&encoded).unwrap();
        assert_eq!(restored.deleted_mark, p.deleted_mark);
        p.deleted_mark = "Уд\u{202e}а\nл\u{202c}ено\r\n".into();
        p.normalize();
        assert_eq!(p.deleted_mark, "Удалено");
        p.deleted_mark = format!("a{}", "\u{0301}".repeat(5000));
        p.normalize();
        assert!(p.deleted_mark.is_empty());
    }

    #[test]
    fn deleted_text_opacity_bounds_and_missing_fields_keep_a_readable_default() {
        let mut prefs: Prefs = serde_json::from_str("{}").unwrap();
        assert_eq!(prefs.copy_opacity(), 0.7);
        for percent in [0, 35, 70, 85, 95, 255] {
            prefs.deleted_opacity = percent;
            prefs.normalize();
            let restored: Prefs =
                serde_json::from_slice(&serde_json::to_vec(&prefs).unwrap()).unwrap();
            assert_eq!(restored.deleted_opacity, percent.clamp(35, 95));
        }
        prefs.fade_deleted = false;
        assert_eq!(prefs.copy_opacity(), 1.);
    }
    #[test]
    fn reading_preferences_validate_ranges_and_round_trip() {
        let mut prefs: Prefs = serde_json::from_str(r#"{"lettering":{"families":{"body":"../file","code":"Consolas"},"spacing":-90,"leading":500,"heavier":true}}"#).unwrap();
        prefs.normalize();
        assert_eq!(prefs.lettering.leading, 180);
        assert_eq!(prefs.lettering.spacing, -3);
        assert!(prefs.lettering.heavier);
        assert_eq!(prefs.lettering.families.body, "");
        assert_eq!(prefs.lettering.families.code, "Consolas");
        let restored: Prefs = serde_json::from_slice(&serde_json::to_vec(&prefs).unwrap()).unwrap();
        assert_eq!(restored.lettering, prefs.lettering);
        let old: Prefs = serde_json::from_str("{}").unwrap();
        assert_eq!(old.lettering, Lettering::default());
    }

    #[test]
    fn preference_migration_and_limits() {
        let mut p: Prefs =
            serde_json::from_str(r#"{"sidebar_width":0,"smooth":false,"font_size":1024}"#).unwrap();
        p.normalize();
        assert_eq!(p.sidebar_width, 245.);
        assert_eq!(p.font_size, 24.);
        assert!(!p.motion().smooth);
        assert!(p.auto_avatars);
    }

    #[test]
    fn audio_preferences_round_trip_and_are_bounded() {
        let mut p: Prefs =
            serde_json::from_str(r#"{"voice_speed":160,"music_speed":75,"player_volume":43}"#)
                .unwrap();
        p.normalize();
        let mut other: Prefs = serde_json::from_slice(&serde_json::to_vec(&p).unwrap()).unwrap();
        assert_eq!(
            (other.voice_speed, other.music_speed, other.player_volume),
            (160, 75, 43)
        );
        other.player_volume = 1024;
        other.voice_speed = u32::MAX;
        other.music_speed = 0;
        other.normalize();
        assert_eq!(
            (other.voice_speed, other.music_speed, other.player_volume),
            (200, 50, 100)
        );
    }
    #[test]
    fn id_kinds_and_visibility() {
        assert_eq!(
            IdFormat::Telegram.format(-1000123456789).as_deref(),
            Some("123456789")
        );
        assert_eq!(IdFormat::BotApi.format(-1234).as_deref(), Some("-1234"));
        assert_eq!(IdFormat::Hidden.format(1234), None);
        assert!(!Visibility::Shift.shows(false));
        assert!(Visibility::Shift.shows(true));
        assert!(!Visibility::Never.shows(true));
    }
}
