//! Route complete standard emoji to the color font. Keep text indices, links
//! and selection identical across Windows and the optional Mac rasterizer.
use super::graphical;
use crate::ui::theme::emoji_font;
use eframe::egui::text::{LayoutJob, TextFormat};
use unicode_segmentation::UnicodeSegmentation;

/// UTF-8 leading bytes for U+2xxx, U+3xxx, variation selectors and supplementary
/// emoji. Skip grapheme segmentation entirely for plain ASCII and Cyrillic.
pub(crate) fn may_have_emoji(s: &str) -> bool {
    s.as_bytes()
        .iter()
        .any(|&b| matches!(b, 0xe2 | 0xe3 | 0xef | 0xf0))
}

pub(crate) fn append(job: &mut LayoutJob, s: &str, fmt: TextFormat) {
    if !may_have_emoji(s) || fmt.color.a() == 0 {
        job.append(s, 0., fmt);
        return;
    }
    // Combine adjacent characters using the same family. Do not split a flag,
    // keycap, skin tone or a sequence joined with U+200D.
    let mut start = 0;
    let mut color = false;
    let push = |job: &mut LayoutJob, part: &str, color: bool| {
        let mut style = fmt.clone();
        if color {
            style.font_id = emoji_font(style.font_id.size);
            style.extra_letter_spacing = 0.;
        }
        job.append(part, 0., style);
    };
    for (offset, cluster) in s.grapheme_indices(true) {
        let next = graphical(cluster).is_some();
        if next != color {
            if start < offset {
                push(job, &s[start..offset], color);
            }
            color = next;
            start = offset;
        }
    }
    push(job, &s[start..], color);
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Color32, FontId};
    use std::ops::Range;
    fn parts(job: &LayoutJob) -> Vec<(&str, bool)> {
        job.sections
            .iter()
            .map(|section| {
                let Range { start, end } = section.byte_range;
                (
                    &job.text[start.0..end.0],
                    section.format.font_id == emoji_font(16.),
                )
            })
            .collect()
    }
    #[test]
    fn complete_emoji_runs_keep_unicode_text_and_explicit_text_selectors() {
        let sample = "Рейс №1 ❤\u{fe0f}❤️‍🔥❤️‍🩹 * ☀\u{fe0e} ⇒ 1️⃣🫱🏽‍🫲🏻🇰🇿 ok";
        let fmt = TextFormat {
            font_id: FontId::proportional(16.),
            color: Color32::WHITE,
            extra_letter_spacing: 1.,
            line_height: Some(21.),
            ..Default::default()
        };
        let mut job = LayoutJob::default();
        append(&mut job, sample, fmt);
        assert_eq!(sample, job.text);
        assert_eq!(
            parts(&job),
            [
                ("Рейс №1 ", false),
                ("❤️❤️‍🔥❤️‍🩹", true),
                (" * ☀\u{fe0e} ⇒ ", false),
                ("1️⃣🫱🏽‍🫲🏻🇰🇿", true),
                (" ok", false),
            ]
        );
        assert_eq!(job.sections[0].format.extra_letter_spacing, 1.);
        assert_eq!(job.sections[1].format.extra_letter_spacing, 0.);
        assert!(
            job.sections
                .iter()
                .all(|s| s.format.line_height == Some(21.))
        );
    }
    #[test]
    fn fast_path_covers_catalog_and_preserves_hidden_custom_placeholders() {
        assert!(!may_have_emoji("Обычный текст 234 + content"));
        for entry in super::super::entries() {
            if graphical(entry.value).is_some() {
                assert!(may_have_emoji(entry.value), "{}", entry.value);
            }
        }
        let mut job = LayoutJob::default();
        append(
            &mut job,
            "👩🏽‍🚀",
            TextFormat {
                color: Color32::TRANSPARENT,
                ..Default::default()
            },
        );
        assert_eq!(parts(&job), [("👩🏽‍🚀", false)]);
        assert_eq!(job.sections[0].format.color, Color32::TRANSPARENT);
    }
}
