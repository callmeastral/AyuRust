use super::inspector::panel_button;
use super::pictures::picture;
use super::*;
use std::sync::Arc;

pub(super) mod portrait;
#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
enum Page {
    #[default]
    Personal,
    Handle,
    Review,
    Title,
    About,
    Timer,
    Photo,
}

#[derive(Default)]
pub(super) struct Editor {
    chat: ChatId,
    page: Page,
    pending: Option<Ticket>,
    saving: bool,
    base: Option<Identity>,
    draft: Identity,
    text: String,
    timer: i32,
    photo: Option<portrait::Photo>,
    picker: Option<mpsc::Receiver<Result<Option<ColorImage>, String>>>,
    pub demo: Option<Identity>,
    pub about: HashMap<ChatId, String>,
    pub ttl: HashMap<ChatId, i32>,
}
impl Editor {
    pub(super) fn header(&self) -> (&'static str, f32, f32) {
        match self.page {
            Page::Personal => ("Мой профиль", 471., 534.),
            Page::Handle | Page::Review => ("Имя пользователя", 468., 370.),
            Page::Title => ("Название чата", 448., 284.),
            Page::About => ("Описание чата", 474., 390.),
            Page::Timer => ("Автоудаление сообщений", 453., 460.),
            Page::Photo => ("Выбор фотографии", 488., 650.),
        }
    }
    pub(super) fn clean(&mut self) {
        self.picker = None;
        self.photo = None;
        if !self.saving {
            self.pending = None;
            self.base = None;
            self.draft = Identity::default();
            self.text.clear();
        }
    }
}
impl Desk {
    fn edit_page(&mut self, chat: ChatId, page: Page) -> bool {
        if self.account.saving {
            self.notify("Дождитесь сохранения изменений");
            return false;
        }
        self.account.clean();
        self.account.chat = chat;
        self.account.page = page;
        self.sheet = Sheet::ProfileEdit;
        true
    }
    fn edit_request(&mut self, req: Request) {
        self.account.saving = !matches!(req, Request::Identity);
        self.account.pending = Some(self.request(req));
    }
    pub(super) fn edit_personal(&mut self) {
        if self.edit_page(self.me, Page::Personal) {
            self.edit_request(Request::Identity);
        }
    }
    pub(super) fn edit_title(&mut self, c: &Chat) {
        if self.edit_page(c.id, Page::Title) {
            self.account.text = c.title.clone();
        }
    }
    pub(super) fn edit_about(&mut self, id: ChatId, about: String) {
        if self.edit_page(id, Page::About) {
            self.account.text = about;
        }
    }
    pub(super) fn edit_timer(&mut self, id: ChatId, seconds: i32) {
        if self.edit_page(id, Page::Timer) {
            self.account.timer = seconds;
        }
    }
    pub(super) fn edit_photo(&mut self, id: ChatId) {
        self.edit_page(id, Page::Photo);
    }
    pub(super) fn edit_result(
        &mut self,
        req: &Request,
        ticket: Ticket,
        result: &Result<Reply, String>,
        ctx: &Context,
    ) -> bool {
        if !matches!(
            req,
            Request::Identity
                | Request::UpdateProfile { .. }
                | Request::Username { .. }
                | Request::SetPhoto { .. }
                | Request::ChangeChat { .. }
        ) {
            return true;
        }
        if self.account.pending != Some(ticket) {
            return false;
        }
        self.account.pending = None;
        let saving = std::mem::take(&mut self.account.saving);
        let open = matches!(self.sheet, Sheet::ProfileEdit);
        let reply = match result {
            Err(e) => {
                self.notify(e.clone());
                return false;
            }
            Ok(v) => v,
        };
        match reply {
            Reply::Identity(v) => {
                self.name = v.name();
                if let Some(c) = self.chats.get_mut(&self.me) {
                    c.username = v.username.clone();
                    c.photo_id = v.photo;
                    *c = c.clone().indexed();
                }
                if let Some(info) = &mut self.info
                    && info.chat == self.me
                {
                    info.bio = v.bio.clone();
                }
                if open {
                    self.account.base = Some(v.clone());
                    self.account.draft = v.clone();
                    self.account.page = Page::Personal;
                }
            }
            Reply::PhotoChanged(id) => {
                if let Request::SetPhoto { chat, source, crop } = req
                    && let Some(c) = self.chats.get_mut(chat)
                {
                    c.photo_id = *id;
                    if self.profile.is_none()
                        && let Some(id) = *id
                    {
                        let key = ImageKey::Avatar(*chat, id);
                        let pixels = (crop.y..crop.y + crop.size)
                            .flat_map(|y| {
                                (crop.x..crop.x + crop.size)
                                    .map(move |x| source[(x as usize, y as usize)])
                            })
                            .collect();
                        self.images.local(
                            ctx,
                            key,
                            ColorImage::new([crop.size as usize; 2], pixels),
                        );
                    }
                    self.refresh_requested = true;
                }
            }
            Reply::Done => {
                if let Request::ChangeChat { chat, change } = req {
                    let info = self.info.as_mut().filter(|v| v.chat == *chat);
                    match change {
                        ChatChange::Title(title) => {
                            if let Some(c) = self.chats.get_mut(chat) {
                                c.title = title.clone();
                                *c = c.clone().indexed();
                                self.list_dirty = true;
                            }
                        }
                        ChatChange::About(s) => {
                            if let Some(info) = info {
                                info.bio = s.clone();
                            }
                        }
                        ChatChange::Timer(s) => {
                            self.history_timer(*chat, *s, Some(ticket));
                        }
                    }
                    self.refresh_requested = true;
                }
            }
            _ => (),
        }
        if saving {
            if open {
                self.sheet = Sheet::None;
            }
            self.notify(match req {
                Request::ChangeChat {
                    change: ChatChange::Timer(0),
                    ..
                } => "Автоудаление отключено",
                Request::ChangeChat {
                    change: ChatChange::Timer(_),
                    ..
                } => "Таймер автоудаления обновлён",
                Request::ChangeChat { .. } => "Информация о чате обновлена",
                Request::SetPhoto { .. } => "Фотография обновлена",
                _ => "Профиль обновлён",
            });
        }
        false
    }
    pub(super) fn account_sheet(&mut self, ui: &mut Ui, r: Rect, t: Theme, prefs: &Prefs) {
        if prefs.streamer {
            self.sheet = Sheet::None;
            self.notify("Отключите режим стримера для редактирования");
            return;
        }
        if self.account.pending.is_some() {
            text(
                ui.painter(),
                r.center(),
                Align2::CENTER_CENTER,
                if self.account.saving {
                    "Сохраняем…"
                } else {
                    "Открываем профиль…"
                },
                normal(14.),
                t.soft,
            );
            return;
        }
        match self.account.page {
            Page::Personal => self.personal(ui, r, t),
            Page::Handle | Page::Review => self.handle_form(ui, r, t),
            Page::Title | Page::About | Page::Timer => self.chat_edit_form(ui, r, t),
            Page::Photo => self.portrait_form(ui, r, t),
        }
    }
}

fn field_area(ui: &mut Ui, r: Rect, script: &mut String, hint: &'static str, t: Theme) {
    soft_rect(ui.painter(), r, 10, t.surface, t.border);
    let mut body = child(ui, "about-text", r.shrink2(vec2(12., 9.)));
    ScrollArea::vertical().show(&mut body, |ui| {
        ui.add(
            TextEdit::multiline(script)
                .desired_width(ui.available_width())
                .desired_rows(2)
                .hint_text(hint)
                .font(normal(14.))
                .text_color(t.text)
                .frame(Frame::NONE),
        );
    });
}

impl Desk {
    fn personal(&mut self, ui: &mut Ui, r: Rect, t: Theme) {
        let Some(base) = &self.account.base else {
            if button(
                ui,
                "again",
                centered(r.center(), 210., 42.),
                "Повторить",
                true,
                t,
            )
            .clicked()
            {
                self.edit_personal();
            }
            return;
        };
        let (x, y, w) = (r.left(), r.top(), r.width());
        let p = ui.painter().clone();
        let portrait = xy(x, y, 68., 68.);
        if let Some(texture) = base
            .photo
            .and_then(|id| self.images.get(ImageKey::Avatar(self.me, id), true))
        {
            picture(&p, portrait, &texture, 34, true);
        } else {
            p.circle_filled(portrait.center(), 34., t.selected);
            icon(&p, Icon::User, portrait.center(), 32., t.accent);
        }
        line(
            &p,
            pos2(x + 85., y + 17.),
            w - 87.,
            base.name(),
            bold(16.),
            t.text,
        );
        let change = xy(x + 84., y + 31., w - 84., 34.);
        text(
            &p,
            change.left_center(),
            Align2::LEFT_CENTER,
            "Выбрать фотографию",
            normal(14.),
            t.accent,
        );
        if hit(ui, "change-photo", change).clicked() || hit(ui, "avatar", portrait).clicked() {
            if self.account.draft != *base {
                self.notify("Сначала сохраните изменения профиля");
                return;
            }
            self.edit_photo(self.me);
            return;
        }
        let handle = xy(x, y + 83., w, 42.);
        let label = if base.username.is_empty() {
            "Выбрать имя пользователя".into()
        } else {
            format!("@{}", base.username)
        };
        if button(ui, "handle", handle, &label, false, t).clicked() {
            if self.account.draft != *base {
                self.notify("Сначала сохраните изменения профиля");
                return;
            }
            self.account.text = base.username.clone();
            self.account.page = Page::Handle;
            return;
        }
        let draft = &mut self.account.draft;
        field(
            ui,
            "first",
            xy(x, y + 140., w, 43.),
            &mut draft.first,
            "Имя",
            false,
            t,
        );
        field(
            ui,
            "last",
            xy(x, y + 194., w, 43.),
            &mut draft.last,
            "Фамилия",
            false,
            t,
        );
        line(&p, pos2(x, y + 258.), w, "О себе", bold(13.), t.accent);
        field_area(
            ui,
            Rect::from_min_max(pos2(x, y + 275.), r.max - vec2(0., 58.)),
            &mut draft.bio,
            "Расскажите немного о себе",
            t,
        );
        if button(
            ui,
            "save-personal",
            xy(x, r.bottom() - 43., w, 43.),
            if self.profile.is_none() {
                "Сохранить в деморежиме"
            } else {
                "Сохранить в Telegram"
            },
            true,
            t,
        )
        .clicked()
        {
            let next = Identity {
                first: draft.first.trim().into(),
                last: draft.last.trim().into(),
                bio: draft.bio.trim().into(),
                ..draft.clone()
            };
            if let Err(e) = next.validate_name() {
                self.notify(e);
                return;
            }
            if &next == base {
                self.sheet = Sheet::None;
                return;
            }
            self.edit_request(Request::UpdateProfile {
                base: Box::new(base.clone()),
                next: Box::new(next),
            });
        }
    }
    fn handle_form(&mut self, ui: &mut Ui, r: Rect, t: Theme) {
        let Some(base) = self.account.base.as_ref() else {
            self.sheet = Sheet::None;
            return;
        };
        let (x, y, w) = (r.left(), r.top(), r.width());
        let review = self.account.page == Page::Review;
        let mut body = child(ui, "handle-info", xy(x, y, w, r.height() - 108.));
        if review {
            let old = if base.username.is_empty() {
                "Нет имени пользователя".into()
            } else {
                format!("@{}", base.username)
            };
            let after = if self.account.text.is_empty() {
                "Удалить имя пользователя".into()
            } else {
                format!("@{}", self.account.text)
            };
            ScrollArea::vertical().show(&mut body,|ui|{
                ui.label(RichText::new(format!("{old}  →  {after}")).size(15.).color(t.text));
                ui.add_space(14.);
                if !base.username.is_empty(){
                    ui.label(RichText::new("Прежнее имя может занять другой человек. Старые ссылки на профиль могут перестать работать.").size(14.).color(t.soft));
                }else{ui.label(RichText::new("По этому имени другие люди смогут найти ваш профиль.").size(14.).color(t.soft));}
            });
        } else {
            field(
                ui,
                "username",
                xy(x, y, w, 42.),
                &mut self.account.text,
                "Имя пользователя",
                false,
                t,
            );
            let msg = "От 5 до 32 символов. Используйте латинские буквы, цифры и подчёркивание. Оставьте поле пустым, чтобы убрать прежнее имя.";
            let p = ui.painter();
            let g = p.layout(msg.to_string(), normal(14.), t.dim, w);
            p.galley(pos2(x, y + 57.), g, t.dim);
        }
        let label = if review {
            if self.offline() {
                "Применить в деморежиме"
            } else {
                "Сохранить в Telegram"
            }
        } else {
            "Продолжить"
        };
        if button(ui, "next", xy(x, r.bottom() - 95., w, 42.), label, true, t).clicked() {
            if review {
                self.edit_request(Request::Username {
                    old: base.username.clone(),
                    next: self.account.text.clone(),
                });
                return;
            }
            let next = self.account.text.trim().trim_start_matches('@').to_string();
            if !valid_handle(&next) {
                self.notify("Проверьте символы и длину имени");
                return;
            }
            if next == base.username {
                self.account.page = Page::Personal;
                return;
            }
            self.account.text = next;
            self.account.page = Page::Review;
        }
        if button(
            ui,
            "back",
            xy(x, r.bottom() - 42., w, 42.),
            "Назад",
            false,
            t,
        )
        .clicked()
        {
            self.account.page = if review { Page::Handle } else { Page::Personal };
        }
    }
    fn chat_edit_form(&mut self, ui: &mut Ui, r: Rect, t: Theme) {
        let (x, y, w) = (r.left(), r.top(), r.width());
        let chat = self.account.chat;
        let Some(c) = self.chats.get(&chat) else {
            self.sheet = Sheet::None;
            return;
        };
        line(
            ui.painter(),
            pos2(x, y + 13.),
            w,
            &c.title,
            bold(15.),
            t.text,
        );
        let area = Rect::from_min_max(pos2(x, y + 39.), r.max - vec2(0., 61.));
        let mut label = "Сохранить";
        match self.account.page {
            Page::Title => {
                field(
                    ui,
                    "title",
                    xy(x, area.top(), w, 42.),
                    &mut self.account.text,
                    "Название",
                    false,
                    t,
                );
            }
            Page::About => field_area(ui, area, &mut self.account.text, "Описание", t),
            Page::Timer => {
                let mut body = child(ui, "timer", area);
                ScrollArea::vertical().show(&mut body,|ui|{
                    let current=self.account.timer;
                    for (seconds,caption) in [(0,"Отключено"),(86400,"Через сутки"),(604800,"Через неделю"),(2592000,"Через 30 дней")]{
                        if panel_button(ui,if current==seconds{Icon::Check}else{Icon::Clock},caption,t,false).clicked(){self.account.timer=seconds;}
                    }
                    ui.add_space(10.);
                    ui.label(RichText::new("Таймер действует на новые сообщения для всех участников. Отсчёт идёт с момента отправки.").size(13.5).color(t.dim));
                });
                label = if self.account.timer == 0 {
                    "Отключить автоудаление"
                } else {
                    "Применить для всех"
                };
            }
            _ => return,
        }
        if !button(
            ui,
            "save-chat",
            xy(x, r.bottom() - 43., w, 43.),
            label,
            true,
            t,
        )
        .clicked()
        {
            return;
        }
        let value = self.account.text.trim().to_owned();
        let info = self.info.as_ref().filter(|v| v.chat == chat);
        let change = match self.account.page {
            Page::Title => {
                if value.is_empty() || value.chars().count() > 128 {
                    self.notify("Укажите название до 128 символов");
                    return;
                }
                if value == c.title {
                    self.sheet = Sheet::None;
                    return;
                }
                ChatChange::Title(value)
            }
            Page::About => {
                if value.chars().count() > 255 {
                    self.notify("Описание длиннее 255 символов");
                    return;
                }
                if info.is_some_and(|v| v.bio == value) {
                    self.sheet = Sheet::None;
                    return;
                }
                ChatChange::About(value)
            }
            Page::Timer => {
                let s = self.account.timer;
                if info.is_some_and(|v| v.ttl == s) {
                    self.sheet = Sheet::None;
                    return;
                }
                if !matches!(s, 0 | 86400 | 604800 | 2592000) {
                    self.notify("Выберите один из интервалов");
                    return;
                }
                ChatChange::Timer(s)
            }
            _ => return,
        };
        self.edit_request(Request::ChangeChat { chat, change });
    }
}
