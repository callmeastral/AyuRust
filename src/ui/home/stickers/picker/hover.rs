//! Hover leaves keyboard focus in the editor. A deliberate click on the
//! button, a focused search, or a keyboard shortcut makes the popup persistent.
use super::*;

const SHOW: f64 = 0.18;
const HIDE: f64 = 0.30;
type Target = (ChatId, Option<MsgId>);

#[derive(Default)]
pub(super) struct Hover {
    waiting: Option<(Target, f64)>,
    visible: bool,
    outside: Option<f64>,
    blocked: bool,
}

impl Hover {
    pub(super) fn automatic(&self) -> bool {
        self.visible
    }
    pub(super) fn pin(&mut self) {
        *self = Self::default();
    }
    pub(super) fn dismiss(&mut self) {
        self.pin();
        self.blocked = true;
    }
    fn open(&mut self, ctx: &Context, target: Target, over: bool) -> bool {
        if !over {
            self.pin();
            return false;
        }
        let (now, moved, busy) = ctx.input(|i| {
            (
                i.time,
                i.events.iter().any(|e| matches!(e, Event::PointerMoved(_))),
                i.pointer.any_down() || i.pointer.any_released() || editing(&i.events),
            )
        });
        if busy || self.blocked {
            self.dismiss();
            return false;
        }
        if self.waiting.is_none_or(|(v, _)| v != target) {
            self.waiting = moved.then_some((target, now + SHOW));
        }
        let Some((_, due)) = self.waiting else {
            return false;
        };
        if now >= due {
            return true;
        }
        ctx.request_repaint_after_secs((due - now) as f32);
        false
    }
    fn leave(&mut self, ctx: &Context, owner: Rect) -> bool {
        let panel = Picker::geometry(owner, ctx.content_rect());
        let (now, inside, typing) = ctx.input(|i| {
            (
                i.time,
                i.pointer.any_down()
                    || i.pointer.hover_pos().is_some_and(|p| {
                        // Keep a path across the small gap above the toggle.
                        panel.expand(3.).contains(p) || owner.expand2(vec2(5., 12.)).contains(p)
                    }),
                editing(&i.events),
            )
        });
        if typing {
            return true;
        }
        if inside {
            self.outside = None;
            return false;
        }
        let until = *self.outside.get_or_insert(now + HIDE) - now;
        if until <= 0. {
            return true;
        }
        ctx.request_repaint_after_secs(until as f32);
        false
    }
}

fn editing(events: &[Event]) -> bool {
    events.iter().any(|event| {
        matches!(
            event,
            Event::Text(_)
                | Event::Paste(_)
                | Event::Cut
                | Event::Ime(_)
                | Event::Key { pressed: true, .. }
        )
    })
}

impl Desk {
    pub(in crate::ui::home) fn picker_button(
        &mut self,
        ui: &Ui,
        center: Pos2,
        t: Theme,
        prefs: &Prefs,
    ) {
        let ctx = ui.ctx();
        let rect = centered(center, 36., 36.);
        let button = hit(ui, "emoji", rect);
        let over = button.hovered();
        let target = self
            .active
            .map(|chat| (chat, self.threads.current.as_ref().map(|v| v.top)));
        if button.clicked() {
            if self.picker.hover.automatic() && self.emoji_open {
                self.picker.hover.pin();
            } else if self.emoji_open {
                self.emoji_open = false;
                self.picker.hover.dismiss();
                self.focus_composer = true;
            } else {
                self.show_picker(prefs);
            }
        } else if !self.emoji_open || self.picker.hover.automatic() {
            let allowed = prefs.hover_picker
                && !prefs.streamer
                && !self.obscured
                && !self.sheet.open()
                && self.draft.edit.is_none()
                && self.selected.is_empty()
                && self.ranking.return_chat.is_none()
                && ui.is_enabled()
                && !Popup::is_any_open(ctx)
                && ctx.input(|i| {
                    i.focused
                        && !i.any_touches()
                        && i.raw.dropped_files.is_empty()
                        && i.raw.hovered_files.is_empty()
                });
            if self.emoji_open {
                if !allowed || self.picker.hover.leave(ctx, rect) {
                    self.emoji_open = false;
                    if over || !allowed {
                        self.picker.hover.dismiss();
                    } else {
                        self.picker.hover.pin();
                    }
                }
            } else if !allowed || self.picker.target.is_some() {
                self.picker.hover.dismiss();
            } else if let Some(target) = target
                && self.picker.hover.open(ctx, target, over)
                && self.thread_writable(target.0)
            {
                self.show_picker(prefs);
                self.picker.hover.visible = true;
            }
        }
        if over || self.emoji_open {
            ui.painter().rect_filled(
                rect,
                10,
                if self.emoji_open {
                    t.selected
                } else {
                    t.surface
                },
            );
        }
        icon(
            ui.painter(),
            Icon::Emoji,
            center,
            20.,
            if self.emoji_open {
                t.accent
            } else if over {
                t.text
            } else {
                t.soft
            },
        );
        if self.emoji_open {
            self.quick_picker(ui, rect, t, prefs);
        } else if !prefs.hover_picker || self.picker.hover.blocked {
            button.on_hover_text("Эмодзи");
        }
    }
}
