//! The active profile exclusively owns its UI and transport. Move them
//! together on a switch. Never open an extra Telegram session on startup.
use super::*;
use crate::ui::home::profiles::{COUNT, Card};

struct Background {
    profile: Profile,
    bridge: Bridge,
    desk: Box<Desk>,
    card: Card,
    tick: Instant,
}

#[derive(Default)]
pub(super) struct Sessions {
    open: [Option<Background>; COUNT],
    pub slots: [bool; COUNT],
    samples: [Option<Box<Desk>>; COUNT],
    cursor: usize,
}

impl Background {
    fn poll(&mut self, ctx: &egui::Context, prefs: &Prefs, alerts: bool, now: Instant) -> bool {
        self.desk.allow_background_alerts(alerts);
        let mut busy = false;
        for n in 0..12 {
            let Some(event) = self.bridge.recv() else {
                if self.bridge.ended() {
                    return false;
                }
                break;
            };
            match event {
                Event::SignedOut
                | Event::Failed(_)
                | Event::LoginDelayed(_)
                | Event::Ready { .. }
                | Event::Challenge(_) => return false,
                event => self.desk.event(event, ctx, prefs),
            }
            busy = true;
            if n == 11 || now.elapsed() >= Duration::from_micros(450) {
                ctx.request_repaint();
                break;
            }
        }
        if busy || now >= self.tick {
            self.desk.background(ctx, prefs, Some(&self.bridge));
            self.desk.refresh_account_card(&mut self.card);
            if now >= self.tick {
                self.tick = now + Duration::from_secs(1);
            }
        }
        ctx.request_repaint_after(self.tick.saturating_duration_since(Instant::now()));
        true
    }
}

impl Sessions {
    pub fn fill_samples(&mut self, options: &Options) {
        for (i, sample) in self.samples.iter_mut().enumerate().skip(1) {
            *sample = Some(Box::new(Desk::sample_benchmark(i as u8, options)));
        }
    }
    pub fn clear_samples(&mut self) {
        self.samples = Default::default();
    }
    pub fn update_book(&self, d: &mut Desk) {
        if !d.offline() {
            d.update_accounts(
                self.slots,
                std::array::from_fn(|i| self.open[i].as_ref().map(|b| b.card.clone())),
            );
        }
    }
    pub fn shutdown(&mut self) {
        for b in self.open.iter_mut().flatten() {
            b.bridge.cancel();
        }
        for b in self.open.iter_mut().filter_map(Option::take) {
            stop(b);
        }
    }
    #[cfg(windows)]
    pub fn alert(
        &mut self,
        ctx: &egui::Context,
        prefs: &Prefs,
    ) -> Option<(u8, String, String, bool)> {
        for b in self.open.iter_mut().flatten() {
            if b.desk.accounts.alerts
                && let Some(m) = b.desk.take_alert(ctx, prefs, false)
            {
                let title = if m.title == "AyuRust" {
                    format!("Профиль {}", b.profile.slot + 1)
                } else {
                    format!("Профиль {} · {}", b.profile.slot + 1, m.title)
                };
                return Some((b.profile.slot, title, m.summary, m.sound));
            }
        }
        None
    }
}

fn stop(mut b: Background) {
    b.desk.finish_storage();
    b.bridge.shutdown();
}

pub(super) fn clear_editor(ctx: &egui::Context) {
    egui::Popup::close_all(ctx);
    ctx.memory_mut(|m| {
        if let Some(f) = m.focused() {
            m.surrender_focus(f);
        }
    });
    ctx.data_mut(|d| d.remove_by_type::<egui::text_edit::TextEditState>());
}

impl AyuApp {
    pub(super) fn background_accounts(&mut self, ctx: &egui::Context) {
        if self.sessions.open.iter().all(Option::is_none) {
            return;
        }
        let prefs = self.preview.as_ref().map_or(&self.prefs, |p| &p.original);
        let alerts = self.locked.is_none()
            && !prefs.streamer
            && self.desk.as_ref().is_some_and(|d| !d.offline());
        let now = Instant::now();
        for _ in 0..COUNT {
            let i = self.sessions.cursor;
            self.sessions.cursor = (i + 1) % COUNT;
            let Some(b) = self.sessions.open[i].as_mut() else {
                continue;
            };
            if !b.poll(ctx, prefs, alerts, now) {
                let Some(mut b) = self.sessions.open[i].take() else {
                    continue;
                };
                b.desk.finish_storage();
                self.sessions.slots[i] = b.profile.has_session();
                if alerts && let Some(d) = &mut self.desk {
                    d.notify(format!(
                        "Профиль {} отключён. Откройте его, чтобы восстановить связь",
                        i + 1
                    ));
                }
            }
            if now.elapsed() >= Duration::from_micros(450) {
                ctx.request_repaint();
                break;
            }
        }
    }
    pub(super) fn restore_open(&mut self, ctx: &egui::Context) -> bool {
        let i = self.prefs.profile as usize;
        let Some(mut b) = self.sessions.open.get_mut(i).and_then(Option::take) else {
            return false;
        };
        if b.profile.slot as usize != i
            || b.profile.protected()
            || b.bridge.ended()
            || !b.profile.has_session()
        {
            b.desk.finish_storage();
            b.bridge.cancel();
            self.cancelling = Some(b.bridge);
            return false;
        }
        b.desk.resume_account();
        self.sessions.update_book(&mut b.desk);
        self.active_profile = Some(b.profile);
        self.bridge = Some(b.bridge);
        self.desk = Some(b.desk);
        self.last_input = Instant::now();
        clear_editor(ctx);
        crate::ui::launch::request_animation(ctx);
        true
    }
    fn switch_sample(&mut self, ctx: &egui::Context, slot: u8) {
        let Some(mut current) = self.desk.take() else {
            return;
        };
        let id = current.accounts.slot;
        let mut cards = current.accounts.cards.clone();
        cards[id as usize] = Some(current.account_card());
        current.park(ctx, None, &self.prefs);
        self.sessions.samples[id as usize] = Some(current);
        let mut d = self.sessions.samples[slot as usize]
            .take()
            .unwrap_or_else(|| Box::new(Desk::sample_account(slot)));
        d.accounts.cards = cards;
        d.resume_account();
        self.desk = Some(d);
        clear_editor(ctx);
        crate::ui::launch::request_animation(ctx);
    }
    pub(super) fn switch_to(&mut self, ctx: &egui::Context, slot: u8) {
        if slot >= MAX_PROFILES {
            return;
        }
        if let Some(d) = &mut self.desk {
            if !d.can_switch() || d.accounts.slot == slot {
                return;
            }
            if d.offline() {
                self.switch_sample(ctx, slot);
                return;
            }
        }
        let before = self.profile();
        let mut pipe = self.bridge.take();
        if let Some(mut d) = self.desk.take() {
            if self.locked.is_none()
                && d.keep_open()
                && pipe.is_some()
                && let Some(p) = before
                && let Some(bridge) = pipe.take()
            {
                let i = p.slot as usize;
                d.park(ctx, Some(&bridge), &self.prefs);
                let card = d.account_card();
                debug_assert!(self.sessions.open[i].is_none());
                self.sessions.open[i] = Some(Background {
                    profile: p,
                    desk: d,
                    bridge,
                    card,
                    tick: Instant::now(),
                });
            } else {
                d.finish_storage();
            }
        }
        if let Some(mut old) = pipe {
            old.cancel();
            self.cancelling = Some(old);
        }
        clear_editor(ctx);
        self.active_profile = None;
        self.locked = None;
        self.prefs.profile = slot;
        self.last_input = Instant::now();
        self.load_profile(ctx, true);
        crate::ui::launch::request_animation(ctx);
    }
}

#[cfg(test)]
mod tests;
