use super::*;
use crate::telegram::{Collection, Pack, Shelf, StickerItem, StickerSource};
pub(super) mod demo;
mod gifs;
mod grid;
mod hints;
mod hold;
pub(super) use hints::Hints;
pub(super) use hold::Hold;
mod pages;
mod picker;
pub(super) use picker::Picker;
mod shortcuts;
mod sources;
mod stars;
use crate::telegram::GifQuery;
pub(super) use sources::source_ids;

mod search;

#[derive(Default)]
pub(super) struct Gallery {
    search_delay: search::Delay,
    shortcuts: shortcuts::Shortcuts,
    tab: Shelf,
    live: bool,
    pub pending: Option<Ticket>,
    pub error: String,
    pub data: Collection,
    pub query: String,
    chosen: Option<StickerItem>,
    pub(super) review_send: Option<Ticket>,
    review_save: Option<Ticket>,
    stars: HashSet<(i64, bool)>,
    suggested: Option<hints::Hint>,
    web_nonce: Option<std::num::NonZeroI64>,
    playing: Option<bool>,
    gif_offsets: HashSet<String>,
    gif_dirty: bool,
    source_back: Option<Vec<i64>>,
    confirming: Option<Pack>,
    pub demo_gifs: Option<Vec<i64>>,
    pub demo_favorites: HashSet<i64>,
    target: Option<(ChatId, Option<MsgId>)>,
}
impl Gallery {
    fn choose(&mut self, item: Option<StickerItem>) {
        self.chosen = item;
        self.review_send = None;
        self.review_save = None;
        self.playing = None;
        self.web_nonce = None;
    }
    pub fn is_current(&self, id: i64) -> bool {
        self.chosen.as_ref().is_some_and(|v| v.id == id)
    }
    pub(super) fn emojis(&self) -> bool {
        matches!(
            self.tab,
            Shelf::Emoji | Shelf::EmojiSources(_) | Shelf::Search { emojis: true, .. }
        ) || self.data.info.as_ref().is_some_and(|p| p.emojis)
    }
    fn in_group(&self, chat: ChatId) -> bool {
        matches!((&self.tab,self.data.attached,self.data.info.as_ref()),(Shelf::Attached(wanted),Some(found),Some(actual)) if wanted==&found&&found.chat==chat&&found.emojis&&actual.emojis&&actual.id==found.id)
    }
    fn can_remove(&self) -> bool {
        matches!(self.tab, Shelf::Favorites | Shelf::SavedGifs)
    }
}
impl Desk {
    pub(super) fn close_shelf(&mut self) {
        if !self.stickers.live {
            return;
        }
        if let Some(ticket) = self.stickers.pending.take() {
            self.cancel_read(ticket);
        }
        self.cancel_sticker_bar();
        let old = std::mem::take(&mut self.stickers);
        self.stickers.shortcuts = old.shortcuts;
        self.stickers.demo_favorites = old.demo_favorites;
        self.stickers.demo_gifs = old.demo_gifs;
    }
    pub(super) fn open_shelf(&mut self, tab: Shelf) {
        self.emoji_open = false;
        self.load_shelf(tab);
        self.sheet = Sheet::Stickers;
    }
    fn load_shelf(&mut self, tab: Shelf) {
        self.stickers.live = true;
        self.stickers.search_delay.clear();
        self.stickers.confirming = None;
        self.stickers.source_back = match (&self.stickers.tab, &tab) {
            (Shelf::EmojiSources(prev), Shelf::EmojiSources(next))
                if prev.len() > 1 && next.len() == 1 && !self.stickers.data.sources.is_empty() =>
            {
                Some(prev.clone())
            }
            (Shelf::EmojiSources(prev), Shelf::EmojiSources(next)) if prev == next => {
                self.stickers.source_back.take()
            }
            _ => None,
        };
        if let Some(old) = self.stickers.pending.take() {
            self.cancel_read(old);
        }
        let append = self.stickers.is_continuation(&tab);
        if !append {
            let groups = if matches!(tab, Shelf::FindGifs(_) | Shelf::SavedGifs) {
                self.stickers.data.gifs.take().map(|mut v| {
                    v.next = None;
                    v.skipped = 0;
                    v
                })
            } else {
                None
            };
            self.stickers.data = Collection {
                gifs: groups,
                ..Default::default()
            };
            self.stickers.gif_offsets.clear();
        }
        match &tab {
            Shelf::FindGifs(q) => self.stickers.query = q.query.clone(),
            Shelf::Search { query, .. } => self.stickers.query = query.clone(),
            _ => self.stickers.query.clear(),
        }
        self.stickers.target = self
            .active
            .map(|c| (c, self.threads.current.as_ref().map(|v| v.top)));
        self.stickers.error.clear();
        self.stickers.choose(None);
        self.stickers.suggested = None;
        self.stickers.gif_dirty = false;
        self.stickers.tab = tab.clone();
        if self.emoji_open {
            if let Shelf::Pack(slug) = &tab {
                self.stickers.shortcuts.reveal = Some(slug.clone());
            }
            if matches!(tab, Shelf::Packs) {
                if self.stickers.shortcuts.current() {
                    self.stickers
                        .data
                        .packs
                        .clone_from(&self.stickers.shortcuts.packs);
                    return;
                }
                // Reuse a request already in flight when the user opens the full list.
                if let Some(ticket) = self.stickers.shortcuts.waiting.take() {
                    self.stickers.pending = Some(ticket);
                    return;
                }
            }
        }
        if matches!(tab, Shelf::Packs | Shelf::SavedGifs | Shelf::FindGifs(_)) {
            self.cancel_sticker_bar();
        }
        self.stickers.pending = Some(self.request(Request::Stickers(tab)));
    }
    pub(super) fn refresh_shelf(&mut self, emojis: bool) {
        let tab = &self.stickers.tab;
        if matches!((tab, emojis), (Shelf::Packs, false) | (Shelf::Emoji, true))
            || matches!(tab, Shelf::Pack(_) | Shelf::EmojiSources(_))
                && self.stickers.emojis() == emojis
        {
            if self.emoji_open {
                self.load_shelf(tab.clone())
            } else {
                self.open_shelf(tab.clone())
            }
        }
    }
    pub(super) fn shelf_ready(&mut self, mut data: Collection) {
        self.stickers.sync_stars(&data);
        if let Shelf::FindGifs(q) = &self.stickers.tab
            && let Some(page) = &mut data.gifs
        {
            self.stickers.gif_offsets.insert(q.offset.clone());
            if page
                .next
                .as_ref()
                .is_some_and(|s| self.stickers.gif_offsets.contains(s))
                || self.stickers.gif_offsets.len() >= 20
                || self.stickers.data.items.len() + data.items.len() >= 500
            {
                page.next = None;
            }
        }
        for meta in data
            .items
            .iter()
            .filter_map(|s| s.custom.as_ref())
            .chain(data.sources.iter().flatten())
        {
            self.images.remember_icon(meta.clone());
        }
        let dst = &mut self.stickers.data;
        if dst.items.is_empty() {
            *dst = data;
            return;
        }
        let mut ids: HashSet<_> = dst.items.iter().map(StickerItem::key).collect();
        dst.items
            .extend(data.items.into_iter().filter(|v| ids.insert(v.key())));
        dst.gifs = data.gifs;
        dst.next = data.next;
    }
    pub(super) fn favorite_applied(
        &mut self,
        ticket: Ticket,
        source: StickerSource,
        save: bool,
        prefs: &Prefs,
    ) {
        self.sticker_hints.refresh_stars();
        if let StickerSource::Document(id) = source {
            self.stickers.saved(id, save);
            if matches!(self.sheet, Sheet::StickerReview)
                && self.stickers.review_save == Some(ticket)
                && self.stickers.is_current(id)
                && !self.restore_quick_review(prefs, false)
            {
                self.sheet = Sheet::Stickers;
            }
        }
        self.notify(if save {
            "Добавлено в коллекцию"
        } else {
            "Удалено из коллекции"
        });
    }
    fn send_chosen(&mut self, prefs: &Prefs) -> bool {
        let Some((chat, top)) = self.stickers.target else {
            self.notify("Выберите чат");
            return false;
        };
        if self.active != Some(chat)
            || self.threads.current.as_ref().map(|v| v.top) != top
            || !self.thread_writable(chat)
            || self.draft.edit.is_some()
            || prefs.streamer
            || self.obscured
        {
            self.notify("Выберите доступный чат для отправки");
            return false;
        }
        let Some(v) = &self.stickers.chosen else {
            return false;
        };
        if self
            .pending
            .values()
            .chain(self.queue.iter().map(|(_, r)| r))
            .any(|r| matches!(r, Request::SendSticker { .. }))
        {
            return false;
        }
        let doc = v.id;
        let web = v.web;
        let kind = if v.gif { Limit::Gif } else { Limit::Stickers };
        if !self.check_posting(chat, kind, true) {
            return false;
        }
        let web_nonce = if web {
            if !(matches!(self.sheet, Sheet::StickerReview)
                || self.emoji_open
                    && matches!(self.sheet, Sheet::None)
                    && matches!(self.stickers.tab, Shelf::FindGifs(_))
                    && !prefs.confirm_quick_media)
                || !self.check_posting(chat, Limit::Inline, true)
            {
                return false;
            }
            Some(*self.stickers.web_nonce.get_or_insert_with(rand::random))
        } else {
            None
        };
        let ticket = self.request(Request::SendSticker {
            web_nonce,
            chat,
            doc,
            reply: self.reply_target(chat),
            silent: prefs.silent || self.draft.silent,
        });
        self.stickers.review_send = Some(ticket);
        self.sticker_hints.posted(ticket, self.stickers.suggested);
        true
    }
    pub(super) fn gallery(&mut self, ui: &mut Ui, r: Rect, t: Theme, prefs: &Prefs) {
        if prefs.streamer || self.obscured {
            self.stickers.search_delay.clear();
            text(
                ui.painter(),
                r.center(),
                Align2::CENTER_CENTER,
                "Скрыто в режиме стримера",
                normal(14.),
                t.dim,
            );
            return;
        }
        if self.stickers.confirming.is_some() {
            self.confirm_pack(ui, r, t, prefs);
            return;
        }
        let emojis = self.stickers.emojis();
        let premium = self.chats.get(&self.me).is_some_and(|c| c.premium)
            || self
                .active
                .is_some_and(|id| self.can_view_sets(id) && self.stickers.in_group(id));
        if icon_button(
            ui,
            "settings-packs",
            pos2(r.right() - 17., r.top() + 20.),
            Icon::Sliders,
            "Управление наборами",
            t,
        )
        .clicked()
        {
            self.open_packs(emojis, prefs);
            return;
        }
        let gifs = self.stickers.gifs();
        if self.stickers.gif_dirty
            && matches!(self.stickers.tab, Shelf::SavedGifs)
            && self.stickers.pending.is_none()
            && self.stickers.query_matches(&self.stickers.query)
        {
            self.open_shelf(Shelf::SavedGifs);
        }
        let group = self.active.filter(|&c| self.can_view_sets(c));
        if let Some(c) = group
            && icon_button(
                ui,
                "group-packs",
                pos2(r.right() - 57., r.top() + 20.),
                Icon::People,
                "Наборы группы",
                t,
            )
            .clicked()
        {
            self.open_group_sets(c, emojis, prefs);
            return;
        }
        let search = xy(
            r.left(),
            r.top(),
            r.width() - if group.is_some() { 126. } else { 86. },
            40.,
        );
        let category = matches!(&self.stickers.tab,Shelf::FindGifs(q) if q.category.is_some());
        let mut tab = None;
        if category {
            if self.stickers.category_field(ui, search, t) {
                tab = Some(Shelf::SavedGifs);
            }
        } else {
            let text_box = field(
                ui,
                "sticker-query",
                search,
                &mut self.stickers.query,
                if gifs {
                    "Найти GIF"
                } else if emojis {
                    if search.width() < 290. {
                        "Поиск эмодзи"
                    } else {
                        "Поиск эмодзи по названию или символу"
                    }
                } else {
                    if search.width() < 290. {
                        "Поиск стикеров"
                    } else {
                        "Поиск стикеров по слову или эмодзи"
                    }
                },
                false,
                t,
            );
            let run = icon_button(
                ui,
                "sticker-search",
                search.right_center() + vec2(26., 0.),
                Icon::Search,
                "Найти",
                t,
            )
            .clicked()
                || text_box.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            if text_box.changed() {
                search::limit(&mut self.stickers.query);
            }
            let editing = !self.stickers.query_matches(&self.stickers.query);
            let delayed = self.stickers.search_delay.submit(
                &text_box,
                &self.stickers.query,
                prefs.media_search_as_you_type
                    && !prefs.streamer
                    && !self.obscured
                    && !emojis
                    && self.stickers.target
                        == self
                            .active
                            .map(|id| (id, self.threads.current.as_ref().map(|v| v.top)))
                    && editing,
            );
            if run || delayed || text_box.changed() && editing && self.stickers.query.is_empty() {
                tab = Some(search::destination(&self.stickers.query, gifs, emojis));
            }
        }
        let width = (r.width() - 24.) / 5.;
        for (i, (label, key)) in [
            ("Недавние", Shelf::Recent),
            ("Любимые", Shelf::Favorites),
            ("Наборы", Shelf::Packs),
            ("Эмодзи", Shelf::Emoji),
            ("GIF", Shelf::SavedGifs),
        ]
        .into_iter()
        .enumerate()
        {
            let rect = xy(
                r.left() + i as f32 * (width + 6.),
                r.top() + 51.,
                width,
                34.,
            );
            let selected = self.stickers.tab == key
                || emojis && key == Shelf::Emoji
                || gifs && key == Shelf::SavedGifs;
            let action = hit(ui, ("sticker-tab", i), rect);
            let color = if selected {
                t.action
            } else if action.hovered() {
                t.hover
            } else {
                t.surface
            };
            ui.painter().rect_filled(rect, 10, color);
            let tint = if selected { Color32::WHITE } else { t.text };
            if width < 79. {
                icon(
                    ui.painter(),
                    [
                        Icon::Clock,
                        Icon::Heart,
                        Icon::Folder,
                        Icon::Emoji,
                        Icon::Play,
                    ][i],
                    rect.center(),
                    18.,
                    tint,
                );
            } else {
                text(
                    ui.painter(),
                    rect.center(),
                    Align2::CENTER_CENTER,
                    label,
                    bold(if width < 88. { 12. } else { 14. }),
                    tint,
                );
            }
            if action.on_hover_text(label).clicked() {
                tab = Some(key);
            }
        }
        let mut y = r.top() + 99.;
        if gifs {
            let rect = xy(r.left(), y - 5., r.width(), 68.);
            tab = tab.or_else(|| {
                self.stickers
                    .categories(ui, rect, t, prefs, &mut self.images)
            });
            y += 66.;
        }
        if !category && !self.stickers.query_matches(&self.stickers.query) {
            if let Some(target) = tab {
                self.open_shelf(target);
            } else {
                search::prompt(
                    ui,
                    Rect::from_min_max(pos2(r.left(), y), r.max),
                    t,
                    self.stickers.search_delay.waiting(),
                );
            }
            return;
        }
        if let Some(pack) = self.stickers.data.info.clone() {
            let bar = xy(r.left(), y, r.width(), 44.);
            if icon_button(
                ui,
                "back-packs",
                bar.left_center() + vec2(15., 0.),
                Icon::Back,
                "Наборы",
                t,
            )
            .clicked()
            {
                if let Shelf::Attached(key) = self.stickers.tab {
                    self.open_group_sets(key.chat, key.emojis, prefs);
                    return;
                }
                tab = Some(if let Some(ids) = self.stickers.source_back.clone() {
                    Shelf::EmojiSources(ids)
                } else if pack.emojis {
                    Shelf::Emoji
                } else {
                    Shelf::Packs
                });
            }
            line(
                ui.painter(),
                bar.left_center() + vec2(38., 0.),
                r.width() - 196.,
                &pack.title,
                bold(15.),
                t.text,
            );
            if let Some(link) = pack.link()
                && icon_button(
                    ui,
                    "copy-pack-link",
                    bar.right_center() - vec2(129., 0.),
                    Icon::Copy,
                    "Скопировать ссылку на набор",
                    t,
                )
                .clicked()
            {
                ui.ctx().copy_text(link);
                self.notify("Ссылка на набор скопирована");
            }
            if self.stickers.data.attached.is_some() && pack.installed {
                let slot = centered(bar.right_center() - vec2(53., 0.), 105., 33.);
                ui.painter().rect_filled(slot, 11, t.selected);
                center_text(
                    ui.painter(),
                    slot.center(),
                    slot.width() - 7.,
                    "В моих",
                    bold(14.),
                    t.accent,
                );
            } else if button(
                ui,
                "pack-toggle",
                centered(bar.right_center() - vec2(53., 0.), 105., 33.),
                if self.stickers.data.attached.is_some() {
                    "Добавить себе"
                } else {
                    pack.toggle().label()
                },
                !pack.installed,
                t,
            )
            .clicked()
                && !self
                    .pending
                    .values()
                    .any(|v| matches!(v, Request::InstallPack(_)))
            {
                self.stickers.confirming = Some(pack);
            }
            y += 51.;
        }
        let area = Rect::from_min_max(pos2(r.left(), y), r.max);
        if !self.stickers.data.sources.is_empty() {
            if let Some(target) =
                tab.or_else(|| self.stickers.sources(ui, area, t, prefs, &mut self.images))
            {
                self.open_shelf(target);
            }
            return;
        }
        let mut list = child(ui, "sticker-list", area);

        let offline = self.offline();
        let mut chosen = None;
        let id = match &self.stickers.tab {
            Shelf::FindGifs(q) => Id::unique(("find-gifs", &q.query, q.category)),
            Shelf::Search { query, .. } => Id::unique((emojis, query)),
            tab => Id::unique(tab),
        };
        let scroll = ScrollArea::vertical().id_salt(id);
        if !self.stickers.data.packs.is_empty() && self.stickers.data.items.is_empty() {
            let packs = &self.stickers.data.packs;
            scroll.show_rows(&mut list, 59., packs.len(), |ui, rows| {
                for pack in &packs[rows] {
                    if pack_row(ui, pack, t, &mut self.images, prefs).clicked() {
                        tab = Some(Shelf::Pack(pack.slug.clone()));
                    }
                }
            });
        } else {
            let down = pages::scrolling_down(&list, area);
            scroll.show_viewport(&mut list, |ui, viewport| {
                let count = if emojis {
                    (area.width() / 57.).floor().clamp(4., 8.) as usize
                } else if gifs {
                    3
                } else if area.width() < 420. {
                    4
                } else {
                    5
                };
                let width = (ui.available_width() - 2.) / count as f32;
                let h = if gifs { width * 0.72 } else { width };
                let pitch = h + ui.spacing().item_spacing.y;
                let total = self.stickers.data.items.len().div_ceil(count);
                let first = ((viewport.top() / pitch) as usize)
                    .saturating_sub(1)
                    .min(total);
                let stop = ((viewport.bottom() / pitch).ceil() as usize + 1).clamp(first, total);
                if first > 0 {
                    ui.add_space(first as f32 * pitch);
                }
                for (row_index, group) in self
                    .stickers
                    .data
                    .items
                    .chunks(count)
                    .enumerate()
                    .skip(first)
                    .take(stop - first)
                {
                    let (row, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
                    if !ui.is_rect_visible(row) {
                        continue;
                    }
                    let layout = gifs.then(|| grid::Row::layout(width, group));
                    for (index, sticker) in group.iter().enumerate() {
                        let item = if let Some(row_layout) = layout {
                            row_layout.tile(row.min, index, width, h)
                        } else {
                            xy(row.left() + width * index as f32, row.top(), width, h)
                        }
                        .shrink(2.);
                        let a = hit(ui, ("sticker", sticker.key()), item);
                        let click = self.media_hold.tile(
                            &a,
                            area,
                            hold::Grid::Catalogue,
                            row_index * count + index,
                            sticker,
                        );
                        if a.hovered() {
                            ui.painter().rect_filled(item, 12, t.hover);
                        }
                        if let Some(doc) = &sticker.custom {
                            let edge = item.width().min(item.height()) * 0.81;
                            let icon_r = centered(item.center(), edge, edge);
                            if !self
                                .images
                                .draw_emoji(ui.painter(), icon_r, doc.id, t.text, prefs)
                            {
                                text(
                                    ui.painter(),
                                    item.center(),
                                    Align2::CENTER_CENTER,
                                    &doc.alt,
                                    normal(23.),
                                    t.soft,
                                );
                            }
                            if !doc.free && !premium {
                                let c = item.right_bottom() - vec2(9., 9.);
                                ui.painter().circle_filled(c, 9., t.action);
                                icon(ui.painter(), Icon::Lock, c, 12., Color32::WHITE);
                            }
                        } else {
                            draw(
                                &mut self.images,
                                ui.painter(),
                                item.shrink(if gifs { 1. } else { 6. }),
                                sticker,
                                t,
                                offline,
                                a.hovered() && (sticker.gif || prefs.animate_stickers),
                            );
                        }
                        if click && a.clicked() {
                            chosen = Some((sticker.clone(), false));
                        }
                        if click && a.secondary_clicked() {
                            chosen = Some((sticker.clone(), true));
                        }
                        if click && !sticker.emoji.is_empty() {
                            if sticker.custom.is_some() {
                                a.on_hover_text(format!("{} · ПКМ для статуса", sticker.emoji));
                            } else {
                                a.on_hover_text(&sticker.emoji);
                            }
                        }
                    }
                }
                if stop < total {
                    ui.add_space((total - stop) as f32 * pitch);
                }
                if tab.is_none()
                    && chosen.is_none()
                    && !self.stickers.data.items.is_empty()
                    && self.stickers.pending.is_none()
                {
                    let retry = !self.stickers.error.is_empty();
                    let page = if retry {
                        Some(self.stickers.tab.clone())
                    } else {
                        self.stickers.next_results()
                    };
                    if let Some(page) = page {
                        let label = if retry {
                            "Повторить"
                        } else if gifs {
                            "Показать ещё GIF"
                        } else {
                            "Показать ещё"
                        };
                        let (r, _) =
                            ui.allocate_exact_size(vec2(ui.available_width(), 40.), Sense::hover());
                        let more = button(ui, "next-page", r, label, false, t).clicked();
                        if self.stickers.query_matches(&self.stickers.query)
                            && (more
                                || (down
                                    && viewport.bottom() >= total as f32 * pitch - pitch * 1.5
                                    && self.stickers.can_advance(&self.stickers.query)))
                        {
                            tab = Some(page);
                        }
                    }
                }
            });
        }
        if self.stickers.data.items.is_empty() && self.stickers.data.packs.is_empty() {
            let s = if self.stickers.pending.is_some() {
                "Загружаем…"
            } else if !self.stickers.error.is_empty() {
                &self.stickers.error
            } else if matches!(self.stickers.tab, Shelf::FindGifs(_)) {
                if self
                    .stickers
                    .data
                    .gifs
                    .as_ref()
                    .is_some_and(|v| v.skipped > 0)
                {
                    "Нет доступных для просмотра GIF"
                } else {
                    "По этому запросу ничего не найдено"
                }
            } else if gifs {
                "В Telegram пока нет сохранённых GIF"
            } else {
                "Здесь пока пусто"
            };
            line(
                ui.painter(),
                area.left_center() + vec2(7., -18.),
                area.width() - 14.,
                s,
                normal(14.),
                t.dim,
            );
            let next = self.stickers.next_results();
            if self.stickers.pending.is_none()
                && self.stickers.query_matches(&self.stickers.query)
                && button(
                    ui,
                    "retry-shelf",
                    centered(area.center() + vec2(0., 29.), 159., 36.),
                    if !self.stickers.error.is_empty() {
                        "Повторить"
                    } else if next.is_some() {
                        if gifs {
                            "Показать ещё GIF"
                        } else {
                            "Показать ещё"
                        }
                    } else {
                        "Обновить"
                    },
                    false,
                    t,
                )
                .clicked()
            {
                tab = Some(if self.stickers.error.is_empty() {
                    next.unwrap_or_else(|| self.stickers.tab.clone())
                } else {
                    self.stickers.tab.clone()
                });
            }
        }
        if let Some(tab) = tab {
            self.open_shelf(tab);
            return;
        }
        if let Some((item, review)) = chosen {
            if let Some(custom) = item.custom {
                if review {
                    self.images.remember_icon(custom.clone());
                    self.open_status(prefs, Some(custom.id));
                } else if let Err(e) = self.put_custom(ui.ctx(), prefs, &custom) {
                    self.notify(e);
                }
                return;
            }
            let ask = item.web
                || review
                || if item.gif {
                    prefs.confirm_gifs
                } else {
                    prefs.confirm_stickers
                };
            self.stickers.choose(Some(item));
            if ask {
                self.sheet = Sheet::StickerReview;
            } else {
                self.send_chosen(prefs);
            }
        }
    }
}

impl Desk {
    pub(super) fn sticker_review(&mut self, ui: &mut Ui, r: Rect, t: Theme, prefs: &Prefs) {
        let destination = self
            .active
            .map(|chat| (chat, self.threads.current.as_ref().map(|v| v.top)));
        if prefs.streamer || self.obscured || destination != self.stickers.target {
            self.stickers.choose(None);
            self.sheet = Sheet::None;
            return;
        }
        let Some(sticker) = self.stickers.chosen.clone() else {
            self.sheet = Sheet::None;
            return;
        };
        let area = Rect::from_min_max(r.min, r.max - vec2(0., 120.));
        let p = ui.painter().clone();
        p.rect_filled(area, 14, t.surface);
        let mut preview = area;
        if let Some(thread) = &self.threads.current {
            let prefix = if thread.post.is_some() {
                "Комментарии  ·  "
            } else {
                "# "
            };
            line(
                &p,
                area.min + vec2(46., 22.),
                area.width() - 59.,
                format!("{prefix}{}", thread.title),
                bold(14.),
                t.accent,
            );
            preview.min.y += 42.;
        }
        let offline = self.offline();
        if sticker.gif {
            self.stickers
                .draw_review(ui, preview, t, prefs, &mut self.images, &sticker);
        } else {
            draw(
                &mut self.images,
                &p,
                preview.shrink(12.),
                &sticker,
                t,
                offline,
                true,
            );
        }
        if icon_button(
            ui,
            "back",
            area.min + vec2(21., 22.),
            Icon::Back,
            if self.is_quick_review() {
                "К быстрой панели · Esc"
            } else {
                "К коллекции"
            },
            t,
        )
        .clicked()
        {
            if !self.restore_quick_review(prefs, false) {
                self.sheet = Sheet::Stickers;
            }
            return;
        }
        let save = self.stickers.should_save(&sticker);
        let saving = self.favorite_waiting(sticker.id);
        let title = stars::label(sticker.gif, save, saving);
        if sticker.web {
            self.stickers
                .provider_line(&p, xy(r.left(), r.bottom() - 105., r.width(), 41.), t);
        } else if button(
            ui,
            "favorite",
            xy(r.left(), r.bottom() - 105., r.width(), 41.),
            title,
            false,
            t,
        )
        .clicked()
            && !saving
        {
            self.stickers.review_save = Some(self.request(Request::FavoriteSticker {
                source: StickerSource::Document(sticker.id),
                save,
            }));
        }
        let target = self
            .active
            .and_then(|id| self.chats.get(&id))
            .map(|v| self.title(v, prefs))
            .unwrap_or_default();
        let pending = self
            .pending
            .values()
            .any(|r| matches!(r, Request::SendSticker { .. }));
        let label = if pending {
            "Отправляем…".to_owned()
        } else {
            format!(
                "Отправить  ·  {}",
                target.chars().take(23).collect::<String>()
            )
        };
        if button(
            ui,
            "send",
            xy(r.left(), r.bottom() - 46., r.width(), 46.),
            &label,
            true,
            t,
        )
        .clicked()
            && !pending
        {
            self.send_chosen(prefs);
        }
    }
}
pub(super) fn pack_row(
    ui: &mut Ui,
    pack: &Pack,
    t: Theme,
    images: &mut Pictures,
    prefs: &Prefs,
) -> Response {
    let (row, res) = ui.allocate_exact_size(vec2(ui.available_width(), 59.), Sense::click());
    let p = ui.painter();
    let at = row.left_center() + vec2(24., 0.);
    if res.hovered() {
        p.rect_filled(row, 11, t.hover);
    }
    images.cover(p, centered(at, 42., 42.), pack, t, prefs);
    line(
        p,
        at + vec2(32., -10.),
        row.width() - 102.,
        &pack.title,
        bold(14.),
        t.text,
    );
    line(
        p,
        at + vec2(32., 11.),
        row.width() - 102.,
        if pack.emojis {
            format!(
                "{} эмодзи  ·  {}",
                pack.count,
                if pack.installed {
                    "Добавлен"
                } else {
                    "Рекомендуем"
                }
            )
        } else {
            format!("Стикеры · {}", pack.count)
        },
        normal(12.),
        t.soft,
    );
    icon(
        p,
        Icon::Next,
        row.right_center() - vec2(18., 0.),
        17.,
        t.dim,
    );
    res.on_hover_cursor(CursorIcon::PointingHand)
}

pub(super) fn draw(
    images: &mut Pictures,
    p: &Painter,
    r: Rect,
    v: &StickerItem,
    t: Theme,
    offline: bool,
    animate: bool,
) {
    if animate
        && v.inline_animation
        && let Some(texture) = images
            .animations
            .get(p.ctx(), v.id, StickerSource::Document(v.id))
    {
        pictures::picture(p, pictures::fit(r, &texture), &texture, 0, false);
        return;
    }
    if offline && !v.gif {
        demo::paint(p, r, v.id);
        return;
    }
    if animate
        && v.gif
        && let Some(frame) = images.clips.gif(p, r, v.key(), None)
    {
        grid::paint(p, r, &frame, t);
        return;
    }
    let key = if v.web {
        ImageKey::WebGif(v.id)
    } else {
        ImageKey::Sticker(v.id)
    };
    if let Some(image) = images.get(key, true) {
        if v.gif {
            grid::paint(p, r, &image, t);
        } else {
            pictures::picture(p, pictures::fit(r, &image), &image, 1, false);
        }
    } else if !v.emoji.is_empty() {
        text(
            p,
            r.center(),
            Align2::CENTER_CENTER,
            &v.emoji,
            normal(27.),
            t.soft,
        );
    } else {
        icon(p, Icon::Image, r.center(), 22., t.dim);
    }
    if v.animated {
        let at = r.right_bottom() - vec2(12., 12.);
        p.circle_filled(at, 10., alpha(Color32::BLACK, 105));
        icon(p, Icon::Play, at, 10., Color32::WHITE);
    }
}

impl Desk {
    fn put_custom(
        &mut self,
        ctx: &Context,
        prefs: &Prefs,
        doc: &crate::telegram::EmojiDoc,
    ) -> Result<(), &'static str> {
        let Some((chat, top)) = self.stickers.target else {
            return Err("Выберите чат");
        };
        if self.active != Some(chat)
            || self.threads.current.as_ref().map(|v| v.top) != top
            || !self.thread_writable(chat)
            || prefs.streamer
            || self.obscured
        {
            return Err("Выберите доступный чат");
        }
        let shared = self.can_view_sets(chat)
            && self.stickers.in_group(chat)
            && self
                .stickers
                .data
                .items
                .iter()
                .any(|item| item.custom.as_ref() == Some(doc));
        if !doc.free && !self.chats.get(&self.me).is_some_and(|c| c.premium) && !shared {
            return Err("Для этого эмодзи нужен Premium");
        }
        let limit = self.stickers.data.emoji_limit.unwrap_or(100);
        self.editor
            .insert_custom(&mut self.draft, ctx, doc, limit)?;
        self.images.remember_icon(doc.clone());
        self.sheet = Sheet::None;
        self.focus_composer = true;
        self.typed(chat, ctx);
        self.draft_input(ctx, prefs);
        self.changed();
        Ok(())
    }
}
