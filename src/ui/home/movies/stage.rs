//! The native player owns the existing Movie while undocked. Its deferred
//! viewport can animate without redrawing the chat for each video frame.
//! Only Desk owns a strong reference. A stale callback cannot keep decoding.
use super::*;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicU64, Ordering},
};

mod screen;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Mode {
    Mini,
    Full,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Action {
    Close,
    Return,
}
struct Window {
    player: Option<Movie>,
    mode: Mode,
    return_to_mini: bool,
    round: bool,
    action: Option<Action>,
    awake: Instant,
    draws: u64,
    last: Option<resume::Sample>,
}
pub(in crate::ui::home) struct Cinema {
    source: (ChatId, MsgId),
    document: i64,
    id: ViewportId,
    size: Vec2,
    position: Option<Pos2>,
    window: Arc<Mutex<Window>>,
    wake: Context,
}
fn size(dim: Vec2) -> Vec2 {
    let aspect = (dim.x / dim.y.max(1.)).clamp(0.55, 2.4);
    let width = (400. * aspect.sqrt()).clamp(312., 530.);
    vec2(width, (width / aspect).clamp(212., 514.))
}
impl Drop for Cinema {
    fn drop(&mut self) {
        // Also cover lock/tray transitions when the main window is hidden.
        if !self.wake.embed_viewports() {
            self.wake
                .send_viewport_cmd_to(self.id, ViewportCommand::Visible(false));
            self.wake.request_repaint_of(ViewportId::ROOT);
        }
    }
}

impl Cinema {
    fn new(ctx: &Context, m: Movie, mode: Mode, round: bool) -> Self {
        static IDS: AtomicU64 = AtomicU64::new(1);
        let id = ViewportId::from_hash_of(("player", IDS.fetch_add(1, Ordering::Relaxed)));
        let size = size(
            m.texture
                .as_ref()
                .map_or(vec2(16., 9.), |v| v.resolution_vec2()),
        );
        let position = ctx
            .input(|i| i.viewport().inner_rect)
            .filter(|r| r.is_finite())
            .map(|r| {
                let left = (r.right() - size.x - 20.).max(r.left());
                let top = (r.bottom() - size.y - 22.).max(r.top());
                pos2(left, top)
            });
        let source = m.source;
        let document = m.document;
        let window = Window {
            player: Some(m),
            mode,
            round,
            action: None,
            awake: Instant::now(),
            draws: 0,
            last: None,
            return_to_mini: mode == Mode::Mini,
        };
        Self {
            source,
            document,
            id,
            size,
            position,
            window: Arc::new(Mutex::new(window)),
            wake: ctx.clone(),
        }
    }
    fn lock(&self) -> std::sync::MutexGuard<'_, Window> {
        self.window.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub(in crate::ui::home) fn sample(&self) -> Option<resume::Sample> {
        let w = self.lock();
        w.player.as_ref().and_then(Movie::sample).or(w.last)
    }
    fn show(&self, ctx: &Context, t: Theme, capturing: bool) {
        let full = self.lock().mode == Mode::Full;
        let mut builder = ViewportBuilder::default()
            .with_title("AyuRust · Видео")
            .with_inner_size(self.size)
            .with_min_inner_size([296., 188.])
            .with_decorations(false)
            .with_fullscreen(full)
            .with_resizable(true)
            .with_active(!capturing)
            .with_taskbar(false)
            .with_window_level(if full {
                WindowLevel::Normal
            } else {
                WindowLevel::AlwaysOnTop
            });
        if let Some(pos) = self.position {
            builder = builder.with_position(pos)
        }
        let window = Arc::downgrade(&self.window);
        ctx.show_viewport_deferred(self.id, builder, move |ui, class| {
            let native = class == ViewportClass::Deferred;
            let Some(w) = window.upgrade() else {
                ui.painter().rect_filled(ui.max_rect(), 0, Color32::BLACK);
                if native {
                    ui.ctx().send_viewport_cmd(ViewportCommand::Visible(false));
                }
                return;
            };
            let mut w = w.lock().unwrap_or_else(|e| e.into_inner());
            if native && ui.input(|i| i.viewport().close_requested()) {
                w.action = Some(Action::Close);
            }
            if w.action.is_none() {
                w.draws += 1;
                w.show(ui, t, native);
            }
            if w.action.is_some() {
                if w.action == Some(Action::Close) {
                    w.last = w.player.as_ref().and_then(Movie::sample);
                    w.player = None;
                    if native {
                        ui.ctx().send_viewport_cmd(ViewportCommand::Visible(false));
                    }
                }
                ui.ctx().request_repaint_of(ViewportId::ROOT);
            }
        });
    }
}

impl Desk {
    pub(super) fn undock(&mut self, ctx: &Context, mode: Mode, round: bool) {
        if let Some(player) = self.movie.take() {
            self.cinema = Some(Cinema::new(ctx, player, mode, round));
            self.sheet = Sheet::None;
            ctx.request_repaint();
        }
    }
    pub(super) fn restore_movie(&mut self, chat: ChatId, id: MsgId) -> bool {
        let Some(c) = self.cinema.as_ref().filter(|c| c.source == (chat, id)) else {
            return false;
        };
        let player = c.lock().player.take();
        self.close_cinema();
        if let Some(player) = player {
            self.movie = Some(player);
            self.sheet = Sheet::Movie(chat, id);
            true
        } else {
            false
        }
    }
    pub(in crate::ui::home) fn movie_edited(&mut self, msg: &Message, ctx: &Context) {
        let source = (msg.chat, msg.id);
        if let Some(m) = self.movie.as_mut().filter(|m| m.source == source) {
            m.chapters = timecodes::chapters(msg);
        }
        if let Some(c) = self.cinema.as_ref().filter(|c| c.source == source) {
            if let Some(m) = &mut c.lock().player {
                m.chapters = timecodes::chapters(msg);
            }
            ctx.request_repaint_of(c.id);
        }
    }
    pub(in crate::ui) fn close_cinema(&mut self) {
        if self.cinema.is_some() {
            self.checkpoint(true);
        }
        self.cinema = None;
    }
    pub(in crate::ui::home) fn cinema_tick(&mut self, ctx: &Context, prefs: &Prefs, perf: &Perf) {
        let Some(c) = &self.cinema else { return };
        let (chat, id) = c.source;
        let valid = !prefs.streamer
            && !self.obscured
            && !self.accounts.parked
            && !self.checking_out
            && self.movie.is_none()
            && !self.audio.has_bar()
            && self.chats.contains_key(&chat)
            && self
                .histories
                .get(&chat)
                .and_then(|h| h.get(id))
                .is_some_and(|m| {
                    m.media.object_id == c.document
                        && !m.media.expiring
                        && m.expires.is_none()
                        && matches!(
                            m.media.kind,
                            MediaKind::Video
                                | MediaKind::Round
                                | MediaKind::Animation
                                | MediaKind::Sticker
                        )
                });
        if !valid {
            self.close_cinema();
            return;
        }
        let action = c.lock().action.take();
        match action {
            Some(Action::Close) => {
                self.close_cinema();
                return;
            }
            Some(Action::Return) => {
                ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
                ctx.send_viewport_cmd(ViewportCommand::Focus);
                if self.sheet.open() {
                    ctx.request_repaint_of(c.id);
                    self.notify("Закройте открытое меню и верните видео ещё раз");
                } else {
                    self.restore_movie(chat, id);
                    ctx.request_repaint();
                    return;
                }
            }
            None => {}
        }
        if let Some(c) = &self.cinema {
            let capturing = self.offline() && perf.opts.capture.is_some();
            if capturing {
                perf.capture_target.set(Some(c.id));
            }
            if perf.active() && perf.opts.scene == "mini-bench" {
                let mut w = c.lock();
                if let Some(m) = &w.player {
                    let stats = m.stream.as_ref().map(crate::stream::Stream::stats);
                    let frames = m.updates;
                    let elapsed = m.position as u32;
                    let prev = perf.mini.get();
                    let loops = prev[3] + u64::from((elapsed as u64 + 1000) < prev[4]);
                    perf.mini.set([
                        w.draws,
                        frames,
                        stats.map_or(0, |s| s.received),
                        loops,
                        elapsed as u64,
                    ]);
                    if frames >= 90
                        && let Some(m) = &mut w.player
                    {
                        m.set_rate(if frames >= 180 { 75 } else { 150 });
                    }
                }
            }
            c.show(
                ctx,
                Theme::styled(true, prefs.style()),
                capturing || perf.active(),
            );
        }
    }
}

impl Movie {
    pub(in crate::ui::home) fn demo_player(&mut self, scene: &str) {
        if scene == "chapters" {
            self.preview_chapters = true;
        } else if scene == "stream-speed" {
            self.preview_speed = true;
            self.set_rate(125);
        } else if matches!(scene, "mini-player" | "mini-bench") {
            self.looping = scene == "mini-bench";
            self.requested = Some(Mode::Mini);
        }
    }
}

#[cfg(test)]
mod tests;
