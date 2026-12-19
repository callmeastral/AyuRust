//! Use the same wheel response for native ScrollAreas and virtual lists.
//! Keep the original mouse events available to those lists. A panel only
//! retains a spring if its ScrollArea actually consumed this frame's delta.
use super::*;
use crate::scroll::smooth_distance;

#[derive(Default)]
struct Axis {
    remaining: f64,
    speed: f64,
}
impl Axis {
    fn push(&mut self, step: f64) {
        if self.remaining * step < 0. {
            *self = Self::default();
        }
        self.remaining += step;
    }
    fn advance(&mut self, dt: f64, motion: Motion) -> f32 {
        let before = self.remaining;
        if before == 0. {
            return 0.;
        }
        self.remaining = smooth_distance(before, &mut self.speed, dt, motion);
        (before - self.remaining) as f32
    }
}

#[derive(Default)]
pub(crate) struct PanelWheel {
    axes: [Axis; 2],
    anchor: Option<(Pos2, Option<LayerId>)>,
    restore_line_speed: Option<f32>,
}

pub(crate) fn take_panel_delta(ctx: &Context) -> Vec2 {
    ctx.input_mut(|i| std::mem::take(&mut i.smooth_scroll_delta))
}

impl PanelWheel {
    /// Before egui accumulates line events, turn off its independent wheel
    /// animation for this frame. Leave Ctrl+wheel zoom completely alone.
    pub(crate) fn before_input(&mut self, ctx: &Context, raw: &RawInput) {
        let mut line = false;
        for event in &raw.events {
            if let Event::MouseWheel {
                modifiers, unit, ..
            } = event
            {
                if modifiers.ctrl || modifiers.command {
                    return;
                }
                line |= *unit == MouseWheelUnit::Line;
            }
        }
        if line && self.restore_line_speed.is_none() {
            self.restore_line_speed =
                Some(ctx.options_mut(|o| {
                    std::mem::replace(&mut o.input_options.line_scroll_speed, 0.)
                }));
        }
    }

    pub(crate) fn after_input(&mut self, ctx: &Context) {
        if let Some(speed) = self.restore_line_speed.take() {
            ctx.options_mut(|o| o.input_options.line_scroll_speed = speed);
        }
    }

    fn stop(&mut self) {
        self.axes = Default::default();
        self.anchor = None;
    }

    pub(crate) fn begin(&mut self, ctx: &Context, motion: Motion) {
        if ctx.current_pass_index() != 0 {
            return;
        }
        let active = ctx.input(|i| {
            self.anchor.is_some()
                || i.smooth_scroll_delta != Vec2::ZERO
                || i.events
                    .iter()
                    .any(|ev| matches!(ev, Event::MouseWheel { .. }))
        });
        if !active {
            return;
        }
        let point = ctx.pointer_hover_pos();
        let layer = point.and_then(|p| ctx.layer_id_at(p));
        ctx.input_mut(|i| {
            let elapsed = f64::from(i.unstable_dt);
            if !i.focused
                || i.pointer.any_pressed()
                || i.modifiers.ctrl
                || i.modifiers.command
                || !motion.smooth
                || elapsed >= 0.25
                || self.anchor.is_some_and(|(at, old)| {
                    old != layer || point.is_none_or(|p| p.distance(at) > 24.)
                })
            {
                self.stop();
            }
            let mut emit = Vec2::ZERO;
            let dt = if elapsed > 0.050 { 1. / 120. } else { elapsed };
            if elapsed > dt {
                for axis in 0..2 {
                    emit[axis] += self.axes[axis].advance(elapsed - dt, motion);
                }
            }
            for ev in &i.events {
                let Event::MouseWheel {
                    delta,
                    modifiers,
                    unit,
                    source,
                    phase,
                } = ev
                else {
                    continue;
                };
                if !i.focused || modifiers.ctrl || modifiers.command || !delta.is_finite() {
                    continue;
                }
                if *phase == TouchPhase::Cancel {
                    self.stop();
                    emit = Vec2::ZERO;
                    continue;
                }
                let mut v = *delta;
                if modifiers.shift {
                    v = vec2(v.x + v.y, 0.);
                }
                v *= match unit {
                    MouseWheelUnit::Line => 54.,
                    MouseWheelUnit::Page => i.viewport_rect().height() * 0.91,
                    MouseWheelUnit::Point => 1.,
                };
                let precise = matches!(
                    source,
                    MouseWheelSource::Trackpad | MouseWheelSource::Momentum
                ) || *unit == MouseWheelUnit::Point
                    && *source != MouseWheelSource::Wheel;
                if precise || !motion.smooth {
                    self.stop();
                    emit += if precise { v } else { v * motion.wheel_scale };
                } else if let Some(at) = point {
                    self.anchor = Some((at, layer));
                    for axis in 0..2 {
                        self.axes[axis].push(f64::from(v[axis]) * f64::from(motion.wheel_scale));
                    }
                }
            }
            for axis in 0..2 {
                emit[axis] += self.axes[axis].advance(dt, motion);
            }
            i.smooth_scroll_delta = emit;
        });
    }

    pub(crate) fn finish(&mut self, ctx: &Context) {
        if self.anchor.is_none() || ctx.current_pass_index() != 0 {
            return;
        }
        let unused = ctx.input(|i| i.smooth_scroll_delta);
        for axis in 0..2 {
            if unused[axis] != 0. {
                self.axes[axis] = Axis::default();
            }
        }
        if self.axes.iter().any(|a| a.remaining != 0.) {
            super::super::launch::request_animation(ctx);
        } else {
            self.stop();
        }
    }
}

#[cfg(test)]
mod tests;
