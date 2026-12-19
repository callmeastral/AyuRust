use super::super::inspector::panel_button;
use super::*;
impl Desk {
    pub(super) fn people_picker(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        t: Theme,
        prefs: &Prefs,
        forward: Option<(ChatId, Vec<MsgId>)>,
    ) {
        let x = r.left();
        let y = r.top();
        let w = r.width();
        let search = xy(x, y, w, 40.);
        field(
            ui,
            "contact-search",
            search,
            &mut self.tools.contact_query,
            "Поиск по имени",
            false,
            t,
        );
        let q = self.tools.contact_query.trim().to_lowercase();
        let mut area = Rect::from_min_max(pos2(x, y + 50.), r.max);
        let add_to = match self.sheet {
            Sheet::InviteMember(id) => Some(id),
            _ => None,
        };
        if forward.is_none() && add_to.is_none() {
            let r = xy(x, area.top(), w, 42.);
            let mut buttons = child(ui, "resolve-area", r);
            if panel_button(
                &mut buttons,
                Icon::Pen,
                "По имени, номеру или ссылке",
                t,
                false,
            )
            .clicked()
            {
                self.tools.query = self.tools.contact_query.clone();
                self.sheet = Sheet::NewChat;
            }
            let w1 = (w - 10.) * 0.5;
            let y = area.top() + 47.;
            if button(ui, "new-group", xy(x, y, w1, 37.), "Новая группа", false, t).clicked()
            {
                self.begin_create(false);
            }
            if button(
                ui,
                "new-channel",
                xy(x + w1 + 10., y, w1, 37.),
                "Новый канал",
                false,
                t,
            )
            .clicked()
            {
                self.begin_create(true);
            }
            area.min.y += 95.;
            if prefs.stories && !prefs.streamer {
                if button(
                    ui,
                    "new-story",
                    xy(x, area.top() - 2., w, 36.),
                    "Новая фотоистория",
                    false,
                    t,
                )
                .clicked()
                {
                    self.new_story_editor();
                }
                area.min.y += 46.;
            }
        }
        let exclude = forward
            .as_ref()
            .filter(|_| self.forwarding.answering())
            .map(|v| v.0);
        let mut picker = child(ui, "people-picker", area);
        let mut selected = None;
        {
            let values: Vec<_> = if forward.is_some() {
                self.order
                    .iter()
                    .filter_map(|id| self.chats.get(id))
                    .filter(|c| !c.locked && exclude != Some(c.id) && c.search_key.contains(&q))
                    .collect()
            } else {
                self.contacts
                    .iter()
                    .filter(|c| c.search_key.contains(&q))
                    .collect()
            };
            if values.is_empty() {
                text(
                    picker.painter(),
                    area.center(),
                    Align2::CENTER_CENTER,
                    "Нет совпадений",
                    normal(14.),
                    t.dim,
                );
            }
            let images = &mut self.images;
            ScrollArea::vertical().id_salt("people-list").show_rows(
                &mut picker,
                54.,
                values.len(),
                |ui, range| {
                    for i in range {
                        let c = values[i];
                        let (rect, res) =
                            ui.allocate_exact_size(vec2(ui.available_width(), 54.), Sense::click());
                        let p = ui.painter();
                        if res.hovered() {
                            p.rect_filled(rect, 11, t.hover);
                        }
                        images.avatar(p, rect.left_center() + vec2(27., 0.), 42., c, prefs, t);
                        let at = rect.left_center() + vec2(62., 0.);
                        line(
                            p,
                            at - vec2(0., 10.),
                            rect.width() - 80.,
                            c.label(prefs.streamer),
                            bold(14.),
                            t.text,
                        );
                        line(
                            p,
                            at + vec2(0., 10.),
                            rect.width() - 80.,
                            if prefs.streamer {
                                c.kind.label()
                            } else {
                                &c.info
                            },
                            normal(12.5),
                            if c.online { t.accent } else { t.dim },
                        );
                        if res.clicked() {
                            selected = Some(c.clone());
                        }
                    }
                },
            );
        }
        if let Some(c) = selected {
            if forward.is_some() {
                self.forwarding.to = Some(c.id);
            } else if let Some(chat) = add_to {
                self.sheet = Sheet::Confirm(Confirm::InviteMember(chat, c.id));
            } else {
                self.open_person(c);
            }
        }
    }
    pub(super) fn folder_form(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        t: Theme,
        prefs: &Prefs,
        index: Option<usize>,
    ) {
        let x = r.left();
        let y = r.top();
        let w = r.width();
        field(
            ui,
            "folder-name",
            xy(x, y, w, 41.),
            &mut self.tools.query,
            "Название папки",
            false,
            t,
        );
        text(
            ui.painter(),
            pos2(x, y + 68.),
            Align2::LEFT_CENTER,
            format!("Чаты · {}", self.tools.peers.len()),
            bold(13.),
            t.accent,
        );
        let area = Rect::from_min_max(pos2(x, y + 87.), pos2(r.right(), r.bottom() - 56.));
        let mut list = child(ui, "folder-choices", area);
        ScrollArea::vertical().show_rows(&mut list, 44., self.order.len(), |ui, range| {
            for i in range {
                let id = self.order[i];
                let Some(c) = self.chats.get(&id) else {
                    continue;
                };
                let (row, res) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 44.), Sense::click());
                let p = ui.painter();
                let checked = self.tools.peers.contains(&id);
                if checked || res.hovered() {
                    p.rect_filled(row, 11, if checked { t.selected } else { t.hover });
                }
                self.images
                    .avatar(p, row.left_center() + vec2(23., 0.), 32., c, prefs, t);
                line(
                    p,
                    row.left_center() + vec2(48., 0.),
                    row.width() - 89.,
                    self.title(c, prefs),
                    normal(14.),
                    t.text,
                );
                if checked {
                    icon(
                        p,
                        Icon::Check,
                        row.right_center() - vec2(21., 0.),
                        17.,
                        t.accent,
                    );
                }
                if res.clicked() && !self.tools.peers.remove(&id) {
                    self.tools.peers.insert(id);
                }
            }
        });
        let mut delete = false;
        let mut apply = r;
        if index.is_some() {
            let at = r.left_bottom() + vec2(20., -22.);
            delete = icon_button(
                ui,
                "remove-folder",
                at,
                Icon::Trash,
                "Удалить локальную папку",
                t,
            )
            .clicked();
            apply.min.x += 54.;
        }
        let save = footer(ui, apply, t, "Сохранить папку");
        if save || delete {
            if delete {
                if let Some(i) = index.filter(|i| *i < self.local.groups.len()) {
                    self.local.groups.remove(i);
                    self.filter = Section::All;
                }
            } else {
                let title = self.tools.query.trim().chars().take(32).collect::<String>();
                if title.is_empty() || self.tools.peers.is_empty() {
                    self.notify("Задайте название и выберите чаты");
                    return;
                }
                let folder = Folder {
                    title,
                    peers: self.tools.peers.clone(),
                };
                if let Some(i) = index.filter(|i| *i < self.local.groups.len()) {
                    self.local.groups[i] = folder;
                } else {
                    self.local.groups.push(folder);
                }
            }
            self.list_dirty = true;
            self.changed();
            self.sheet = Sheet::None;
        }
    }
}
