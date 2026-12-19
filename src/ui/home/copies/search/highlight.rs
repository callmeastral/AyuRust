//! Highlight only the visible snippets and the open card. Keep the original
//! text, character offsets, emoji font, inline marks, and line metrics intact.
use super::*;
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

const MAX_MARKS: usize = 96;

impl Needle {
    /// Expand partial matches (skin tones, flags, ZWJ or combining letters)
    /// to grapheme boundaries before making any layout cuts.
    fn first_cluster_match(&self, text: &str) -> Option<Range<usize>> {
        let hit = self.matched(text)?;
        if hit.is_empty() {
            return None;
        }
        let mut seen = 0;
        let mut begin = 0;
        for (at, cluster) in text.grapheme_indices(true) {
            if seen <= hit.start {
                begin = at;
            }
            seen += cluster.chars().count();
            if seen >= hit.end {
                return Some(begin..at + cluster.len());
            }
        }
        None
    }
    fn highlights(&self, text: &str) -> Vec<Range<usize>> {
        let mut spans: Vec<Range<usize>> = Vec::new();
        if self.is_empty() {
            return spans;
        }
        let mut cursor = 0;
        for _ in 0..MAX_MARKS {
            let Some(part) = self.first_cluster_match(&text[cursor..]) else {
                break;
            };
            let range = cursor + part.start..cursor + part.end;
            cursor = range.end;
            if let Some(prev) = spans.last_mut().filter(|v| v.end == range.start) {
                prev.end = range.end;
            } else {
                spans.push(range);
            }
        }
        spans
    }
}

impl Matches {
    pub(in crate::ui::home::copies) fn mark(
        &self,
        job: &mut text::LayoutJob,
        t: Theme,
    ) -> Option<usize> {
        let hits = self.needle.highlights(&job.text);
        let first = hits.first()?.start;
        Self::apply_marks(job, t, &hits, None);
        Some(job.text[..first].chars().count())
    }

    fn apply_marks(
        job: &mut text::LayoutJob,
        t: Theme,
        hits: &[Range<usize>],
        current: Option<usize>,
    ) {
        let fill = alpha(t.accent, if t.dark { 92 } else { 64 });
        let before = std::mem::take(&mut job.sections);
        job.sections.reserve(before.len() + hits.len() * 2);
        let mut pending = hits.iter().peekable();
        for mut section in before {
            let end = section.byte_range.end.0;
            while section.byte_range.start.0 < end {
                let start = section.byte_range.start.0;
                while pending.peek().is_some_and(|v| v.end <= start) {
                    pending.next();
                }
                let Some(hit) = pending.peek().filter(|v| v.start < end) else {
                    break;
                };
                let mut part = section.clone();
                let boundary = if start < hit.start {
                    hit.start
                } else {
                    part.format.background = if Some(hit.start) == current {
                        alpha(t.accent, if t.dark { 148 } else { 100 })
                    } else {
                        fill
                    };
                    end.min(hit.end)
                };
                part.byte_range.end.0 = boundary;
                job.sections.push(part);
                section.leading_space = 0.;
                section.byte_range.start.0 = boundary;
            }
            if section.byte_range.start.0 < end {
                job.sections.push(section);
            }
        }
    }

    pub(in crate::ui::home::copies) fn draw_line(
        &self,
        p: &Painter,
        at: Pos2,
        width: f32,
        value: String,
        title: bool,
        t: Theme,
    ) {
        if width < 4. {
            return;
        }
        let mut job = text::LayoutJob::default();
        job.wrap.max_width = width;
        job.wrap.max_rows = 1;
        job.wrap.break_anywhere = true;
        job.break_on_newline = false;
        let fmt = TextFormat {
            font_id: if title { bold(14.) } else { normal(14.) },
            color: if title { t.text } else { t.soft },
            ..Default::default()
        };
        crate::ui::emoji::runs::append(&mut job, &value, fmt);
        self.mark(&mut job, t);
        let galley = p.layout_job(job);
        p.galley(at - vec2(0., galley.size().y * 0.5), galley, t.text);
    }
}

#[derive(Default)]
pub(super) struct Card {
    key: Option<(ChatId, MsgId, bool)>,
    offsets: Vec<Range<usize>>,
    index: usize,
}

impl Card {
    fn update(&mut self, n: &Needle, text: &str, key: (ChatId, MsgId, bool)) {
        if self.key == Some(key) {
            return;
        }
        self.key = Some(key);
        self.index = 0;
        self.offsets.clear();
        if n.is_empty() {
            return;
        }
        let mut cursor = 0;
        while let Some(part) = n.first_cluster_match(&text[cursor..]) {
            self.offsets.push(cursor + part.start..cursor + part.end);
            cursor += part.end;
        }
    }

    fn controls(&mut self, ui: &Ui, r: Rect, t: Theme) -> bool {
        let total = self.offsets.len();
        let source = ui.ctx();
        let mut step = 0isize;
        if source.current_pass_index() == 0 && !Popup::is_any_open(source) {
            ui.input_mut(|i| {
                if i.focused && !i.pointer.any_pressed() {
                    if i.consume_key(Modifiers::SHIFT, Key::F3) {
                        step = -1;
                    } else if i.consume_key(Modifiers::NONE, Key::F3) {
                        step = 1;
                    }
                }
            });
        }
        for (left, shift, icon, tip) in [
            (56., -1, Icon::Up, "Предыдущее совпадение · Shift+F3"),
            (18., 1, Icon::Down, "Следующее совпадение · F3"),
        ] {
            let at = r.right_center() - vec2(left, 0.);
            if icon_button(ui, ("copy-match", self.key, shift), at, icon, tip, t).clicked() {
                step = shift;
            }
            #[cfg(test)]
            source.data_mut(|d| d.insert_temp(Id::unique(("match-button", shift)), at));
        }
        self.index = (self.index as isize + step).rem_euclid(total as isize) as usize;
        let title = if r.width() > 267. {
            "Совпадение "
        } else {
            ""
        };
        line(
            ui.painter(),
            r.left_center() + vec2(4., 0.),
            r.width() - 83.,
            format!("{title}{} из {total}", self.index + 1),
            normal(13.),
            t.soft,
        );
        #[cfg(test)]
        source.data_mut(|d| d.insert_temp(Id::unique("copy-match-position"), (self.index, total)));
        step != 0
    }
}

impl Matches {
    pub(in crate::ui::home::copies) fn mark_card(
        &mut self,
        ui: &Ui,
        area: &mut Rect,
        job: &mut text::LayoutJob,
        key: (ChatId, MsgId, bool),
        t: Theme,
        reveal: &mut bool,
    ) -> Option<usize> {
        self.card.update(&self.needle, &job.text, key);
        if self.card.offsets.is_empty() {
            return None;
        }
        if *reveal {
            self.card.index = 0;
        }
        if self.card.offsets.len() > 1 {
            let r = xy(area.left(), area.top() - 6., area.width(), 36.);
            *reveal |= self.card.controls(ui, r, t);
            area.min.y += 36.;
        }
        let hits = &self.card.offsets;
        // Keep navigation through every occurrence, while each formatted
        // paragraph needs only a bounded number of extra layout sections.
        let first = self
            .card
            .index
            .saturating_sub(MAX_MARKS / 2)
            .min(hits.len().saturating_sub(MAX_MARKS));
        let subset = &hits[first..(first + MAX_MARKS).min(hits.len())];
        let at = hits[self.card.index].start;
        Self::apply_marks(job, t, subset, (hits.len() > 1).then_some(at));
        Some(job.text[..at].chars().count())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn grapheme_matches_cover_complete_clusters_controls_and_expanding_letters() {
        for (s, q, expected) in [
            ("İ 👩🏽‍🔬 музыка", "🔬", "👩🏽‍🔬"),
            ("он 🇰🇿 тут", "🇰", "🇰🇿"),
            ("в 11 Съёмка", "съемка", "Съёмка"),
            ("зал\tожидания", "ЗАЛ ОЖИДАНИЯ", "зал\tожидания"),
            ("ÖİİABC", "\u{307}ab", "İAB"),
            ("ага ❤️‍🔥", "❤", "❤️‍🔥"),
            ("вот e\u{301}", "e", "e\u{301}"),
        ] {
            let mut n = Needle::default();
            n.replace(q);
            let ranges = n.highlights(s);
            assert_eq!(ranges.len(), 1, "{s}");
            assert_eq!(&s[ranges[0].clone()], expected);
        }
    }
    #[test]
    fn highlighted_sections_keep_all_styles_leading_space_and_character_offsets() {
        let t = Theme::new(&Prefs::default());
        let mut m = Matches::default();
        let mut job = text::LayoutJob::default();
        job.append(
            "👋🏾 до Съ",
            2.,
            TextFormat {
                font_id: bold(14.),
                ..Default::default()
            },
        );
        job.append(
            "ёмка и СЪЕМКА.",
            0.,
            TextFormat {
                italics: true,
                ..Default::default()
            },
        );
        let original = job.text.clone();
        m.begin("съЕмКА", 1);
        let first = m.mark(&mut job, t);
        assert_eq!(first, Some("👋🏾 до ".chars().count()));
        let parts = job
            .sections
            .iter()
            .map(|x| {
                (
                    &job.text[x.byte_range.start.0..x.byte_range.end.0],
                    x.format.background.a() > 0,
                    x.format.italics,
                    x.leading_space,
                )
            })
            .collect::<Vec<_>>();
        assert_eq!(original, job.text);
        assert_eq!(
            parts,
            vec![
                ("👋🏾 до ", false, false, 2.),
                ("Съ", true, false, 0.),
                ("ёмка", true, true, 0.),
                (" и ", false, true, 0.),
                ("СЪЕМКА", true, true, 0.),
                (".", false, true, 0.)
            ]
        );
        m.begin("отсутствует", 1);
        let same = job.clone();
        assert_eq!(m.mark(&mut job, t), None);
        assert_eq!(job, same);
    }
    #[test]
    fn empty_and_repetitive_queries_have_bounded_work() {
        let mut n = Needle::default();
        assert!(n.highlights("🙂").is_empty());
        n.replace("а");
        assert_eq!(n.highlights(&"АБ".repeat(700)).len(), MAX_MARKS);
        let spans = n.highlights("ааА");
        assert_eq!(spans.len(), 1);
        assert_eq!(spans[0], 0.."ааА".len());
    }
}

#[cfg(test)]
mod occurrences {
    use super::*;
    #[test]
    fn formatting_limit_does_not_hide_navigation_beyond_the_first_96_hits() {
        let mut m = Matches::default();
        let value = "🫱🏽‍🫲🏼 ".repeat(300);
        m.begin("🫲", 1);
        m.card.update(&m.needle, &value, (101, 22, false));
        assert_eq!(m.card.offsets.len(), 300);
        assert_eq!(&value[m.card.offsets[299].clone()], "🫱🏽‍🫲🏼");
        m.begin("слово", 1);
        assert!(m.card.offsets.is_empty());
    }
}
