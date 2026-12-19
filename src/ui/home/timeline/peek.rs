//! Quick media preview. A regular click stays in the gallery/player.
//! Activation and reaction selection deliberately use independent holds.
use super::*;
use crate::settings::PeekMode;
const ARM_REACTION: f64 = 0.150;
const DEAD_ZONE: f32 = 32.;
const SLOP: f32 = 8.;
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
struct Source {
    chat: ChatId,
    id: MsgId,
    media: i64,
    edited: Option<i64>,
}
impl Source {
    fn of(m: &Message) -> Self {
        Self {
            chat: m.chat,
            id: m.id,
            media: m.media.object_id,
            edited: m.edit_time,
        }
    }
}
fn allowed(m: &Message) -> bool {
    m.id > 0
        && m.can_export()
        && !m.service
        && !m.failed
        && m.meta.schedule.is_none()
        && !m.media.spoiler
        && matches!(
            m.media.kind,
            MediaKind::Photo
                | MediaKind::Video
                | MediaKind::Animation
                | MediaKind::Round
                | MediaKind::Sticker
        )
        && !m
            .entities
            .iter()
            .any(|e| matches!(e.kind, EntityType::Spoiler))
}
#[derive(Clone, Copy)]
struct Press {
    key: Source,
    origin: Pos2,
    since: f64,
    opened: Option<f64>,
    target_since: Option<f64>,
    armed: bool,
}
#[derive(Default)]
pub(in crate::ui::home) struct Peek {
    press: Option<Press>,
    start: bool,
    matched: bool,
    suppress: bool,
    sample: Option<(MsgId, bool)>,
    reveal_at: f64,
}
#[derive(Default)]
pub(super) struct Outcome {
    pub(super) block_click: bool,
    pub(super) quick_react: Option<MsgId>,
}

pub(super) mod paint;

impl Peek {
    pub(in crate::ui::home) fn cancel(&mut self) {
        self.suppress |= self.press.take().is_some() && self.sample.is_none();
        self.matched = false;
        self.start = false;
        self.sample = None;
    }
    pub(in crate::ui::home) fn escape(&mut self, ctx: &Context) -> bool {
        if self.press.is_some()
            && ctx.input_mut(|i| {
                i.consume_key(Modifiers::NONE, Key::Escape)
                    || i.consume_key(Modifiers::ALT, Key::Escape)
            })
        {
            self.cancel();
            ctx.request_repaint();
            return true;
        }
        false
    }
    pub(super) fn begin(&mut self, ctx: &Context, prefs: &Prefs, enabled: bool) {
        self.matched = false;
        self.start = false;
        if !enabled || prefs.peek == PeekMode::Off || prefs.streamer {
            self.cancel();
            return;
        }
        if self.sample.is_some() {
            self.start = true;
            return;
        }
        if self.press.is_none() && !ctx.input(|i| i.pointer.primary_pressed()) {
            return;
        }
        if Popup::is_any_open(ctx) {
            self.cancel();
            return;
        }
        ctx.input(|i| {
            let pointer = &i.pointer;
            if pointer.primary_pressed() {
                self.suppress = false
            }
            if !i.focused
                || pointer.secondary_pressed()
                || pointer.button_pressed(PointerButton::Middle)
                || i.modifiers.command
                || i.modifiers.shift
                || i.modifiers.ctrl
                || i.modifiers.mac_cmd
                || i.events
                    .iter()
                    .any(|v| matches!(v, Event::MouseWheel { .. } | Event::PointerGone))
            {
                self.cancel();
                return;
            }
            if pointer.primary_pressed() && (i.modifiers.alt || prefs.peek == PeekMode::Hold) {
                self.start = true;
                self.reveal_at = i.time
                    + if i.modifiers.alt {
                        0.
                    } else {
                        f64::from(prefs.peek_delay_ms) / 1000.
                    };
            }
        });
    }
    /// Only the actual media/tile owns the initial press. Once open the
    /// pointer may leave the tile, but its source must still be visible.
    pub(super) fn offer(&mut self, r: &Response, m: &Message, rect: Rect) {
        #[cfg(test)]
        if allowed(m) {
            r.ctx
                .data_mut(|d| d.insert_temp(Id::unique(("peek-item", m.chat, m.id)), rect));
        }
        if (!self.start && self.press.is_none()) || self.matched || !allowed(m) {
            return;
        }
        let key = Source::of(m);
        if let Some(press) = self.press {
            self.matched = press.key == key;
            return;
        }
        let sample = self.sample.is_some_and(|(n, _)| n == m.id);
        if !sample && (!r.is_pointer_button_down_on() || self.sample.is_some()) {
            return;
        }
        let (at, now) = r.ctx.input(|i| (i.pointer.interact_pos(), i.time));
        let Some(origin) = (if sample { Some(rect.center()) } else { at }) else {
            return;
        };
        if !sample
            && (!rect.contains(origin)
                || (m.media.kind == MediaKind::Round
                    && origin.distance(rect.center()) > rect.width() * 0.5))
        {
            return;
        }
        self.matched = true;
        self.start = false;
        self.press = Some(Press {
            key,
            origin,
            since: now,
            opened: sample.then_some(now - 1.),
            target_since: None,
            armed: false,
        })
    }
    pub(super) fn finish(
        &mut self,
        ctx: &Context,
        scope: &paint::Scope<'_>,
        images: &mut Pictures,
    ) -> Outcome {
        if self.press.is_none() && !self.suppress {
            return Outcome::default();
        }
        let (now, mouse, down, release) = ctx.input(|i| {
            (
                i.time,
                i.pointer.interact_pos(),
                i.pointer.primary_down(),
                i.pointer.primary_released(),
            )
        });
        let mut out = Outcome {
            block_click: self.suppress,
            ..Default::default()
        };
        if !down || release {
            self.suppress = false
        }
        let Some(mut hold) = self.press.take() else {
            return out;
        };
        let fake = self.sample;
        let Some(m) = scope
            .history
            .get(hold.key.id)
            .filter(|m| self.matched && Source::of(m) == hold.key && allowed(m))
        else {
            self.suppress = down;
            out.block_click = true;
            return out;
        };
        let at = if fake.is_some() {
            Some(hold.origin)
        } else {
            mouse
        };
        let Some(pos) = at else {
            self.suppress = down;
            out.block_click = true;
            return out;
        };
        if hold.opened.is_none() {
            if pos.distance(hold.origin) > SLOP || now < hold.since {
                self.suppress = down;
                out.block_click = true;
                return out;
            }
            if now < self.reveal_at {
                if down && !release {
                    self.press = Some(hold);
                    ctx.request_repaint_after(Duration::from_secs_f64(self.reveal_at - now));
                }
                return out;
            }
            hold.opened = Some(now);
        }
        out.block_click = true;
        let target = scope.reaction_box(ctx, m, hold.origin);
        let hot = target.is_some_and(|r| r.contains(pos) && pos.distance(hold.origin) > DEAD_ZONE);
        if !hot {
            hold.target_since = None;
            hold.armed = false;
        }
        if release || !down {
            if fake.is_none() {
                if release && hot && hold.armed {
                    out.quick_react = Some(m.id);
                }
                ctx.request_repaint();
                return out;
            }
        } else if hot {
            let since = *hold.target_since.get_or_insert(now);
            hold.armed = now - since >= ARM_REACTION;
            if !hold.armed {
                crate::ui::launch::request_animation(ctx)
            }
        }
        if fake.is_some_and(|v| v.1) {
            hold.armed = true;
            hold.target_since = Some(now - 1.);
        }
        scope.draw(ctx, images, m, hold, target, now);
        self.press = Some(hold);
        out
    }
}
impl Viewport {
    pub(in crate::ui::home) fn cancel_peek(&mut self) {
        self.peek.cancel()
    }
    pub(in crate::ui::home) fn peek_escape(&mut self, ctx: &Context) -> bool {
        self.peek.escape(ctx)
    }
    #[cfg(test)]
    pub(in crate::ui::home) fn peeking(&self) -> Option<MsgId> {
        self.peek
            .press
            .filter(|v| v.opened.is_some())
            .map(|v| v.key.id)
    }
}

impl Viewport {
    pub(in crate::ui::home) fn sample_peek(&mut self, id: MsgId, selected: bool) {
        self.peek.sample = Some((id, selected))
    }
}
