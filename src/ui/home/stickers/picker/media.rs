use super::*;

impl Picker {
    fn gif_tabs(
        &mut self,
        d: &mut Desk,
        ui: &mut Ui,
        r: Rect,
        t: Theme,
        prefs: &Prefs,
    ) -> Option<Shelf> {
        let p = ui.painter();
        let mut next = None;
        let Some(data) = &d.stickers.data.gifs else {
            if button(ui, "saved-gifs", r, "Сохранённые GIF", false, t).clicked() {
                return Some(Shelf::SavedGifs);
            }
            return None;
        };
        let at = r.left_center() + vec2(20., 0.);
        let key = match &d.stickers.tab {
            Shelf::FindGifs(q) => q.category,
            _ => None,
        };
        let home = hit(ui, "gif-recent", centered(at, 36., 34.)).on_hover_text("Сохранённые GIF");
        let saved = matches!(d.stickers.tab, Shelf::SavedGifs);
        if saved || home.hovered() {
            p.rect_filled(home.rect, 10, if saved { t.selected } else { t.hover });
        }
        icon(
            p,
            Icon::Clock,
            at,
            20.,
            if saved { t.accent } else { t.soft },
        );
        if home.clicked() {
            next = Some(Shelf::SavedGifs)
        }
        let bar = Rect::from_min_max(r.min + vec2(44., 0.), r.max);
        let rail = super::pack_bar::Window::new(bar, data.groups.len());
        rail.update(&mut self.gif_bar, None);
        let row = rail.row(ui, &mut self.gif_bar, t, prefs, true);
        let p = row.painter();
        let offset = self.gif_bar.offset() as f32;
        for i in rail.visible(offset) {
            let v = &data.groups[i];
            let cell = rail.cell(i, offset);
            let resp = hit(&row, ("gif-category", v.icon, i), cell).on_hover_text(&v.title);
            let active = key == Some(v.icon);
            if active || resp.hovered() {
                p.rect_filled(cell, 10, if active { t.selected } else { t.hover });
            }
            if !d
                .images
                .draw_emoji(p, cell.shrink(4.), v.icon, t.accent, prefs)
            {
                text(
                    p,
                    cell.center(),
                    Align2::CENTER_CENTER,
                    &v.emoji,
                    normal(20.),
                    t.text,
                );
            }
            if resp.clicked() {
                next = Some(if active {
                    Shelf::SavedGifs
                } else {
                    Shelf::FindGifs(GifQuery {
                        category: Some(v.icon),
                        query: v.emoji.clone(),
                        offset: String::new(),
                    })
                });
            }
        }
        next
    }
    pub(super) fn media(&mut self, d: &mut Desk, ui: &mut Ui, r: Rect, t: Theme, prefs: &Prefs) {
        if prefs.streamer || d.obscured {
            return;
        }
        let gifs = self.tab == Tab::Gifs;
        if gifs
            && d.stickers.gif_dirty
            && d.stickers.query_matches(&self.search)
            && d.stickers.pending.is_none()
            && matches!(d.stickers.tab, Shelf::SavedGifs)
        {
            d.load_shelf(Shelf::SavedGifs);
        }
        let header = xy(r.left() + 2., r.top(), r.width() - 4., 36.);
        let next = if gifs {
            self.gif_tabs(d, ui, header, t, prefs)
        } else {
            self.sticker_tabs(d, ui, header, t, prefs)
        };
        if let Some(shelf) = next {
            self.keys.clear();
            self.delay.clear();
            self.search.clear();
            self.scroll.jump(0.);
            d.load_shelf(shelf);
            return;
        }
        let bar = xy(r.left() + 6., r.bottom() - 28., r.width() - 12., 28.);
        let pending = d.stickers.pending.is_some();
        let preview = match prefs.peek {
            crate::settings::PeekMode::Hold => "Удерживайте для просмотра",
            crate::settings::PeekMode::Alt => "Alt + клик для просмотра",
            crate::settings::PeekMode::Off => "ПКМ для просмотра",
        };
        let editing = !d.stickers.query_matches(&self.search);
        let notice = if editing {
            if gifs {
                "Запрос получит бот поиска GIF".into()
            } else {
                "Поиск стикеров в Telegram".into()
            }
        } else if pending {
            "Загружаем…".into()
        } else if self.keys.index().is_some() {
            if matches!(d.stickers.tab, Shelf::Packs) {
                "Enter · Открыть набор".into()
            } else if prefs.confirm_quick_media {
                "Enter · Предпросмотр".into()
            } else {
                "Enter · Отправить    Shift+Enter · Просмотр".into()
            }
        } else if !d.stickers.error.is_empty() {
            "Не удалось загрузить".into()
        } else if matches!(d.stickers.tab, Shelf::Packs) {
            "Выберите набор".into()
        } else if let Some(set) = &d.stickers.data.info {
            format!("{}  ·  Стикеров {}", set.title, set.count)
        } else if gifs && let Some(data) = d.stickers.data.gifs.as_deref() {
            format!("Через @{}  ·  {preview}", data.provider)
        } else if prefs.confirm_quick_media {
            "Клик открывает предпросмотр".into()
        } else {
            format!("Клик отправляет  ·  {preview}")
        };
        line(
            ui.painter(),
            bar.left_center() + vec2(4., 0.),
            bar.width() - 8.,
            notice,
            normal(12.),
            if d.stickers.error.is_empty() {
                t.dim
            } else {
                t.red
            },
        );
        let view = Rect::from_min_max(
            header.left_bottom() + vec2(0., 6.),
            pos2(header.right(), bar.top()),
        );
        if view.height() < 12. {
            return;
        }
        if editing {
            self.keys.clear();
            search::prompt(ui, view, t, self.delay.waiting());
            return;
        }
        let mut grid = child(ui, ("quick-media", self.tab as u8), view);
        if d.stickers.data.items.is_empty() && d.stickers.data.packs.is_empty() {
            self.keys.clear();
            if pending {
                grid.place(
                    centered(view.center(), 26., 26.),
                    Spinner::new().color(t.accent),
                );
                return;
            }
            let error = !d.stickers.error.is_empty();
            let next = d.stickers.next_results();
            let empty = if error {
                &d.stickers.error
            } else {
                match &d.stickers.tab {
                    Shelf::Favorites => "Любимых стикеров пока нет",
                    Shelf::Recent => "Недавних стикеров пока нет",
                    Shelf::SavedGifs => "Выберите категорию или найдите GIF",
                    Shelf::Packs => "Установленных наборов пока нет",
                    _ => "Ничего не найдено",
                }
            };
            let can_browse = next.is_some() || !gifs && !matches!(d.stickers.tab, Shelf::Packs);
            center_text(
                grid.painter(),
                view.center() - vec2(0., if error || can_browse { 26. } else { 0. }),
                view.width() - 12.,
                empty,
                normal(13.),
                t.soft,
            );
            if !editing
                && (error || can_browse)
                && button(
                    &grid,
                    "quick-retry",
                    centered(view.center() + vec2(0., 20.), 184., 34.),
                    if error {
                        "Повторить"
                    } else if next.is_some() {
                        "Показать ещё"
                    } else {
                        "Мои наборы"
                    },
                    false,
                    t,
                )
                .clicked()
            {
                let next = if error {
                    d.stickers.tab.clone()
                } else {
                    next.unwrap_or(Shelf::Packs)
                };
                self.scroll.jump(0.);
                d.load_shelf(next);
            }
            return;
        }
        self.tiles(d, &grid, view, t, prefs);
    }
}

impl Picker {
    fn tiles(&mut self, d: &mut Desk, grid: &Ui, view: Rect, t: Theme, prefs: &Prefs) {
        let packs = d.stickers.data.items.is_empty();
        let gifs = self.tab == Tab::Gifs;
        let cols = if packs {
            1
        } else if gifs {
            3
        } else {
            5
        };
        let w = (view.width() - 7.) / cols as f32;
        let height = if packs {
            57.
        } else if gifs {
            w * 0.75
        } else {
            w
        };
        let items = if packs {
            d.stickers.data.packs.len()
        } else {
            d.stickers.data.items.len()
        };
        let rows = items.div_ceil(cols);
        let next = d.stickers.next_results();
        let more = next.is_some() || d.stickers.pending.is_some() || !d.stickers.error.is_empty();
        let total = rows as f32 * height + if more { 43. } else { 0. };
        self.scroll.resize(total.into(), view.height().into());
        if scroll_input(grid, view, &mut self.scroll, prefs.motion(), false)
            || !d.stickers.query_matches(&self.search)
        {
            self.keys.clear();
        }
        let page_key = self.keys.wants_page(&d.stickers.data.items, cols);
        let keyboard = self.keys.choose(
            items,
            cols,
            (view.height() / height).floor() as usize,
            |i| {
                if packs {
                    keyboard::Item::Pack(d.stickers.data.packs[i].id)
                } else {
                    keyboard::Item::Media(d.stickers.data.items[i].key())
                }
            },
        );
        self.keys
            .reveal(&mut self.scroll, cols, height, view, prefs.smooth);
        let advance = next.is_some()
            && (page_key
                || self.scroll.remaining() <= f64::from(height * 1.5 + 43.)
                    && pages::scrolling_down(grid, view))
            && d.stickers.can_advance(&self.search);
        let y = self.scroll.offset() as f32;
        let start = (y / height).floor() as usize;
        let end = rows.min(start + (view.height() / height).ceil() as usize + 1);
        let mut choose = None;
        let mut star = None;
        let mut pack = None;
        if let Some((i, review)) = keyboard {
            if packs {
                pack = Some(d.stickers.data.packs[i].slug.clone());
            } else {
                choose = Some((d.stickers.data.items[i].clone(), review));
            }
        }
        let offline = d.offline();
        let mut trio = None;
        for i in start * cols..(end * cols).min(items) {
            let col = i % cols;
            if gifs && !packs && col == 0 {
                trio = Some(grid::Row::layout(w, &d.stickers.data.items[i..]));
            }
            let top = (view.top() + height * (i / cols) as f32 - y).round();
            let tile = if let Some(row) = trio {
                row.tile(pos2(view.left(), top), col, w, height)
            } else {
                xy(view.left() + w * col as f32, top, w, height)
            }
            .shrink(1.);
            let p = grid.painter();
            if packs {
                let data = &d.stickers.data.packs[i];
                let resp = hit(grid, ("quick-pack", data.id), tile);
                if resp.hovered() {
                    p.rect_filled(tile, 11, t.hover);
                }
                self.keys.paint(p, i, tile, t);
                let at = tile.left_center() + vec2(26., 0.);
                d.images.cover(p, centered(at, 41., 41.), data, t, prefs);
                line(
                    p,
                    at + vec2(30., -9.),
                    tile.width() - 89.,
                    &data.title,
                    bold(14.),
                    t.text,
                );
                line(
                    p,
                    at + vec2(30., 11.),
                    tile.width() - 89.,
                    format!("Стикеров · {}", data.count),
                    normal(12.),
                    t.soft,
                );
                icon(
                    p,
                    Icon::Next,
                    tile.right_center() - vec2(15., 0.),
                    15.,
                    t.dim,
                );
                if resp.clicked() {
                    pack = Some(data.slug.clone());
                }
                continue;
            }
            let item = &d.stickers.data.items[i];
            #[cfg(test)]
            grid.ctx()
                .data_mut(|d| d.insert_temp(Id::unique(("quick-media-tile", item.key(), i)), tile));
            let resp = hit(grid, ("quick-item", item.key(), i), tile);
            if resp.hovered() {
                p.rect_filled(tile, 10, t.selected);
            }
            draw(
                &mut d.images,
                p,
                tile.shrink(if gifs { 1. } else { 5. }),
                item,
                t,
                offline,
                (resp.hovered() || self.keys.index() == Some(i))
                    && (item.gif || prefs.animate_stickers),
            );
            self.keys.paint(p, i, tile, t);
            let corner = d.collection_button(grid, &resp, i, item, t);
            let released = d.media_hold.tile(&resp, view, hold::Grid::Picker, i, item);
            if let stars::Corner::Change(save) = corner {
                star = Some((item.key(), save));
            } else if released
                && !matches!(corner, stars::Corner::Reserved)
                && (resp.clicked() || resp.secondary_clicked())
            {
                choose = Some((item.clone(), resp.secondary_clicked()));
            }
            if item.web {
                let stamp = tile.left_bottom() + vec2(22., -12.);
                p.rect_filled(centered(stamp, 39., 19.), 8, alpha(Color32::BLACK, 155));
                text(
                    p,
                    stamp,
                    Align2::CENTER_CENTER,
                    "@GIF",
                    bold(10.),
                    Color32::WHITE,
                );
            }
        }
        if more && d.stickers.pending.is_none() {
            let foot = xy(
                view.left() + 10.,
                view.top() + rows as f32 * height - y + 4.,
                view.width() - 20.,
                34.,
            );
            let retry = !d.stickers.error.is_empty();
            let clicked = button(
                grid,
                "quick-page",
                foot,
                if retry {
                    "Повторить"
                } else {
                    "Ещё"
                },
                false,
                t,
            )
            .clicked();
            if (advance || clicked && d.stickers.query_matches(&self.search))
                && choose.is_none()
                && star.is_none()
                && pack.is_none()
            {
                if retry {
                    d.load_shelf(d.stickers.tab.clone())
                } else if let Some(next) = next {
                    d.load_shelf(next);
                }
                return;
            }
        }
        scrollbar(grid, "quick-scroll", view, &mut self.scroll, t);
        if let Some((key, save)) = star {
            self.keys.clear();
            self.hover.pin();
            d.quick_favorite(key, save, prefs);
        } else if let Some(slug) = pack {
            self.keys.clear();
            self.scroll.jump(0.);
            d.load_shelf(Shelf::Pack(slug));
        } else if let Some((item, review)) = choose {
            let key = item.key();
            d.quick_item(grid.ctx(), item, review, prefs);
            if matches!(d.sheet, Sheet::StickerReview) {
                self.keys.clear();
                self.hover.pin();
                self.review = Some(key);
            }
        }
    }
}
impl Desk {
    fn quick_item(&mut self, ctx: &Context, item: StickerItem, review: bool, prefs: &Prefs) {
        if self.obscured
            || prefs.streamer
            || !self.emoji_open
            || self.sheet.open()
            || !self.stickers.live
            || !self
                .stickers
                .data
                .items
                .iter()
                .any(|entry| entry.key() == item.key())
        {
            return;
        }
        if let Some(custom) = item.custom {
            if let Err(reason) = self.put_custom(ctx, prefs, &custom) {
                self.notify(reason);
            }
            return;
        }
        self.stickers.choose(Some(item));
        if review || prefs.confirm_quick_media {
            self.emoji_open = false;
            self.sheet = Sheet::StickerReview;
        } else if self.send_chosen(prefs) {
            self.emoji_open = self.emoji_dock.is_some();
            if self.emoji_open {
                self.stickers.choose(None);
            }
            self.focus_composer = true;
        } else {
            self.stickers.choose(None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture(scene: &str) -> (Desk, Context, Prefs) {
        let mut d = Desk::demo(&Options::parse(["--demo".to_owned()].into_iter()));
        let p = Prefs::default();
        let ctx = Context::default();
        d.picker_scene(scene, &p);
        d.dispatch(&ctx, &p, None);
        (d, ctx, p)
    }
    fn sent(d: &Desk) -> usize {
        d.queue
            .iter()
            .filter(|(_, r)| matches!(r, Request::SendSticker { .. }))
            .count()
    }
    #[test]
    fn only_an_explicit_fresh_choice_in_the_same_writable_chat_can_send() {
        let (mut d, ctx, mut p) = fixture("quick-stickers");
        let item = d.stickers.data.items[0].clone();
        let chat = d.active.unwrap();
        d.stickers.target = Some((chat, Some(777)));
        d.quick_item(&ctx, item.clone(), false, &p);
        d.stickers.target = Some((chat, None));
        d.chats.get_mut(&chat).unwrap().locked = true;
        d.quick_item(&ctx, item.clone(), false, &p);
        d.chats.get_mut(&chat).unwrap().locked = false;
        d.obscured = true;
        d.quick_item(&ctx, item.clone(), false, &p);
        d.obscured = false;
        p.streamer = true;
        d.quick_item(&ctx, item.clone(), false, &p);
        p.streamer = false;
        let stale = StickerItem {
            id: 98972,
            ..item.clone()
        };
        d.quick_item(&ctx, stale, false, &p);
        assert_eq!(sent(&d), 0);
        d.quick_item(&ctx, item.clone(), false, &p);
        assert_eq!(sent(&d), 1);
        assert!(!d.emoji_open);
        d.emoji_open = true;
        d.quick_item(&ctx, item, false, &p);
        assert_eq!(sent(&d), 1);
    }
    #[test]
    fn review_does_not_send_and_web_results_preserve_the_inline_nonce() {
        let (mut d, ctx, p) = fixture("quick-gif-search");
        let item = d
            .stickers
            .data
            .items
            .iter()
            .find(|v| v.web)
            .unwrap()
            .clone();
        d.quick_item(&ctx, item.clone(), true, &p);
        assert!(matches!(d.sheet, Sheet::StickerReview));
        assert_eq!(sent(&d), 0);
        d.sheet = Sheet::None;
        d.emoji_open = true;
        d.quick_item(&ctx, item.clone(), false, &p);
        assert!(d.queue.iter().any(
            |(_, r)| matches!(r,Request::SendSticker{doc,web_nonce:Some(_),..} if *doc==item.id)
        ));
        assert_eq!(sent(&d), 1);
    }
    #[test]
    fn sticker_in_a_forum_targets_the_current_topic_and_keeps_the_text() {
        let (mut d, ctx, p) = fixture("quick-stickers");
        d.close_shelf();
        d.open_dialog(-201);
        d.dispatch(&ctx, &p, None);
        let topic = d.threads.topics[1].clone();
        let top = topic.id;
        d.show_thread(-201, None, -201, topic);
        d.draft.text = "позже".into();
        d.picker_scene("quick-stickers", &p);
        d.dispatch(&ctx, &p, None);
        let item = d.stickers.data.items[0].clone();
        d.quick_item(&ctx, item, false, &p);
        assert_eq!(d.draft.text, "позже");
        assert!(d.queue.iter().any(
            |(_, r)| matches!(r,Request::SendSticker{chat:-201,reply,..} if reply.id==Some(top))
        ));
    }
}
