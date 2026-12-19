//! Apply known deletions to the existing layout. The history journal
//! only exposes positions when no album boundary needs regrouping.
use super::*;

impl Viewport {
    pub(super) fn apply_removals(&mut self, h: &History, anchor: &mut Option<(MsgId, f64)>) {
        let previous = self.revision;
        while let Some(positions) = h.removal_after(self.revision) {
            self.remove_rows(positions, anchor);
            self.revision += 1;
        }
        if previous != self.revision {
            self.cache
                .retain(|_, bubble| bubble.source.is_none_or(|id| !h.deleted.contains(&id)));
        }
    }

    fn remove_rows(&mut self, positions: &[usize], anchor: &mut Option<(MsgId, f64)>) {
        let Some(&last) = self.indices.back() else {
            return;
        };
        if positions[0] > last {
            return;
        }
        let dense = last + 1 == self.indices.len();
        // Filtered messages consume history slots without occupying a row.
        // Album members are never targeted on this path.
        let selected: Vec<_> = positions
            .iter()
            .take_while(|&&i| i <= last)
            .filter_map(|&i| {
                if dense {
                    Some(i)
                } else {
                    self.indices.binary_search(&i).ok()
                }
            })
            .collect();
        for &i in &selected {
            let id = self.ids[i];
            self.cache.remove(&id);
            self.measured.remove(&id);
            if let Some(next) = self.ids.get(i + 1) {
                // A new date, avatar or sender boundary may start here.
                self.cache.remove(next);
            }
        }
        if let Some((id, _)) = *anchor
            && let Some(at) = self.find(id)
            && selected.binary_search(&at).is_ok()
        {
            // The line being read disappeared. Use its next surviving
            // neighbour, or the preceding line at the end of the chat.
            *anchor = ((at + 1)..self.ids.len())
                .chain((0..at).rev())
                .find(|i| selected.binary_search(i).is_err())
                .map(|i| (self.ids[i], 0.));
        }
        self.rows.remove_sorted(&selected);
        if let Some(&first) = selected.first() {
            if selected.last() == Some(&(first + selected.len() - 1)) {
                self.ids.drain(first..first + selected.len());
            } else {
                let mut targets = selected.iter().copied().peekable();
                let mut index = 0usize;
                self.ids.retain(|_| {
                    let keep = targets.next_if_eq(&index).is_none();
                    index += 1;
                    keep
                });
            }
        }
        if dense {
            self.indices.truncate(self.ids.len());
        } else {
            let mut cursor = 0;
            self.indices.retain_mut(|i| {
                while cursor < positions.len() && positions[cursor] < *i {
                    cursor += 1;
                }
                if positions.get(cursor) == Some(i) {
                    false
                } else {
                    *i -= cursor;
                    true
                }
            });
        }
        debug_assert_eq!(self.indices.len(), self.ids.len());
        debug_assert_eq!(self.rows.len(), self.ids.len());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn msg(id: i32) -> Message {
        Message {
            id,
            chat: 101,
            sender: 17,
            text: "привет".into(),
            ..Default::default()
        }
    }
    fn sync(v: &mut Viewport, h: &History, l: &Local) {
        let chat = Chat {
            id: 101,
            kind: Kind::User,
            ..Default::default()
        };
        v.sync(h, &chat, l, &Prefs::default(), 500., 640.);
    }
    #[test]
    fn prepend_edit_deletion_and_append_keep_real_heights_and_reading_position() {
        let mut h = History::default();
        h.page((401..=2100).map(msg).collect(), false, 0);
        let mut view = Viewport::default();
        let local = Local::default();
        sync(&mut view, &h, &local);
        h.page((1..=400).map(msg).collect(), true, 0);
        sync(&mut view, &h, &local);
        let row = view.find(1101).unwrap();
        view.rows.set(row, 159.);
        view.scroll.jump(view.rows.start(row) + 15.);
        let cached = Arc::new(Bubble::default());
        view.cache.insert(1101, Arc::clone(&cached));
        view.cache.insert(
            889,
            Arc::new(Bubble {
                source: Some(15),
                ..Default::default()
            }),
        );
        view.cache.insert(98, Arc::default());
        view.cache.insert(102, Arc::default());
        let old = view.revision;
        h.remove(&(1..=100).collect::<Vec<_>>());
        h.remove(&[
            101, 101, 240, 500, 501, 601, 700, 1502, 1504, 1506, 1600, 1601, 1700, 1800,
        ]);
        assert_eq!(h.removal_after(old).unwrap().len(), 100);
        h.update(111, |m| m.views = Some(15));
        h.upsert(msg(2101));
        sync(&mut view, &h, &local);
        assert_eq!(view.anchor(), Some((1101, 15.)));
        let now = view.find(1101).unwrap();
        assert_eq!(view.rows.start(now + 1) - view.rows.start(now), 159.);
        assert!(Arc::ptr_eq(&cached, &view.cache[&1101]));
        assert!(!view.cache.contains_key(&889));
        assert!(!view.cache.contains_key(&98) && !view.cache.contains_key(&102));
        assert!(view.indices.iter().copied().eq(0..h.len()));
        assert!(view.ids.iter().copied().eq(h.iter().map(|m| m.id)));
        h.remove(&[1100, 1101, 1102]);
        sync(&mut view, &h, &local);
        assert_eq!(view.anchor(), Some((1103, 0.)));
    }
    #[test]
    fn removed_rows_with_hidden_items_agree_with_rebuilding_from_scratch() {
        let mut h = History::default();
        h.page((100..=1000).map(msg).collect(), false, 0);
        let mut local = Local::default();
        local.hidden.extend((1..=1000).step_by(3).map(|i| (101, i)));
        let mut v = Viewport::default();
        sync(&mut v, &h, &local);
        assert!(v.ids.len() < h.len());
        for i in 0..30 {
            let ids = (0..13)
                .map(|j| 100 + (i * 71 + j * 7) % 901)
                .collect::<Vec<_>>();
            h.remove(&ids);
            if i == 3 {
                h.page((1..100).map(msg).collect(), true, 0);
            }
            if i % 2 == 0 {
                h.upsert(msg(1001 + i));
            }
            sync(&mut v, &h, &local);
            let mut all = Viewport::default();
            sync(&mut all, &h, &local);
            assert_eq!(all.ids, v.ids);
            assert_eq!(all.indices, v.indices);
            assert_eq!(all.rows.total(), v.rows.total());
        }
    }
}
