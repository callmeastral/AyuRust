//! Advance a search only on an intentional downward gesture near its last row.
//! In particular a short first page must not trigger a chain of network requests.
use super::*;

pub(super) fn scrolling_down(ui: &Ui, view: Rect) -> bool {
    ui.is_enabled()
        && ui.rect_contains_pointer(view)
        && ui.input(|i| {
            i.focused
                && !i.pointer.any_down()
                && !i.pointer.any_released()
                && i.events.iter().any(|event| {
                    matches!(event,
                        Event::MouseWheel {delta, modifiers, source, ..}
                        if delta.y < 0. && delta.y.abs() >= delta.x.abs() && modifiers.is_none()
                            && *source != MouseWheelSource::Momentum
                    )
                })
        })
}

impl Gallery {
    pub(super) fn query_matches(&self, input: &str) -> bool {
        let input = input.trim();
        match &self.tab {
            Shelf::FindGifs(q) => input == q.query || (q.category.is_some() && input.is_empty()),
            Shelf::Search { query, .. } => query == input,
            _ => input.is_empty(),
        }
    }
    pub(super) fn next_results(&self) -> Option<Shelf> {
        if self.pending.is_some() {
            return None;
        }
        match &self.tab {
            Shelf::FindGifs(_) => self.next_gifs(),
            Shelf::Search {
                query,
                emojis,
                offset,
            } => {
                let next = self.data.next.filter(|n| n > offset)?;
                Some(Shelf::Search {
                    query: query.clone(),
                    offset: next,
                    emojis: *emojis,
                })
            }
            _ => None,
        }
    }
    pub(super) fn can_advance(&self, input: &str) -> bool {
        self.live
            && self.error.is_empty()
            && self.pending.is_none()
            && self.query_matches(input)
            && !self.data.items.is_empty()
            && self.chosen.is_none()
    }
    pub(super) fn is_continuation(&self, tab: &Shelf) -> bool {
        match (tab, &self.tab) {
            (
                Shelf::Search {
                    query,
                    offset,
                    emojis,
                },
                Shelf::Search {
                    query: old,
                    emojis: old_emojis,
                    ..
                },
            ) => {
                *offset > 0
                    && Some(*offset) == self.data.next
                    && query == old
                    && emojis == old_emojis
            }
            (Shelf::FindGifs(q), Shelf::FindGifs(old)) => {
                !q.offset.is_empty()
                    && q.query == old.query
                    && q.category == old.category
                    && self.data.gifs.as_ref().and_then(|v| v.next.as_ref()) == Some(&q.offset)
            }
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn search(query: &str, offset: i32, emojis: bool) -> Shelf {
        Shelf::Search {
            query: query.into(),
            offset,
            emojis,
        }
    }
    #[test]
    fn media_pages_offsets_belong_to_a_specific_query_and_content_type() {
        let mut g = Gallery {
            tab: search("кот", 0, false),
            live: true,
            data: Collection {
                next: Some(51),
                items: vec![StickerItem {
                    id: 18,
                    ..Default::default()
                }],
                ..Default::default()
            },
            ..Default::default()
        };
        assert_eq!(g.next_results(), Some(search("кот", 51, false)));
        assert!(g.is_continuation(&search("кот", 51, false)));
        assert!(!g.is_continuation(&search("кот", 51, true)));
        assert!(!g.is_continuation(&search("лис", 51, false)));
        assert!(!g.is_continuation(&search("кот", 52, false)));
        assert!(g.can_advance(" кот "));
        assert!(!g.can_advance("котик"));
        g.pending = Some(51);
        assert!(!g.can_advance("кот"));
        assert!(g.next_results().is_none());
        g.pending = None;
        g.tab = search("кот", 51, false);
        assert!(g.next_results().is_none());
        g.data.next = Some(49);
        assert!(g.next_results().is_none());
    }
}
