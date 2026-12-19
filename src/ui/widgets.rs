mod panels;
use super::icons::*;
use super::theme::{Theme, *};
use crate::scroll::{Motion, Scroll};
use eframe::egui::*;
pub(crate) use panels::{PanelWheel, take_panel_delta};
use std::hash::Hash;

pub fn hit(ui: &Ui, id: impl Hash + std::fmt::Debug, r: Rect) -> Response {
    ui.interact(r, ui.scope_id().with(id), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand)
}

pub fn icon_button(
    ui: &Ui,
    id: impl Hash + std::fmt::Debug,
    c: Pos2,
    g: Icon,
    tip: &str,
    t: Theme,
) -> Response {
    let r = centered(c, 36., 36.);
    let res = hit(ui, id, r);
    let color = if res.hovered() {
        ui.painter().rect_filled(r, 10, t.surface);
        t.text
    } else {
        t.soft
    };
    icon(ui.painter(), g, c, 20., color);
    res.on_hover_text(tip)
}

pub fn button(
    ui: &Ui,
    id: impl Hash + std::fmt::Debug,
    r: Rect,
    label: &str,
    primary: bool,
    t: Theme,
) -> Response {
    let res = hit(ui, id, r);
    let p = ui.painter();
    let mut fill = if primary { t.action } else { t.surface };
    if res.hovered() {
        fill = mix(fill, if primary { Color32::WHITE } else { t.accent }, 0.13);
    }
    if res.is_pointer_button_down_on() {
        fill = mix(fill, Color32::BLACK, 0.12);
    }
    p.rect_filled(r, 11, fill);
    text(
        p,
        r.center(),
        Align2::CENTER_CENTER,
        label,
        bold(14.),
        if primary { Color32::WHITE } else { t.text },
    );
    res
}

pub fn toggle(
    ui: &Ui,
    id: impl Hash + std::fmt::Debug,
    r: Rect,
    value: &mut bool,
    t: Theme,
) -> bool {
    let res = hit(ui, id, r);
    if res.clicked() {
        *value = !*value;
    }
    let a = ui.ctx().animate_bool_with_time(res.id, *value, 0.115);
    let body = centered(r.center(), 38., 22.);
    ui.painter()
        .rect_filled(body, 11, mix(mix(t.surface, t.dim, 0.38), t.action, a));
    ui.painter().circle_filled(
        pos2(body.left() + 11. + 16. * a, body.center().y),
        8.4,
        Color32::WHITE,
    );
    res.clicked()
}

pub fn field(
    ui: &mut Ui,
    id: impl Hash + std::fmt::Debug,
    r: Rect,
    s: &mut String,
    hint: &'static str,
    secret: bool,
    t: Theme,
) -> Response {
    let name = ui.scope_id().with(id);
    let focus = ui.memory(|m| m.has_focus(name));
    soft_rect(
        ui.painter(),
        r,
        11,
        t.surface,
        if focus { t.accent } else { t.border },
    );
    let inner = r.shrink2(vec2(13., 1.));
    let resp = ui.place(
        inner,
        TextEdit::singleline(s)
            .id(name)
            .align(Align2::LEFT_CENTER)
            .text_color(t.text)
            .font(normal(14.))
            .password(secret)
            .frame(Frame::NONE)
            .margin(0.)
            .hint_text(RichText::new(hint).color(t.dim))
            .desired_width(inner.width()),
    );
    if secret && let Some(mut state) = TextEdit::load_state(ui.ctx(), name) {
        state.clear_undoer();
        TextEdit::store_state(ui.ctx(), name, state);
    }
    resp
}

pub fn child(ui: &mut Ui, id: impl Hash + std::fmt::Debug, r: Rect) -> Ui {
    let clip = r.intersect(ui.clip_rect());
    let mut inner = ui.new_child(
        UiBuilder::new()
            .id_salt(id)
            .max_rect(r)
            .layout(Layout::top_down(Align::Min)),
    );
    inner.set_clip_rect(clip);
    inner
}

/// Consume original wheel packets. A fixed wheel notch is normalized to
/// 54 logical points. Touch and system momentum keep their exact deltas.
pub fn scroll_input(
    ui: &Ui,
    rect: Rect,
    scroll: &mut Scroll,
    motion: Motion,
    keyboard: bool,
) -> bool {
    scroll_axis(ui, rect, scroll, motion, keyboard, false)
}

/// Horizontal strips accept either wheel direction and prefer the dominant
/// axis for diagonal trackpad events, so one gesture is applied only once.
pub fn strip_input(ui: &Ui, rect: Rect, scroll: &mut Scroll, motion: Motion) -> bool {
    scroll_axis(ui, rect, scroll, motion, false, true)
}

fn scroll_axis(
    ui: &Ui,
    rect: Rect,
    scroll: &mut Scroll,
    motion: Motion,
    keyboard: bool,
    horizontal: bool,
) -> bool {
    let mut touched = false;
    let focused = ui.rect_contains_pointer(rect) && ui.is_enabled();
    let dt = ui.input(|input| {
        let elapsed = f64::from(input.unstable_dt);
        // After an idle frame, settle the old motion before consuming a
        // new impulse. In a continuous burst use the whole frame interval.
        let step = if elapsed > 0.050 {
            let start = 1. / 120.;
            if elapsed >= 0.250 {
                scroll.finish();
            } else {
                scroll.advance(elapsed - start, motion);
            }
            start
        } else {
            elapsed
        };
        if focused {
            for ev in &input.events {
                if let Event::MouseWheel {
                    unit,
                    delta,
                    source,
                    modifiers,
                    ..
                } = ev
                {
                    let axis = if horizontal && delta.x.abs() > delta.y.abs() {
                        delta.x
                    } else {
                        delta.y
                    };
                    if modifiers.command || modifiers.ctrl || axis == 0. {
                        continue;
                    }
                    let scale = match unit {
                        MouseWheelUnit::Point => 1.,
                        MouseWheelUnit::Line => 54.,
                        MouseWheelUnit::Page => {
                            (if horizontal {
                                rect.width()
                            } else {
                                rect.height()
                            }) * 0.91
                        }
                    };
                    let precise = matches!(
                        source,
                        MouseWheelSource::Trackpad | MouseWheelSource::Momentum
                    ) || matches!(unit, MouseWheelUnit::Point)
                        && *source != MouseWheelSource::Wheel;
                    scroll.wheel(-(axis * scale) as f64, precise, motion);
                    touched = true;
                }
            }
        }
        if keyboard && ui.is_enabled() {
            let h = (rect.height() * 0.9) as f64;
            if input.key_pressed(Key::PageUp) {
                scroll.wheel(-h / motion.wheel_scale as f64, false, motion);
                touched = true;
            }
            if input.key_pressed(Key::PageDown) {
                scroll.wheel(h / motion.wheel_scale as f64, false, motion);
                touched = true;
            }
            if input.modifiers.command && input.key_pressed(Key::Home) {
                scroll.seek(0., motion.smooth);
                touched = true;
            }
            if input.modifiers.command && input.key_pressed(Key::End) {
                scroll.seek(scroll.limit(), motion.smooth);
                touched = true;
            }
        }
        step
    });
    if scroll.advance(dt, motion) {
        super::launch::request_animation(ui.ctx());
    }
    touched
}

pub fn scrollbar(
    ui: &Ui,
    key: impl Hash + std::fmt::Debug,
    r: Rect,
    s: &mut Scroll,
    t: Theme,
) -> bool {
    if s.limit() <= 0. || r.height() < 28. {
        return false;
    }
    let track = xy(r.right() - 11., r.top() + 3., 10., r.height() - 6.);
    let h =
        (track.height() * r.height() / (s.limit() as f32 + r.height())).clamp(22., track.height());
    let range = track.height() - h;
    let fraction = (s.offset() / s.limit()) as f32;
    let mut top = track.top() + range * fraction;
    let resp = ui.interact(track, ui.scope_id().with(key), Sense::click_and_drag());
    let active = resp.dragged() || resp.hovered();
    if (resp.clicked() || resp.dragged())
        && let Some(pt) = resp.interact_pointer_pos()
    {
        let anchor = resp.id.with("thumb");
        // Read pointer state before taking the widget-data lock. Both access
        // the same Context. Anchor to the actual press, even on a slow drag.
        let offset = if resp.drag_started() {
            let y = ui.input(|i| i.pointer.press_origin()).unwrap_or(pt).y - top;
            let offset = if (0.0..=h).contains(&y) { y } else { h * 0.5 };
            ui.data_mut(|d| d.insert_temp(anchor, offset));
            offset
        } else if resp.dragged() {
            ui.data(|d| d.get_temp::<f32>(anchor)).unwrap_or(h * 0.5)
        } else {
            h * 0.5
        };
        s.jump(s.limit() * ((pt.y - offset - track.top()) / range.max(1.)) as f64);
        top = track.top() + range * (s.offset() / s.limit()) as f32;
    }
    if active || s.moving() || ui.rect_contains_pointer(r) {
        let w = if active { 6. } else { 3. };
        let rect = xy(track.center().x - w * 0.5, top, w, h);
        ui.painter()
            .rect_filled(rect, 3, alpha(t.dim, if active { 170 } else { 80 }));
    }
    resp.dragged() || resp.clicked()
}

pub fn brand_icon(edge: usize) -> IconData {
    // Supersampled ribbon monogram. Only the generated RGBA pixels are used.
    let mut rgba = Vec::with_capacity(edge * edge * 4);
    let segment = |p: Vec2, a: Vec2, b: Vec2| {
        let ab = b - a;
        let t = ((p - a).dot(ab) / ab.length_sq()).clamp(0., 1.);
        (p - (a + ab * t)).length()
    };
    for y in 0..edge {
        for x in 0..edge {
            let mut rgb_sum = [0u32; 3];
            let mut n = 0u32;
            for j in 0..3 {
                for i in 0..3 {
                    let p = vec2(
                        x as f32 + (i as f32 + 0.5) / 3.,
                        y as f32 + (j as f32 + 0.5) / 3.,
                    ) / edge as f32;
                    let q = (p - vec2(0.5, 0.5)).abs() - vec2(0.255, 0.255);
                    if q.max(Vec2::ZERO).length() > 0.235 {
                        continue;
                    }
                    let mut c = mix(rgb(0x61d7ff), rgb(0x4046e5), 0.3 * p.x + 0.7 * p.y);
                    let (a, b, d) = (vec2(0.235, 0.73), vec2(0.49, 0.24), vec2(0.743, 0.73));
                    if segment(p, b, d) < 0.062 {
                        c = rgb(0xb6e6ff);
                    }
                    if segment(p, a, b) < 0.062 {
                        c = Color32::WHITE;
                    }
                    if (p - vec2(0.49, 0.68)).length() < 0.069 {
                        c = Color32::WHITE;
                    }
                    n += 1;
                    for (sum, v) in rgb_sum.iter_mut().zip([c.r(), c.g(), c.b()]) {
                        *sum += v as u32;
                    }
                }
            }
            rgba.extend(rgb_sum.map(|v| (v / n.max(1)) as u8));
            rgba.push((n * 255 / 9) as u8);
        }
    }
    IconData {
        rgba,
        width: edge as u32,
        height: edge as u32,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scrollbar_drag_anchors_at_press_and_clamps_at_both_ends() {
        let ctx = Context::default();
        let theme = Theme::new(&crate::settings::Prefs::default());
        let rect = xy(0., 0., 300., 206.);
        let mut s = Scroll::default();
        s.resize(824., 206.);
        let mut frame = |events| {
            let input = RawInput {
                screen_rect: Some(rect),
                events,
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                scrollbar(ui, "test-scrollbar", rect, &mut s, theme);
            });
            output.textures_delta.clear();
            s.offset()
        };
        let moved = |y| Event::PointerMoved(pos2(294., y));
        let button = |y, pressed| Event::PointerButton {
            pos: pos2(294., y),
            pressed,
            button: PointerButton::Primary,
            modifiers: Modifiers::NONE,
        };
        frame(vec![]);
        frame(vec![moved(12.)]);
        frame(vec![button(12., true)]);
        frame(vec![moved(14.)]);
        let position = frame(vec![moved(87.)]);
        // Track = 200, handle = 50, travel = 150. A 75 point drag is exactly half.
        assert!((position - 309.).abs() < 0.01, "{position}");
        assert_eq!(frame(vec![moved(210.)]), 618.);
        assert_eq!(frame(vec![moved(-5.)]), 0.);
        frame(vec![button(-5., false)]);
        frame(vec![moved(103.)]);
        frame(vec![button(103., true)]);
        assert!((frame(vec![button(103., false)]) - 309.).abs() < 0.01);
    }
}

#[cfg(test)]
mod wheel_tests;
