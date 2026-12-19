use super::{
    icons::*,
    theme::{Theme, *},
    widgets::*,
};
use crate::storage::{MAX_PROFILES, Profile};
use eframe::egui::*;
use std::{
    sync::mpsc,
    time::{Duration, Instant},
};
use zeroize::{Zeroize, Zeroizing};

pub enum ResultAction {
    Nothing,
    Unlock,
    Switch(u8),
}

pub struct Locked {
    pub profile: Profile,
    answer: Zeroizing<String>,
    error: String,
    count: u32,
    delay: Option<Instant>,
    worker: Option<mpsc::Receiver<Result<(), String>>>,
    focus: bool,
    demo: bool,
}
impl Locked {
    pub fn new(profile: Profile, demo: bool) -> Self {
        Self {
            profile,
            answer: Zeroizing::new(String::new()),
            error: String::new(),
            count: 0,
            delay: None,
            worker: None,
            focus: true,
            demo,
        }
    }
    fn submit(&mut self, ctx: &Context) {
        if self.worker.is_some() || self.answer.is_empty() || self.delay.is_some() {
            return;
        }
        let profile = self.profile.clone();
        let ctx = ctx.clone();
        let password = std::mem::take(&mut self.answer);
        let (tx, rx) = mpsc::channel();
        self.error.clear();
        self.worker = Some(rx);
        let _ = std::thread::Builder::new()
            .name("ayu-unlock".into())
            .spawn(move || {
                let outcome = profile.unlock(&password).map_err(|e| e.to_string());
                drop(password);
                let _ = tx.send(outcome);
                ctx.request_repaint();
            });
    }
    pub fn show(&mut self, ui: &mut Ui, t: Theme) -> ResultAction {
        let ctx = ui.ctx().clone();
        let r = ui.max_rect();
        let p = ui.painter().clone();
        p.rect_filled(r, 0, t.panel);
        if let Some(rx) = &self.worker {
            let result = match rx.try_recv() {
                Ok(result) => Some(result),
                Err(mpsc::TryRecvError::Disconnected) => Some(Err("Проверка прервана".into())),
                _ => None,
            };
            if let Some(v) = result {
                self.worker = None;
                self.answer.zeroize();
                match v {
                    Ok(()) => return ResultAction::Unlock,
                    Err(reason) => {
                        self.error = reason;
                        self.count = self.count.saturating_add(1);
                        if self.count >= 3 {
                            self.delay = Some(
                                Instant::now()
                                    + Duration::from_secs(
                                        (1u64 << (self.count - 3).min(5)).min(30),
                                    ),
                            );
                        }
                        self.focus = true;
                    }
                }
            } else {
                ctx.request_repaint_after_secs(0.25);
            }
        }
        if self.delay.is_some_and(|d| Instant::now() >= d) {
            self.delay = None;
            self.focus = true;
        }
        let middle = r.center();
        let center = middle - vec2(0., 128.);
        p.circle_filled(center, 37., t.selected);
        icon(&p, Icon::Lock, center, 34., t.accent);
        text(
            &p,
            middle - vec2(0., 58.),
            Align2::CENTER_CENTER,
            "AyuRust заблокирован",
            bold(24.),
            t.text,
        );
        text(
            &p,
            middle - vec2(0., 24.),
            Align2::CENTER_CENTER,
            format!("Профиль {}  ·  Локальный пароль", self.profile.slot + 1),
            normal(14.),
            t.dim,
        );
        let w = (r.width() - 58.).min(354.);
        let entry = centered(middle + vec2(0., 24.), w, 44.);
        let mut submit = false;
        if self.worker.is_none() && self.delay.is_none() {
            let resp = field(
                ui,
                "unlock-local",
                entry,
                &mut self.answer,
                "Пароль на этом компьютере",
                true,
                t,
            );
            if std::mem::take(&mut self.focus) {
                resp.request_focus();
            }
            submit = resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        } else {
            p.rect_filled(entry, 10, t.surface);
            let s = if let Some(delay) = self.delay {
                ctx.request_repaint_after_secs(0.25);
                format!(
                    "Повторите через {} с",
                    delay.saturating_duration_since(Instant::now()).as_secs() + 1
                )
            } else {
                "Проверяем…".into()
            };
            text(
                &p,
                entry.center(),
                Align2::CENTER_CENTER,
                s,
                normal(14.),
                t.soft,
            );
        }
        if !self.error.is_empty() {
            let g = p.layout(self.error.clone(), normal(13.), t.red, w);
            p.galley(pos2(middle.x - g.size().x * 0.5, middle.y + 53.), g, t.red);
        }
        let action = centered(middle + vec2(0., 111.), w, 44.);
        if button(ui, "unlock", action, "Разблокировать", true, t).clicked() || submit
        {
            if self.demo {
                return ResultAction::Unlock;
            }
            self.submit(&ctx);
        }
        let switch = button(
            ui,
            "other-account",
            centered(middle + vec2(0., 166.), w, 38.),
            "Другой профиль",
            false,
            t,
        );
        let mut result = ResultAction::Nothing;
        if self.worker.is_none() {
            Popup::menu(&switch).show(|ui| {
                ui.set_min_width(200.);
                for slot in 0..MAX_PROFILES {
                    if slot != self.profile.slot
                        && ui.button(format!("Профиль {}", slot + 1)).clicked()
                    {
                        result = ResultAction::Switch(slot);
                        ui.close();
                    }
                }
            });
        }
        result
    }
}
