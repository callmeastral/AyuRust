//! Sticker suggestions for a single emoji. Matching runs locally on the
//! user's recent and starred shelves. The draft never becomes an automatic
//! search query. Clicking the separate search action is the only exception.
use super::*;
use crate::ui::emoji;
use unicode_segmentation::UnicodeSegmentation;

const RECENT: usize = 0;
const STARS: usize = 1;
const MAX: usize = 12;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct Hint {
    chat: ChatId,
    top: Option<MsgId>,
    face: usize,
}

fn single(d: &Draft) -> Option<usize> {
    if d.text.is_empty()
        || d.text.len() > 64
        || d.edit.is_some()
        || d.scheduled.is_some()
        || d.effect.is_some()
        || d.delivery.is_some()
        || d.caption_target.is_some()
        || !d.files.is_empty()
        || !d.entities.is_empty()
        || d.repeat.is_some()
    {
        return None;
    }
    emoji::graphical(&d.text)
}
fn base(mut id: usize) -> usize {
    let all = emoji::entries();
    while id > 0 && all[id].category == u8::MAX {
        id -= 1;
    }
    id
}
#[derive(Default)]
struct Index {
    ticket: Option<Ticket>,
    fresh_until: Option<Instant>,
    entries: Vec<(Vec<usize>, StickerItem)>,
}
impl Index {
    fn update(&mut self, page: &Collection) {
        self.entries.clear();
        for item in page
            .items
            .iter()
            .filter(|v| !v.gif && !v.web && v.custom.is_none() && v.id != 0)
            .take(256)
        {
            let ids: Vec<_> = item
                .emoji
                .graphemes(true)
                .take(8)
                .filter_map(emoji::find)
                .map(base)
                .collect();
            if !ids.is_empty() {
                self.entries.push((ids, item.clone()));
            }
        }
        self.fresh_until = Some(Instant::now() + Duration::from_secs(180));
    }
}
#[derive(Default)]
pub(in crate::ui::home) struct Hints {
    library: [Index; 2],
    shown: Option<Hint>,
    dismissed: Option<Hint>,
    panel: Option<Rect>,
    sending: Option<(Ticket, Hint)>,
    pub(super) visible: Vec<StickerItem>,
    dirty: bool,
}
impl Hints {
    pub(in crate::ui::home) fn over(&self, ctx: &Context) -> bool {
        self.panel
            .is_some_and(|r| ctx.pointer_interact_pos().is_some_and(|p| r.contains(p)))
    }
    pub(in crate::ui::home) fn edited(&mut self) {
        self.sending = None;
        self.dismissed = None;
        self.hide();
    }
    pub(in crate::ui::home) fn dismiss(&mut self) -> bool {
        let Some(value) = self.shown else {
            return false;
        };
        self.dismissed = Some(value);
        self.hide();
        true
    }
    fn hide(&mut self) {
        self.shown = None;
        self.panel = None;
        self.visible.clear();
    }
    fn collect(&mut self, hint: Hint) {
        if self.shown == Some(hint) && !self.dirty {
            return;
        }
        self.shown = Some(hint);
        self.visible.clear();
        self.dirty = false;
        let target = base(hint.face);
        for list in &self.library {
            for (faces, item) in &list.entries {
                if faces.contains(&target) && !self.visible.iter().any(|v| v.id == item.id) {
                    self.visible.push(item.clone());
                    if self.visible.len() >= MAX {
                        return;
                    }
                }
            }
        }
    }
    pub(super) fn posted(&mut self, ticket: Ticket, hint: Option<Hint>) {
        self.sending = hint.map(|h| (ticket, h));
        self.hide();
    }
    pub(super) fn refresh_stars(&mut self) {
        self.library[STARS].fresh_until = None;
        self.library[STARS].entries.clear();
        self.dirty = true;
    }
    pub(in crate::ui::home) fn received(
        &mut self,
        ticket: Ticket,
        shelf: &Shelf,
        result: &Result<Reply, String>,
        gallery: bool,
    ) -> bool {
        let idx = match shelf {
            Shelf::Recent => RECENT,
            Shelf::Favorites => STARS,
            _ => return false,
        };
        let dest = &mut self.library[idx];
        let own = dest.ticket == Some(ticket);
        if !(own || gallery) {
            return false;
        }
        if own {
            dest.ticket = None;
        }
        if let Ok(Reply::Stickers(page)) = result {
            dest.update(page);
            self.dirty = true;
        } else if own {
            dest.fresh_until = Some(Instant::now() + Duration::from_secs(30));
        }
        own
    }
}
impl Desk {
    pub(in crate::ui) fn clear_sticker_hints(&mut self) {
        let hints = std::mem::take(&mut self.sticker_hints);
        for deck in hints.library {
            if let Some(t) = deck.ticket {
                self.cancel_read(t);
            }
        }
    }
    fn hint_target(&self, c: &Chat, prefs: &Prefs) -> Option<Hint> {
        if self.active != Some(c.id)
            || !prefs.sticker_hints
            || prefs.streamer
            || self.obscured
            || c.left
            || !self.thread_writable(c.id)
            || self.posting_issue(c.id, Limit::Stickers, true).is_some()
        {
            return None;
        }
        Some(Hint {
            chat: c.id,
            top: self.threads.current.as_ref().map(|v| v.top),
            face: single(&self.draft)?,
        })
    }
    pub(in crate::ui::home) fn finish_sticker_hint(
        &mut self,
        ticket: Ticket,
        delivered: bool,
        ctx: &Context,
        prefs: &Prefs,
    ) {
        if delivered {
            self.sticker_hints.library[RECENT].fresh_until = None;
        }
        let Some((sent, hint)) = self.sticker_hints.sending else {
            return;
        };
        if sent != ticket {
            return;
        }
        self.sticker_hints.sending = None;
        if !delivered
            || self.active != Some(hint.chat)
            || self.threads.current.as_ref().map(|v| v.top) != hint.top
            || single(&self.draft) != Some(hint.face)
        {
            return;
        }
        self.draft.text.clear();
        self.editor.reset(ctx);
        self.typed(hint.chat, ctx);
        self.draft_input(ctx, prefs);
    }

    fn load_hint_library(&mut self) {
        let now = Instant::now();
        for (i, shelf) in [Shelf::Recent, Shelf::Favorites].into_iter().enumerate() {
            let entry = &self.sticker_hints.library[i];
            if entry.ticket.is_none()
                && entry.fresh_until.is_none_or(|end| end <= now)
                && !(self.stickers.pending.is_some() && self.stickers.tab == shelf)
            {
                let ticket = self.request(Request::Stickers(shelf));
                self.sticker_hints.library[i].ticket = Some(ticket);
            }
        }
    }

    fn choose_hint(&mut self, key: Hint, doc: i64, review: bool, prefs: &Prefs) {
        if self.sticker_hints.shown != Some(key)
            || self.sheet.open()
            || self.emoji_open
            || self
                .chats
                .get(&key.chat)
                .and_then(|c| self.hint_target(c, prefs))
                != Some(key)
        {
            return;
        }
        let Some(item) = self
            .sticker_hints
            .visible
            .iter()
            .find(|v| v.id == doc)
            .cloned()
        else {
            return;
        };
        self.close_shelf();
        self.stickers.target = Some((key.chat, key.top));
        self.stickers.live = true;
        self.stickers.data.items = self.sticker_hints.visible.clone();
        self.stickers.query = emoji::entries()[key.face].value.to_owned();
        self.stickers.tab = Shelf::Search {
            query: self.stickers.query.clone(),
            offset: 0,
            emojis: false,
        };
        self.stickers.choose(Some(item));
        self.stickers.suggested = Some(key);
        if review || prefs.confirm_quick_media {
            self.sticker_hints.hide();
            self.sheet = Sheet::StickerReview;
        } else if self.send_chosen(prefs) {
            self.focus_composer = true;
        } else {
            self.close_shelf();
        }
    }
}

impl Desk {
    pub(in crate::ui::home) fn sticker_hint_row(
        &mut self,
        ui: &Ui,
        anchor: Rect,
        id: Id,
        c: &Chat,
        t: Theme,
        prefs: &Prefs,
    ) {
        let ctx = ui.ctx();
        let offline = self.offline();
        let Some(key) = self.hint_target(c, prefs) else {
            self.sticker_hints.hide();
            self.sticker_hints.dismissed = None;
            return;
        };
        if self.sheet.open()
            || self.emoji_open
            || self.sticker_hints.dismissed == Some(key)
            || self.sticker_hints.sending.is_some()
            || Popup::is_any_open(ctx)
            || !offline
                && (!ctx.input(|i| i.focused)
                    || !ui.memory(|m| m.has_focus(id)) && !self.sticker_hints.over(ctx))
        {
            self.sticker_hints.hide();
            return;
        }
        self.load_hint_library();
        let hints = &mut self.sticker_hints;
        hints.collect(key);
        if hints.visible.is_empty() && hints.library.iter().any(|v| v.ticket.is_some()) {
            hints.panel = None;
            return;
        }
        let max = anchor.width().min(532.);
        if max < 136. {
            hints.panel = None;
            return;
        }
        let limit = ((max - 16.) / 72.).floor().max(1.) as usize;
        let n = limit.min(hints.visible.len());
        let wanted = (n as f32 * 72. + 16.).max(if n == 0 { 241. } else { 252. });
        let height = if n == 0 { 46. } else { 117. };
        let r = xy(
            anchor.left(),
            anchor.top() - height - 7.,
            wanted.min(max),
            height,
        );
        hints.panel = Some(r);
        let mut choose = None;
        let mut find = false;
        let mut close = false;
        Area::new(Id::unique(("by-emoji", key.chat, key.top, key.face)))
            .movable(false)
            .order(Order::Foreground)
            .fixed_pos(r.min)
            .show(ctx, |ui| {
                ui.set_min_size(r.size());
                let p = ui.painter().clone();
                soft_rect(&p, r, 16, t.panel, t.border);
                let y = r.top() + if n == 0 { 23. } else { 20. };
                close = icon_button(
                    ui,
                    "close-sticker-hints",
                    pos2(r.right() - 22., y),
                    Icon::Close,
                    "Скрыть · Esc",
                    t,
                )
                .clicked();
                let x = if n == 0 {
                    r.left() + 7.
                } else {
                    r.right() - 110.
                };
                let area = xy(x, y - 15., r.right() - 43. - x, 30.);
                let more = hit(ui, "search-sticker-hints", area);
                if more.hovered() {
                    p.rect_filled(area, 9, t.hover);
                }
                icon(&p, Icon::Search, pos2(area.left() + 13., y), 15., t.accent);
                line(
                    &p,
                    pos2(area.left() + 25., y),
                    area.width() - 28.,
                    if n == 0 {
                        if r.width() >= 210. {
                            "Найти стикеры"
                        } else {
                            "Поиск"
                        }
                    } else {
                        "Ещё"
                    },
                    bold(13.),
                    t.accent,
                );
                let face = emoji::entries()[key.face].value;
                if n == 0 && r.width() >= 226. {
                    text(
                        &p,
                        pos2(area.right() - 20., y),
                        Align2::CENTER_CENTER,
                        face,
                        normal(17.),
                        t.text,
                    );
                }
                find = more
                    .on_hover_text("Найти по этому эмодзи в Telegram")
                    .clicked();
                if n == 0 {
                    return;
                }
                if r.width() >= 201. {
                    line(
                        &p,
                        pos2(r.left() + 13., y),
                        x - r.left() - 15.,
                        "Стикеры",
                        bold(14.),
                        t.text,
                    );
                }
                if r.width() >= 230. {
                    text(
                        &p,
                        pos2(r.left() + 96., y),
                        Align2::CENTER_CENTER,
                        face,
                        normal(16.),
                        t.text,
                    );
                }
                let width = ((r.width() - 16.) / n as f32).min(76.);
                for (j, item) in hints.visible.iter().take(n).enumerate() {
                    let tile = xy(r.left() + 8. + j as f32 * width, r.top() + 38., width, 71.);
                    let resp = hit(ui, ("suggest-sticker", item.id), tile);
                    if resp.hovered() {
                        p.rect_filled(tile, 10, t.selected);
                    }
                    draw(
                        &mut self.images,
                        &p,
                        tile.shrink(5.),
                        item,
                        t,
                        offline,
                        resp.hovered() && prefs.animate_stickers,
                    );
                    if !self.media_hold.tile(&resp, r, hold::Grid::Hints, j, item) {
                        continue;
                    }
                    if resp.clicked() || resp.secondary_clicked() {
                        choose = Some((item.id, resp.secondary_clicked()));
                    }
                    resp.on_hover_text(if prefs.confirm_quick_media {
                        "Посмотреть стикер"
                    } else {
                        "Отправить · ПКМ для просмотра"
                    });
                }
            });
        if close {
            self.sticker_hints.dismiss();
            self.focus_composer = true;
        } else if find {
            self.sticker_hints.hide();
            self.find_by_emoji(key.face);
        } else if let Some((doc, review)) = choose {
            self.choose_hint(key, doc, review, prefs);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> (Desk, Hint, Prefs, Context) {
        let mut d = Desk::demo(&Options::parse(["--demo".into()].into_iter()));
        let p = Prefs::default();
        let ctx = Context::default();
        d.draft.text = "😊".into();
        let key = d.hint_target(&d.chats[&d.active.unwrap()], &p).unwrap();
        d.load_hint_library();
        d.dispatch(&ctx, &p, None);
        d.sticker_hints.collect(key);
        (d, key, p, ctx)
    }
    #[test]
    fn base_skin_tones_deduplicate_and_ignore_animation_files_and_invalid_contexts() {
        let data = Collection {
            items: vec![
                StickerItem {
                    id: 17,
                    emoji: "👍".into(),
                    ..Default::default()
                },
                StickerItem {
                    id: 19,
                    emoji: "❤️👍🏾".into(),
                    ..Default::default()
                },
                StickerItem {
                    id: 0,
                    emoji: "👍".into(),
                    ..Default::default()
                },
                StickerItem {
                    id: 20,
                    emoji: "👍".into(),
                    gif: true,
                    ..Default::default()
                },
                StickerItem {
                    id: 21,
                    emoji: "👍".into(),
                    web: true,
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let mut sh = Hints::default();
        for index in &mut sh.library {
            index.update(&data);
        }
        let key = Hint {
            chat: 8,
            top: None,
            face: emoji::find("👍🏻").unwrap(),
        };
        sh.collect(key);
        assert_eq!(
            sh.visible.iter().map(|v| v.id).collect::<Vec<_>>(),
            [17, 19]
        );
        let mut draft = Draft {
            text: "😊".to_string(),
            ..Default::default()
        };
        assert_eq!(single(&draft), emoji::find("😊"));
        draft.text.push(' ');
        assert!(single(&draft).is_none());
        draft.text = "😊😊".into();
        assert!(single(&draft).is_none());
        draft.text = "😊".into();
        draft.scheduled = Some(30000);
        assert!(single(&draft).is_none());
        draft.scheduled = None;
        draft.edit = Some(58);
        assert!(single(&draft).is_none());
    }
    #[test]
    fn suggested_send_receipt_cannot_clear_a_new_draft_or_follow_a_changed_chat() {
        let (mut d, key, p, ctx) = fixture();
        d.choose_hint(key, 1, false, &p);
        let (ticket, _) = d.sticker_hints.sending.unwrap();
        d.draft.text = "Другое сообщение".into();
        d.typed(key.chat, &ctx);
        d.finish_sticker_hint(ticket, true, &ctx, &p);
        assert_eq!(d.draft.text, "Другое сообщение");
        let (mut d, key, p, ctx) = fixture();
        d.choose_hint(key, 1, false, &p);
        let (ticket, _) = d.sticker_hints.sending.unwrap();
        d.finish_sticker_hint(ticket + 1, true, &ctx, &p);
        assert_eq!(d.draft.text, "😊");
        d.finish_sticker_hint(ticket, false, &ctx, &p);
        assert_eq!(d.draft.text, "😊");
        let (mut d, key, p, _) = fixture();
        d.select(102);
        d.draft.text = "😊".into();
        d.choose_hint(key, 1, false, &p);
        assert!(
            !d.queue
                .iter()
                .any(|(_, r)| matches!(r, Request::SendSticker { .. }))
        );
    }
    #[test]
    fn no_draft_is_used_as_an_automatic_search_and_canceled_responses_are_ignored() {
        let (mut d, key, mut p, _) = fixture();
        d.clear_sticker_hints();
        d.queue.clear();
        d.load_hint_library();
        d.load_hint_library();
        assert_eq!(d.queue.len(), 2);
        assert!(
            d.queue
                .iter()
                .all(|(_, r)| matches!(r, Request::Stickers(Shelf::Favorites | Shelf::Recent)))
        );
        let old = d.sticker_hints.library[RECENT].ticket.unwrap();
        d.clear_sticker_hints();
        assert!(!d.sticker_hints.received(
            old,
            &Shelf::Recent,
            &Ok(Reply::Stickers(Collection::default())),
            false
        ));
        assert!(d.sticker_hints.library[RECENT].fresh_until.is_none());
        p.streamer = true;
        assert!(d.hint_target(&d.chats[&key.chat], &p).is_none());
        p.streamer = false;
        d.obscured = true;
        assert!(d.hint_target(&d.chats[&key.chat], &p).is_none());
    }
}
