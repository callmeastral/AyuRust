use super::*;
use EntityType as T;
use std::ops::Range;

impl EntityType {
    fn exclusive(&self) -> bool {
        matches!(self, T::Code | T::Pre(_))
    }
    fn family(&self) -> u8 {
        match self {
            T::Quote | T::CollapsedQuote => 0,
            T::Link(_) | T::Mention(_) | T::AutoLink(_) => 1,
            T::CustomEmoji(_) => 2,
            T::Code | T::Pre(_) => 3,
            T::Bold => 4,
            T::Italic => 5,
            T::Strike => 6,
            T::Underline => 7,
            T::Spoiler => 8,
        }
    }
    pub fn same_style(&self, other: &Self) -> bool {
        self.family() == other.family()
    }
}
impl Entity {
    pub fn overlaps(&self, r: &Range<usize>) -> bool {
        self.start < r.end && r.start < self.end
    }
    pub fn covers(&self, r: &Range<usize>) -> bool {
        self.start <= r.start && r.end <= self.end
    }
}

fn normalize(spans: &mut Vec<Entity>) {
    spans.retain(|e| e.start < e.end);
    spans.sort_by_key(|e| (e.kind.family(), e.start, e.end));
    spans.dedup_by(|later, first| {
        if later.kind == first.kind
            && later.start <= first.end
            && !matches!(first.kind, T::CustomEmoji(_) | T::Mention(_))
        {
            first.end = first.end.max(later.end);
            true
        } else {
            false
        }
    });
}

impl Draft {
    /// The editor stores byte offsets so UTF-8 slices are direct and cheap.
    /// The egui and Telegram adapters convert at the edges.
    pub fn edit_text(&mut self, r: Range<usize>, insert: &str) {
        if self.text.get(r.clone()).is_none() {
            return;
        }
        let edge = |n: usize| {
            if n <= r.start {
                n
            } else if n < r.end {
                r.start
            } else {
                n - r.len()
            }
        };
        self.entities.retain_mut(|e| {
            if matches!(e.kind, T::CustomEmoji(_) | T::Mention(_) | T::AutoLink(_))
                && e.overlaps(&r)
            {
                return false;
            }
            let replaced = e.start == r.start && e.end == r.end && !r.is_empty();
            let a = edge(e.start);
            let b = edge(e.end);
            if a == b && !replaced {
                return false;
            }
            e.start = a + if a >= r.start && !replaced {
                insert.len()
            } else {
                0
            };
            e.end = b + if b > r.start || replaced {
                insert.len()
            } else {
                0
            };
            e.start < e.end
        });
        self.text.replace_range(r, insert);
    }
    pub fn styled(&self, selection: &Range<usize>, tag: &T) -> bool {
        self.entities
            .iter()
            .any(|e| e.kind.same_style(tag) && e.covers(selection))
    }
    pub fn format_range(
        &mut self,
        mut range: Range<usize>,
        style: Option<T>,
    ) -> Result<(), &'static str> {
        let selected = self
            .text
            .get(range.clone())
            .ok_or("Выделите текст заново")?;
        if selected.trim().is_empty() {
            return Err("Сначала выделите текст");
        }
        if matches!(style, Some(T::Quote)) {
            let before = &self.text[..range.start];
            range.start = before.rfind('\n').map_or(0, |n| n + 1);
            let end = before.len() + selected.trim_end_matches('\n').len();
            range.end = self.text[end..]
                .find('\n')
                .map_or(self.text.len(), |n| end + n);
        }
        let mut next = Vec::with_capacity(self.entities.len() + 1);
        let remove = style.as_ref().is_none_or(|kind| {
            !matches!(kind,T::Link(url)if !url.is_empty()) && self.styled(&range, kind)
        });
        for span in &self.entities {
            let affected = style.as_ref().is_none_or(|k| {
                k.same_style(&span.kind) || !remove && (k.exclusive() || span.kind.exclusive())
            });
            if !span.overlaps(&range) || !affected {
                next.push(span.clone());
                continue;
            }
            // URL and custom emoji entities are indivisible.
            if matches!(
                span.kind,
                T::Link(_) | T::AutoLink(_) | T::Mention(_) | T::CustomEmoji(_)
            ) {
                continue;
            }
            if span.start < range.start {
                next.push(Entity {
                    end: range.start,
                    ..span.clone()
                });
            }
            if span.end > range.end {
                next.push(Entity {
                    start: range.end,
                    ..span.clone()
                });
            }
        }
        if !remove && let Some(kind) = style {
            next.push(Entity {
                start: range.start,
                end: range.end,
                kind,
            });
        }
        normalize(&mut next);
        if next.len() > 100 {
            return Err("Слишком много фрагментов с форматированием");
        }
        self.entities = next;
        Ok(())
    }

    /// Telegram accepts nesting but not crossing intervals. More specific
    /// formatting is split at any boundary it would cross. Keep explicit links,
    /// block quotes and custom emoji intact.
    pub fn visible_entities(&self) -> Result<Vec<Entity>, &'static str> {
        if self.entities.is_empty() {
            return Ok(Vec::new());
        }
        if self.entities.len() > 512 {
            return Err("Слишком много фрагментов");
        }
        let mut source = self.entities.clone();
        normalize(&mut source);
        let mut result: Vec<Entity> = Vec::new();
        for span in source {
            if matches!(span.kind, T::AutoLink(_)) {
                continue;
            }
            self.text
                .get(span.start..span.end)
                .ok_or("Текст изменился. Снимите форматирование")?;
            let mut cuts = vec![span.start, span.end];
            let range = span.start..span.end;
            for outer in &result {
                if !outer.overlaps(&range) {
                    continue;
                }
                if span.kind.exclusive() || outer.kind.exclusive() {
                    return Err("Моноширинный текст не совмещается с другими стилями");
                }
                if outer.covers(&range) || span.covers(&(outer.start..outer.end)) {
                    continue;
                }
                if span.kind.family() <= 2 {
                    return Err("Выделите всю ссылку или всю цитату");
                }
                if outer.start > span.start && outer.start < span.end {
                    cuts.push(outer.start);
                }
                if outer.end > span.start && outer.end < span.end {
                    cuts.push(outer.end);
                }
            }
            cuts.sort_unstable();
            cuts.dedup();
            for pair in cuts.windows(2) {
                let start = pair[0];
                let end = start + self.text[start..pair[1]].trim_end().len();
                if start >= end {
                    continue;
                }
                result.push(Entity {
                    start,
                    end,
                    kind: span.kind.clone(),
                });
                if result.len() > 100 {
                    return Err("Упростите форматирование сообщения");
                }
            }
        }
        result.sort_by_key(|s| (s.start, std::cmp::Reverse(s.end), s.kind.family()));
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn edits_across_repeated_text_preserve_the_correct_bytes() {
        let mut d = Draft {
            text: "яя😀яя".to_owned(),
            ..Default::default()
        };
        d.format_range(2..10, Some(T::Bold)).unwrap();
        d.edit_text(0..0, "я");
        assert_eq!((d.entities[0].start, d.entities[0].end), (4, 12));
        d.edit_text(6..10, "парк");
        assert_eq!(&d.text[d.entities[0].start..d.entities[0].end], "япаркя");
        d.edit_text(0..6, "");
        assert_eq!(d.entities[0].start, 0);
        assert_eq!(&d.text[..d.entities[0].end], "паркя");
        d.edit_text(0..d.text.len(), "");
        assert!(d.entities.is_empty());
    }
    #[test]
    fn overlapping_formats_are_split_without_crossing_ranges() {
        let mut d = Draft {
            text: "0123456789".into(),
            ..Default::default()
        };
        d.format_range(0..6, Some(T::Bold)).unwrap();
        d.format_range(4..9, Some(T::Italic)).unwrap();
        let spans = d.visible_entities().unwrap();
        assert_eq!(spans.len(), 3);
        assert_eq!((spans[1].start, spans[1].end), (4, 6));
        d.format_range(2..4, Some(T::Bold)).unwrap();
        assert!(!d.styled(&(2..4), &T::Bold));
        d.format_range(1..8, Some(T::Code)).unwrap();
        for s in d.visible_entities().unwrap() {
            if s.kind != T::Code {
                assert!(!s.overlaps(&(1..8)));
            }
        }
    }
    #[test]
    fn quote_extends_to_complete_lines_and_clear_only_removes_selected_part() {
        let mut d = Draft {
            text: "one\ntwo\nthree".to_owned(),
            ..Default::default()
        };
        d.format_range(5..6, Some(T::Quote)).unwrap();
        assert_eq!(
            d.entities[0],
            Entity {
                start: 4,
                end: 7,
                kind: T::Quote
            }
        );
        d.format_range(0..13, Some(T::Bold)).unwrap();
        d.format_range(4..7, None).unwrap();
        assert_eq!(d.entities.len(), 2);
        assert!(d.styled(&(0..3), &T::Bold) && d.styled(&(8..13), &T::Bold));
    }
}
