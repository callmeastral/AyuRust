//! Picking a status is a draft. Only the explicit Save action can update
//! the account. A delayed RPC must not overwrite a newer server update.
use super::*;

#[derive(Default)]
pub(super) struct Editor {
    base: Option<StatusEmoji>,
    chosen: Option<StatusEmoji>,
    group: StatusGroup,
    items: Vec<StatusEmoji>,
    timer: usize,
    dirty: bool,
    confirm_gift: bool,
    loading: Option<Ticket>,
    saving: Option<Ticket>,
    error: Option<String>,
    failed: bool,
}

fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

impl Desk {
    fn my_status(&self, at: i64) -> Option<&StatusEmoji> {
        StatusEmoji::current(
            self.chats
                .get(&self.me)
                .and_then(|p| p.emoji_status.as_ref()),
            at,
        )
    }
    fn can_set_status(&self) -> bool {
        self.offline() || self.chats.get(&self.me).is_some_and(|v| v.premium)
    }
    pub(super) fn open_status(&mut self, prefs: &Prefs, initial: Option<i64>) {
        if self.obscured || prefs.streamer {
            return;
        }
        if self.status.saving.is_some() {
            self.notify("Статус сохраняется");
            return;
        }
        if let Some(t) = self.status.loading.take() {
            self.cancel_read(t);
        }
        let base = self.my_status(now()).cloned();
        let choice = initial.filter(|&v| v != 0).map(|doc| StatusEmoji {
            doc,
            ..Default::default()
        });
        self.status = Editor {
            dirty: choice.is_some(),
            chosen: choice.or_else(|| base.clone()),
            base,
            ..Default::default()
        };
        self.sheet = Sheet::EmojiStatus;
        self.load_statuses(StatusGroup::Featured);
    }
    fn load_statuses(&mut self, group: StatusGroup) {
        if let Some(t) = self.status.loading.take() {
            self.cancel_read(t);
        }
        self.status.group = group;
        self.status.items.clear();
        self.status.failed = false;
        self.status.loading = Some(self.request(Request::StatusChoices(group)));
    }
    pub(super) fn refresh_recent_statuses(&mut self) {
        if matches!(self.sheet, Sheet::EmojiStatus)
            && !self.obscured
            && self.status.group == StatusGroup::Recent
            && self.status.saving.is_none()
        {
            self.load_statuses(StatusGroup::Recent);
        }
    }
    pub(super) fn sync_status_editor(&mut self) {
        if !self.obscured && matches!(self.sheet, Sheet::EmojiStatus) {
            return;
        }
        if let Some(t) = self.status.loading.take() {
            self.cancel_read(t);
        }
        let saving = self.status.saving;
        if self.status.dirty
            || self.status.base.is_some()
            || !self.status.items.is_empty()
            || self.status.error.is_some()
        {
            self.status = Editor {
                saving,
                ..Default::default()
            };
        }
    }
    pub(super) fn status_choices_ready(&mut self, ticket: Ticket, result: Result<Reply, String>) {
        if self.status.loading != Some(ticket) {
            return;
        }
        self.status.loading = None;
        if !matches!(self.sheet, Sheet::EmojiStatus) || self.obscured {
            return;
        }
        match result {
            Ok(Reply::StatusChoices(items)) => self.status.items = items,
            _ => self.status.failed = true,
        }
    }
    pub(super) fn status_saved(
        &mut self,
        ticket: Ticket,
        before: Option<StatusEmoji>,
        result: Result<Reply, String>,
        prefs: &Prefs,
    ) {
        if self.status.saving != Some(ticket) {
            return;
        }
        self.status.saving = None;
        let active = matches!(self.sheet, Sheet::EmojiStatus) && !self.obscured && !prefs.streamer;
        match result {
            Ok(Reply::StatusConflict(actual)) => {
                let at = now();
                if self.my_status(at) == StatusEmoji::current(before.as_ref(), at)
                    && let Some(chat) = self.chats.get_mut(&self.me)
                {
                    chat.update_emoji_status(actual);
                }
                if active {
                    self.status.base = self.my_status(at).cloned();
                    self.status.chosen = self.status.base.clone();
                    self.status.timer = 0;
                    self.status.dirty = false;
                    self.status.confirm_gift = false;
                    self.status.error = Some("Статус изменился. Выберите эмодзи заново".into());
                }
            }
            Ok(Reply::StatusUpdated(next)) => {
                let at = now();
                let live = self.my_status(at);
                let current = live == StatusEmoji::current(before.as_ref(), at)
                    || live == StatusEmoji::current(next.as_ref(), at);
                let cleared = next.is_none();
                if current && let Some(chat) = self.chats.get_mut(&self.me) {
                    chat.update_emoji_status(next);
                }
                if active {
                    self.sheet = Sheet::None;
                    self.notify(if !current {
                        "Статус уже изменён на другом устройстве"
                    } else if cleared {
                        "Статус снят"
                    } else {
                        "Эмодзи-статус установлен"
                    });
                }
            }
            other => {
                if !self.offline() {
                    self.sync.peer(self.me);
                }
                if active {
                    self.status.error = Some(
                        other
                            .err()
                            .unwrap_or_else(|| "Не удалось изменить статус".into()),
                    );
                    self.status.confirm_gift = false;
                } else if !self.obscured && !prefs.streamer {
                    self.notify("Не удалось изменить статус");
                }
            }
        }
    }
    fn pick_status(&mut self, item: Option<StatusEmoji>) {
        self.status.chosen = item;
        self.status.dirty = true;
        self.status.confirm_gift = false;
        self.status.error = None;
    }
    fn save_status(&mut self, prefs: &Prefs) {
        if !matches!(self.sheet, Sheet::EmojiStatus)
            || self.obscured
            || prefs.streamer
            || self.status.saving.is_some()
            || !self.status.dirty
        {
            return;
        }
        let at = now();
        let before = StatusEmoji::current(self.status.base.as_ref(), at).cloned();
        if self.my_status(at) != before.as_ref() {
            self.status.error = Some("Статус изменился. Откройте выбор заново".into());
            self.status.confirm_gift = false;
            return;
        }
        let next = match self.status.chosen.as_ref() {
            Some(v) => {
                if !self.can_set_status() {
                    return;
                }
                let Ok(item) = v.with_timer(self.status.timer, at) else {
                    return;
                };
                if item.validate(at).is_err() {
                    return;
                }
                if item.gift.is_some() && !self.status.confirm_gift {
                    self.status.confirm_gift = true;
                    return;
                }
                Some(item)
            }
            None => None,
        };
        if next == before {
            self.sheet = Sheet::None;
            return;
        }
        self.status.error = None;
        self.status.saving = Some(self.request(Request::SetStatusEmoji { before, next }));
    }
}

fn timer_label(item: &StatusEmoji) -> String {
    if let Some(gift) = &item.gift {
        return gift.title.clone();
    }
    if let Some(t) = item
        .until
        .and_then(|v| chrono::DateTime::from_timestamp(i64::from(v), 0))
    {
        return format!(
            "До {}",
            t.with_timezone(&chrono::Local).format("%d.%m в %H:%M")
        );
    }
    "Действует без срока".into()
}
fn draw(pic: &mut pictures::Pictures, p: &Painter, slot: Rect, id: i64, t: Theme) {
    if !pic.paint_emoji(p, slot, id, t.accent, true) {
        if let Some(alt) = pic.emoji_alt(id).filter(|s| !s.is_empty()) {
            text(
                p,
                slot.center(),
                Align2::CENTER_CENTER,
                alt,
                normal(slot.height() * 0.62),
                t.soft,
            );
        } else {
            icon(p, Icon::Emoji, slot.center(), slot.height() * 0.64, t.dim);
        }
    }
}

impl Desk {
    fn statuses_grid(&mut self, ui: &mut Ui, area: Rect, t: Theme) {
        let group = self.status.group;
        if self.status.failed {
            if button(
                ui,
                "retry-status",
                centered(area.center(), 196., 37.),
                "Загрузить снова",
                false,
                t,
            )
            .clicked()
            {
                self.load_statuses(group);
            }
            return;
        }
        if self.status.items.is_empty() {
            let empty = if self.status.loading.is_some() {
                "Загрузка…"
            } else {
                match group {
                    StatusGroup::Recent => "Вы пока не выбирали статус",
                    StatusGroup::Gifts => "Нет коллекционных подарков",
                    _ => "Здесь пока пусто",
                }
            };
            text(
                ui.painter(),
                area.center(),
                Align2::CENTER_CENTER,
                empty,
                normal(14.),
                t.soft,
            );
            return;
        }
        let mut grid = child(ui, "status-grid", area);
        let mut pick = None;
        ScrollArea::vertical()
            .id_salt(("status-emojis", group))
            .show(&mut grid, |ui| {
                ui.spacing_mut().item_spacing.y = 1.;
                let cols = (ui.available_width() / 51.).floor().clamp(4., 9.) as usize;
                let step = (ui.available_width() - 4.) / cols as f32;
                for chunk in self.status.items.chunks(cols) {
                    let (row, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), step), Sense::hover());
                    if !ui.is_rect_visible(row) {
                        continue;
                    }
                    for (i, value) in chunk.iter().enumerate() {
                        let slot =
                            xy(row.left() + i as f32 * step, row.top(), step, step).shrink(2.);
                        let a = hit(
                            ui,
                            ("status-item", value.doc, value.gift.as_ref().map(|g| g.id)),
                            slot,
                        );
                        let p = ui.painter();
                        if self.status.chosen.as_ref().is_some_and(|s| s.same(value)) {
                            soft_rect(p, slot, 13, t.selected, t.accent);
                        } else if a.hovered() {
                            p.rect_filled(slot, 13, t.hover);
                        }
                        draw(&mut self.images, p, slot.shrink(5.), value.doc, t);
                        if a.clicked() {
                            pick = Some(value.clone());
                        }
                        if let Some(g) = &value.gift {
                            a.on_hover_text(&g.title);
                        }
                    }
                }
            });
        if let Some(item) = pick {
            self.pick_status(Some(item));
        }
    }
    fn gift_warning(&mut self, ui: &Ui, r: Rect, t: Theme, prefs: &Prefs) {
        let Some(status) = self.status.chosen.as_ref() else {
            self.status.confirm_gift = false;
            return;
        };
        let p = ui.painter();
        let y = r.top() + r.height() * 0.26;
        draw(
            &mut self.images,
            p,
            centered(pos2(r.center().x, y), 104., 104.),
            status.doc,
            t,
        );
        let mut name =
            egui::text::LayoutJob::simple_singleline(timer_label(status), bold(18.), t.text);
        name.wrap.max_width = r.width() - 12.;
        name.wrap.max_rows = 1;
        name.wrap.break_anywhere = true;
        let g = p.layout_job(name);
        p.galley(pos2(r.center().x - g.size().x * 0.5, y + 66.), g, t.text);
        let mut job=egui::text::LayoutJob::simple("Telegram заменит цвета и узор профиля оформлением подарка. Предыдущие настройки будут сброшены.".into(),normal(15.),t.soft,r.width().min(345.));
        job.halign = Align::Center;
        let g = p.layout_job(job);
        p.galley(pos2(r.center().x, y + 111.), g, t.soft);
        let w = (r.width() - 10.) * 0.5;
        if button(
            ui,
            "back-warning",
            xy(r.left(), r.bottom() - 43., w, 43.),
            "Назад",
            false,
            t,
        )
        .clicked()
        {
            self.status.confirm_gift = false;
        }
        if button(
            ui,
            "accept-warning",
            xy(r.right() - w, r.bottom() - 43., w, 43.),
            "Установить",
            true,
            t,
        )
        .clicked()
        {
            self.save_status(prefs);
        }
    }
}

impl Desk {
    pub(super) fn status_form(&mut self, ui: &mut Ui, r: Rect, t: Theme, prefs: &Prefs) {
        if prefs.streamer || self.obscured {
            self.sheet = Sheet::None;
            self.sync_status_editor();
            return;
        }
        if self.status.saving.is_some() {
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
        if self.status.confirm_gift {
            return self.gift_warning(ui, r, t, prefs);
        }
        let p = ui.painter().clone();
        let at = now();
        let current = StatusEmoji::current(self.status.base.as_ref(), at);
        let preview = if self.status.dirty {
            self.status.chosen.as_ref()
        } else {
            current
        };
        let c = r.min + vec2(29., 28.);
        p.circle_filled(c, 27., t.surface);
        if let Some(item) = preview {
            draw(&mut self.images, &p, centered(c, 42., 42.), item.doc, t);
        } else {
            icon(&p, Icon::Star, c, 29., t.dim);
        }
        line(
            &p,
            r.min + vec2(69., 16.),
            r.width() - 120.,
            self.name.clone(),
            bold(16.),
            t.text,
        );
        let label = match preview {
            Some(v) if !self.status.dirty || v.gift.is_some() => timer_label(v),
            Some(_) => "Предпросмотр статуса".into(),
            None if self.status.dirty && current.is_some() => "Статус будет снят".into(),
            None => "Выберите эмодзи".into(),
        };
        line(
            &p,
            r.min + vec2(69., 39.),
            r.width() - 120.,
            label,
            normal(14.),
            t.soft,
        );
        if preview.is_some()
            && icon_button(
                ui,
                "remove-status",
                pos2(r.right() - 20., c.y),
                Icon::Trash,
                "Снять статус",
                t,
            )
            .clicked()
        {
            self.pick_status(None);
        }
        let width = (r.width() - 12.) / 3.;
        for (i, (group, label)) in StatusGroup::ALL.into_iter().enumerate() {
            let rect = xy(
                r.left() + (width + 6.) * i as f32,
                r.top() + 68.,
                width,
                36.,
            );
            if button(
                ui,
                ("status-group", group),
                rect,
                label,
                self.status.group == group,
                t,
            )
            .clicked()
                && self.status.group != group
            {
                self.load_statuses(group);
            }
        }
        let footer = r.bottom() - 119.;
        self.statuses_grid(
            ui,
            xy(r.left(), r.top() + 114., r.width(), footer - r.top() - 123.),
            t,
        );
        p.hline(r.x_range(), footer, Stroke::new(1., t.border));
        if self.status.chosen.is_some() {
            let fixed = 83.;
            let w = (r.width() - 20. - fixed) / 5.;
            let mut x = r.left();
            for (index, (_, label)) in STATUS_TIMES.iter().enumerate() {
                let width = if index == 0 { fixed } else { w };
                let rect = xy(x, footer + 10., width, 34.);
                let a = hit(ui, ("timer", index), rect);
                let active = index == self.status.timer
                    && (self.status.dirty
                        || self
                            .status
                            .chosen
                            .as_ref()
                            .is_some_and(|s| s.until.is_none()));
                p.rect_filled(
                    rect,
                    10,
                    if active {
                        t.selected
                    } else if a.hovered() {
                        t.hover
                    } else {
                        t.surface
                    },
                );
                text(
                    &p,
                    rect.center(),
                    Align2::CENTER_CENTER,
                    label,
                    bold(13.),
                    if active { t.accent } else { t.soft },
                );
                if a.clicked() {
                    self.status.timer = index;
                    self.status.dirty = true;
                    self.status.error = None;
                }
                x += width + 4.;
            }
        }
        let allowed = self.status.chosen.is_none() || self.can_set_status();
        if let Some(err) = &self.status.error {
            let slot = xy(r.left(), footer + 46., r.width(), 29.);
            line(
                &p,
                slot.left_center(),
                slot.width(),
                err,
                normal(13.),
                t.red,
            );
            ui.interact(slot, ui.scope_id().with("status-error"), Sense::hover())
                .on_hover_text(err);
        } else if !self.can_set_status() {
            text(
                &p,
                pos2(r.center().x, footer + 60.),
                Align2::CENTER_CENTER,
                "Для установки нужен Telegram Premium",
                normal(13.),
                t.soft,
            );
        }
        let action = xy(r.left(), r.bottom() - 42., r.width(), 42.);
        let clear = self.status.chosen.is_none();
        let label = if clear && self.status.dirty {
            "Снять статус"
        } else {
            "Сохранить"
        };
        if allowed && self.status.dirty && (!clear || self.my_status(at).is_some()) {
            if button(ui, "save-status", action, label, true, t).clicked() {
                self.save_status(prefs);
            }
        } else {
            p.rect_filled(action, 11, t.surface);
            text(
                &p,
                action.center(),
                Align2::CENTER_CENTER,
                "Сохранить",
                bold(14.),
                t.dim,
            );
        }
    }
    pub(super) fn preview_status(&mut self, prefs: &Prefs, gift: bool) {
        self.open_status(prefs, Some(5004));
        self.status.timer = 1;
        if gift {
            self.load_statuses(StatusGroup::Gifts);
            self.status.chosen = sample_statuses(StatusGroup::Gifts).into_iter().next();
            self.status.confirm_gift = true;
        }
    }
}
pub(super) fn sample_statuses(group: StatusGroup) -> Vec<StatusEmoji> {
    let docs: Vec<i64> = match group {
        StatusGroup::Featured => (5001..=5023).chain([4001, 4009]).collect(),
        StatusGroup::Recent => vec![5014, 5004, 5015, 5003, 5008],
        StatusGroup::Gifts => vec![5012, 5018],
    };
    docs.into_iter()
        .map(|doc| StatusEmoji {
            doc,
            until: None,
            gift: (group == StatusGroup::Gifts).then(|| {
                std::sync::Arc::new(Collectible {
                    id: doc + 9,
                    backdrop: [0x775ed1, 0x4460b1, 0xf2e4ff, 0xfffffe],
                    pattern: doc,
                    title: if doc == 5012 {
                        "Полярное сияние"
                    } else {
                        "Путешествие"
                    }
                    .into(),
                })
            }),
        })
        .collect()
}
