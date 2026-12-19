//! Installed pack covers for the quick picker. Their independent request must
//! never replace Recent, Favorites, a search result or the selected pack.
use super::*;

#[derive(Default)]
pub(super) struct Shortcuts {
    pub packs: Vec<Pack>,
    pub scroll: Scroll,
    pub waiting: Option<Ticket>,
    fresh: Option<Instant>,
    retry_after: Option<Instant>,
    pub reveal: Option<String>,
}

impl Shortcuts {
    pub(super) fn current(&self) -> bool {
        self.fresh.is_some_and(|until| Instant::now() < until)
    }

    fn remember(&mut self, page: &Collection) {
        let mut seen = HashSet::new();
        self.packs = page
            .packs
            .iter()
            .filter(|p| !p.emojis && !p.archived && !p.slug.is_empty() && seen.insert(p.id))
            .cloned()
            .collect();
        self.fresh = Some(Instant::now() + Duration::from_secs(180));
        self.retry_after = None;
    }

    fn failed(&mut self) {
        self.retry_after = Some(Instant::now() + Duration::from_secs(30));
    }
}

impl Desk {
    pub(super) fn warm_sticker_bar(&mut self) {
        let s = &self.stickers.shortcuts;
        if !self.emoji_open
            || self.obscured
            || !self.stickers.live
            || s.current()
            || s.waiting.is_some()
            || s.retry_after.is_some_and(|t| Instant::now() < t)
            || !matches!(
                self.stickers.tab,
                Shelf::Recent | Shelf::Favorites | Shelf::Pack(_)
            )
        {
            return;
        }
        self.stickers.shortcuts.waiting = Some(self.request(Request::Stickers(Shelf::Packs)));
    }

    pub(super) fn cancel_sticker_bar(&mut self) {
        if let Some(ticket) = self.stickers.shortcuts.waiting.take() {
            self.cancel_read(ticket);
        }
    }

    pub(in crate::ui::home) fn clear_sticker_bar(&mut self) {
        self.cancel_sticker_bar();
        self.stickers.shortcuts = Shortcuts::default();
    }

    pub(in crate::ui::home) fn sticker_bar_reply(
        &mut self,
        ticket: Ticket,
        result: &Result<Reply, String>,
        prefs: &Prefs,
    ) -> bool {
        let background = self.stickers.shortcuts.waiting == Some(ticket);
        if !background && self.stickers.pending != Some(ticket) {
            return false;
        }
        if background {
            self.stickers.shortcuts.waiting = None;
        }
        if self.obscured || prefs.streamer {
            self.clear_sticker_bar();
            if !background {
                self.stickers.pending = None;
            }
            return true;
        }
        if self.stickers.live && (!background || self.emoji_open) {
            if let Ok(Reply::Stickers(page)) = result {
                self.stickers.shortcuts.remember(page);
                if let Shelf::Pack(name) = &self.stickers.tab {
                    self.stickers.shortcuts.reveal = Some(name.clone());
                }
            } else {
                self.stickers.shortcuts.failed();
            }
        }
        background
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn opening() -> (Desk, Context, Prefs) {
        let mut d = Desk::demo(&Options::parse(["--demo".to_string()].into_iter()));
        let prefs = Prefs::default();
        d.picker_scene("quick-stickers", &prefs);
        (d, Context::default(), prefs)
    }
    fn pending_lists(d: &Desk) -> usize {
        d.queue
            .iter()
            .filter(|(_, r)| matches!(r, Request::Stickers(Shelf::Packs)))
            .count()
    }

    #[test]
    fn the_cover_list_and_recent_results_are_independent_in_either_order() {
        for first in [false, true] {
            let (mut d, ctx, p) = opening();
            let bar = d.stickers.shortcuts.waiting.unwrap();
            assert_ne!(d.stickers.pending, Some(bar));
            if first {
                let i = d.queue.iter().position(|(t, _)| *t == bar).unwrap();
                d.queue.swap(0, i);
            }
            d.dispatch(&ctx, &p, None);
            assert_eq!(d.stickers.data.items.len(), 24);
            assert_eq!(d.stickers.shortcuts.packs.len(), 3);
            assert!(d.stickers.data.packs.is_empty());
            assert_eq!(d.stickers.tab, Shelf::Recent);
            assert!(d.stickers.shortcuts.waiting.is_none());
            assert!(d.stickers.pending.is_none());
            d.warm_sticker_bar();
            assert_eq!(pending_lists(&d), 0);
        }
    }

    #[test]
    fn opening_the_list_reuses_the_pending_request_then_the_cached_result() {
        let (mut d, ctx, p) = opening();
        let fetching = d.stickers.shortcuts.waiting.unwrap();
        d.load_shelf(Shelf::Packs);
        assert_eq!(pending_lists(&d), 1);
        assert_eq!(d.stickers.pending, Some(fetching));
        assert!(d.stickers.shortcuts.waiting.is_none());
        d.dispatch(&ctx, &p, None);
        assert_eq!(d.stickers.data.packs.len(), 3);
        assert!(d.stickers.shortcuts.current());
        d.load_shelf(Shelf::Pack("paper1".into()));
        d.dispatch(&ctx, &p, None);
        assert_eq!(d.stickers.data.items.len(), 8);
        assert_eq!(d.stickers.data.info.as_ref().unwrap().title, "Мишки");
        d.load_shelf(Shelf::Packs);
        assert_eq!(pending_lists(&d), 0);
        assert_eq!(d.stickers.data.packs.len(), 3);
        assert!(d.stickers.data.items.is_empty());
    }

    #[test]
    fn closing_the_popup_cancels_background_work_and_ignores_late_replies() {
        let (mut d, _, p) = opening();
        let late = d.stickers.shortcuts.waiting.unwrap();
        let original = d.simulate(&Request::Stickers(Shelf::Packs));
        d.emoji_open = false;
        d.close_shelf();
        assert_eq!(pending_lists(&d), 0);
        assert!(!d.sticker_bar_reply(late, &original, &p));
        assert!(d.stickers.shortcuts.packs.is_empty());
    }

    #[test]
    fn changing_installed_packs_expires_covers_and_ignores_the_previous_ticket() {
        let (mut d, ctx, p) = opening();
        let old = d.stickers.shortcuts.waiting.unwrap();
        d.packs_changed(false, &p);
        d.warm_sticker_bar();
        assert_eq!(pending_lists(&d), 1);
        let now = d.stickers.shortcuts.waiting.unwrap();
        assert_ne!(old, now);
        assert!(!d.sticker_bar_reply(old, &Err("late".into()), &p));
        d.dispatch(&ctx, &p, None);
        assert!(d.stickers.shortcuts.current());
        d.packs_changed(true, &p);
        assert!(d.stickers.shortcuts.current());
        d.packs_changed(false, &p);
        assert!(d.stickers.shortcuts.packs.is_empty());
    }

    #[test]
    fn private_modes_do_not_cache_incoming_pack_names() {
        for locked in [true, false] {
            let (mut d, ctx, mut p) = opening();
            d.obscured = locked;
            p.streamer = !locked;
            d.dispatch(&ctx, &p, None);
            assert!(d.stickers.shortcuts.packs.is_empty());
            assert!(d.stickers.shortcuts.waiting.is_none());
            assert!(!d.stickers.shortcuts.current());
        }
    }

    #[test]
    fn a_cover_fetch_failure_does_not_break_recent_or_retry_on_every_frame() {
        let (mut d, ctx, p) = opening();
        let id = d.stickers.shortcuts.waiting.unwrap();
        assert!(d.sticker_bar_reply(id, &Err("network".into()), &p));
        d.cancel_read(id);
        d.dispatch(&ctx, &p, None);
        assert!(!d.stickers.data.items.is_empty());
        assert!(d.stickers.error.is_empty());
        for _ in 0..60 {
            d.warm_sticker_bar();
        }
        assert_eq!(pending_lists(&d), 0);
        d.load_shelf(Shelf::Packs);
        assert_eq!(pending_lists(&d), 1);
    }

    #[test]
    fn the_index_excludes_archived_emoji_duplicate_and_invalid_packs() {
        let (mut d, _, _) = opening();
        let Ok(Reply::Stickers(mut page)) = d.simulate(&Request::Stickers(Shelf::Packs)) else {
            panic!()
        };
        page.packs[0].archived = true;
        page.packs[2].emojis = true;
        page.packs.push(page.packs[1].clone());
        page.packs.push(Pack::default());
        d.stickers.shortcuts.remember(&page);
        assert_eq!(d.stickers.shortcuts.packs.len(), 1);
        assert_eq!(d.stickers.shortcuts.packs[0].slug, "paper1");
    }
}

#[cfg(test)]
#[test]
fn foreground_pack_request_must_not_repopulate_a_hidden_gallery() {
    let mut d = Desk::demo(&Options::parse(["--demo".into()].into_iter()));
    let mut p = Prefs::default();
    d.picker_scene("quick-packs", &p);
    p.streamer = true;
    d.dispatch(&Context::default(), &p, None);
    assert!(d.stickers.pending.is_none());
    assert!(d.stickers.data.packs.is_empty());
    assert!(d.stickers.shortcuts.packs.is_empty());
}
