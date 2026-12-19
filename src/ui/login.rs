use super::{
    icons::*,
    theme::{Theme, *},
    widgets::*,
};
use crate::telegram::{Challenge, CodePrompt, Command, Keys, Login, RepeatCode};
use eframe::egui::*;
use zeroize::{Zeroize, Zeroizing};
mod code;
mod qr;
mod regions;
mod registration;
mod retry;

pub enum Step {
    Registration,
    RegistrationHelp,
    Setup,
    Connecting,
    Scanned,
    SetupEmail,
    Code(CodePrompt),
    Password(String),
    Qr {
        modules: usize,
        bits: Zeroizing<Vec<bool>>,
        expires: i64,
    },
}
pub struct Access {
    step: Step,
    pub api_id: String,
    pub hash: String,
    proxy: String,
    show_proxy: bool,
    expanded: bool,
    phone: String,
    regions: regions::Picker,
    by_phone: bool,
    qr_sample: bool,
    qr_large: bool,
    answer: String,
    pub error: String,
    busy: bool,
    wait: retry::Timer,
    focus_next: bool,
    pub slots: [bool; 6],
}
impl Default for Access {
    fn default() -> Self {
        Self {
            step: Step::Setup,
            api_id: String::new(),
            hash: String::new(),
            proxy: String::new(),
            phone: String::new(),
            regions: Default::default(),
            show_proxy: false,
            expanded: false,
            by_phone: false,
            qr_sample: false,
            qr_large: false,
            answer: String::new(),
            error: String::new(),
            busy: false,
            wait: retry::Timer::default(),
            focus_next: true,
            slots: [false; 6],
        }
    }
}
impl Drop for Access {
    fn drop(&mut self) {
        self.hash.zeroize();
        self.phone.zeroize();
        self.proxy.zeroize();
        self.answer.zeroize();
    }
}

pub enum UserAction {
    None,
    Connect(Keys, Login),
    Submit(Command),
    Demo,
    Cancel,
    Switch(u8),
}
impl Access {
    pub(super) fn preview(&mut self, name: &str) {
        self.by_phone = matches!(
            name,
            "login-phone"
                | "login-region"
                | "login-code"
                | "login-password"
                | "login-wait"
                | "login-resend"
        );
        match name {
            "login-qr" | "login-qr-zoom" | "login-qr-zoom-125" | "login-qr-zoom-150"
            | "login-qr-zoom-175" | "login-qr-zoom-200" | "login-qr-125" | "login-qr-150"
            | "login-qr-175" | "login-qr-200" => {
                self.qr_sample = true;
                self.qr_large = name.starts_with("login-qr-zoom");
                self.challenge(crate::telegram::sample_qr());
            }
            "login-scanned" => self.challenge(Challenge::QrScanned),
            "login-wait" | "login-code" | "login-resend" => {
                self.phone = "+1 202 555 0101".into();
                self.challenge(Challenge::Code(CodePrompt{length:Some(5),fragment:None,
                    repeat:Some(RepeatCode{at:std::time::Instant::now()+std::time::Duration::from_secs(if name=="login-resend"{0}else{45}),label:"Запросить код в SMS"}),
                    hint:"Код отправлен в Telegram на другом устройстве. Откройте служебный чат Telegram.".into()}));
                self.answer = "0".repeat(3);
                if name == "login-wait" {
                    self.challenge(Challenge::Wait(
                        std::time::Instant::now() + std::time::Duration::from_secs(72),
                    ))
                }
            }
            "login-password" => self.challenge(Challenge::Password(String::new())),
            "login-setup" | "login" => self.first_run(),
            "login-help" => self.step = Step::RegistrationHelp,
            "login-region" => {
                self.regions.start();
                self.regions.query = "ка".into();
            }
            _ => (),
        }
    }

    pub fn set_keys(&mut self, keys: &Keys) {
        self.api_id = keys.id.to_string();
        self.hash.zeroize();
        self.proxy.zeroize();
        self.hash = keys.hash.clone();
        self.proxy = keys.proxy.clone();
        self.show_proxy = !self.proxy.is_empty();
    }
    pub(super) fn awaiting_phone_code(&self) -> bool {
        self.by_phone && !self.busy && matches!(self.step, Step::Code(_) | Step::SetupEmail)
    }
    pub fn connect(&mut self) {
        self.step = Step::Connecting;
        self.expanded = false;
        self.busy = true;
        self.error.clear();
    }
    pub fn reset(&mut self, error: String) {
        self.error = error;
        self.qr_large = false;
        self.answer.zeroize();
        self.step = Step::Setup;
        self.regions.open = false;
        self.busy = false;
        self.focus_next = true;
    }
    pub fn challenge(&mut self, c: Challenge) {
        self.answer.zeroize();
        self.error.clear();
        self.busy = false;
        self.focus_next = true;
        self.qr_large &= matches!(c, Challenge::Qr { .. });
        self.step = match c {
            Challenge::Code(p) => {
                self.by_phone = true;
                Step::Code(p)
            }
            Challenge::QrScanned => {
                self.busy = true;
                Step::Scanned
            }
            Challenge::SetupEmail => Step::SetupEmail,
            Challenge::Password(h) => Step::Password(h),
            Challenge::Qr {
                modules,
                bits,
                expires,
            } => Step::Qr {
                modules,
                bits,
                expires,
            },
            Challenge::Wait(at) => {
                self.wait.start(at);
                return;
            }
            Challenge::RepeatDelayed(at) => {
                if let Step::Code(c) = &mut self.step
                    && let Some(r) = &mut c.repeat
                {
                    r.at = at;
                    self.error =
                        "Telegram просит подождать. Пока можно ввести предыдущий код.".into();
                }
                return;
            }
            Challenge::RepeatUnavailable => {
                if let Step::Code(prompt) = &mut self.step {
                    prompt.repeat = None;
                    self.error = "Telegram не может отправить другой код. Проверьте предыдущий или войдите по QR-коду.".into();
                }
                return;
            }
            Challenge::Retry(error) => {
                self.error = error;
                return;
            }
        };
    }
    fn action(&mut self) -> UserAction {
        if self.wait.active() {
            return UserAction::None;
        }
        let login = if self.by_phone {
            let Some(normalized) = normalize_phone(&self.phone) else {
                self.error = "Проверьте номер с кодом страны".into();
                return UserAction::None;
            };
            Login::Phone(Zeroizing::new(normalized))
        } else {
            Login::Qr
        };
        let keys = match Keys::parse(&self.api_id, &self.hash, &self.proxy) {
            Ok(k) => k,
            Err(msg) => {
                self.expanded = true;
                self.error = if self.api_id.trim().is_empty() {
                    "Для этого экземпляра нужно один раз подключить Telegram API.".into()
                } else {
                    msg.into()
                };
                return UserAction::None;
            }
        };
        UserAction::Connect(keys, login)
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        t: Theme,
        logo: &TextureHandle,
        slot: &mut u8,
        dark: &mut bool,
    ) -> UserAction {
        let r = ui.max_rect();
        let p = ui.painter().clone();
        p.rect_filled(r, 0, t.panel);
        if self.qr_large && matches!(self.step, Step::Qr { .. }) {
            return self.zoomed_qr(ui, r, t);
        }
        let wide = r.width() >= 910.;
        let compact = r.height() < 700.;
        let panel = if wide {
            let x = r.left() + (r.width() * 0.455).round();
            let side = Rect::from_min_max(r.min, pos2(x, r.bottom()));
            welcome(&p, side, logo, t);
            Rect::from_min_max(pos2(x, r.top()), r.max)
        } else {
            r
        };
        let mode = if t.dark { Icon::Sun } else { Icon::Moon };
        if icon_button(
            ui,
            "theme",
            panel.right_top() + vec2(-35., 34.),
            mode,
            "Сменить тему",
            t,
        )
        .clicked()
        {
            *dark = !*dark;
        }
        let left = panel.left() + 22.;
        let slot_rect = xy(left, panel.top() + 16., 137., 35.);
        let picker = hit(ui, "profile", slot_rect);
        let mut choose = None;
        Popup::menu(&picker).show(|ui| {
            ui.set_min_width(211.);
            for (i, stored) in self.slots.iter().enumerate() {
                let caption = if *stored {
                    "подключён"
                } else {
                    "войти"
                };
                let label = format!("Профиль {}   ·   {caption}", i + 1);
                if ui.selectable_label(*slot as usize == i, label).clicked() {
                    choose = Some(i as u8);
                    ui.close();
                }
            }
        });
        if let Some(next) = choose {
            return UserAction::Switch(next);
        }
        p.rect_filled(slot_rect, 10, t.surface);
        icon(
            &p,
            Icon::User,
            pos2(left + 19., slot_rect.center().y),
            16.,
            t.soft,
        );
        text(
            &p,
            pos2(left + 35., slot_rect.center().y),
            Align2::LEFT_CENTER,
            format!("Профиль {}", *slot + 1),
            normal(13.),
            t.soft,
        );
        if self.slots[*slot as usize] {
            p.circle_filled(
                pos2(slot_rect.right() - 25., slot_rect.center().y),
                3.,
                t.green,
            );
        }
        icon(
            &p,
            Icon::Next,
            pos2(slot_rect.right() - 13., slot_rect.center().y),
            13.,
            t.dim,
        );
        let form_w = (panel.width() - 54.).clamp(265., 382.);
        let x = panel.center().x - form_w * 0.5;
        let mut action = UserAction::None;
        let setup = matches!(self.step, Step::Setup);
        let pending = self.wait.remaining(ui.ctx());
        let wait = pending.as_deref();
        let enter_key = retry::enter(ui);
        let saved_slot = self.slots[*slot as usize];
        let error_space = if self.error.is_empty() { 0. } else { 42. };
        let extra = if self.by_phone { 58. } else { 0. }
            + if self.expanded { 166. } else { 0. }
            + if self.expanded && self.show_proxy {
                58.
            } else {
                0.
            };
        let baseline = if matches!(self.step, Step::Registration) {
            (if compact { 465. } else { 515. })
                + error_space
                + if self.show_proxy { 57. } else { 0. }
        } else if matches!(self.step, Step::RegistrationHelp) {
            if compact { 445. } else { 488. }
        } else if setup {
            (if compact { 297. } else { 333. })
                + extra
                + error_space
                + if saved_slot { 54. } else { 0. }
        } else if matches!(self.step, Step::Qr { .. }) {
            if compact { 444. } else { 504. }
        } else if let Step::Code(c) = &self.step {
            316. + error_space
                + if c.repeat.is_some() { 40. } else { 0. }
                + if c.fragment.is_some() { 57. } else { 0. }
        } else {
            282. + error_space
        };
        let top = (panel.center().y - baseline * 0.5).max(panel.top() + 64.);
        let viewport = Rect::from_min_max(
            pos2(panel.left() + 4., top),
            pos2(panel.right() - 4., panel.bottom() - 12.),
        );
        let mut layer = child(ui, "login-view", viewport);
        let help = matches!(self.step, Step::RegistrationHelp);
        ScrollArea::vertical().id_salt(("onboarding-scroll", help)).show(&mut layer,|ui|{
            let top=ui.cursor().top();
            let p=ui.painter().clone();
            let center=x+form_w/2.;
            let field_h=if compact{40.}else{45.};
            let dy=field_h+12.;
            let mut y=top;
            if !wide && !compact && setup {
                p.image(logo.id(),xy(x,y,55.,55.),uv(),Color32::WHITE);
                y+=70.;
            }
            let heading=match self.step{
                Step::Registration=>"Настройка AyuRust",
                Step::RegistrationHelp=>"Как получить API ID",
                Step::Setup if self.by_phone=>"Вход по номеру",
                Step::Setup=>"Вход по QR-коду",
                Step::Scanned=>"QR-код принят",
                Step::Connecting=>"Подключение",
                Step::Code(_)=>"Код подтверждения",
                Step::SetupEmail=>"Почта для входа",
                Step::Password(_)=>"Облачный пароль",
                Step::Qr{..}=>"Сканируйте QR-код"
            };
            text(&p,pos2(x,y),Align2::LEFT_TOP,heading,bold(if compact{26.}else{29.}),t.text);
            y+=if compact{39.}else{47.};
            let prompt=match &self.step{
                Step::Registration=>"Для входа по QR-коду или телефону один раз укажите данные своего приложения Telegram.",
                Step::RegistrationHelp=>"Если у вас уже есть приложение, откройте его на my.telegram.org/apps и перейдите к шагу 3.",
                Step::Setup if self.by_phone=>"Введите номер телефона с кодом страны. Telegram пришлёт код подтверждения.",
                Step::Setup=>"Подтвердите вход в приложении Telegram на телефоне.",
                Step::Connecting=>"Устанавливаем соединение с Telegram…",
                Step::Scanned=>"Получаем подтверждение входа от Telegram…",
                Step::Code(c)=>c.hint.as_str(),
                Step::SetupEmail=>"Telegram просит привязать почту для входа. Введите свой адрес, чтобы получить письмо. Привязка произойдёт после подтверждения кода.",
                Step::Password(h) if !h.is_empty()=>h.as_str(),
                Step::Password(_)=>"Для этого аккаунта включена двухэтапная проверка.",
                Step::Qr{..}=>"Откройте Telegram на телефоне. В настройках выберите «Устройства» → «Подключить устройство»."
            };
            let desc=p.layout(prompt.into(),normal(14.),t.soft,form_w);
            y+=desc.size().y;
            p.galley(pos2(x,y-desc.size().y),desc,t.soft);
            y+=if compact{15.}else{21.};
            if matches!(self.step, Step::Code(_)) && let Some(number) = masked_number(&self.phone) {
                let phone_bar = xy(x, y, form_w, 25.);
                text(&p, phone_bar.left_center(), Align2::LEFT_CENTER, number, bold(14.), t.text);
                let edit = xy(phone_bar.right()-133.,y,133.,25.);
                let resp = hit(ui, "change-number", edit);
                text(&p, edit.right_center(), Align2::RIGHT_CENTER, "Изменить номер", normal(13.), t.accent);
                if resp.clicked() { action=UserAction::Cancel; }
                y+=if compact{32.}else{39.};
            }
            match &self.step {
                Step::RegistrationHelp=>{
                    y=self.registration_help(ui,xy(x,y,form_w,field_h),t);
                }
                Step::Registration=>{
                    (y,action)=self.registration(ui,xy(x,y,form_w,field_h),wait,t);
                }
                Step::Setup=>{
                    let mut enter=false;
                    if saved_slot{
                        if button(ui,"resume",xy(x,y,form_w,field_h),"Восстановить подключение",false,t).clicked(){
                            match Keys::parse(&self.api_id,&self.hash,&self.proxy){
                                Ok(keys)=>action=UserAction::Connect(keys,Login::Resume),
                                Err(e)=>{self.expanded=true;self.error=e.into();}
                            }
                        }
                        y+=dy;
                    }
                    if self.by_phone{
                        let width=90_f32.min(form_w*0.31);
                        self.regions.button(ui,xy(x,y,width,field_h),&self.phone,t);
                        let f=field(ui,"phone",xy(x+width+8.,y,form_w-width-8.,field_h),&mut self.phone,"+  Номер телефона",false,t);
                        let focus=std::mem::take(&mut self.focus_next);
                        if focus {f.request_focus();}
                        if let Some(mut state)=TextEdit::load_state(ui.ctx(),f.id){
                            if focus {state.cursor.set_char_range(Some(text::CCursorRange::one(text::CCursor::end_of_str(&self.phone))));}
                            state.clear_undoer();TextEdit::store_state(ui.ctx(),f.id,state);
                        }
                        enter=f.lost_focus();y+=dy;
                    }
                    let setup_rect=xy(x,y,form_w,28.);
                    let res=hit(ui,"api",setup_rect);
                    let configured = !self.hash.is_empty() && !self.api_id.is_empty();
                    icon(&p,Icon::Sliders,setup_rect.left_center()+vec2(9.,0.),16.,t.dim);
                    let label=if configured{"Параметры подключения"}else{"Настроить приложение"};
                    text(&p,setup_rect.left_center()+vec2(26.,0.),Align2::LEFT_CENTER,label,normal(13.),if res.hovered(){t.accent}else{t.soft});
                    icon(&p,if self.expanded{Icon::Up}else{Icon::Down},setup_rect.right_center()-vec2(9.,0.),15.,t.dim);
                    if res.clicked(){self.expanded = !self.expanded;self.error.clear();}
                    y+=if compact{35.}else{43.};
                    if self.expanded{
                        let a=field(ui,"id",xy(x,y,form_w,field_h),&mut self.api_id,"API ID",false,t);
                        y+=dy;
                        let b=field(ui,"hash",xy(x,y,form_w,field_h),&mut self.hash,"API hash",true,t);
                        y+=dy;
                        enter|=a.lost_focus()||b.lost_focus();
                        if self.show_proxy{
                            let f=field(ui,"proxy",xy(x,y,form_w,field_h),&mut self.proxy,"socks5://адрес:порт",true,t);
                            enter|=f.lost_focus();y+=dy;
                        }
                        let key_link=xy(x,y,197.,26.);
                        let res=hit(ui,"get-id",key_link);
                        text(&p,key_link.left_center(),Align2::LEFT_CENTER,"Получить на my.telegram.org",normal(13.),t.accent);
                        if res.clicked(){let _=webbrowser::open("https://my.telegram.org/apps");}
                        let proxy_button=xy(x+form_w-86.,y,86.,26.);
                        if hit(ui,"toggle-proxy",proxy_button).clicked(){self.show_proxy = !self.show_proxy;if !self.show_proxy{self.proxy.zeroize();}}
                        text(&p,proxy_button.right_center(),Align2::RIGHT_CENTER,if self.show_proxy{"Без прокси"}else{"Прокси"},normal(13.),t.dim);
                        y+=if compact{35.}else{44.};
                    }
                    y=error_label(&p,x,y,form_w,&self.error,t);
                    let r=xy(x,y,form_w,field_h+2.);
                    if retry::control(ui,"login",r,if self.by_phone{"Получить код"}else{"Показать QR-код"},wait,t) ||
                        wait.is_none()&&enter && enter_key {action=self.action();}
                    if enter && wait.is_some(){self.focus_next=true;}
                    y+=dy;
                    let alt=xy(x,y,form_w,34.);
                    if hit(ui,"alt",alt).clicked(){
                        self.by_phone = !self.by_phone;self.error.clear();self.focus_next=true;
                        if !self.by_phone&&configured{action=self.action();}
                    }
                    text(&p,alt.center(),Align2::CENTER_CENTER,if self.by_phone{"Войти по QR-коду"}else{"Войти по номеру телефона"},bold(13.5),t.accent);
                    y+=if compact{42.}else{54.};
                    p.line_segment([pos2(x,y),pos2(x+form_w,y)],Stroke::new(1.,t.border));
                    y+=if compact{12.}else{18.};
                    if button(ui,"demo",xy(x,y,form_w,field_h),"Открыть демо без входа",false,t).clicked(){action=UserAction::Demo;}
                    y+=dy;
                }
                Step::Code(_)|Step::SetupEmail|Step::Password(_)=>{
                    let pwd=matches!(self.step,Step::Password(_));
                    let email=matches!(self.step,Step::SetupEmail);
                    let label=if pwd{"Пароль"}else if email{"Адрес электронной почты"}else{"Код подтверждения"};
                    let cells=if let Step::Code(prompt)=&self.step{prompt.length.filter(|n|(3..=10).contains(n))}else{None};
                    let resp=if let Some(n)=cells{
                        code::row(ui,xy(x,y,form_w,field_h+6.),&mut self.answer,n,t,&mut self.error)
                    }else{
                        field(ui,if pwd{"password"}else if email{"email"}else{"code"},xy(x,y,form_w,field_h),&mut self.answer,label,!email,t)
                    };
                    if email && let Some(mut state)=TextEdit::load_state(ui.ctx(),resp.id) {
                        state.clear_undoer();TextEdit::store_state(ui.ctx(),resp.id,state);
                    }
                    if cells.is_some(){y+=10.;}
                    if std::mem::take(&mut self.focus_next){resp.request_focus();}
                    y+=dy;
                    y=error_label(&p,x,y,form_w,&self.error,t);
                    let clicked=retry::control(ui,"submit",xy(x,y,form_w,field_h),if email{"Получить письмо"}else{"Продолжить"},if self.busy{Some("Подождите…")}else{wait},t);
                    let submit = !self.busy&&wait.is_none()&&(clicked||resp.lost_focus()&&enter_key);
                    if resp.lost_focus() && wait.is_some(){self.focus_next=true;}
                    if submit&&cells.is_some_and(|n|self.answer.len()!=n){
                        self.error="Введите код целиком".into();self.focus_next=true;
                    }else if submit&&!self.answer.is_empty(){
                        let payload=Zeroizing::new(std::mem::take(&mut self.answer));
                        self.busy=true;
                        action=UserAction::Submit(if pwd{Command::Password(payload)}else if email{Command::SetupEmail(payload)}else{Command::Code(payload)});
                    }
                    y+=dy;
                    if let Step::Code(c)=&self.step {
                        if let Some(url)=&c.fragment {
                            if button(ui,"fragment",xy(x,y,form_w,field_h),"Открыть fragment.com",false,t).clicked(){let _=webbrowser::open(url);}
                            y+=dy;
                        }
                        if let Some(repeat)=c.repeat && wait.is_none(){
                            let left=repeat.at.saturating_duration_since(std::time::Instant::now());
                            let r=xy(x,y,form_w,32.);
                            if left.is_zero()&&!self.busy{
                                text(&p,r.center(),Align2::CENTER_CENTER,repeat.label,bold(13.),t.accent);
                                if hit(ui,"resend",r).clicked(){
                                    self.answer.zeroize();self.busy=true;
                                    action=UserAction::Submit(Command::Resend);
                                }
                            }else if !left.is_zero(){
                                let label=format!("{} через {}",repeat.label,retry::duration_label(left));
                                let desc=p.layout(label,normal(13.),t.dim,form_w);
                                p.galley(r.center()-desc.size()*0.5,desc,t.dim);
                                ui.ctx().request_repaint_after(left.min(std::time::Duration::from_secs(1)));
                            }
                            y+=40.;
                        }
                    }
                }
                Step::Connecting|Step::Scanned=>{
                    ui.place(centered(pos2(center,y+36.),42.,42.),Spinner::new().size(29.).color(t.accent));
                    y+=83.;
                }
                Step::Qr{modules,bits,expires}=>{
                    let edge=form_w.min(if compact{229.}else{272.});
                    let area=centered(pos2(center,y+edge/2.),edge,edge);
                    qr::panel(ui,area,*modules,bits,*expires,self.qr_sample,t);
                    let zoom=hit(ui,"qr-zoom",area).on_hover_cursor(CursorIcon::ZoomIn);
                    let fullscreen=icon_button(ui,"qr-maximize",pos2((area.right()+23.).min(panel.right()-23.),area.top()+19.),Icon::FullView,"Увеличить QR-код · Пробел",t);
                    if zoom.clicked()||fullscreen.clicked()||qr::space(ui) {
                        self.qr_large=true;
                    }
                    y+=edge+37.;
                }
            }
            if matches!(self.step,Step::Qr{..}) || matches!(self.step,Step::Connecting) && !self.by_phone && !saved_slot {
                if button(ui,"phone-from-qr",xy(x,y,form_w,field_h),"Войти по номеру телефона",true,t).clicked() {
                    self.by_phone=true;
                    action=UserAction::Cancel;
                }
                y+=dy;
                let settings=xy(x,y,form_w,30.);
                let r=hit(ui,"login-settings",settings);
                text(&p,settings.center(),Align2::CENTER_CENTER,"Параметры подключения",normal(13.),if r.hovered(){t.accent}else{t.soft});
                if r.clicked(){self.expanded=true;action=UserAction::Cancel;}
                if ui.input(|i|i.key_pressed(Key::Escape)){action=UserAction::Cancel;}
                y+=36.;
            } else if !setup && !matches!(self.step,Step::Registration|Step::RegistrationHelp|Step::Setup) {
                if button(ui,"cancel",xy(x,y,form_w,43.),"Назад",false,t).clicked()||ui.input(|i|i.key_pressed(Key::Escape)){action=UserAction::Cancel;}
                y+=55.;
            }
            ui.set_min_height((y-top).max(10.));
        });
        if self.regions.open {
            if self.regions.present(ui.ctx(), &mut self.phone, t) {
                self.error.clear();
                self.focus_next = true;
            }
            return UserAction::None;
        }
        action
    }
}

fn error_label(p: &Painter, x: f32, y: f32, w: f32, msg: &str, t: Theme) -> f32 {
    if msg.is_empty() {
        return y;
    }
    let g = p.layout(msg.into(), normal(13.), t.red, w);
    let h = g.size().y;
    p.galley(pos2(x, y), g, t.red);
    y + h + 14.
}

fn masked_number(raw: &str) -> Option<String> {
    let digits = Zeroizing::new(normalize_phone(raw)?);
    let end = digits.len();
    let dial = regions::prefix(&digits[1..]).map_or_else(String::new, |code| format!("+{code} "));
    Some(format!("{dial}••• ••• •• {}", &digits[end - 2..]))
}

fn normalize_phone(raw: &str) -> Option<String> {
    let s = raw.trim().strip_prefix('+').unwrap_or(raw.trim());
    if !s.chars().all(|c| {
        c.is_ascii_digit()
            || c.is_whitespace()
            || matches!(c, '-' | '(' | ')' | '‑' | '–' | '—' | '‒')
    }) {
        return None;
    }
    let digits: String = s.chars().filter(char::is_ascii_digit).collect();
    if !(7..=15).contains(&digits.len()) || digits.starts_with('0') {
        return None;
    }
    Some(format!("+{digits}"))
}

pub fn uv() -> Rect {
    Rect::from_min_max(Pos2::ZERO, pos2(1., 1.))
}

fn welcome(p: &Painter, r: Rect, logo: &TextureHandle, t: Theme) {
    let p = p.with_clip_rect(r);
    let c = |d, l| rgb(if t.dark { d } else { l });
    gradient(
        &p,
        r,
        c(0x131f37, 0xf0f6ff),
        c(0x172844, 0xe8f1ff),
        c(0x142844, 0xd9e8ff),
        c(0x101a2f, 0xe2ecff),
    );
    let center = r.center() - vec2(0., 29.);
    let scale = (r.width() / 492.).min(1.);
    for (i, rad) in [139., 189., 244., 306., 377.].into_iter().enumerate() {
        p.circle_stroke(
            center,
            rad * scale,
            Stroke::new(1., alpha(t.accent, 27 - i as u8 * 3)),
        );
    }
    for (rad, angle, glyph, s) in [
        (189., -0.57f32, Icon::Chat, 48.),
        (244., -2.57, Icon::Paperclip, 46.),
        (244., 0.88, Icon::Image, 47.),
        (189., 2.39, Icon::Emoji, 44.),
    ] {
        let pos = center + vec2(angle.cos(), angle.sin()) * rad * scale;
        let tile = centered(pos, s, s);
        soft_rect(&p, tile, 15, c(0x233c60, 0xf5f9ff), alpha(t.accent, 72));
        icon(&p, glyph, pos, s * 0.5, t.accent);
    }
    p.image(
        logo.id(),
        centered(center - vec2(0., 43.), 104., 104.),
        uv(),
        Color32::WHITE,
    );
    text(
        &p,
        center + vec2(0., 47.),
        Align2::CENTER_CENTER,
        "AyuRust",
        bold(39.),
        t.text,
    );
    text(
        &p,
        center + vec2(0., 91.),
        Align2::CENTER_CENTER,
        "Клиент Telegram на Rust",
        normal(15.),
        t.soft,
    );
    let pos = r.center_bottom() - vec2(0., 44.);
    icon(&p, Icon::Lock, pos - vec2(133., 0.), 16., t.dim);
    text(
        &p,
        pos + vec2(12., 0.),
        Align2::CENTER_CENTER,
        "Сессия защищена профилем Windows",
        normal(13.),
        t.dim,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    fn frame(a: &mut Access, ctx: &Context, mut events: Vec<Event>) -> UserAction {
        // Ordinary key taps are down + up. Use raw_frame to exercise held keys.
        let release: Vec<_> = events
            .iter()
            .filter_map(|e| {
                if let Event::Key {
                    key,
                    physical_key,
                    pressed: true,
                    modifiers,
                    ..
                } = e
                {
                    Some(Event::Key {
                        key: *key,
                        physical_key: *physical_key,
                        modifiers: *modifiers,
                        pressed: false,
                        repeat: false,
                    })
                } else {
                    None
                }
            })
            .collect();
        events.extend(release);
        raw_frame(a, ctx, events)
    }
    fn raw_frame(a: &mut Access, ctx: &Context, events: Vec<Event>) -> UserAction {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(650., 660.))),
            focused: true,
            events,
            ..Default::default()
        };
        let p = crate::settings::Prefs::default();
        let t = Theme::new(&p);
        let icon = ctx.load_texture(
            "test",
            ColorImage::new([1, 1], vec![Color32::BLUE]),
            TextureOptions::LINEAR,
        );
        let mut action = UserAction::None;
        let mut output = ctx.run_ui(input, |ui| {
            let mut slot = 0;
            let mut dark = p.dark;
            let next = a.show(ui, t, &icon, &mut slot, &mut dark);
            if !matches!(next, UserAction::None) {
                action = next;
            }
        });
        output.textures_delta.clear();
        action
    }
    #[test]
    fn phone_code_retry_and_second_factor_use_separate_input() {
        let ctx = Context::default();
        let mut access = Access::default();
        access.preview("login-phone");
        let press = || Event::Key {
            key: Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        access.set_keys(&Keys::parse("12345", &"f".repeat(32), "").unwrap());
        let prompt = CodePrompt {
            hint: "Код из приложения".into(),
            repeat: None,
            fragment: None,
            length: Some(5),
        };
        for _ in 0..3 {
            frame(&mut access, &ctx, vec![]);
        }
        frame(
            &mut access,
            &ctx,
            vec![Event::Paste("+1 (202) 555-0101".into())],
        );
        let result = frame(&mut access, &ctx, vec![press()]);
        assert!(
            matches!(result,UserAction::Connect(_,Login::Phone(phone)) if phone.as_str()=="+12025550101")
        );
        access.connect();
        access.challenge(Challenge::Code(prompt));
        assert!(access.awaiting_phone_code());
        for entry in ["00004", "00005"] {
            frame(&mut access, &ctx, vec![]);
            frame(&mut access, &ctx, vec![Event::Text(entry.into())]);
            let result = frame(&mut access, &ctx, vec![press()]);
            assert!(matches!(result,UserAction::Submit(Command::Code(c)) if c.as_str()==entry));
            assert!(access.answer.is_empty() && access.busy);
            assert!(!access.awaiting_phone_code());
            assert!(matches!(
                frame(&mut access, &ctx, vec![press()]),
                UserAction::None
            ));
            if entry == "00004" {
                access.challenge(Challenge::Retry("Повторите".into()));
            }
        }
        access.challenge(Challenge::Password("Подсказка".into()));
        assert!(!access.awaiting_phone_code());
        frame(&mut access, &ctx, vec![]);
        frame(&mut access, &ctx, vec![Event::Text("  spaced  ".into())]);
        let result = frame(&mut access, &ctx, vec![press()]);
        assert!(
            matches!(result,UserAction::Submit(Command::Password(p)) if p.as_str()=="  spaced  ")
        );
        assert!(access.answer.is_empty());
    }
    #[test]
    fn code_field_paste_selection_and_short_input() {
        let ctx = Context::default();
        let mut a = Access::default();
        let press = |key, modifiers| Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        };
        a.challenge(Challenge::Code(CodePrompt {
            hint: "Тест".into(),
            repeat: None,
            fragment: None,
            length: Some(6),
        }));
        frame(&mut a, &ctx, vec![]);
        frame(&mut a, &ctx, vec![]);
        frame(&mut a, &ctx, vec![Event::Text("12".into())]);
        assert!(matches!(
            frame(&mut a, &ctx, vec![press(Key::Enter, Modifiers::NONE)]),
            UserAction::None
        ));
        assert!(!a.error.is_empty());
        frame(&mut a, &ctx, vec![]);
        frame(&mut a, &ctx, vec![Event::Paste("12‑3 4 56".into())]);
        assert_eq!(a.answer, "123456");
        frame(&mut a, &ctx, vec![press(Key::Backspace, Modifiers::NONE)]);
        assert_eq!(a.answer, "12345");
        frame(&mut a, &ctx, vec![press(Key::A, Modifiers::COMMAND)]);
        frame(&mut a, &ctx, vec![Event::Paste("0 0 0 0 0 7".into())]);
        assert_eq!(a.answer, "000007");
        assert!(
            matches!(frame(&mut a,&ctx,vec![press(Key::Enter,Modifiers::NONE)]),UserAction::Submit(Command::Code(n))if n.as_str()=="000007")
        );
        assert!(a.answer.is_empty());
    }
    #[cfg(windows)]
    #[test]
    fn choosing_country_then_typing_appends_and_does_not_submit() {
        let ctx = Context::default();
        let mut a = Access::default();
        a.preview("login-phone");
        frame(&mut a, &ctx, vec![]);
        a.regions.start();
        for _ in 0..3 {
            frame(&mut a, &ctx, vec![]);
        }
        frame(&mut a, &ctx, vec![Event::Text("kz".into())]);
        assert_eq!(a.regions.query, "kz");
        let event = Event::Key {
            key: Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        assert!(matches!(frame(&mut a, &ctx, vec![event]), UserAction::None));
        assert_eq!(a.phone, "+7 ");
        frame(&mut a, &ctx, vec![]);
        frame(&mut a, &ctx, vec![Event::Text("12".into())]);
        assert_eq!(a.phone, "+7 12");
        a.regions.start();
        a.regions.query = "DE".into();
        for _ in 0..3 {
            frame(&mut a, &ctx, vec![]);
        }
        frame(
            &mut a,
            &ctx,
            vec![Event::Key {
                key: Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
        );
        assert_eq!(a.phone, "+49 12");
    }
    #[test]
    fn login_retry_discards_answers_and_keeps_unsent_setup_in_one_slot() {
        let mut a = Access::default();
        a.set_keys(&Keys::parse("12345", &"a".repeat(32), "socks5://localhost:9050").unwrap());
        a.preview("login-resend");
        let label = masked_number(&a.phone).unwrap();
        assert!(label.ends_with("01"));
        assert!(!label.contains("555"));
        assert!(masked_number("too short").is_none());
        assert!(
            matches!(&a.step,Step::Code(c) if c.repeat.is_some_and(|r|r.at<=std::time::Instant::now()))
        );
        a.busy = true;
        a.challenge(Challenge::RepeatUnavailable);
        assert!(matches!(&a.step,Step::Code(c) if c.repeat.is_none()));
        assert!(!a.busy && !a.error.is_empty());
        a.answer = "12345".into();
        a.reset("Нет сети".into());
        assert!(a.answer.is_empty());
        assert!(matches!(a.step, Step::Setup));
        assert!(
            matches!(a.action(), UserAction::Connect(keys,Login::Phone(n)) if n.as_str()=="+12025550101"&&keys.proxy=="socks5://localhost:9050")
        );
        a.challenge(Challenge::Password("…".into()));
        a.answer = "test-only".into();
        a.reset(String::new());
        assert!(a.answer.is_empty());
        assert!(!a.busy);
    }

    #[test]
    fn wait_for_manual_submit_after_timeout_and_held_enter() {
        use std::time::{Duration, Instant};
        let mut a = Access::default();
        let ctx = Context::default();
        a.preview("login-wait");
        let key = |pressed, repeat| Event::Key {
            key: Key::Enter,
            physical_key: None,
            pressed,
            repeat,
            modifiers: Modifiers::NONE,
        };
        for _ in 0..3 {
            frame(&mut a, &ctx, vec![]);
        }
        frame(&mut a, &ctx, vec![Event::Text("00003".into())]);
        assert!(matches!(
            raw_frame(&mut a, &ctx, vec![key(true, false)]),
            UserAction::None
        ));
        assert_eq!(a.answer, "00003");
        a.wait.start(Instant::now() - Duration::from_millis(5));
        assert!(matches!(raw_frame(&mut a, &ctx, vec![]), UserAction::None));
        assert!(matches!(
            raw_frame(&mut a, &ctx, vec![key(true, true)]),
            UserAction::None
        ));
        assert_eq!(a.answer, "00003");
        raw_frame(&mut a, &ctx, vec![key(false, false)]);
        a.focus_next = true;
        frame(&mut a, &ctx, vec![]);
        assert!(
            matches!(frame(&mut a,&ctx,vec![key(true,false)]),UserAction::Submit(Command::Code(c)) if c.as_str()=="00003")
        );
    }
    #[test]
    fn quick_double_click_submits_the_complete_code_once() {
        let ctx = Context::default();
        let mut a = Access::default();
        a.preview("login-code");
        a.answer = "00001".into();
        for _ in 0..3 {
            frame(&mut a, &ctx, vec![]);
        }
        let pos = pos2(325., 353.);
        let click = |pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let mut submits = 0;
        for _ in 0..2 {
            for pressed in [true, false] {
                match frame(&mut a, &ctx, vec![Event::PointerMoved(pos), click(pressed)]) {
                    UserAction::None => (),
                    UserAction::Submit(Command::Code(code)) if code.as_str() == "00001" => {
                        submits += 1
                    }
                    _ => panic!("unexpected action"),
                }
            }
        }
        assert_eq!(submits, 1);
        assert!(a.busy && a.answer.is_empty());
    }
    #[test]
    fn withheld_resend_does_not_disable_previous_code() {
        use std::time::{Duration, Instant};
        let mut a = Access::default();
        a.preview("login-resend");
        let at = Instant::now() + Duration::from_secs(300);
        a.challenge(Challenge::RepeatDelayed(at));
        assert!(a.awaiting_phone_code());
        assert!(matches!(&a.step,Step::Code(p) if p.repeat.is_some_and(|r|r.at==at)));
        assert!(!a.wait.active());
        a.challenge(Challenge::Wait(at));
        a.reset(String::new());
        a.set_keys(&Keys::parse("12345", &"a".repeat(32), "").unwrap());
        assert!(a.wait.active());
        assert!(matches!(a.action(), UserAction::None));
    }
    #[test]
    fn help_retains_registration_and_never_starts_a_login_on_enter() {
        let ctx = Context::default();
        let mut a = Access::default();
        a.first_run();
        a.api_id = "10000".into();
        a.hash = "b".repeat(32);
        a.proxy = "socks5://localhost:1080".into();
        a.show_proxy = true;
        let key = |key| Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        frame(&mut a, &ctx, vec![]);
        for press in [Key::F1, Key::Enter, Key::Escape] {
            assert!(matches!(
                frame(&mut a, &ctx, vec![key(press)]),
                UserAction::None
            ));
            if press == Key::Escape {
                assert!(matches!(a.step, Step::Registration));
            } else {
                assert!(matches!(a.step, Step::RegistrationHelp));
            }
            assert!(matches!(frame(&mut a, &ctx, vec![]), UserAction::None));
        }
        assert!(a.api_id == "10000" && a.hash == "b".repeat(32));
        assert!(a.show_proxy && a.proxy == "socks5://localhost:1080");
    }
    #[test]
    fn zoom_preserves_qr_renewal_and_escape_keeps_login_open() {
        let ctx = Context::default();
        let mut a = Access::default();
        a.preview("login-qr");
        let key = |key| Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        frame(&mut a, &ctx, vec![]);
        assert!(matches!(
            frame(&mut a, &ctx, vec![key(Key::Space)]),
            UserAction::None
        ));
        assert!(a.qr_large);
        a.challenge(crate::telegram::sample_qr());
        assert!(a.qr_large);
        assert!(matches!(
            frame(&mut a, &ctx, vec![key(Key::Escape)]),
            UserAction::None
        ));
        assert!(!a.qr_large && matches!(a.step, Step::Qr { .. }));
        a.preview("login-qr-zoom");
        assert!(a.qr_large);
        a.challenge(Challenge::QrScanned);
        assert!(!a.qr_large && matches!(a.step, Step::Scanned));
    }
    #[test]
    fn qr_is_default_and_phone_handles_paste() {
        assert!(!Access::default().by_phone);
        assert_eq!(
            normalize_phone("+1 (202) 555-0101").as_deref(),
            Some("+12025550101")
        );
        assert_eq!(
            normalize_phone("+1 202‑555‒0101").as_deref(),
            Some("+12025550101")
        );
        assert!(normalize_phone("+1234").is_none());
        assert!(normalize_phone("+1234xx12345").is_none());
        assert!(normalize_phone("0 1234 12345").is_none());
    }
}
