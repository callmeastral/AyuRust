use super::*;
use eframe::egui::text::LayoutJob;

use unicode_segmentation::UnicodeSegmentation;
pub(in crate::ui::home) struct InlineEmoji {
    pub id: i64,
    pub range: std::ops::Range<usize>,
    pub alt: String,
}
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Destination {
    Url(String),
    Cue(timecodes::Cue),
}
pub(super) type Spans = Vec<(std::ops::Range<usize>, Destination)>;
type Links = Vec<(std::ops::Range<usize>, String)>;
pub(super) fn text_job(
    m: &Message,
    width: f32,
    prefs: &Prefs,
    t: Theme,
    revealed: bool,
) -> (LayoutJob, Links) {
    let (job, links, _) = layout(m, width, prefs, t, revealed, false, &[]);
    (
        job,
        links
            .into_iter()
            .filter_map(|(range, kind)| match kind {
                Destination::Url(url) => Some((range, url)),
                Destination::Cue(_) => None,
            })
            .collect(),
    )
}
pub(in crate::ui::home) fn layout(
    m: &Message,
    width: f32,
    prefs: &Prefs,
    t: Theme,
    revealed: bool,
    images: bool,
    cues: &[timecodes::Stamp],
) -> (LayoutJob, Spans, Vec<InlineEmoji>) {
    layout_text(
        Content {
            text: &m.text,
            entities: &m.entities,
            outgoing: m.outgoing,
        },
        width,
        prefs,
        t,
        revealed,
        images,
        cues,
    )
}

struct Content<'a> {
    text: &'a str,
    entities: &'a [Entity],
    outgoing: bool,
}

/// Retained text uses the same fonts and formatting as live text. No live links,
/// custom emoji documents, media lookups, timecodes or message actions.
pub(in crate::ui::home) fn copy_job(
    entry: &CopyText,
    width: f32,
    prefs: &Prefs,
    t: Theme,
) -> LayoutJob {
    if entry.marks.is_empty() && !prefs.streamer {
        let mut job = LayoutJob::default();
        job.wrap.max_width = width;
        let fmt = fonts::Letters::message(prefs).format(t.text);
        if prefs.filter_zalgo {
            crate::ui::emoji::runs::append(&mut job, &clean_text(&entry.body), fmt);
        } else {
            crate::ui::emoji::runs::append(&mut job, &entry.body, fmt);
        }
        return job;
    }
    layout_text(
        Content {
            text: &entry.body,
            entities: &entry.styles(),
            outgoing: false,
        },
        width,
        prefs,
        t,
        false,
        false,
        &[],
    )
    .0
}
fn layout_text(
    m: Content<'_>,
    width: f32,
    prefs: &Prefs,
    t: Theme,
    revealed: bool,
    images: bool,
    cues: &[timecodes::Stamp],
) -> (LayoutJob, Spans, Vec<InlineEmoji>) {
    let mut icons = Vec::new();
    let mut job = LayoutJob::default();
    job.wrap.max_width = width;
    job.wrap.break_anywhere = false;
    let letters = fonts::Letters::message(prefs);
    let mut links = Vec::new();
    if prefs.streamer {
        job.append("Содержимое скрыто", 0., letters.format(t.soft));
        return (job, links, icons);
    }
    let mut offsets = vec![0, m.text.len()];
    for stamp in cues {
        offsets.extend([stamp.range.start, stamp.range.end]);
    }
    for entity in m.entities {
        offsets.extend([entity.start, entity.end]);
    }
    offsets.sort_unstable();
    offsets.dedup();
    let mut char_count = 0;
    for window in offsets.windows(2) {
        let (a, b) = (window[0], window[1]);
        let Some(raw) = m.text.get(a..b) else {
            continue;
        };
        let mut fmt = letters.format(t.text);
        let mut hidden = false;
        let mut custom = None;
        let mut href = None;
        for entity in m.entities.iter().filter(|e| e.start <= a && e.end >= b) {
            match &entity.kind {
                EntityType::Bold => fmt.font_id = letters.strong(),
                EntityType::Italic => fmt.italics = true,
                EntityType::Underline => fmt.underline = Stroke::new(1., t.text),
                EntityType::Strike => fmt.strikethrough = Stroke::new(1., t.text),
                EntityType::Quote | EntityType::CollapsedQuote => {
                    fmt.italics = true;
                    fmt.color = t.soft;
                }
                EntityType::CustomEmoji(id)
                    if images && entity.start == a && entity.end == b && *id != 0 =>
                {
                    custom = Some(*id)
                }
                EntityType::CustomEmoji(_) => (),
                EntityType::Mention(person) => {
                    fmt.color = if m.outgoing && t.dark {
                        rgb(0xc1e2ff)
                    } else {
                        t.accent
                    };
                    href = Some(format!("tg://user?id={person}"));
                }
                EntityType::Code | EntityType::Pre(_) => {
                    fmt.font_id = letters.code();
                    fmt.font_id.size -= 0.5;
                    fmt.extra_letter_spacing = 0.;
                    fmt.background = alpha(t.rail, 115);
                }
                EntityType::Spoiler => hidden = !revealed,
                EntityType::Link(url) | EntityType::AutoLink(url) => {
                    fmt.color = if m.outgoing && t.dark {
                        rgb(0xc1e2ff)
                    } else {
                        t.accent
                    };
                    fmt.underline = Stroke::new(0.7, fmt.color);
                    href = Some(url.clone());
                }
            }
        }
        let s = if hidden {
            fmt.color = if m.outgoing {
                mix(t.outgoing, t.text, 0.25)
            } else {
                t.dim
            };
            "▓".repeat(raw.chars().count().min(32))
        } else if prefs.filter_zalgo {
            clean_text(raw)
        } else {
            raw.to_owned()
        };
        let end = char_count + s.chars().count();
        if images
            && !hidden
            && let Some(id) = custom
            && !s.is_empty()
            && s.len() <= 96
            && !s.chars().any(char::is_control)
            && s.graphemes(true).count() == 1
            && icons.len() < 100
        {
            // Keep the exact scalar sequence for selection and links, even if
            // the graphic is still being fetched or contains a ZWJ sequence.
            icons.push(InlineEmoji {
                id,
                range: char_count..end,
                alt: s.clone(),
            });
            fmt.color = Color32::TRANSPARENT;
            fmt.underline = Stroke::NONE;
        }
        if !hidden && let Some(url) = href {
            links.push((char_count..end, Destination::Url(url)));
        } else if !hidden
            && let Some(stamp) = cues.iter().find(|s| s.range.start <= a && s.range.end >= b)
        {
            fmt.color = if m.outgoing && t.dark {
                rgb(0xc1e2ff)
            } else {
                t.accent
            };
            fmt.underline = Stroke::new(0.7, fmt.color);
            links.push((char_count..end, Destination::Cue(stamp.cue)));
        }
        char_count = end;
        crate::ui::emoji::runs::append(&mut job, &s, fmt);
    }
    (job, links, icons)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn passive_copy_has_the_same_unicode_styles_as_live_text_but_no_hidden_link_destination() {
        let mut p = Prefs::default();
        let t = Theme::new(&p);
        let chat = Chat {
            id: 19,
            ..Default::default()
        };
        let mut m = Message {
            chat: 19,
            sender: 19,
            time: 100,
            id: 7,
            text: "Код 🚀 ready".into(),
            ..Default::default()
        };
        let a = m.text.find('🚀').unwrap();
        let b = m.text.find("ready").unwrap();
        for (start, end, kind) in [
            (0, a, EntityType::Bold),
            (0, b, EntityType::Italic),
            (b, m.text.len(), EntityType::Pre("plain".into())),
        ] {
            m.push_entity(Entity { start, end, kind });
        }
        let copy = CopyText::from_message(&m, &chat, 102).unwrap();
        let live = layout(&m, 305., &p, t, true, false, &[]).0;
        let passive = copy_job(&copy, 305., &p, t);
        assert_eq!(live, passive);
        m.push_entity(Entity {
            start: b,
            end: m.text.len(),
            kind: EntityType::Link("https://example.org".into()),
        });
        m.push_entity(Entity {
            start: a,
            end: a + 4,
            kind: EntityType::CustomEmoji(7),
        });
        let copy = CopyText::from_message(&m, &chat, 103).unwrap();
        assert_eq!(copy_job(&copy, 305., &p, t), passive);
        p.streamer = true;
        assert_eq!(copy_job(&copy, 305., &p, t).text, "Содержимое скрыто");
    }
    #[test]
    fn joined_color_emoji_do_not_shift_link_or_selection_offsets() {
        let p = Prefs::default();
        let t = Theme::new(&p);
        let mut m = Message {
            id: 32,
            chat: 19,
            sender: 19,
            time: 100,
            text: "Тут ❤️‍🔥 👩🏽‍🚀 сайт и 🇰🇿".into(),
            ..Default::default()
        };
        let start = m.text.find("сайт").unwrap();
        m.push_entity(Entity {
            start,
            end: start + "сайт".len(),
            kind: EntityType::Link("https://example.org".into()),
        });
        let (job, links, icons) = layout(&m, 310., &p, t, true, true, &[]);
        let index = m.text[..start].chars().count();
        assert_eq!(job.text, m.text);
        assert!(icons.is_empty());
        assert_eq!(links[0].0, index..index + 4);
        assert_eq!(
            job.sections
                .iter()
                .filter(|s| s.format.font_id.family == emoji_font(15.).family)
                .count(),
            3
        );
        let entry = CopyText::from_message(
            &m,
            &Chat {
                id: 19,
                ..Default::default()
            },
            102,
        )
        .unwrap();
        let passive = copy_job(&entry, 310., &p, t);
        assert_eq!(passive.text, m.text);
        assert_eq!(
            passive
                .sections
                .iter()
                .filter(|s| s.format.font_id.family == emoji_font(15.).family)
                .count(),
            3
        );
    }
    #[test]
    fn different_faces_keep_tracking_out_of_code_and_preserve_link_indices() {
        let mut p = Prefs::default();
        p.lettering.families.body = "Georgia".into();
        p.lettering.families.code = "Consolas".into();
        p.lettering.spacing = 15;
        p.lettering.leading = 160;
        let t = Theme::new(&p);
        let m = Message {
            text: "Я!x🔗".into(),
            entities: vec![
                Entity {
                    start: 2,
                    end: 3,
                    kind: EntityType::Bold,
                },
                Entity {
                    start: 3,
                    end: 4,
                    kind: EntityType::Code,
                },
                Entity {
                    start: 4,
                    end: 8,
                    kind: EntityType::Link("tg://resolve?domain=telegram".into()),
                },
            ]
            .into(),
            ..Default::default()
        };
        let (job, links, _) = layout(&m, 200., &p, t, true, true, &[]);
        let formats: Vec<_> = job.sections.iter().map(|s| &s.format).collect();
        assert_eq!(formats.len(), 4);
        assert_ne!(formats[0].font_id.family, formats[1].font_id.family);
        assert_ne!(formats[1].font_id.family, formats[2].font_id.family);
        assert_eq!(formats[0].extra_letter_spacing, 1.5);
        assert_eq!(formats[2].extra_letter_spacing, 0.);
        assert!(formats.iter().all(|fmt| fmt.line_height == Some(24.)));
        assert_eq!(links[0].0, 3..4);
    }
    #[test]
    fn custom_inline_preserves_text_indices_and_does_not_expose_hidden_content() {
        let mut p = Prefs::default();
        let t = Theme::new(&p);
        let mut m = Message {
            text: "Я 🪐 за 👩‍🚀!".into(),
            ..Default::default()
        };
        for (i, alt) in ["🪐", "👩‍🚀"].into_iter().enumerate() {
            let start = m.text.find(alt).unwrap();
            m.push_entity(Entity {
                start,
                end: start + alt.len(),
                kind: EntityType::CustomEmoji(75 + i as i64),
            });
        }
        let (job, _, icons) = layout(&m, 140., &p, t, false, true, &[]);
        assert_eq!(job.text, m.text);
        assert_eq!(icons.len(), 2);
        assert_eq!(icons[0].range, 2..3);
        assert_eq!(icons[1].range, 7..10);
        m.push_entity(Entity {
            start: 0,
            end: m.text.len(),
            kind: EntityType::Spoiler,
        });
        let (job, _, icons) = layout(&m, 140., &p, t, false, true, &[]);
        assert!(icons.is_empty() && !job.text.contains("🪐"));
        assert_eq!(layout(&m, 140., &p, t, true, true, &[]).2.len(), 2);
        assert!(layout(&m, 140., &p, t, true, false, &[]).2.is_empty());
        p.streamer = true;
        let (job, _, icons) = layout(&m, 140., &p, t, true, true, &[]);
        assert!(icons.is_empty() && !job.text.contains("🪐"));
    }
}
