//! The Unicode text stays intact (including variation selectors, modifiers,
//! flags and ZWJ). Only the final rendering of a full grapheme is replaced.
pub(crate) use crate::emoji::{COUNT, DEFAULTS, graphical};
pub use crate::emoji::{Entry, entries, find};
use eframe::egui::{Context, FontPriority, GlyphRasterizer};
use std::path::{Path, PathBuf};
mod atlas;
pub(crate) mod download;
pub(crate) mod runs;
mod search;
pub use atlas::install_from;
pub use search::search;
/// Whole emoji clusters, including flags and combined skin tones. Preserve
/// the original string when it is measured, selected or sent to Telegram.
pub(crate) fn large_size(s: &str, width: f32, font: f32) -> Option<f32> {
    use unicode_segmentation::UnicodeSegmentation;
    if s.is_empty() || s.len() > 200 || s.is_ascii() {
        return None;
    }
    let mut n = 0;
    let mut spaces = 0;
    for ch in s.graphemes(true) {
        if ch == " " && n > 0 && spaces < n && !s.ends_with(' ') {
            spaces += 1;
            continue;
        }
        graphical(ch)?;
        n += 1;
        if n > 3 {
            return None;
        }
    }
    let target = match n {
        1 => 54.,
        2 => 44.,
        3 => 38.,
        _ => return None,
    } * (font / 15.).clamp(0.85, 1.12);
    let fit = width / (n as f32 * 1.31 + spaces as f32 * 0.43);
    let size = target.min(fit).floor();
    (size > font + 2.).then_some(size)
}
#[derive(Clone, Copy, Default, Debug, Eq, PartialEq)]
pub(crate) enum Source {
    #[default]
    Missing,
    Installed,
    Active,
}
fn set_source(ctx: &Context, value: Source) {
    ctx.data_mut(|d| d.insert_temp(eframe::egui::Id::unique("mac-emoji"), value));
}
pub(crate) fn source(ctx: &Context) -> Source {
    ctx.data(|d| d.get_temp(eframe::egui::Id::unique("mac-emoji")))
        .unwrap_or_default()
}

fn remember(ctx: &Context, root: &Path) {
    ctx.data_mut(|d| d.insert_temp(eframe::egui::Id::unique("mac-emoji-root"), root.to_owned()));
}
pub(crate) fn reactivate(ctx: &Context) -> bool {
    let root = ctx.data(|d| d.get_temp::<PathBuf>(eframe::egui::Id::unique("mac-emoji-root")));
    root.is_some_and(|root| attach(ctx, &root))
}
pub(crate) fn system(ctx: &Context) {
    if source(ctx) == Source::Active {
        ctx.set_glyph_rasterizers(vec![]);
        set_source(ctx, Source::Installed);
    }
}
pub(crate) fn initial(ctx: &Context, root: &Path, system: bool) {
    if system {
        if atlas::Atlas::open(root).is_some() {
            remember(ctx, root);
            set_source(ctx, Source::Installed);
        }
    } else {
        attach(ctx, root);
    }
}

pub fn attach(ctx: &Context, root: &Path) -> bool {
    let Some(set) = atlas::Atlas::open(root) else {
        if source(ctx) != Source::Active {
            ctx.data_mut(|d| d.remove::<PathBuf>(eframe::egui::Id::unique("mac-emoji-root")));
            set_source(ctx, Source::Missing);
        }
        return false;
    };
    ctx.set_glyph_rasterizers(vec![
        GlyphRasterizer::new("ayurust::mac/d4b7546e", move |request| {
            set.glyph(graphical(request.cluster)?, request.font_size_px)
        })
        .with_priority(FontPriority::Highest),
    ]);
    remember(ctx, root);
    set_source(ctx, Source::Active);
    true
}
#[cfg(test)]
mod tests {
    use super::*;
    use unicode_segmentation::UnicodeSegmentation;
    #[test]
    fn only_short_messages_of_complete_emoji_clusters_are_enlarged() {
        for (body, expected) in [
            ("😘", 54.),
            ("🇰🇿", 54.),
            ("👨‍👩‍👧‍👦", 54.),
            ("🫱🏽‍🫲🏻", 54.),
            ("❤️ ☕", 44.),
            ("🎉👍🏽❤️", 38.),
        ] {
            assert_eq!(large_size(body, 390., 15.), Some(expected), "{body}");
        }
        for body in [
            "",
            ":)",
            "☑",
            "✔",
            "текст 😁",
            "100",
            "👋👋👋👋",
            "😎\n😎",
            "🇰🇿 ",
            "🚀\t⭐",
        ] {
            assert!(large_size(body, 420., 15.).is_none(), "{body}");
        }
        assert!(large_size("👍🏽👍🏽👍🏽", 105., 15.).unwrap() < 38.);
    }
    #[test]
    fn catalog_is_in_ayu_order_with_whole_graphemes() {
        let all = entries();
        assert_eq!(all.iter().filter(|v| v.category < 8).count(), 1896);
        for (i, v) in all.iter().enumerate() {
            assert!(!v.name.is_empty() && !v.words.is_empty());
            assert_eq!(v.value.graphemes(true).count(), 1, "{i} {}", v.value);
            assert_eq!(find(v.value), Some(i), "{}", v.value);
            assert!(matches!(v.variants, 0 | 5 | 25));
            for var in &all[i + 1..i + 1 + v.variants as usize] {
                assert_eq!(var.category, u8::MAX);
            }
        }
        for (s, id) in [
            ("😀", 0),
            ("👍", 184),
            ("👩🏽‍🦰", 512),
            ("🏹", 2465),
            ("🚗", 2779),
            ("🚀", 2829),
            ("⌚", 2910),
            ("❤️", 3142),
            ("🎻", 3735),
        ] {
            assert_eq!(find(s), Some(id), "{s}");
        }
    }
    #[test]
    fn original_text_and_ui_punctuation_are_preserved() {
        for s in [
            "", "a", "Ж", "1", "777", "©", "✖", "™", "❤︎", "✔", "▶", "▶︎", "↪", "Пуск", "😀😃",
        ] {
            assert_eq!(graphical(s), None, "{s}");
        }
        for s in [
            "1️⃣",
            "©️",
            "✖️",
            "🇰🇿",
            "👩‍💻",
            "🥹",
            "🤝🏾",
            "🫱🏿‍🫲🏻",
            "🧑🏾‍🦽",
            "🏳️‍🌈",
            "❤️‍🔥",
        ] {
            assert!(graphical(s).is_some(), "{s}");
        }
        assert_eq!(find("🫱🏼‍🫲🏼"), find("🤝🏼"));
        assert_eq!(find("❤️"), find("❤"));
        assert_eq!(find("🧑🏾‍❤️‍🧑🏾"), find("💑🏾"));
        assert_ne!(find("👍🏾"), find("👍🏻"));
    }
}
