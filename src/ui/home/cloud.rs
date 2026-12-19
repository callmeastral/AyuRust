use super::*;

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Hash)]
enum Page {
    #[default]
    Rules,
    Include,
    Exclude,
    Pins,
}

#[derive(Default)]
pub(super) struct Editor {
    original: Option<CloudFolder>,
    value: CloudFolder,
    query: String,
    page: Page,
    confirm: bool,
    saving: Option<Ticket>,
    last: Ticket,
    refresh: bool,
}
impl Editor {
    fn selected(&self, k: ChatId) -> bool {
        match self.page {
            Page::Include => self.value.included.contains(&k),
            Page::Exclude => self.value.excluded.contains(&k),
            Page::Pins => self.value.pinned.contains(&k),
            Page::Rules => false,
        }
    }
    fn flip(&mut self, k: ChatId) {
        let v = &mut self.value;
        match self.page {
            Page::Include => {
                if !v.included.remove(&k) {
                    v.excluded.remove(&k);
                    v.included.insert(k);
                }
            }
            Page::Exclude => {
                if !v.excluded.remove(&k) {
                    v.included.remove(&k);
                    v.pinned.retain(|&p| p != k);
                    v.excluded.insert(k);
                }
            }
            Page::Pins => {
                if let Some(i) = v.pinned.iter().position(|&p| p == k) {
                    v.pinned.remove(i);
                } else {
                    v.excluded.remove(&k);
                    v.pinned.push(k);
                }
            }
            Page::Rules => (),
        }
    }
}

impl Desk {
    pub(super) fn edit_cloud(&mut self, id: Option<i32>) {
        if self.cloud.saving.is_some() {
            self.notify("Дождитесь сохранения папки");
            return;
        }
        let original = id
            .and_then(|id| self.folders.iter().find(|f| f.id == id))
            .cloned();
        if original.as_ref().is_some_and(|f| f.shared) {
            self.notify("Общая папка доступна для просмотра");
            return;
        }
        if original.is_none() && id.is_some() {
            self.notify("Папка недоступна");
            return;
        }
        let value = original.clone().unwrap_or_else(|| CloudFolder {
            skip_archived: true,
            ..Default::default()
        });
        self.cloud = Editor {
            original,
            value,
            last: self.cloud.last,
            refresh: self.cloud.refresh,
            ..Default::default()
        };
        self.sheet = Sheet::Cloud;
    }
    pub(super) fn refresh_folders(&mut self) {
        if self
            .pending
            .values()
            .chain(self.queue.iter().map(|(_, v)| v))
            .any(|v| matches!(v, Request::Folders | Request::SetFolder { .. }))
        {
            self.cloud.refresh = true;
        } else {
            self.cloud.refresh = false;
            self.request(Request::Folders);
        }
    }
    pub(super) fn folder_result(
        &mut self,
        ticket: Ticket,
        req: &Request,
        result: &Result<Reply, String>,
    ) -> bool {
        if let Request::SetFolder { next, .. } = req {
            if self.cloud.saving != Some(ticket) {
                return false;
            }
            self.cloud.saving = None;
            self.cloud.confirm = false;
            if result.is_ok() {
                if matches!(self.sheet, Sheet::Cloud) {
                    self.settings(SettingsPage::Filters);
                }
                self.notify(if next.is_some() {
                    "Папка сохранена"
                } else {
                    "Папка удалена"
                });
            }
            if !self.offline() {
                self.cloud.refresh = true;
            }
        } else if !matches!(req, Request::Folders) {
            return true;
        }
        if self.cloud.refresh {
            self.refresh_folders();
        }
        if self.cloud.last > ticket {
            return false;
        }
        if result.is_ok() {
            self.cloud.last = ticket;
        }
        true
    }
    pub(super) fn submit_folder(&mut self, delete: bool) {
        if self.cloud.saving.is_some() {
            return;
        }
        if delete && self.cloud.original.is_none() {
            return;
        }
        self.cloud.value.title = self.cloud.value.title.trim().to_owned();
        if !delete && let Err(e) = self.cloud.value.validate() {
            self.notify(e);
            return;
        }
        if self
            .cloud
            .original
            .as_ref()
            .is_some_and(|o| !self.folders.contains(o))
        {
            self.notify("Папка уже изменилась. Откройте её заново");
            return;
        }
        let base = self.cloud.original.clone().map(Box::new);
        let next = (!delete).then(|| Box::new(self.cloud.value.clone()));
        if base == next {
            self.settings(SettingsPage::Filters);
            return;
        }
        self.cloud.saving = Some(self.request(Request::SetFolder { base, next }));
    }
    pub(super) fn cloud_form(&mut self, ui: &mut Ui, r: Rect, t: Theme, prefs: &Prefs) {
        let p = ui.painter().clone();
        if self.cloud.saving.is_some() {
            text(
                &p,
                r.center(),
                Align2::CENTER_CENTER,
                "Сохраняем папку…",
                normal(15.),
                t.soft,
            );
            return;
        }
        let (x, y, w) = (r.left(), r.top(), r.width());
        if self.cloud.confirm {
            let center = r.center();
            p.circle_filled(center - vec2(0., 90.), 35., alpha(t.red, 24));
            icon(&p, Icon::Trash, center - vec2(0., 90.), 31., t.red);
            text(
                &p,
                center - vec2(0., 20.),
                Align2::CENTER_CENTER,
                "Удалить папку на всех устройствах?",
                bold(16.),
                t.text,
            );
            text(
                &p,
                center + vec2(0., 10.),
                Align2::CENTER_CENTER,
                "Чаты и сообщения сохранятся.",
                normal(14.),
                t.dim,
            );
            if button(
                ui,
                "back",
                centered(center + vec2(0., 113.), 240., 40.),
                "Отмена",
                false,
                t,
            )
            .clicked()
            {
                self.cloud.confirm = false;
            }
            let mut red = t;
            red.action = rgb(0xc33749);
            if button(
                ui,
                "delete",
                centered(center + vec2(0., 62.), 240., 40.),
                "Удалить папку",
                true,
                red,
            )
            .clicked()
            {
                self.submit_folder(true);
            }
            return;
        }
        let name = xy(x, y, w - 60., 42.);
        field(
            ui,
            "cloud-title",
            name,
            &mut self.cloud.value.title,
            "Название папки",
            false,
            t,
        );
        let n = self.cloud.value.title.chars().count();
        text(
            &p,
            pos2(r.right(), name.center().y),
            Align2::RIGHT_CENTER,
            format!("{n}/12"),
            normal(13.),
            if n > 12 { t.red } else { t.dim },
        );
        let narrow = w < 427.;
        let tab = (w - 12.) / 4.;
        let pages = [
            (Page::Rules, "Правила", "Правила"),
            (Page::Include, "Добавить", "Всегда"),
            (Page::Exclude, "Исключить", "Скрыть"),
            (Page::Pins, "Закрепить", "Закреп."),
        ];
        for (i, (page, label, small)) in pages.into_iter().enumerate() {
            let a = xy(x + i as f32 * (tab + 4.), y + 56., tab, 35.);
            let active = page == self.cloud.page;
            let resp = hit(ui, ("cloud-tab", page), a);
            p.rect_filled(
                a,
                9,
                if active {
                    t.selected
                } else if resp.hovered() {
                    t.hover
                } else {
                    t.surface
                },
            );
            text(
                &p,
                a.center(),
                Align2::CENTER_CENTER,
                if narrow { small } else { label },
                bold(13.),
                if active { t.accent } else { t.soft },
            );
            if resp.clicked() {
                self.cloud.page = page;
                self.cloud.query.clear();
            }
        }
        let area = Rect::from_min_max(pos2(x, y + 104.), pos2(r.right(), r.bottom() - 61.));
        if self.cloud.page == Page::Rules {
            let mut scroll = child(ui, "criteria", area);
            let v = &mut self.cloud.value;
            let rules = [
                ("Контакты", &mut v.contacts),
                ("Остальные пользователи", &mut v.strangers),
                ("Группы", &mut v.groups),
                ("Каналы", &mut v.channels),
                ("Боты", &mut v.bots),
                ("Без уведомлений", &mut v.skip_muted),
                ("Прочитанные", &mut v.skip_read),
                ("Архив", &mut v.skip_archived),
            ];
            scroll.spacing_mut().item_spacing.y = 1.;
            ScrollArea::vertical().show(&mut scroll, |ui| {
                for (i, (label, value)) in rules.into_iter().enumerate() {
                    if i == 0 || i == 5 {
                        let (row, _) =
                            ui.allocate_exact_size(vec2(ui.available_width(), 29.), Sense::hover());
                        text(
                            ui.painter(),
                            row.left_center() + vec2(4., 0.),
                            Align2::LEFT_CENTER,
                            if i == 0 {
                                "Включить по типу"
                            } else {
                                "Исключить из папки"
                            },
                            bold(13.),
                            t.accent,
                        );
                    }
                    let (row, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 39.), Sense::hover());
                    let left = xy(row.left(), row.top(), row.width() - 55., row.height());
                    let clicked = hit(ui, ("folder-rule", i), left);
                    if clicked.hovered() {
                        ui.painter().rect_filled(row, 8, t.hover);
                    }
                    if clicked.clicked() {
                        *value = !*value;
                    }
                    line(
                        ui.painter(),
                        row.left_center() + vec2(4., 0.),
                        left.width() - 7.,
                        label,
                        normal(14.),
                        t.text,
                    );
                    toggle(
                        ui,
                        ("rule", i),
                        centered(row.right_center() - vec2(26., 0.), 46., 35.),
                        value,
                        t,
                    );
                }
            });
        } else {
            self.cloud_picker(ui, area, t, prefs);
        }
        let mut footer = xy(x, r.bottom() - 43., w, 43.);
        if self.cloud.original.is_some() {
            if icon_button(
                ui,
                "trash-folder",
                footer.left_center() + vec2(21., 0.),
                Icon::Trash,
                "Удалить папку",
                t,
            )
            .clicked()
            {
                self.cloud.confirm = true;
            }
            footer.min.x += 54.;
        }
        let label = if self.offline() {
            "Сохранить в деморежиме"
        } else {
            "Сохранить в Telegram"
        };
        if button(ui, "save-folder", footer, label, true, t).clicked() {
            self.submit_folder(false);
        }
    }
    fn cloud_picker(&mut self, ui: &mut Ui, r: Rect, t: Theme, prefs: &Prefs) {
        let q = xy(r.left(), r.top(), r.width(), 40.);
        field(
            ui,
            "cloud-search",
            q,
            &mut self.cloud.query,
            "Поиск чатов",
            false,
            t,
        );
        let search = self.cloud.query.trim().to_lowercase();
        let mut ids = self
            .order
            .iter()
            .copied()
            .filter(|k| {
                search.is_empty()
                    || self
                        .chats
                        .get(k)
                        .is_some_and(|c| c.search_key.contains(&search))
            })
            .collect::<Vec<_>>();
        let mut unseen = self
            .cloud
            .value
            .pinned
            .iter()
            .chain(&self.cloud.value.included)
            .chain(&self.cloud.value.excluded)
            .filter(|k| self.cloud.selected(**k) && !self.chats.contains_key(k))
            .copied()
            .collect::<Vec<_>>();
        unseen.sort_unstable();
        unseen.dedup();
        if search.is_empty() {
            ids.extend(unseen);
        }
        let count = match self.cloud.page {
            Page::Include => self.cloud.value.included.len(),
            Page::Exclude => self.cloud.value.excluded.len(),
            Page::Pins => self.cloud.value.pinned.len(),
            _ => 0,
        };
        let note = if self.cloud.page == Page::Pins {
            "Закреплены по порядку выбора"
        } else {
            "Выбрано чатов"
        };
        line(
            ui.painter(),
            r.min + vec2(2., 58.),
            r.width(),
            format!("{note} · {count}"),
            normal(13.),
            t.dim,
        );
        let mut view = child(
            ui,
            ("folder-rows", self.cloud.page),
            Rect::from_min_max(r.min + vec2(0., 77.), r.max),
        );
        ScrollArea::vertical().show_rows(&mut view, 45., ids.len(), |ui, range| {
            for index in range {
                let k = ids[index];
                let (row, response) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 45.), Sense::click());
                let selected = self.cloud.selected(k);
                let p = ui.painter();
                if selected || response.hovered() {
                    p.rect_filled(row, 10, if selected { t.selected } else { t.hover });
                }
                if let Some(c) = self.chats.get(&k) {
                    self.images
                        .avatar(p, row.left_center() + vec2(23., 0.), 33., c, prefs, t);
                    line(
                        p,
                        row.left_center() + vec2(50., 0.),
                        row.width() - 106.,
                        self.title(c, prefs),
                        normal(14.),
                        t.text,
                    );
                } else {
                    line(
                        p,
                        row.left_center() + vec2(12., 0.),
                        row.width() - 60.,
                        if prefs.streamer {
                            "Чат".into()
                        } else {
                            format!("Чат {k}")
                        },
                        normal(14.),
                        t.soft,
                    );
                }
                if selected {
                    if self.cloud.page == Page::Pins
                        && let Some(i) = self.cloud.value.pinned.iter().position(|&id| id == k)
                    {
                        text(
                            p,
                            row.right_center() - vec2(23., 0.),
                            Align2::CENTER_CENTER,
                            format!("{}", i + 1),
                            bold(14.),
                            t.accent,
                        );
                    } else {
                        icon(
                            p,
                            Icon::Check,
                            row.right_center() - vec2(23., 0.),
                            18.,
                            t.accent,
                        );
                    }
                }
                if response.clicked() {
                    self.cloud.flip(k);
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exclusions_remove_conflicting_pins_and_explicit_chats() {
        let mut editor = Editor {
            page: Page::Include,
            ..Default::default()
        };
        editor.flip(35);
        editor.page = Page::Pins;
        editor.flip(-12);
        editor.flip(35);
        assert_eq!(editor.value.pinned, [-12, 35]);
        editor.page = Page::Exclude;
        editor.flip(35);
        assert!(editor.selected(35));
        assert!(!editor.value.included.contains(&35));
        assert_eq!(editor.value.pinned, [-12]);
        editor.page = Page::Include;
        editor.flip(35);
        assert!(editor.value.excluded.is_empty());
    }
}
