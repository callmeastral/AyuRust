use super::{
    home::{Desk, Navigation},
    launch::{Options, Perf},
    login::{Access, UserAction},
    theme::{self, Theme},
    widgets::{PanelWheel, brand_icon},
};
use crate::{
    settings::Prefs,
    storage::{MAX_PROFILES, Profile, user_root},
    telegram::{Bridge, Command, Event, Keys, Login},
};
use eframe::egui::{self, ColorImage, TextureHandle};
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

mod preview;
mod sessions;
pub struct AyuApp {
    sessions: sessions::Sessions,
    preview: Option<preview::Preview>,
    #[cfg(windows)]
    last_banner: Option<u8>,
    root: Option<PathBuf>,
    prefs: Prefs,
    last_save: Prefs,
    writer: Option<crate::storage::Writer<Prefs>>,
    dirty: Option<Instant>,
    theme: Theme,
    logo: TextureHandle,
    perf: Perf,
    panel_wheel: PanelWheel,
    access: Access,
    active_profile: Option<Profile>,
    locked: Option<super::lock::Locked>,
    last_input: Instant,
    bridge: Option<Bridge>,
    cancelling: Option<Bridge>,
    desk: Option<Box<Desk>>,
    closed: bool,
    #[cfg(windows)]
    tray: Option<super::tray::Tray>,
    in_tray: bool,
    quitting: bool,
}
impl AyuApp {
    pub fn new(cc: &eframe::CreationContext<'_>, options: Options) -> Self {
        let ctx = &cc.egui_ctx;
        theme::install_fonts(ctx);
        let root = if options.isolated {
            None
        } else {
            user_root().ok()
        };
        let mut prefs = root
            .as_ref()
            .and_then(|r| Prefs::load(r).ok())
            .unwrap_or_default();
        if let Some(dir) = root.as_deref() {
            super::emoji::initial(ctx, dir, prefs.system_emoji);
        } else if options.demo_emoji
            && let Ok(dir) = user_root()
        {
            super::emoji::attach(ctx, &dir);
        }
        if options.light {
            prefs.dark = false;
            prefs.follow_system = false;
        } else if prefs.follow_system
            && let Some(mode) = ctx.system_theme()
        {
            prefs.dark = mode == egui::Theme::Dark;
        }
        if options.no_smooth {
            prefs.smooth = false;
        }
        let theme = Theme::new(&prefs);
        theme.apply(ctx);
        let logo = brand_icon(192);
        let logo = ctx.load_texture(
            "AyuRust",
            ColorImage::from_rgba_unmultiplied([192, 192], &logo.rgba),
            egui::TextureOptions::LINEAR,
        );
        let demo = options.demo;
        let mut app = Self {
            sessions: Default::default(),
            preview: None,
            panel_wheel: PanelWheel::default(),
            #[cfg(windows)]
            last_banner: None,
            root,
            prefs: prefs.clone(),
            last_save: prefs,
            writer: None,
            theme,
            dirty: None,
            logo,
            perf: Perf::new(options, cc),
            active_profile: None,
            locked: None,
            last_input: Instant::now(),
            access: Access::default(),
            bridge: None,
            cancelling: None,
            desk: None,
            closed: false,
            #[cfg(windows)]
            tray: None,
            in_tray: false,
            quitting: false,
        };
        if demo {
            app.launch_demo();
            if app.perf.opts.scene == "lock"
                && let Ok(p) = Profile::at(std::path::Path::new("."), 0)
            {
                app.locked = Some(super::lock::Locked::new(p, true));
            }
        } else if app.perf.opts.isolated && app.perf.opts.capture.is_some() {
            if let Some(scale) = app
                .perf
                .opts
                .scene
                .strip_prefix("login-qr-")
                .map(|s| s.strip_prefix("zoom-").unwrap_or(s))
                .and_then(|s| s.parse::<u16>().ok())
                .filter(|v| matches!(v, 125 | 150 | 175 | 200))
            {
                ctx.set_zoom_factor(f32::from(scale) * 0.01);
            }
            app.access.preview(&app.perf.opts.scene);
        } else {
            app.load_profile(ctx, true);
        }
        app
    }

    fn profile(&self) -> Option<Profile> {
        self.active_profile
            .clone()
            .filter(|p| p.slot == self.prefs.profile)
    }

    fn load_profile(&mut self, ctx: &egui::Context, resume: bool) {
        // Cancel the old login and detach its mailbox before changing slots.
        self.locked = None;
        self.bridge = None;
        self.access = Access::default();
        if resume && self.restore_open(ctx) {
            return;
        }
        let Some(root) = &self.root else {
            return;
        };
        for slot in 0..MAX_PROFILES {
            if let Ok(p) = Profile::at(root, slot) {
                self.access.slots[slot as usize] = p.has_session();
            }
        }
        self.sessions.slots = self.access.slots;
        if self.profile().is_none() {
            self.active_profile = Profile::at(root, self.prefs.profile).ok();
        }
        let Some(profile) = self.profile() else {
            return;
        };
        if profile.protected() && !profile.unlocked() {
            self.locked = Some(super::lock::Locked::new(profile, false));
            return;
        }
        let stored = Keys::load_for(&profile);
        match stored {
            Ok(Some(keys)) => {
                self.access.set_keys(&keys);
                if resume && !self.perf.opts.isolated {
                    let how = if profile.has_session() {
                        Login::Resume
                    } else {
                        Login::Qr
                    };
                    self.start(ctx, keys, how);
                }
            }
            Ok(None) => self.access.first_run(),
            Err(_) => {
                self.access.error =
                    "Windows не смогла прочитать данные приложения. Выберите другой профиль".into()
            }
        }
    }
    fn start(&mut self, ctx: &egui::Context, keys: Keys, login: Login) {
        let Some(profile) = self.profile() else {
            self.access
                .reset("Для входа запустите AyuRust без параметров деморежима".into());
            return;
        };
        self.access.connect();
        match Bridge::start(ctx, profile, keys, login, self.cancelling.take()) {
            Ok(bridge) => self.bridge = Some(bridge),
            Err(err) => self.access.reset(err.to_string()),
        }
    }

    fn launch_demo(&mut self) {
        self.sessions.clear_samples();
        if self.perf.active() && self.perf.opts.scene == "profiles-switch" {
            self.sessions.fill_samples(&self.perf.opts);
            self.desk = Some(Box::new(Desk::sample_benchmark(0, &self.perf.opts)));
            self.perf.fixture_ready();
        } else {
            self.desk = Some(Box::new(Desk::demo(&self.perf.opts)));
        }
    }

    fn connection_closed(&mut self, ctx: &egui::Context, error: String) {
        self.bridge = None;
        // While signing in, keep the user's input in this slot only. A retry
        // should never require typing the connection settings a second time.
        if self.desk.is_none()
            && self.locked.is_none()
            && let Some(profile) = self.profile()
        {
            self.access.slots[profile.slot as usize] = profile.has_session();
            self.access.reset(error);
            return;
        }
        if let Some(d) = &mut self.desk {
            d.finish_storage();
        }
        self.desk = None;
        if self.locked.is_some() {
            self.active_profile = None;
        }
        self.load_profile(ctx, false);
        self.access.reset(error);
    }

    fn cancel_login(&mut self) {
        if let Some(mut old) = self.bridge.take() {
            if !self.access.awaiting_phone_code() || !old.send(Command::CancelCode) {
                old.cancel();
            }
            // No further messages from the old mailbox reach the login UI.
            self.cancelling = Some(old);
        }
        self.access.reset(String::new());
    }
    fn poll(&mut self, ctx: &egui::Context) {
        if self.cancelling.as_ref().is_some_and(Bridge::ended) {
            self.cancelling = None;
        }
        for n in 0..96 {
            let Some(event) = self.bridge.as_ref().and_then(Bridge::recv) else {
                if self.bridge.as_ref().is_some_and(Bridge::ended) {
                    self.connection_closed(
                        ctx,
                        "Сетевое соединение закрыто. Попробуйте снова".into(),
                    );
                }
                break;
            };
            match event {
                Event::Challenge(c) => self.access.challenge(c),
                Event::Ready {
                    me,
                    name,
                    local,
                    slot,
                } => {
                    if let Some(p) = self.profile().filter(|p| p.slot == slot) {
                        self.access = Access::default();
                        self.sessions.slots[slot as usize] = true;
                        self.desk = Some(Box::new(Desk::connected(me, name, p, local)));
                    }
                }
                Event::SignedOut => {
                    self.bridge = None;
                    self.desk = None;
                    self.active_profile = None;
                    self.load_profile(ctx, false);
                    return;
                }
                Event::LoginDelayed(at) => {
                    self.connection_closed(ctx, String::new());
                    self.access.challenge(crate::telegram::Challenge::Wait(at));
                    return;
                }
                Event::Failed(s) => {
                    self.connection_closed(ctx, s);
                    return;
                }
                other => {
                    if let Some(d) = &mut self.desk {
                        d.event(other, ctx, &self.prefs);
                    }
                }
            }
            if n == 95 {
                ctx.request_repaint();
            }
        }
    }

    fn save(&mut self) {
        self.dirty = None;
        if self.preview.is_some() || self.prefs == self.last_save {
            return;
        }
        if let Some(root) = &self.root {
            if self.writer.is_none() {
                let path = root.clone();
                self.writer =
                    crate::storage::Writer::start("ayu-prefs", move |p: Prefs| p.save(&path)).ok();
            }
            if !self
                .writer
                .as_ref()
                .is_some_and(|w| w.post(self.prefs.clone()))
            {
                if let Some(d) = &mut self.desk {
                    d.notify("Не удалось сохранить настройки");
                }
                return;
            }
        }
        self.last_save = self.prefs.clone();
    }

    fn home_action(&mut self, action: Navigation, ctx: &egui::Context) {
        match action {
            Navigation::Stay => (),
            Navigation::Lock => self.lock_now(ctx),
            Navigation::Switch(slot) => self.switch_to(ctx, slot),
            Navigation::Login => self.end_preview(ctx),
            Navigation::Logout => {
                if let Some(d) = &mut self.desk {
                    d.finish_storage();
                }
                if !self
                    .bridge
                    .as_ref()
                    .is_some_and(|b| b.send(Command::Logout))
                    && let Some(d) = &mut self.desk
                {
                    d.event(
                        Event::SignedOutFailed("Сеть занята. Выход не выполнен".into()),
                        ctx,
                        &self.prefs,
                    );
                }
            }
        }
    }
}
impl eframe::App for AyuApp {
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        self.panel_wheel.before_input(ctx, raw);
    }
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.panel_wheel.after_input(ctx);
        #[cfg(windows)]
        self.tray_tick(ctx, _frame);
        if self.quitting {
            return;
        }
        self.background_accounts(ctx);
        let hidden = self.in_tray || ctx.input(|i| i.viewport().visible() == Some(false));
        if hidden {
            self.poll(ctx);
            let limit = Duration::from_secs(u64::from(self.prefs.auto_lock_minutes) * 60);
            if self.locked.is_none()
                && !limit.is_zero()
                && self.active_profile.as_ref().is_some_and(Profile::unlocked)
                && self.desk.is_some()
            {
                let remaining = limit.saturating_sub(self.last_input.elapsed());
                if remaining.is_zero() {
                    self.lock_now(ctx);
                } else {
                    ctx.request_repaint_after(remaining);
                }
            }
            if let Some(d) = &mut self.desk {
                if self.locked.is_some() {
                    d.locked_tick(ctx);
                } else {
                    self.sessions.update_book(d);
                    if self.in_tray {
                        d.close_cinema();
                    }
                    d.background(ctx, &self.prefs, self.bridge.as_ref());
                }
            } else if self.in_tray {
                self.restore(ctx);
            }
            if self.preview.is_none() && self.prefs != self.last_save {
                self.save();
            }
            #[cfg(windows)]
            self.update_tip(ctx);
        }
    }
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        if self.quitting || self.in_tray && self.locked.is_none() {
            ui.painter()
                .rect_filled(ui.max_rect(), 0, Theme::new(&self.prefs).panel);
            return;
        }
        let now = self.perf.begin(ui.ctx());
        self.panel_wheel.begin(ui.ctx(), self.prefs.motion());
        let ctx = ui.ctx().clone();
        if self.perf.active()
            && self.perf.opts.scene == "profiles-switch"
            && self.perf.opts.isolated
        {
            let desired = ((self.perf.elapsed() * 30.) as usize % MAX_PROFILES as usize) as u8;
            if self
                .desk
                .as_ref()
                .is_some_and(|d| d.offline() && d.accounts.slot != desired)
            {
                self.switch_to(&ctx, desired);
                self.perf.switched = true;
            }
        }
        self.check_lock(&ctx);
        self.poll(&ctx);
        if self.prefs.follow_system
            && let Some(mode) = ctx.system_theme()
        {
            self.prefs.dark = mode == egui::Theme::Dark;
        }
        let t = Theme::new(&self.prefs);
        if self.theme != t {
            t.apply(&ctx);
            self.theme = t;
        }
        if let Some(lock) = &mut self.locked {
            if let Some(d) = &mut self.desk {
                d.locked_tick(&ctx);
            }
            use super::lock::ResultAction;
            match lock.show(ui, t) {
                ResultAction::Nothing => (),
                ResultAction::Switch(slot) => self.home_action(Navigation::Switch(slot), &ctx),
                ResultAction::Unlock => {
                    self.locked = None;
                    self.last_input = Instant::now();
                    if let Some(d) = &mut self.desk {
                        d.unlock_window();
                    } else {
                        self.load_profile(&ctx, true);
                    }
                    ctx.request_repaint();
                }
            }
        } else if let Some(d) = &mut self.desk {
            self.sessions.update_book(d);
            #[cfg(windows)]
            d.room_host(_frame);
            let action = d.show(
                ui,
                &mut self.prefs,
                t,
                &self.logo,
                &self.perf,
                self.bridge.as_ref(),
            );
            self.home_action(action, &ctx);
        } else {
            let action = self.access.show(
                ui,
                t,
                &self.logo,
                &mut self.prefs.profile,
                &mut self.prefs.dark,
            );
            if t.dark != self.prefs.dark {
                self.prefs.follow_system = false;
            }
            match action {
                UserAction::None => (),
                UserAction::Connect(keys, how) => self.start(&ctx, keys, how),
                UserAction::Submit(answer) => {
                    if !self.bridge.as_ref().is_some_and(|b| b.send(answer)) {
                        self.connection_closed(
                            &ctx,
                            "Нет соединения. Запустите вход заново".into(),
                        );
                    }
                }
                UserAction::Demo => self.begin_preview(&ctx),
                UserAction::Cancel => self.cancel_login(),
                UserAction::Switch(slot) => {
                    self.cancel_login();
                    self.switch_to(&ctx, slot);
                }
            }
        }
        if self
            .writer
            .as_ref()
            .is_some_and(crate::storage::Writer::failed)
            && let Some(d) = &mut self.desk
        {
            d.notify("Не удалось сохранить настройки");
        }
        if self.preview.is_none() && self.prefs != self.last_save {
            let timer = self.dirty.get_or_insert_with(Instant::now);
            if timer.elapsed() >= Duration::from_millis(500) {
                self.save();
            } else {
                ctx.request_repaint_after(Duration::from_millis(510));
            }
        }
        #[cfg(windows)]
        self.update_tip(&ctx);
        self.panel_wheel.finish(&ctx);
        self.perf.finish(&ctx, now, _frame);
    }
    fn on_exit(&mut self) {
        if self.closed {
            return;
        }
        self.closed = true;
        #[cfg(windows)]
        {
            self.tray = None;
        }
        self.restore_preview_settings(None);
        self.save();
        self.writer = None;
        if let Some(d) = &mut self.desk {
            d.finish_storage();
        }
        self.sessions.shutdown();
        if let Some(b) = &mut self.cancelling {
            b.shutdown();
        }
        if let Some(b) = &mut self.bridge {
            b.shutdown();
        }
    }
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        Theme::new(&self.prefs).panel.to_normalized_gamma_f32()
    }
}

impl AyuApp {
    fn lock_now(&mut self, ctx: &egui::Context) {
        let Some(profile) = self.profile().filter(Profile::unlocked) else {
            return;
        };
        if let Some(d) = &mut self.desk {
            if d.adjusting_passcode() {
                return;
            }
            d.hide_for_lock(ctx, self.bridge.as_ref(), &self.prefs);
        }
        self.locked = Some(super::lock::Locked::new(profile, false));
        ctx.request_repaint();
    }
    fn check_lock(&mut self, ctx: &egui::Context) {
        if self.locked.is_some() {
            return;
        }
        if self.desk.as_ref().is_none_or(|d| d.adjusting_passcode())
            || self.active_profile.as_ref().is_none_or(|p| !p.unlocked())
        {
            self.last_input = Instant::now();
            return;
        }
        let now = Instant::now();
        let limit = Duration::from_secs(u64::from(self.prefs.auto_lock_minutes) * 60);
        let shortcut =
            crate::settings::shortcuts::fixed(ctx, egui::Modifiers::COMMAND, egui::Key::L);
        if shortcut || !limit.is_zero() && now.duration_since(self.last_input) >= limit {
            self.lock_now(ctx);
            return;
        }
        let active = ctx.input(|i| {
            i.focused
                && i.events.iter().any(|v| {
                    matches!(
                        v,
                        egui::Event::Key { .. }
                            | egui::Event::PointerButton { .. }
                            | egui::Event::PointerMoved(_)
                            | egui::Event::MouseWheel { .. }
                            | egui::Event::Text(_)
                            | egui::Event::Paste(_)
                            | egui::Event::PasteImage(_)
                            | egui::Event::Touch { .. }
                    )
                })
        });
        if active {
            self.last_input = now;
        }
        if !limit.is_zero() {
            ctx.request_repaint_after(limit.saturating_sub(now.duration_since(self.last_input)));
        }
    }
}

impl AyuApp {
    fn restore(&mut self, ctx: &egui::Context) {
        use egui::ViewportCommand as Cmd;
        self.in_tray = false;
        ctx.send_viewport_cmd(Cmd::Visible(true));
        ctx.send_viewport_cmd(Cmd::Minimized(false));
        ctx.send_viewport_cmd(Cmd::Focus);
        ctx.request_repaint();
    }
    #[cfg(windows)]
    fn tray_tick(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        use super::tray::{Action, Tray};
        use egui::ViewportCommand as Cmd;
        if self.quitting {
            return;
        }
        let wanted = self.prefs.tray
            && self.desk.is_some()
            && !self.perf.active()
            && self.perf.opts.capture.is_none();
        if !wanted {
            if self.in_tray {
                self.restore(ctx);
            }
            self.tray = None;
            return;
        }
        if self.tray.is_none() {
            self.tray = Tray::create(frame, ctx);
        }
        let action = self.tray.as_ref().and_then(Tray::take);
        if self.tray.as_ref().is_none_or(|t| !t.ready()) || action == Some(Action::Lost) {
            self.tray = None;
            self.prefs.tray = false;
            if self.in_tray {
                self.restore(ctx);
            }
            if let Some(d) = &mut self.desk {
                d.notify("Windows не показала значок в трее");
            }
            return;
        }
        if let Some(action) = action {
            match action {
                Action::Open => self.restore(ctx),
                Action::OpenAlert => {
                    self.restore(ctx);
                    if let Some(slot) = self.last_banner.take()
                        && self.locked.is_none()
                        && !self.prefs.streamer
                        && let Some(d) = &mut self.desk
                        && !d.offline()
                    {
                        d.alert_accounts(slot);
                    }
                }
                Action::Streamer if self.locked.is_none() => {
                    self.prefs.streamer = !self.prefs.streamer
                }
                Action::Dark if self.locked.is_none() => self.prefs.flip_dark(),
                Action::Lock if self.locked.is_none() => self.lock_now(ctx),
                Action::Exit => {
                    self.quitting = true;
                    ctx.send_viewport_cmd(Cmd::Close);
                    return;
                }
                _ => (),
            }
        }
        if self.prefs.close_to_tray && ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(Cmd::CancelClose);
            if self.desk.as_ref().is_some_and(|d| d.adjusting_passcode()) {
                if let Some(d) = &mut self.desk {
                    d.notify("Дождитесь завершения изменения пароля");
                }
                return;
            }
            if self.locked.is_none() {
                self.lock_now(ctx);
            }
            self.in_tray = true;
            ctx.send_viewport_cmd(Cmd::Visible(false));
        }
    }
    #[cfg(windows)]
    fn update_tip(&mut self, ctx: &egui::Context) {
        if let (Some(tray), Some(d)) = (&self.tray, &mut self.desk) {
            let locked = self.locked.is_some();
            let can_lock = !locked
                && !d.adjusting_passcode()
                && self.active_profile.as_ref().is_some_and(Profile::unlocked);
            tray.update(super::tray::State {
                dark: self.prefs.dark,
                streamer: self.prefs.streamer,
                show_streamer: self.prefs.buttons.tray_streamer,
                can_lock,
                locked,
                badge: if self.prefs.unread_badge
                    && self.prefs.counters
                    && !locked
                    && !self.prefs.streamer
                {
                    d.unread().saturating_add(if d.offline() {
                        0
                    } else {
                        d.accounts.other_unread()
                    })
                } else {
                    0
                },
            });
            if let Some(summary) = d.take_voice_alert(ctx, &self.prefs, locked) {
                self.last_banner = None;
                tray.show_banner("Входящий звонок", &summary, true);
            } else if let Some(banner) = d.take_alert(ctx, &self.prefs, locked) {
                self.last_banner = Some(d.accounts.slot);
                tray.show_banner(&banner.title, &banner.summary, banner.sound);
            } else if !locked
                && !self.prefs.streamer
                && !d.offline()
                && let Some((slot, title, summary, sound)) = self.sessions.alert(ctx, &self.prefs)
            {
                self.last_banner = Some(slot);
                tray.show_banner(&title, &summary, sound);
            }
        }
    }
}

#[cfg(all(windows, test))]
mod tests {
    use super::*;
    use crate::ui::tray::{Action, Tray};
    use eframe::{
        App,
        egui::{Context, RawInput, ViewportCommand as Cmd, ViewportEvent, ViewportId},
    };
    use std::ptr;
    use windows_sys::Win32::{Foundation::HWND, UI::WindowsAndMessaging::*};
    struct Hidden(HWND);
    impl Drop for Hidden {
        fn drop(&mut self) {
            unsafe {
                DestroyWindow(self.0);
            }
        }
    }

    fn logic(app: &mut AyuApp, ctx: &Context, close: bool) -> Vec<Cmd> {
        let mut input = RawInput::default();
        let viewport = input.viewports.entry(ViewportId::ROOT).or_default();
        viewport.minimized = Some(true);
        if close {
            viewport.events.push(ViewportEvent::Close);
        }
        let output = ctx.run_logic(&input, |ctx| {
            app.logic(ctx, &mut eframe::Frame::_new_kittest())
        });
        output
            .viewport_commands
            .get(&ViewportId::ROOT)
            .cloned()
            .unwrap_or_default()
    }
    #[test]
    fn app_closes_by_default_and_hides_only_when_tray_is_ready() {
        let ctx = Context::default();
        let cc = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = AyuApp::new(
            &cc,
            Options {
                demo: true,
                isolated: true,
                ..Default::default()
            },
        );
        assert!(!logic(&mut app, &ctx, true).contains(&Cmd::CancelClose));
        let class = "STATIC\0".encode_utf16().collect::<Vec<_>>();
        let win = Hidden(unsafe {
            CreateWindowExW(
                0,
                class.as_ptr(),
                class.as_ptr(),
                WS_POPUP,
                0,
                0,
                10,
                10,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null(),
            )
        });
        assert!(!win.0.is_null());
        app.prefs.tray = true;
        app.tray = Tray::install(win.0, &ctx);
        assert!(!logic(&mut app, &ctx, true).contains(&Cmd::CancelClose));
        app.prefs.close_to_tray = true;
        let commands = logic(&mut app, &ctx, true);
        assert!(commands.contains(&Cmd::CancelClose) && commands.contains(&Cmd::Visible(false)));
        assert!(app.in_tray);
        app.tray.as_ref().unwrap().trigger(Action::Open);
        let commands = logic(&mut app, &ctx, false);
        assert!(commands.contains(&Cmd::Visible(true)) && commands.contains(&Cmd::Focus));
        assert!(!app.in_tray);
        let dark = app.prefs.dark;
        app.tray.as_ref().unwrap().trigger(Action::Dark);
        logic(&mut app, &ctx, false);
        assert_ne!(app.prefs.dark, dark);
        logic(&mut app, &ctx, true);
        assert!(app.in_tray);
        app.tray.as_ref().unwrap().trigger(Action::Exit);
        assert!(logic(&mut app, &ctx, false).contains(&Cmd::Close));
        assert!(!logic(&mut app, &ctx, true).contains(&Cmd::CancelClose));
        assert_eq!(unsafe { IsWindowVisible(win.0) }, 0);
        app.on_exit();
    }
}

#[cfg(test)]
mod login_tests {
    use super::*;

    #[test]
    fn network_failure_keeps_setup_in_memory_and_switch_drops_it() {
        let ctx = egui::Context::default();
        let cc = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = AyuApp::new(
            &cc,
            Options {
                isolated: true,
                ..Default::default()
            },
        );
        let root =
            std::env::temp_dir().join(format!("ayurust-login-test-{}", rand::random::<u64>()));
        app.root = Some(root.clone());
        app.load_profile(&ctx, false);
        app.access
            .set_keys(&Keys::parse("98765", &"f".repeat(32), "").unwrap());
        app.access.preview("login-code");
        app.connection_closed(&ctx, "Нет сети".into());
        assert_eq!(app.access.api_id, "98765");
        assert_eq!(app.access.hash.len(), 32);
        assert_eq!(app.access.error, "Нет сети");
        assert!(app.bridge.is_none());
        app.home_action(Navigation::Switch(1), &ctx);
        assert!(app.access.api_id.is_empty() && app.access.hash.is_empty());
        assert!(!root.exists());
        app.root = None;
    }
}
