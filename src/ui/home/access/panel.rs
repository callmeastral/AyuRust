use super::*;

fn stamp(at: i32) -> String {
    local_time(i64::from(at))
        .format("%d.%m.%Y  ·  %H:%M")
        .to_string()
}
fn label(link: &AccessLink) -> String {
    if !link.title.trim().is_empty() {
        link.title.clone()
    } else if link.main {
        "Основная ссылка".into()
    } else {
        link.link.clone()
    }
}
fn description(link: &AccessLink) -> String {
    let until = if link.revoked {
        "Отозвана".into()
    } else if link.paid {
        "Платная подписка".into()
    } else if link
        .until
        .is_some_and(|v| i64::from(v) <= chrono::Utc::now().timestamp())
    {
        "Истекла".into()
    } else if link.limit.is_some_and(|v| link.used >= v) {
        "Лимит исчерпан".into()
    } else if let Some(v) = link.until {
        format!("До {}", stamp(v))
    } else if link.main {
        "Основная".into()
    } else {
        "Бессрочная".into()
    };
    if link.approval {
        format!("{until}  ·  Заявок {}", link.pending)
    } else if let Some(cap) = link.limit {
        format!("{until}  ·  Вступили {} из {cap}", link.used)
    } else {
        format!("{until}  ·  Вступили {}", link.used)
    }
}
fn qr_code(ctx: &Context, value: &str) -> Option<TextureHandle> {
    let code = qrcode::QrCode::new(value.as_bytes()).ok()?;
    let side = code.width() + 8;
    let mut img = ColorImage::new([side, side], vec![Color32::WHITE; side * side]);
    for y in 4..side - 4 {
        for x in 4..side - 4 {
            if code[(x - 4, y - 4)] == qrcode::Color::Dark {
                img[(x, y)] = Color32::BLACK;
            }
        }
    }
    Some(ctx.load_texture("invite-qr", img, TextureOptions::NEAREST))
}

enum Choice {
    Tab(Tab),
    Pick(Detail),
    Refresh,
    Next,
    New,
    Back,
    Confirm,
    Copy(String),
    Search,
}

impl List {
    fn overview(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        t: Theme,
        prefs: &Prefs,
        images: &mut Pictures,
    ) -> Option<Choice> {
        let p = ui.painter().clone();
        let mut y = r.top();
        if let Tab::ForLink {
            pending, revoked, ..
        } = &self.tab
        {
            if icon_button(
                ui,
                "back-links",
                pos2(r.left() + 18., y + 18.),
                Icon::Back,
                "К ссылкам",
                t,
            )
            .clicked()
            {
                return Some(Choice::Tab(Tab::Links(*revoked)));
            }
            line(
                &p,
                pos2(r.left() + 43., y + 18.),
                r.width() - 80.,
                if *pending {
                    "Заявки по ссылке"
                } else {
                    "Вступили по ссылке"
                },
                bold(16.),
                t.text,
            );
        } else {
            let step = (r.width() + 7.) / 3.;
            for (i, (tab, name)) in [
                (Tab::Requests, "Заявки"),
                (Tab::Links(false), "Мои ссылки"),
                (Tab::Links(true), "Отозванные"),
            ]
            .into_iter()
            .enumerate()
            {
                if button(
                    ui,
                    ("link-tab", i),
                    xy(r.left() + i as f32 * step, y, step - 7., 37.),
                    name,
                    self.tab == tab,
                    t,
                )
                .clicked()
                    && self.tab != tab
                {
                    return Some(Choice::Tab(tab));
                }
            }
        }
        y += 47.;
        if self.tab == Tab::Requests {
            let response = field(
                ui,
                "request-search",
                xy(r.left(), y, r.width(), 39.),
                &mut self.search,
                "Поиск по имени",
                false,
                t,
            );
            if response.changed() {
                self.search_at = Some(Instant::now());
                self.people.clear();
                self.total = 0;
                self.next_person = None;
                return Some(Choice::Search);
            }
            if let Some(at) = self.search_at {
                if at.elapsed() >= Duration::from_millis(280)
                    || response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))
                {
                    return Some(Choice::Refresh);
                }
                ui.ctx().request_repaint_after_secs(0.29);
            }
            y += 47.;
        }
        let msg = if self.stale {
            "Список изменился. Обновить".into()
        } else if self.loading.is_some() || self.search_at.is_some() {
            "Загружаем…".into()
        } else if self.tab == Tab::Requests {
            format!("Ожидают решения  ·  {}", self.total)
        } else {
            format!("Всего  ·  {}", self.total)
        };
        line(
            &p,
            pos2(r.left() + 5., y + 16.),
            r.width() - 44.,
            msg,
            bold(13.),
            if self.stale { t.accent } else { t.dim },
        );
        if self.stale && hit(ui, "pending-changed", xy(r.left(), y, r.width() - 42., 32.)).clicked()
        {
            return Some(Choice::Refresh);
        }
        if icon_button(
            ui,
            "reload-invites",
            pos2(r.right() - 18., y + 16.),
            Icon::Refresh,
            "Обновить",
            t,
        )
        .clicked()
        {
            return Some(Choice::Refresh);
        }
        y += 38.;
        let mut bottom = r.bottom();
        if matches!(self.tab, Tab::Links(false)) {
            bottom -= 53.;
            if button(
                ui,
                "make-link",
                xy(r.left(), bottom + 10., r.width(), 43.),
                "Создать ссылку",
                true,
                t,
            )
            .clicked()
            {
                return Some(Choice::New);
            }
        }
        let rect = xy(r.left(), y, r.width(), (bottom - y).max(24.));
        let busy = self.loading.is_some() || self.search_at.is_some();
        if self.links.is_empty() && self.people.is_empty() {
            let msg = if let Some(e) = &self.error {
                e.as_str()
            } else if busy {
                "Загружаем…"
            } else if self.tab.pending() {
                "Новых заявок нет"
            } else if matches!(self.tab, Tab::Links(_)) {
                "Список ссылок пуст"
            } else {
                "По этой ссылке ещё не вступали"
            };
            let g = p.layout(msg.into(), normal(14.), t.soft, rect.width() - 30.);
            p.galley(rect.center() - g.size() * 0.5, g, t.soft);
            return None;
        }
        let mut choice = None;
        let mut list = child(ui, "invite-list", rect);
        let links = matches!(self.tab, Tab::Links(_));
        let len = if links {
            self.links.len()
        } else {
            self.people.len()
        };
        let more = self.next_link.is_some() || self.next_person.is_some();
        let row_h = if links { 69. } else { 82. };
        list.spacing_mut().item_spacing.y = 0.;
        ScrollArea::vertical()
            .id_salt(("access", self.chat, self.scroll_id))
            .show_rows(&mut list, row_h, len + usize::from(more), |ui, rows| {
                for i in rows {
                    let (area, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), row_h), Sense::hover());
                    let area = area.shrink2(vec2(1., 2.));
                    if i >= len {
                        if button(
                            ui,
                            "next-links",
                            centered(area.center(), 184., 38.),
                            if busy {
                                "Загружаем…"
                            } else if self.error.is_some() {
                                "Повторить"
                            } else {
                                "Показать ещё"
                            },
                            false,
                            t,
                        )
                        .clicked()
                            && !busy
                        {
                            choice = Some(Choice::Next);
                        }
                        continue;
                    }
                    let active = hit(ui, ("invite", i), area);
                    let p = ui.painter();
                    if active.hovered() {
                        p.rect_filled(area, 12, t.hover);
                    }
                    let c = area.left_center() + vec2(28., 0.);
                    if links {
                        let v = &self.links[i];
                        let usable = v.active(chrono::Utc::now().timestamp());
                        p.circle_filled(c, 21., if usable { t.selected } else { t.surface });
                        icon(
                            p,
                            if v.approval { Icon::People } else { Icon::Link },
                            c,
                            21.,
                            if usable { t.accent } else { t.dim },
                        );
                        line(
                            p,
                            c + vec2(34., -11.),
                            area.width() - 94.,
                            label(v),
                            bold(14.5),
                            t.text,
                        );
                        line(
                            p,
                            c + vec2(34., 12.),
                            area.width() - 94.,
                            description(v),
                            normal(12.5),
                            t.dim,
                        );
                        if active.clicked() && !busy {
                            let qr = usable.then(|| qr_code(ui.ctx(), &v.link)).flatten();
                            choice = Some(Choice::Pick(Detail::Link(v.clone(), qr)));
                        }
                    } else {
                        let v = &self.people[i];
                        images.avatar(p, c, 44., &v.user, prefs, t);
                        let left = c + vec2(34., 0.);
                        line(
                            p,
                            left - vec2(0., 21.),
                            area.width() - 94.,
                            &v.user.title,
                            bold(14.5),
                            t.text,
                        );
                        let fallback = format!("ID {}", v.user.id);
                        let text = if !v.about.trim().is_empty() {
                            v.about.clone()
                        } else if let Some(admin) = &v.approved_by {
                            format!("Принял(а) {admin}")
                        } else {
                            fallback
                        };
                        line(p, left, area.width() - 94., text, normal(13.), t.soft);
                        line(
                            p,
                            left + vec2(0., 21.),
                            area.width() - 94.,
                            stamp(v.date),
                            normal(12.),
                            t.dim,
                        );
                        if active.clicked() && !busy {
                            choice = Some(Choice::Pick(Detail::Person(Box::new(v.clone()))));
                        }
                    }
                    icon(
                        p,
                        Icon::Next,
                        area.right_center() - vec2(14., 0.),
                        16.,
                        t.dim,
                    );
                }
            });
        choice
    }
}

impl Desk {
    pub(in crate::ui::home) fn access_form(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        t: Theme,
        chat: ChatId,
        prefs: &Prefs,
    ) {
        let Some(c) = self
            .chats
            .get(&chat)
            .filter(|c| c.can_invite && !c.left && !prefs.streamer)
        else {
            self.sheet = Sheet::None;
            return;
        };
        let Some(list) = self.access.list.as_mut().filter(|v| v.chat == chat) else {
            self.sheet = Sheet::None;
            return;
        };
        if list.changing.is_some() {
            text(
                ui.painter(),
                r.center(),
                Align2::CENTER_CENTER,
                "Дожидаемся ответа Telegram…",
                normal(14.),
                t.soft,
            );
            return;
        }
        let choice = if let Some(detail) = list.detail.as_ref() {
            detail.view(
                ui,
                r,
                t,
                prefs,
                DetailPanel {
                    images: &mut self.images,
                    room: &c.title,
                    stale: list.stale,
                },
            )
        } else {
            list.overview(ui, r, t, prefs, &mut self.images)
        };
        let Some(choice) = choice else {
            return;
        };
        ui.ctx().request_repaint();
        match choice {
            Choice::Tab(tab) => self.access_tab(chat, tab),
            Choice::Pick(detail) => list.detail = Some(detail),
            Choice::New => self.new_invite_link(chat),
            Choice::Back => list.detail = None,
            Choice::Confirm => self.access_commit(),
            Choice::Refresh => self.access_load(false),
            Choice::Next => self.access_load(true),
            Choice::Search => {
                if let Some(ticket) = list.loading.take() {
                    self.cancel_read(ticket);
                }
            }
            Choice::Copy(link) => {
                ui.ctx().copy_text(link);
                self.notify("Ссылка скопирована");
            }
        }
    }
}

struct DetailPanel<'a> {
    images: &'a mut Pictures,
    room: &'a str,
    stale: bool,
}

impl Detail {
    fn view(
        &self,
        ui: &mut Ui,
        r: Rect,
        t: Theme,
        prefs: &Prefs,
        panel: DetailPanel<'_>,
    ) -> Option<Choice> {
        let DetailPanel {
            images,
            room,
            stale,
        } = panel;
        let p = ui.painter().clone();
        let top = r.top() + 17.;
        if icon_button(
            ui,
            "back-access",
            pos2(r.left() + 15., top),
            Icon::Back,
            "К списку",
            t,
        )
        .clicked()
        {
            return Some(Choice::Back);
        }
        line(
            &p,
            pos2(r.left() + 43., top),
            r.width() - 53.,
            room,
            bold(15.),
            t.text,
        );
        let bar = xy(r.left(), r.bottom() - 43., r.width(), 43.);
        let w = (bar.width() - 10.) * 0.5;
        let a = xy(bar.left(), bar.top(), w, bar.height());
        let b = xy(bar.right() - w, bar.top(), w, bar.height());
        let body = Rect::from_min_max(r.min + vec2(0., 47.), r.max - vec2(0., 58.));
        if stale && matches!(self, Detail::Person(_) | Detail::Decide(_, _)) {
            let g = p.layout(
                "Список изменился. Откройте заявку заново, чтобы проверить её статус.".into(),
                normal(15.),
                t.soft,
                r.width() - 36.,
            );
            p.galley(body.center() - g.size() * 0.5, g, t.soft);
            return button(ui, "update-request", bar, "Обновить список", true, t)
                .clicked()
                .then_some(Choice::Refresh);
        }
        let mut contents = child(ui, "invite-body", body);
        let mut answer = None;
        ScrollArea::vertical().id_salt(("access-details",std::mem::discriminant(self))).show(&mut contents,|ui|{
            ui.vertical_centered(|ui|{
                ui.add_space(8.);
                match self{
                    Detail::Person(person)|Detail::Decide(person,_)=>{
                        let (avatar,_)=ui.allocate_exact_size(vec2(82.,82.),Sense::hover());
                        images.avatar(ui.painter(),avatar.center(),80.,&person.user,prefs,t);
                        ui.add_space(12.);
                        ui.label(RichText::new(&person.user.title).font(bold(20.)).color(t.text));
                        let suffix=if person.user.username.is_empty(){String::new()}else{format!("@{}  ·  ",person.user.username)};
                        ui.label(RichText::new(format!("{suffix}ID {}",person.user.id)).color(t.dim).size(13.));
                        ui.add_space(14.);
                        ui.label(RichText::new(stamp(person.date)).color(t.soft).size(14.));
                        if let Some(admin)=&person.approved_by{ui.label(format!("Заявку одобрил(а) {admin}"));}
                        if !person.about.trim().is_empty(){
                            ui.add_space(12.);
                            ui.label(RichText::new(&person.about).color(t.soft).size(15.));
                        }
                        if let Detail::Decide(_,approved)=self{
                            ui.add_space(22.);
                            let msg=if *approved{"Принять этого человека в чат?"}else{"Отклонить заявку на вступление?"};
                            ui.label(RichText::new(msg).font(bold(16.)).color(if *approved{t.text}else{t.red}));
                        }
                    }
                    Detail::Link(link,qr)=>{
                        ui.label(RichText::new(label(link)).font(bold(16.)).color(t.text));
                        ui.label(RichText::new(description(link)).color(t.soft).size(13.));
                        ui.add_space(10.);
                        if link.active(chrono::Utc::now().timestamp())&&let Some(qr)=qr{
                            let side=qr.resolution_vec2().x;
                            let scale=(ui.available_width().min(196.)/side).floor().max(1.);
                            let (rect,_)=ui.allocate_exact_size(Vec2::splat(side*scale),Sense::hover());
                            pictures::picture(ui.painter(),rect,qr,0,false);
                            ui.add_space(10.);
                        }
                        if !link.title.is_empty()||link.main{ui.label(RichText::new(&link.link).color(t.soft).size(13.5));}
                        ui.add_space(12.);
                        for (pending,total) in [(false,link.used),(true,link.pending)]{
                            if total<=0||pending&&link.revoked{continue;}
                            let title=if pending{format!("Заявки  ·  {total}")}else{format!("Вступили  ·  {total}")};
                            let (rect,_)=ui.allocate_exact_size(vec2(ui.available_width()-2.,37.),Sense::hover());
                            if button(ui,("inspect",pending),rect,&title,false,t).clicked(){
                                answer=Some(Choice::Tab(Tab::ForLink{link:link.link.clone(),pending,revoked:link.revoked}));
                            }
                        }
                    }
                    Detail::Revoke(link)=>{
                        ui.add_space(40.);
                        let (rect,_)=ui.allocate_exact_size(Vec2::splat(68.),Sense::hover());
                        ui.painter().circle_filled(rect.center(),33.,alpha(t.red,29));
                        icon(ui.painter(),Icon::Link,rect.center(),32.,t.red);
                        ui.add_space(21.);
                        ui.label(RichText::new("Отозвать приглашение?").font(bold(19.)).color(t.text));
                        ui.label(RichText::new(&link.link).color(t.accent).size(13.5));
                        ui.add_space(16.);
                        ui.label("Ссылка перестанет работать. Участники, которые уже вступили по ней, останутся в чате.");
                        if link.main{ui.label(RichText::new("Telegram заменит основную ссылку.").color(t.red));}
                    }
                }
            });
        });
        if answer.is_some() {
            return answer;
        }
        match self {
            Detail::Person(v) if v.requested => {
                if button(ui, "deny", a, "Отклонить…", false, t).clicked() {
                    return Some(Choice::Pick(Detail::Decide(v.clone(), false)));
                }
                if button(ui, "accept", b, "Принять…", true, t).clicked() {
                    return Some(Choice::Pick(Detail::Decide(v.clone(), true)));
                }
            }
            Detail::Decide(_, _) | Detail::Revoke(_) => {
                let action = match self {
                    Detail::Decide(_, true) => "Принять",
                    Detail::Decide(_, false) => "Отклонить",
                    _ => "Отозвать",
                };
                if button(ui, "cancel", a, "Отмена", false, t).clicked() {
                    return Some(Choice::Back);
                }
                if button(ui, "confirm", b, action, true, t).clicked() {
                    return Some(Choice::Confirm);
                }
            }
            Detail::Link(v, _) if !v.revoked => {
                if !v.paid && button(ui, "revoke", a, "Отозвать…", false, t).clicked() {
                    return Some(Choice::Pick(Detail::Revoke(v.clone())));
                }
                if v.active(chrono::Utc::now().timestamp())
                    && button(
                        ui,
                        "copy",
                        if v.paid { bar } else { b },
                        "Скопировать",
                        true,
                        t,
                    )
                    .clicked()
                {
                    return Some(Choice::Copy(v.link.clone()));
                }
            }
            _ => {
                if button(ui, "access-back", bar, "Назад", false, t).clicked() {
                    return Some(Choice::Back);
                }
            }
        }
        None
    }
}
