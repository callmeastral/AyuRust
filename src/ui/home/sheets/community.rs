use super::*;

impl Desk {
    pub(in crate::ui::home) fn begin_create(&mut self, channel: bool) {
        self.tools.query.clear();
        self.tools.about.clear();
        self.sheet = Sheet::Create(channel);
    }
    pub(in crate::ui::home) fn open_destination(&mut self) {
        let s = self.tools.query.trim().to_owned();
        if s.starts_with('+') {
            let phone: String = s
                .chars()
                .skip(1)
                .filter(|c| !matches!(c, ' ' | '-' | '(' | ')'))
                .collect();
            if (6..=15).contains(&phone.len()) && phone.bytes().all(|c| c.is_ascii_digit()) {
                self.request(Request::LookupPhone(phone));
                return;
            }
            self.notify("Проверьте номер телефона");
            return;
        }
        let name = s.trim_start_matches('@');
        if !name.is_empty()
            && name.len() <= 64
            && name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
        {
            self.request(Request::Resolve(name.into()));
            return;
        }
        let address = if s.contains("://") {
            s
        } else {
            format!("https://{s}")
        };
        if let Ok(url) = url::Url::parse(&address)
            && self.internal_link(&url)
        {
            return;
        }
        self.notify("Проверьте имя или ссылку t.me");
    }
    pub(super) fn create_room_sheet(&mut self, ui: &mut Ui, r: Rect, t: Theme, channel: bool) {
        paragraph(
            ui,
            r.min,
            r.width(),
            if channel {
                "Канал будет закрытым. Подписчиков можно добавить после создания."
            } else {
                "Сначала создадим закрытую группу. Пригласить людей можно в информации о группе."
            },
            t,
        );
        field(
            ui,
            "title",
            xy(r.left(), r.top() + 58., r.width(), 42.),
            &mut self.tools.query,
            "Название",
            false,
            t,
        );
        field(
            ui,
            "description",
            xy(r.left(), r.top() + 111., r.width(), 42.),
            &mut self.tools.about,
            "Описание (необязательно)",
            false,
            t,
        );
        if footer(
            ui,
            r,
            t,
            if channel {
                "Создать канал"
            } else {
                "Создать группу"
            },
        ) {
            let title = self.tools.query.trim().to_string();
            let about = self.tools.about.trim().to_string();
            if title.is_empty() || title.chars().count() > 128 {
                self.notify("Введите название до 128 символов");
                return;
            }
            if about.chars().count() > 255 {
                self.notify("Сократите описание до 255 символов");
                return;
            }
            if self
                .pending
                .values()
                .any(|r| matches!(r, Request::CreateRoom { .. }))
            {
                self.notify("Дождитесь создания чата");
                return;
            }
            self.request(Request::CreateRoom {
                channel,
                title,
                about,
            });
            self.sheet = Sheet::None;
        }
    }
    pub(super) fn contact_sheet(&mut self, ui: &mut Ui, r: Rect, t: Theme, chat: ChatId) {
        paragraph(
            ui,
            r.min,
            r.width(),
            "Имя сохранится в ваших контактах Telegram. Видимость номера останется по настройкам приватности.",
            t,
        );
        field(
            ui,
            "first-name",
            xy(r.left(), r.top() + 58., r.width(), 42.),
            &mut self.tools.first,
            "Имя",
            false,
            t,
        );
        field(
            ui,
            "last-name",
            xy(r.left(), r.top() + 111., r.width(), 42.),
            &mut self.tools.last,
            "Фамилия",
            false,
            t,
        );
        if footer(ui, r, t, "Сохранить контакт") {
            let a = self.tools.first.trim();
            let b = self.tools.last.trim();
            if a.is_empty() || a.chars().count() > 64 || b.chars().count() > 64 {
                self.notify("Заполните имя. До 64 символов в каждом поле");
                return;
            }
            self.request(Request::SetContact {
                chat,
                name: Some((a.into(), b.into())),
            });
            self.sheet = Sheet::None;
        }
    }
    pub(in crate::ui::home) fn new_invite_link(&mut self, chat: ChatId) {
        self.tools.link.clear();
        self.tools.hours = 24;
        self.tools.approval = false;
        self.tools.link_title.clear();
        self.tools.link_limit = None;
        self.tools.link_ticket = None;
        self.sheet = Sheet::InviteLink(chat);
    }
    pub(super) fn link_sheet(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        t: Theme,
        chat: ChatId,
        prefs: &Prefs,
    ) {
        if prefs.streamer
            || self
                .chats
                .get(&chat)
                .is_none_or(|c| !c.can_invite || c.left)
        {
            self.sheet = Sheet::None;
            return;
        }
        let x = r.left();
        let y = r.top();
        let w = r.width();
        if !self.tools.link.is_empty() {
            paragraph(
                ui,
                r.min,
                w,
                "Ссылка создана. Отправляйте её только тем, кому хотите дать доступ к чату.",
                t,
            );
            let body = xy(x, y + 70., w, 72.);
            ui.painter().rect_filled(body, 12, t.surface);
            paragraph(ui, body.min + vec2(12., 12.), w - 24., &self.tools.link, t);
            if button(
                ui,
                "all-links",
                xy(x, r.bottom() - 94., w, 40.),
                "Заявки и ссылки",
                false,
                t,
            )
            .clicked()
            {
                self.open_access(chat, false);
            }
            if footer(ui, r, t, "Скопировать ссылку") {
                ui.ctx().copy_text(self.tools.link.clone());
                self.tools.link.clear();
                self.sheet = Sheet::None;
                self.notify("Ссылка скопирована");
            }
            return;
        }
        let mut u = child(
            ui,
            "link-options",
            Rect::from_min_max(r.min, r.max - vec2(0., 54.)),
        );
        ScrollArea::vertical().show(&mut u,|ui|{
            let (area,_)=ui.allocate_exact_size(vec2(ui.available_width(),297.),Sense::hover());
            let x=area.left();let y=area.top();let w=area.width();
            field(ui,"invite-title",xy(x,y,w,41.),&mut self.tools.link_title,"Название для администраторов (необязательно)",false,t);
            line(ui.painter(),pos2(x,y+69.),w,"Срок действия",bold(14.),t.text);
            let cell=(w-16.)/3.;
            for (i,(label,hours)) in [("Час",1),("Сутки",24),("Неделя",168)].into_iter().enumerate(){
                if button(ui,("expire",i),xy(x+(cell+8.)*i as f32,y+89.,cell,38.),label,self.tools.hours==hours,t).clicked(){
                    self.tools.hours=hours;
                }
            }
            line(ui.painter(),pos2(x,y+162.),w-55.,"Одобрение администратором",normal(14.),t.text);
            toggle(ui,"approval",xy(area.right()-44.,y+145.,44.,34.),&mut self.tools.approval,t);
            if self.tools.approval{
                self.tools.link_limit=None;
                paragraph(ui,pos2(x,y+199.),w,"Заявки появятся в разделе «Заявки и ссылки». Вступить можно будет только после одобрения.",t);
            }else{
                line(ui.painter(),pos2(x,y+211.),w,"Сколько человек могут вступить",bold(14.),t.text);
                let step=(w+7.)/4.;
                for (i,(label,limit)) in [("Без лимита",None),("1",Some(1)),("10",Some(10)),("100",Some(100))].into_iter().enumerate(){
                    let label=if i==0&&step<94.{"∞"}else{label};
                    if button(ui,("limit",i),xy(x+step*i as f32,y+232.,step-7.,38.),label,self.tools.link_limit==limit,t).clicked(){
                        self.tools.link_limit=limit;
                    }
                }
            }
        });
        let busy = self
            .pending
            .values()
            .any(|r| matches!(r, Request::MakeLink { .. }));
        if footer(
            ui,
            r,
            t,
            if busy {
                "Создаём…"
            } else {
                "Создать ссылку"
            },
        ) && !busy
        {
            let title = self.tools.link_title.trim().to_owned();
            if title.encode_utf16().count() > 32 {
                self.notify("Сократите название до 32 символов");
                return;
            }
            self.tools.link_ticket = Some(self.request(Request::MakeLink {
                chat,
                approval: self.tools.approval,
                hours: self.tools.hours,
                title,
                limit: self.tools.link_limit,
            }));
        }
    }
    pub(super) fn join_sheet(&mut self, ui: &mut Ui, r: Rect, t: Theme, prefs: &Prefs) {
        let Some((hash, v)) = &self.tools.invite else {
            text(
                ui.painter(),
                r.center(),
                Align2::CENTER_CENTER,
                "Проверяем ссылку…",
                normal(14.),
                t.soft,
            );
            return;
        };
        let p = ui.painter().clone();
        let center = r.center_top();
        let icon_at = center + vec2(0., 25.);
        p.circle_filled(icon_at, 25., t.selected);
        icon(
            &p,
            if v.channel {
                Icon::Volume
            } else {
                Icon::People
            },
            icon_at,
            25.,
            t.accent,
        );
        let title = if prefs.streamer {
            "Закрытый чат"
        } else {
            v.title.as_str()
        };
        let title = p.layout_no_wrap(title.into(), bold(17.), t.text);
        let y = center.y + 72.;
        if title.size().x <= r.width() {
            p.galley(
                pos2(center.x - title.size().x / 2., y - title.size().y / 2.),
                title,
                t.text,
            );
        } else {
            line(
                &p,
                pos2(r.left(), y),
                r.width(),
                &v.title,
                bold(16.),
                t.text,
            );
        }
        let kind = if v.channel {
            "Канал"
        } else {
            "Группа"
        };
        let mut subtitle = if v.members > 0 {
            format!("{kind}  ·  {} участников", v.members)
        } else {
            kind.into()
        };
        if v.verified {
            subtitle.push_str("  ·  Подтверждено");
        }
        text(
            &p,
            pos2(center.x, y + 25.),
            Align2::CENTER_CENTER,
            subtitle,
            normal(13.),
            t.dim,
        );
        let mut area = child(
            ui,
            "invite-bio",
            xy(r.left(), y + 49., r.width(), r.height() - 177.),
        );
        ScrollArea::vertical().show(&mut area, |ui| {
            if v.suspicious {
                ui.colored_label(t.red, "Telegram пометил чат как подозрительный.");
            }
            if v.paid {
                ui.label("Подписка платная. Для оплаты откройте ссылку в официальном Telegram.");
            }
            if !prefs.streamer && !v.about.is_empty() {
                ui.label(RichText::new(&v.about).size(14.).color(t.soft));
            }
        });
        let label = if v.paid {
            "Закрыть"
        } else if v.request {
            "Подать заявку"
        } else if v.channel {
            "Подписаться"
        } else {
            "Вступить в группу"
        };
        if footer(ui, r, t, label) {
            if !v.paid {
                self.request(Request::AcceptInvite(hash.clone()));
            }
            self.tools.invite = None;
            self.sheet = Sheet::None;
        }
    }
}
