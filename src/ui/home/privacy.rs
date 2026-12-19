use super::inspector::panel_button;
use super::*;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Tab {
    #[default]
    List,
    Rule,
    Exception(bool),
    Confirm,
    Blocked,
    Unblock(ChatId),
}

#[derive(Default)]
pub(super) struct Editor {
    tab: Tab,
    key: PrivacyKey,
    data: Option<Ruleset>,
    draft: Policy,
    query: String,
    error: String,
    request: Option<Ticket>,
    saving: bool,
    blocked: Vec<Chat>,
    next: Option<i32>,
    demo: HashMap<PrivacyKey, Policy>,
    pub demo_blocked: HashSet<ChatId>,
}

impl Desk {
    pub(super) fn open_privacy(&mut self, key: Option<PrivacyKey>) {
        if self.privacy.saving {
            self.notify("Применяем предыдущие настройки");
            return;
        }
        self.sheet = Sheet::Privacy;
        self.privacy.data = None;
        self.privacy.error.clear();
        self.privacy.request = None;
        self.privacy.query.clear();
        if let Some(k) = key {
            self.privacy.tab = Tab::Rule;
            self.privacy.key = k;
            self.privacy.request = Some(self.request(Request::Privacy(k)));
        } else {
            self.privacy.tab = Tab::List;
        }
    }
    pub(super) fn open_blocked(&mut self, offset: i32) {
        if self.privacy.saving {
            return;
        }
        self.sheet = Sheet::Privacy;
        self.privacy.tab = Tab::Blocked;
        if offset == 0 {
            self.privacy.blocked.clear();
            self.privacy.query.clear();
        }
        self.privacy.next = None;
        self.privacy.error.clear();
        self.privacy.request = Some(self.request(Request::Blocked(offset)));
    }
    pub(super) fn privacy_response(
        &mut self,
        r: &Request,
        ticket: Ticket,
        result: &Result<Reply, String>,
    ) -> bool {
        let saving = matches!(
            r,
            Request::SetPrivacy { .. } | Request::Dialog(_, DialogAction::Block(_))
        );
        if !saving && !matches!(r, Request::Privacy(_) | Request::Blocked(_)) {
            return true;
        }
        if self.privacy.request != Some(ticket) {
            return matches!(r, Request::Dialog(..));
        }
        self.privacy.request = None;
        self.privacy.saving = false;
        match result {
            Err(e) => {
                if saving {
                    self.privacy.tab = if matches!(r, Request::SetPrivacy { .. }) {
                        Tab::Rule
                    } else {
                        Tab::Blocked
                    };
                    self.notify(e.clone());
                } else {
                    self.privacy.error = e.clone();
                }
                false
            }
            Ok(Reply::Privacy(set)) => {
                self.privacy.data = Some(set.clone());
                self.privacy.draft = set.policy.clone();
                self.privacy.tab = Tab::Rule;
                if saving {
                    self.notify("Приватность обновлена");
                }
                false
            }
            Ok(Reply::Blocked { users, more }) => {
                let mut known = self
                    .privacy
                    .blocked
                    .iter()
                    .map(|c| c.id)
                    .collect::<HashSet<_>>();
                self.privacy
                    .blocked
                    .extend(users.iter().filter(|c| known.insert(c.id)).cloned());
                self.privacy.next = *more;
                false
            }
            Ok(Reply::Done) => {
                self.privacy.tab = Tab::Blocked;
                if let Request::Dialog(id, DialogAction::Block(false)) = r {
                    self.privacy.blocked.retain(|c| c.id != *id);
                    self.privacy.next = self.privacy.next.map(|v| v.saturating_sub(1));
                    self.notify("Блокировка снята");
                }
                true
            }
            _ => false,
        }
    }
    pub(super) fn demo_privacy(&mut self, key: PrivacyKey, next: Option<&Policy>) -> Reply {
        let initial = || Policy {
            audience: if key == PrivacyKey::Phone {
                Audience::Nobody
            } else {
                Audience::Contacts
            },
            always: if key == PrivacyKey::LastSeen {
                [Subject::User(101)].into()
            } else {
                Default::default()
            },
            ..Default::default()
        };
        let p = self.privacy.demo.entry(key).or_insert_with(initial);
        if let Some(next) = next {
            *p = next.clone();
        }
        let people = self
            .chats
            .values()
            .filter_map(|c| Subject::from_chat(c).map(|who| (who, c.clone())))
            .collect();
        Reply::Privacy(Ruleset {
            policy: p.clone(),
            people,
        })
    }
    pub(super) fn privacy_sheet(&mut self, ui: &mut Ui, r: Rect, t: Theme, prefs: &Prefs) {
        let p = ui.painter().clone();
        let st = &self.privacy;
        let mut content = r;
        let top = xy(r.left(), r.top(), r.width(), 36.);
        let back = icon_button(
            ui,
            "return",
            top.left_center() + vec2(20., 0.),
            Icon::Back,
            "Назад",
            t,
        )
        .clicked();
        let title = match st.tab {
            Tab::List => "Правила доступа",
            Tab::Blocked | Tab::Unblock(_) => "Заблокированные",
            Tab::Exception(true) => "Всегда разрешать",
            Tab::Exception(false) => "Всегда запрещать",
            Tab::Confirm | Tab::Rule => st.key.label(),
        };
        line(
            &p,
            top.left_center() + vec2(47., 0.),
            r.width() - 99.,
            title,
            bold(16.),
            t.text,
        );
        content.min.y += 48.;
        if st.request.is_some() && (st.tab != Tab::Blocked || st.blocked.is_empty()) {
            let status = if st.saving {
                "Сохраняем…"
            } else {
                "Загрузка…"
            };
            text(
                &p,
                content.center(),
                Align2::CENTER_CENTER,
                status,
                normal(14.),
                t.dim,
            );
            if back && !st.saving {
                self.open_privacy(None);
            }
            return;
        }
        if back {
            match st.tab {
                Tab::List => self.settings(SettingsPage::Privacy),
                Tab::Rule | Tab::Blocked => self.open_privacy(None),
                Tab::Unblock(_) => self.privacy.tab = Tab::Blocked,
                Tab::Exception(_) | Tab::Confirm => self.privacy.tab = Tab::Rule,
            }
            return;
        }
        if !st.error.is_empty() {
            let msg = p.layout(st.error.clone(), normal(14.), t.soft, content.width());
            p.galley(
                content.center() - msg.size() * 0.5 - vec2(0., 45.),
                msg,
                t.soft,
            );
            if button(
                ui,
                "retry",
                centered(content.center() + vec2(0., 36.), 246., 40.),
                "Повторить",
                true,
                t,
            )
            .clicked()
            {
                if st.tab == Tab::Blocked {
                    self.open_blocked(0);
                } else {
                    self.open_privacy(Some(st.key));
                }
            }
            return;
        }
        if matches!(st.tab, Tab::Rule | Tab::Blocked)
            && icon_button(
                ui,
                "reload",
                top.right_center() - vec2(20., 0.),
                Icon::Refresh,
                "Загрузить заново",
                t,
            )
            .clicked()
        {
            if st.tab == Tab::Blocked {
                self.open_blocked(0);
            } else {
                self.open_privacy(Some(st.key));
            }
            return;
        }
        match st.tab {
            Tab::List => {
                let mut part = child(ui, "privacy-keys", content);
                ScrollArea::vertical().show(&mut part, |ui| {
                    for k in PrivacyKey::ALL {
                        let glyph = match k {
                            PrivacyKey::Phone | PrivacyKey::Lookup => Icon::Hash,
                            PrivacyKey::Bio | PrivacyKey::Birthday => Icon::User,
                            PrivacyKey::Avatar => Icon::Image,
                            PrivacyKey::Invite => Icon::People,
                            PrivacyKey::Voice => Icon::Mic,
                            PrivacyKey::Forward => Icon::Forward,
                            PrivacyKey::LastSeen => Icon::Clock,
                            PrivacyKey::Music => Icon::Play,
                            PrivacyKey::DirectCall | PrivacyKey::Calls => Icon::Volume,
                        };
                        if panel_button(ui, glyph, k.label(), t, false).clicked() {
                            self.open_privacy(Some(k));
                        }
                    }
                    ui.separator();
                    if panel_button(ui, Icon::Shield, "Заблокированные", t, false).clicked()
                    {
                        self.open_blocked(0);
                    }
                });
            }
            Tab::Rule => self.privacy_rule(ui, content, t, prefs),
            Tab::Exception(allow) => self.exception_list(ui, content, t, prefs, allow),
            Tab::Blocked => self.blocked_list(ui, content, t, prefs),
            Tab::Unblock(id) => {
                let c = st.blocked.iter().find(|c| c.id == id);
                let name = c.map(|c| c.label(prefs.streamer)).unwrap_or_default();
                let g = p.layout(
                    format!("Разблокировать «{name}» в Telegram?"),
                    bold(16.),
                    t.text,
                    r.width() - 20.,
                );
                p.galley(content.center() - g.size() / 2. - vec2(0., 66.), g, t.text);
                if button(
                    ui,
                    "unblock",
                    centered(content.center() + vec2(0., 12.), 226., 42.),
                    "Разблокировать",
                    true,
                    t,
                )
                .clicked()
                {
                    self.privacy.request =
                        Some(self.request(Request::Dialog(id, DialogAction::Block(false))));
                    self.privacy.saving = true;
                }
                if button(
                    ui,
                    "cancel",
                    centered(content.center() + vec2(0., 66.), 226., 42.),
                    "Отмена",
                    false,
                    t,
                )
                .clicked()
                {
                    self.privacy.tab = Tab::Blocked;
                }
            }
            Tab::Confirm => self.confirm_policy(ui, content, t),
        }
    }
}

impl Desk {
    fn privacy_rule(&mut self, ui: &mut Ui, r: Rect, t: Theme, prefs: &Prefs) {
        let st = &mut self.privacy;
        let Some(data) = st.data.as_ref() else {
            return;
        };
        let editable = data.policy.editable(st.key);
        let mut body = child(
            ui,
            "rule-options",
            Rect::from_min_max(r.min, r.max - vec2(0., 55.)),
        );
        let mut pick = None;
        ScrollArea::vertical().show(&mut body,|ui|{
            ui.label(RichText::new(st.key.question()).size(15.).color(t.text));
            ui.add_space(14.);
            for &choice in st.key.choices(){
                let (row,res)=ui.allocate_exact_size(vec2(ui.available_width(),44.),Sense::click());
                let selected=st.draft.audience==choice;
                let p=ui.painter();
                if selected||res.hovered(){p.rect_filled(row,9,if selected{t.selected}else{t.hover});}
                let point=row.left_center()+vec2(22.,0.);
                p.circle_stroke(point,8.,Stroke::new(1.7,if selected{t.accent}else{t.dim}));
                if selected{p.circle_filled(point,4.,t.accent);}
                text(p,point+vec2(23.,0.),Align2::LEFT_CENTER,choice.label(),normal(14.5),t.text);
                if res.clicked()&&editable{st.draft.audience=choice;}
            }
            let note=match st.key{
                PrivacyKey::DirectCall=>"Собеседник при прямом соединении может увидеть ваш IP-адрес. Настройка действует во всех клиентах.",
                PrivacyKey::Phone=>"Пользователи, у которых уже есть ваш номер, по-прежнему его знают.",
                PrivacyKey::LastSeen=>"Если скрыть время посещения, Telegram может ограничить видимость времени посещения других людей.",
                PrivacyKey::Lookup=>"Поиск по номеру имеет значение, когда видимость номера ограничена.",
                PrivacyKey::Voice=>"Telegram может потребовать Premium для изменения этого правила.",
                _=>"Правило действует на всех устройствах вашего аккаунта.",
            };
            ui.add_space(8.);
            ui.label(RichText::new(note).size(13.).color(t.dim));
            if !editable{
                ui.add_space(10.);
                ui.label(RichText::new("Сложное правило доступно для просмотра.").color(t.accent));
                for s in &data.policy.special{ui.label(RichText::new(*s).color(t.soft));}
            }
            ui.add_space(14.);
            if st.key!=PrivacyKey::Lookup||!st.draft.always.is_empty()||!st.draft.never.is_empty(){
                ui.label(RichText::new("Исключения").size(13.).color(t.accent));
                for (allow,title,set) in [(true,"Всегда разрешать",&st.draft.always),(false,"Всегда запрещать",&st.draft.never)]{
                    let caption=format!("{title} · {}",set.len());
                    if panel_button(ui,if allow{Icon::Check}else{Icon::Close},&caption,t,false).clicked(){pick=Some(allow);}
                    if !set.is_empty(){
                        let mut names=set.iter().take(3).filter_map(|who|data.people.get(who)).map(|c|c.label(prefs.streamer)).collect::<Vec<_>>();
                        if set.len()>names.len(){names.push(format!("ещё {}",set.len()-names.len()));}
                        ui.label(RichText::new(names.join(", ")).size(12.).color(t.dim));
                    }
                }
            }
        });
        if let Some(allow) = pick {
            st.query.clear();
            st.tab = Tab::Exception(allow);
            if self.contacts.is_empty() {
                self.request(Request::Contacts);
            }
            return;
        }
        let changes = editable && st.draft != data.policy;
        let label = if changes {
            "Проверить изменения"
        } else {
            "К списку настроек"
        };
        if button(
            ui,
            "review-policy",
            xy(r.left(), r.bottom() - 43., r.width(), 43.),
            label,
            changes,
            t,
        )
        .clicked()
        {
            if changes {
                st.tab = Tab::Confirm;
            } else {
                self.open_privacy(None);
            }
        }
    }
    fn confirm_policy(&mut self, ui: &mut Ui, r: Rect, t: Theme) {
        let st = &self.privacy;
        let Some(data) = st.data.as_ref() else {
            return;
        };
        let next = &st.draft;
        let base = &data.policy;
        let mut body = child(
            ui,
            "confirm-policy",
            Rect::from_min_max(r.min, r.max - vec2(0., 108.)),
        );
        ScrollArea::vertical().show(&mut body, |ui| {
            ui.add_space(20.);
            ui.label(RichText::new(st.key.question()).size(16.).color(t.text));
            ui.add_space(14.);
            for (label, v) in [("Сейчас", base), ("После сохранения", next)] {
                ui.label(RichText::new(label).color(t.accent).size(13.));
                ui.label(RichText::new(v.audience.label()).size(17.).color(t.text));
                ui.label(
                    RichText::new(format!(
                        "Всегда разрешать · {}     Всегда запрещать · {}",
                        v.always.len(),
                        v.never.len()
                    ))
                    .color(t.soft)
                    .size(13.),
                );
                ui.add_space(15.);
            }
            ui.label(
                RichText::new("Изменение вступит в силу на всех устройствах Telegram.")
                    .color(t.dim)
                    .size(14.),
            );
        });
        let label = if self.offline() {
            "Применить в деморежиме"
        } else {
            "Сохранить в Telegram"
        };
        if button(
            ui,
            "apply-rule",
            xy(r.left(), r.bottom() - 96., r.width(), 42.),
            label,
            true,
            t,
        )
        .clicked()
        {
            let request = Request::SetPrivacy {
                key: st.key,
                base: Box::new(base.clone()),
                next: Box::new(next.clone()),
            };
            self.privacy.request = Some(self.request(request));
            self.privacy.saving = true;
            return;
        }
        if button(
            ui,
            "cancel",
            xy(r.left(), r.bottom() - 42., r.width(), 42.),
            "Назад",
            false,
            t,
        )
        .clicked()
        {
            self.privacy.tab = Tab::Rule;
        }
    }
}

impl Desk {
    fn exception_list(&mut self, ui: &mut Ui, r: Rect, t: Theme, prefs: &Prefs, allow: bool) {
        let st = &mut self.privacy;
        let Some(data) = st.data.as_ref() else {
            return;
        };
        let editable = data.policy.editable(st.key);
        field(
            ui,
            "rule-query",
            xy(r.left(), r.top(), r.width(), 41.),
            &mut st.query,
            "Поиск людей и групп",
            false,
            t,
        );
        let q = st.query.trim().to_lowercase();
        let mut seen = HashSet::new();
        let selected = if allow {
            &st.draft.always
        } else {
            &st.draft.never
        };
        let chosen = selected.iter().map(|&who| (who, data.people.get(&who)));
        let other = self
            .order
            .iter()
            .filter_map(|k| self.chats.get(k))
            .chain(&self.contacts)
            .chain(data.people.values())
            .filter(|c| c.id != self.me)
            .filter_map(|c| Subject::from_chat(c).map(|who| (who, Some(c))));
        let rows = chosen
            .chain(other.take(if editable { usize::MAX } else { 0 }))
            .filter(|(k, c)| {
                seen.insert(*k) && (q.is_empty() || c.is_some_and(|c| c.search_key.contains(&q)))
            })
            .collect::<Vec<_>>();
        let mut body = child(
            ui,
            ("exceptions", allow),
            Rect::from_min_max(r.min + vec2(0., 56.), r.max - vec2(0., 56.)),
        );
        let mut picked = None;
        if rows.is_empty() {
            text(
                body.painter(),
                body.max_rect().center(),
                Align2::CENTER_CENTER,
                "Нет совпадений",
                normal(14.),
                t.dim,
            );
        }
        ScrollArea::vertical().show_rows(&mut body, 52., rows.len(), |ui, range| {
            for i in range {
                let (who, c) = &rows[i];
                let value = st.draft.exception(*who);
                let selected = value == Some(allow);
                let (row, res) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 52.), Sense::click());
                let p = ui.painter();
                if selected || res.hovered() {
                    p.rect_filled(row, 10, if selected { t.selected } else { t.hover });
                }
                let mut name_x = row.left() + 12.;
                if let Some(c) = c {
                    self.images
                        .avatar(p, row.left_center() + vec2(25., 0.), 37., c, prefs, t);
                    name_x += 40.;
                }
                let name = c
                    .as_ref()
                    .map(|c| c.label(prefs.streamer))
                    .unwrap_or_else(|| {
                        if prefs.streamer {
                            "Исключение".into()
                        } else {
                            match who {
                                Subject::User(id) => format!("Пользователь {id}"),
                                Subject::Group(id) => format!("Участники группы {id}"),
                            }
                        }
                    });
                let hint = if value == Some(!allow) {
                    if allow {
                        "Сейчас запрещено. Выбор изменит правило"
                    } else {
                        "Сейчас разрешено. Выбор изменит правило"
                    }
                } else if matches!(who, Subject::Group(_)) {
                    "Все участники группы"
                } else {
                    "Пользователь"
                };
                let at = pos2(name_x, row.center().y);
                line(
                    p,
                    at - vec2(0., 9.),
                    row.right() - name_x - 42.,
                    name,
                    normal(14.),
                    t.text,
                );
                line(
                    p,
                    at + vec2(0., 10.),
                    row.right() - name_x - 42.,
                    hint,
                    normal(12.),
                    t.dim,
                );
                if selected {
                    icon(
                        p,
                        Icon::Check,
                        row.right_center() - vec2(22., 0.),
                        18.,
                        t.accent,
                    );
                }
                if res.clicked() && editable {
                    picked = Some((*who, (!selected).then_some(allow), c.cloned()));
                }
            }
        });
        drop(rows);
        if let Some((who, allow, c)) = picked {
            st.draft.set(who, allow);
            if let Some(c) = c
                && let Some(data) = &mut st.data
            {
                data.people.insert(who, c);
            }
        }
        if button(
            ui,
            "back-to-rule",
            xy(r.left(), r.bottom() - 43., r.width(), 43.),
            "Готово",
            true,
            t,
        )
        .clicked()
        {
            st.tab = Tab::Rule;
        }
    }
    fn blocked_list(&mut self, ui: &mut Ui, r: Rect, t: Theme, prefs: &Prefs) {
        let st = &mut self.privacy;
        field(
            ui,
            "block-search",
            xy(r.left(), r.top(), r.width(), 41.),
            &mut st.query,
            "Поиск среди загруженных",
            false,
            t,
        );
        let query = st.query.trim().to_lowercase();
        let rows = st
            .blocked
            .iter()
            .filter(|c| c.search_key.contains(&query))
            .collect::<Vec<_>>();
        let mut area = Rect::from_min_max(r.min + vec2(0., 55.), r.max);
        if st.next.is_some() || st.request.is_some() {
            area.max.y -= 55.;
        }
        let mut body = child(ui, "blocked-list", area);
        if rows.is_empty() {
            text(
                body.painter(),
                area.center(),
                Align2::CENTER_CENTER,
                if st.blocked.is_empty() {
                    "Здесь пока никого нет"
                } else {
                    "Нет совпадений"
                },
                normal(15.),
                t.dim,
            );
        }
        let mut picked = None;
        ScrollArea::vertical().show_rows(&mut body, 55., rows.len(), |ui, range| {
            for i in range {
                let c = rows[i];
                let (row, res) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 55.), Sense::click());
                let p = ui.painter();
                if res.hovered() {
                    p.rect_filled(row, 10, t.hover);
                }
                self.images
                    .avatar(p, row.left_center() + vec2(25., 0.), 41., c, prefs, t);
                line(
                    p,
                    row.left_center() + vec2(56., -9.),
                    row.width() - 90.,
                    c.label(prefs.streamer),
                    bold(14.),
                    t.text,
                );
                line(
                    p,
                    row.left_center() + vec2(56., 10.),
                    row.width() - 90.,
                    "Снять блокировку",
                    normal(12.),
                    t.accent,
                );
                icon(
                    p,
                    Icon::Next,
                    row.right_center() - vec2(19., 0.),
                    16.,
                    t.dim,
                );
                if res.clicked() && st.request.is_none() {
                    picked = Some(c.id);
                }
            }
        });
        if let Some(id) = picked {
            st.tab = Tab::Unblock(id);
        }
        if let Some(offset) = st.next
            && button(
                ui,
                "next-batch",
                xy(r.left(), r.bottom() - 43., r.width(), 43.),
                "Загрузить ещё",
                false,
                t,
            )
            .clicked()
        {
            self.open_blocked(offset);
        }
    }
}
