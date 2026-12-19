use super::*;

enum Action {
    Load(PackQuery),
    Preview(Pack),
    Back,
    Update(PackCmd),
    Close,
}

impl pictures::Pictures {
    pub(in crate::ui::home) fn cover(
        &mut self,
        p: &Painter,
        slot: Rect,
        pack: &Pack,
        t: Theme,
        prefs: &Prefs,
    ) {
        if !p.clip_rect().intersects(slot) {
            return;
        }
        match pack.art {
            Some(PackArt::Sample(n)) => {
                stickers::demo::paint(p, slot, n);
                return;
            }
            Some(PackArt::Emoji(id)) if self.draw_emoji(p, slot, id, t.accent, prefs) => return,
            Some(PackArt::Thumbnail(thumb)) => {
                if let Some(tex) = self.get(ImageKey::Pack(thumb), prefs.auto_photos) {
                    pictures::picture(p, pictures::fit(slot, &tex), &tex, 0, false);
                    return;
                }
            }
            _ => (),
        }
        p.circle_filled(slot.center(), slot.width() * 0.46, t.selected);
        icon(
            p,
            if pack.emojis {
                Icon::Emoji
            } else {
                Icon::Image
            },
            slot.center(),
            slot.width() * 0.58,
            t.accent,
        );
    }
}

impl Detail {
    fn show(
        &self,
        ui: &mut Ui,
        r: Rect,
        t: Theme,
        prefs: &Prefs,
        images: &mut pictures::Pictures,
        demo: bool,
    ) -> Option<Action> {
        let p = ui.painter();
        images.cover(p, xy(r.left(), r.top(), 46., 46.), &self.pack, t, prefs);
        line(
            p,
            r.left_top() + vec2(58., 12.),
            r.width() - 60.,
            &self.pack.title,
            bold(16.),
            t.text,
        );
        line(
            p,
            r.left_top() + vec2(58., 36.),
            r.width() - 60.,
            format!(
                "{}   ·   {}",
                if self.pack.emojis {
                    "Эмодзи"
                } else {
                    "Стикеры"
                },
                self.pack.count
            ),
            normal(13.),
            t.soft,
        );
        if button(
            ui,
            "close-detail",
            xy(r.left(), r.bottom() - 42., r.width(), 42.),
            "К списку",
            false,
            t,
        )
        .clicked()
        {
            return Some(Action::Back);
        }
        if self.ticket.is_some() {
            ui.place(centered(r.center(), 30., 30.), Spinner::new());
            return None;
        }
        if let Some(e) = &self.error {
            center_text(p, r.center(), r.width(), e, normal(14.), t.red);
            return None;
        }
        let grid = Rect::from_min_max(r.min + vec2(0., 61.), r.max - vec2(0., 56.));
        let mut inner = child(ui, "detail-grid", grid);
        let n = (grid.width() / if self.pack.emojis { 55. } else { 92. })
            .floor()
            .max(3.) as usize;
        let w = (grid.width() - 12.) / n as f32;
        ScrollArea::vertical()
            .id_salt(("detail", self.pack.id))
            .show_rows(&mut inner, w, self.items.len().div_ceil(n), |ui, rows| {
                for i in rows {
                    let (row, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), w), Sense::hover());
                    for col in 0..n {
                        let Some(v) = self.items.get(i * n + col) else {
                            break;
                        };
                        let slot = xy(row.left() + w * col as f32, row.top(), w, w).shrink(4.);
                        let a = ui.interact(
                            slot,
                            ui.scope_id().with(("inspect-item", v.id)),
                            Sense::hover(),
                        );
                        if let Some(doc) = &v.custom {
                            if !images.draw_emoji(ui.painter(), slot, doc.id, t.accent, prefs) {
                                text(
                                    ui.painter(),
                                    slot.center(),
                                    Align2::CENTER_CENTER,
                                    &v.emoji,
                                    normal(23.),
                                    t.soft,
                                );
                            }
                        } else {
                            stickers::draw(images, ui.painter(), slot, v, t, demo, a.hovered());
                        }
                        if !v.emoji.is_empty() {
                            a.on_hover_text(&v.emoji);
                        }
                    }
                }
            });
        None
    }
}

impl pictures::Pictures {
    pub(in crate::ui::home) fn confirm_set(
        &mut self,
        ui: &Ui,
        r: Rect,
        t: Theme,
        prefs: &Prefs,
        (pack, op): (&Pack, PackAction),
    ) -> Option<bool> {
        let p = ui.painter();
        let c = pos2(r.center().x, r.top() + r.height() * 0.24);
        self.cover(p, centered(c, 116., 116.), pack, t, prefs);
        center_text(
            p,
            c + vec2(0., 87.),
            r.width(),
            &pack.title,
            bold(18.),
            t.text,
        );
        let prompt = match op {
            PackAction::Archive => {
                "Набор исчезнет с панели на всех устройствах. Его можно будет вернуть из архива."
            }
            PackAction::Remove => {
                "Удалить набор из вашей коллекции на всех устройствах? Старые сообщения сохранятся."
            }
            PackAction::Install => {
                "Добавить набор на панель? Если лимит исчерпан, Telegram перенесёт старые наборы в архив."
            }
            PackAction::Restore => {
                "Вернуть набор на панель? Если лимит исчерпан, Telegram перенесёт старые наборы в архив."
            }
        };
        let mut job =
            egui::text::LayoutJob::simple(prompt.into(), normal(15.), t.soft, r.width().min(388.));
        job.halign = Align::Center;
        let g = p.layout_job(job);
        p.galley(c + vec2(0., 117.), g, t.soft);
        let w = (r.width() - 10.) * 0.5;
        let area = xy(r.right() - w, r.bottom() - 43., w, 43.);
        let primary = if op == PackAction::Remove {
            Theme {
                action: rgb(0xd63142),
                ..t
            }
        } else {
            t
        };
        if button(ui, "confirm-pack", area, op.label(), true, primary).clicked() {
            return Some(true);
        }
        if button(
            ui,
            "keep-pack",
            xy(r.left(), r.bottom() - 43., w, 43.),
            "Отмена",
            false,
            t,
        )
        .clicked()
        {
            return Some(false);
        }
        None
    }
}

impl View {
    fn list(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        t: Theme,
        images: &mut pictures::Pictures,
        prefs: &Prefs,
    ) -> Option<Action> {
        const H: f32 = 66.;
        let editing = self.query.tab == PackTab::Installed
            && self.filter.trim().is_empty()
            && !self.stale
            && self.loading.is_none();
        if !self.indexed {
            self.visible.clear();
            self.indexed = true;
            let q = self.filter.trim().to_lowercase();
            self.visible
                .extend(self.rows.iter().enumerate().filter_map(|(i, p)| {
                    (q.is_empty()
                        || p.title.to_lowercase().contains(&q)
                        || p.slug.to_lowercase().contains(&q))
                    .then_some(i)
                }));
        }
        let count = self.visible.len();
        let inner = child(ui, "pack-rows", r);
        let p = inner.painter();
        if count == 0 {
            let label = if self.loading.is_some() {
                "Загрузка…"
            } else if self.error.is_some() {
                "Не удалось загрузить наборы"
            } else if !self.filter.trim().is_empty() {
                "Ничего не найдено"
            } else {
                match self.query.tab {
                    PackTab::Installed => "Наборов пока нет",
                    PackTab::Archive => "Архив пуст",
                    PackTab::Featured => "Нет рекомендаций",
                }
            };
            text(
                p,
                r.center(),
                Align2::CENTER_CENTER,
                label,
                normal(14.),
                t.dim,
            );
            return None;
        }
        self.scroll
            .resize(f64::from(H) * count as f64, f64::from(r.height()));
        scroll_input(&inner, r, &mut self.scroll, prefs.motion(), true);
        let top = r.top() - self.scroll.offset() as f32;
        let start = (self.scroll.offset() / H as f64) as usize;
        let end = (start + (r.height() / H).ceil() as usize + 1).min(count);
        let mut movement = None;
        let mut selected = None;
        for j in start..end {
            let idx = self.visible[j];
            let pack = &self.rows[idx];
            let row = xy(r.left(), top + H * j as f32, r.width() - 9., H - 3.);
            if !row.intersects(r) {
                continue;
            }
            let grip = centered(row.left_center() + vec2(11., 0.), 24., 46.);
            if editing {
                let a = inner
                    .interact(
                        grip,
                        inner.scope_id().with(("grip", pack.id)),
                        Sense::drag(),
                    )
                    .on_hover_cursor(CursorIcon::Grab);
                if a.drag_started() {
                    self.dragging = Some(pack.id);
                }
                a.on_hover_text("Перетащить набор");
            }
            let dragging = self.dragging == Some(pack.id);
            if dragging || inner.rect_contains_pointer(row) {
                p.rect_filled(row, 12, if dragging { t.selected } else { t.hover });
            }
            if editing {
                for x in [-2.5, 2.5] {
                    for y in [-5., 0., 5.] {
                        p.circle_filled(grip.center() + vec2(x, y), 1.4, t.dim);
                    }
                }
            }
            let left = row.left_center() + vec2(if editing { 49. } else { 25. }, 0.);
            images.cover(p, centered(left, 43., 43.), pack, t, prefs);
            let mut right = row.right() - 19.;
            let mut command = None;
            if !self.changed && !self.stale && self.loading.is_none() {
                for (op, symbol, tip) in [
                    (PackAction::Remove, Icon::Trash, "Удалить из коллекции"),
                    (PackAction::Archive, Icon::Archive, "Переместить в архив"),
                    (PackAction::Restore, Icon::Undo, "Вернуть из архива"),
                    (PackAction::Install, Icon::Plus, "Добавить набор"),
                ] {
                    if !op.valid(pack) {
                        continue;
                    }
                    if icon_button(
                        &inner,
                        (pack.id, op.label()),
                        pos2(right, row.center().y),
                        symbol,
                        tip,
                        t,
                    )
                    .clicked()
                    {
                        command = Some(op);
                    }
                    right -= 36.;
                }
            }
            if editing {
                if self.changed {
                    right -= 72.;
                }
                for (down, symbol, label) in [(true, Icon::Down, "Ниже"), (false, Icon::Up, "Выше")]
                {
                    let target = if down {
                        idx.saturating_add(1)
                    } else {
                        idx.saturating_sub(1)
                    };
                    let at = pos2(right, row.center().y);
                    if idx != target && target < count {
                        if icon_button(&inner, (pack.id, label), at, symbol, label, t).clicked() {
                            movement = Some((idx, target));
                        }
                    } else {
                        icon(p, symbol, at, 17., alpha(t.dim, 83));
                    }
                    right -= 36.;
                }
            }
            let width = (right + 12. - left.x - 30.).max(15.);
            line(
                p,
                left + vec2(30., -11.),
                width,
                &pack.title,
                bold(14.),
                t.text,
            );
            let label = if pack.emojis {
                "эмодзи"
            } else {
                "стикеров"
            };
            let description = if self.query.tab == PackTab::Featured && pack.installed {
                "Уже добавлен".into()
            } else {
                format!("{} · {}", pack.count, label)
            };
            line(
                p,
                left + vec2(30., 12.),
                width,
                description,
                normal(13.),
                t.soft,
            );
            if !pack.slug.is_empty() {
                let a = hit(
                    &inner,
                    ("view-pack", pack.id),
                    xy(left.x - 22., row.top(), width + 52., row.height()),
                );
                if a.clicked() && self.dragging.is_none() {
                    selected = Some(Action::Preview(pack.clone()));
                }
                a.on_hover_text(format!("{} · Просмотреть", pack.title));
            }
            if let Some(action) = command {
                self.confirm = Some((pack.clone(), action));
            }
        }
        if let Some(id) = self.dragging {
            if !editing || !inner.input(|i| i.pointer.primary_down()) {
                self.dragging = None;
            } else if let Some(pos) = inner.input(|i| i.pointer.interact_pos())
                && let Some(i) = self.rows.iter().position(|v| v.id == id)
            {
                inner.ctx().set_cursor_icon(CursorIcon::Grabbing);
                let j = (((pos.y - top) / H).floor() as usize).min(count - 1);
                movement = Some((i, j));
                let dir = if pos.y < r.top() + 18. {
                    -1.
                } else if pos.y > r.bottom() - 18. {
                    1.
                } else {
                    0.
                };
                if dir != 0. {
                    let dt = inner.input(|i| i.stable_dt.min(0.05));
                    self.scroll
                        .jump(self.scroll.offset() + f64::from(dir * dt * 410.));
                    inner.ctx().request_repaint();
                }
            }
        }
        if let Some((i, j)) = movement {
            self.move_to(i, j);
        }
        scrollbar(&inner, "scroll-packs", r, &mut self.scroll, t);
        selected
    }
}

impl View {
    fn footer(&mut self, ui: &Ui, r: Rect, t: Theme) -> Option<Action> {
        let p = ui.painter();
        let y = r.bottom() - 41.;
        let caption = xy(r.left(), y - 31., r.width(), 27.);
        let label = if self.stale {
            "Список уже изменён на другом устройстве"
        } else if let Some(e) = &self.error {
            e
        } else if self.changed {
            "Новый порядок ещё не сохранён"
        } else if self.query.tab == PackTab::Installed && self.filter.trim().is_empty() {
            "Порядок меняется перетаскиванием или стрелками"
        } else {
            "Нажмите на название для просмотра"
        };
        let issue = self.stale || self.error.is_some();
        line(
            p,
            caption.left_center(),
            caption.width(),
            label,
            normal(13.),
            if issue { t.red } else { t.soft },
        );
        if issue {
            ui.interact(caption, ui.scope_id().with("packs-status"), Sense::hover())
                .on_hover_text(label);
        }
        let w = (r.width() - 9.) * 0.5;
        let left = xy(r.left(), y, w, 41.);
        let right = xy(r.right() - w, y, w, 41.);
        if self.changed && !self.stale {
            if button(ui, "undo-order", left, "Отменить", false, t).clicked() {
                self.reset_order();
            } else if button(ui, "save-order", right, "Сохранить", true, t).clicked() {
                return Some(Action::Update(PackCmd::Order {
                    emojis: self.query.emojis,
                    base: self.base.clone(),
                    order: self.ids(),
                }));
            }
        } else {
            if button(ui, "done", left, "Закрыть", false, t).clicked() {
                return Some(Action::Close);
            }
            if self.loading.is_some() {
                text(
                    p,
                    right.center(),
                    Align2::CENTER_CENTER,
                    "Загрузка…",
                    normal(13.),
                    t.dim,
                );
            } else if self.stale || self.error.is_some() {
                if button(ui, "reload", right, "Обновить", true, t).clicked() {
                    return Some(Action::Load(PackQuery {
                        cursor: 0,
                        ..self.query
                    }));
                }
            } else if let Some(cursor) = self.next {
                if button(ui, "more", right, "Загрузить ещё", true, t).clicked() {
                    return Some(Action::Load(PackQuery {
                        cursor,
                        ..self.query
                    }));
                }
            } else {
                text(
                    p,
                    right.center(),
                    Align2::CENTER_CENTER,
                    format!("Наборов  ·  {}", self.visible.len()),
                    normal(14.),
                    t.soft,
                );
            }
        }
        None
    }
}

impl View {
    fn show(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        t: Theme,
        prefs: &Prefs,
        images: &mut pictures::Pictures,
        demo: bool,
    ) -> Option<Action> {
        if let Some(d) = &self.details {
            return d.show(ui, r, t, prefs, images, demo);
        }
        if let Some((pack, op)) = self.confirm.as_ref() {
            if images.confirm_set(ui, r, t, prefs, (pack, *op))? {
                return Some(Action::Update(PackCmd::Change(pack.clone(), *op)));
            }
            self.confirm = None;
            return None;
        }
        let w = (r.width() - 8.) * 0.5;
        let select = |q: PackQuery| {
            if self.changed {
                None
            } else {
                Some(Action::Load(q))
            }
        };
        for (i, label) in ["Стикеры", "Эмодзи"].iter().enumerate() {
            let emojis = i == 1;
            let slot = xy(r.left() + (w + 8.) * i as f32, r.top(), w, 38.);
            if button(ui, ("kind", i), slot, label, self.query.emojis == emojis, t).clicked()
                && self.query.emojis != emojis
            {
                return select(PackQuery {
                    emojis,
                    tab: self.query.tab,
                    cursor: 0,
                });
            }
        }
        let w = (r.width() - 12.) / 3.;
        for (i, (tab, label)) in PackTab::ALL.into_iter().enumerate() {
            let rect = xy(r.left() + (w + 6.) * i as f32, r.top() + 47., w, 35.);
            let a = hit(ui, ("tab", tab), rect);
            let selected = self.query.tab == tab;
            if selected || a.hovered() {
                ui.painter()
                    .rect_filled(rect, 10, if selected { t.selected } else { t.hover });
            }
            text(
                ui.painter(),
                rect.center(),
                Align2::CENTER_CENTER,
                label,
                bold(13.5),
                if selected { t.accent } else { t.soft },
            );
            if a.clicked() && !selected {
                return select(PackQuery {
                    tab,
                    cursor: 0,
                    ..self.query
                });
            }
        }
        let search = xy(r.left(), r.top() + 91., r.width() - 45., 38.);
        let changed = field(
            ui,
            "pack-filter",
            search,
            &mut self.filter,
            "Найти в списке",
            false,
            t,
        )
        .changed();
        let clear = !self.filter.is_empty();
        let control = icon_button(
            ui,
            "pack-refresh",
            r.right_top() + vec2(-18., 110.),
            if clear { Icon::Close } else { Icon::Refresh },
            if clear {
                "Очистить"
            } else {
                "Обновить список"
            },
            t,
        );
        if control.clicked() && !clear {
            return select(PackQuery {
                cursor: 0,
                ..self.query
            });
        }
        if changed || control.clicked() {
            if control.clicked() {
                self.filter.clear();
            }
            if self.filter.chars().count() > 100 {
                self.filter = self.filter.chars().take(100).collect();
            }
            self.indexed = false;
            self.scroll.jump(0.);
        }
        let area = Rect::from_min_max(r.min + vec2(0., 138.), r.max - vec2(0., 77.));
        let action = self.list(ui, area, t, images, prefs);
        action.or_else(|| self.footer(ui, r, t))
    }
}
impl Desk {
    pub(in crate::ui::home) fn manage_packs(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        t: Theme,
        prefs: &Prefs,
    ) {
        if self.obscured || prefs.streamer {
            self.sheet = Sheet::None;
            self.close_packs();
            return;
        }
        if self.packs.writing.is_some() {
            text(
                ui.painter(),
                r.center(),
                Align2::CENTER_CENTER,
                "Сохраняем…",
                normal(15.),
                t.soft,
            );
            return;
        }
        let demo = self.offline();
        let Some(v) = self.packs.view.as_mut() else {
            self.sheet = Sheet::None;
            return;
        };
        let Some(action) = v.show(ui, r, t, prefs, &mut self.images, demo) else {
            return;
        };
        match action {
            Action::Load(q) => self.load_packs(q),
            Action::Preview(pack) => {
                let ticket = self.request(Request::Stickers(Shelf::Pack(pack.slug.clone())));
                self.packs.view.as_mut().unwrap().details = Some(Detail {
                    pack,
                    ticket: Some(ticket),
                    items: Vec::new(),
                    error: None,
                });
            }
            Action::Back => {
                if let Some(ticket) = v.details.take().and_then(|d| d.ticket) {
                    self.cancel_read(ticket);
                }
            }
            Action::Update(op) => self.write_packs(op),
            Action::Close => {
                self.sheet = Sheet::None;
                self.close_packs();
            }
        }
    }
}
