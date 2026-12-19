use super::*;

const POINTER: Pos2 = pos2(123., 132.);
fn notch(lines: f32) -> Event {
    Event::MouseWheel {
        unit: MouseWheelUnit::Line,
        delta: vec2(0., -lines),
        source: MouseWheelSource::Wheel,
        phase: TouchPhase::Move,
        modifiers: Modifiers::NONE,
    }
}
#[derive(Default)]
struct Panel {
    ctx: Context,
    adapter: PanelWheel,
    motion: Motion,
    time: f64,
    at: Option<Pos2>,
    delta: Vec2,
    zoom: f32,
    unconsumed: bool,
    horizontal: bool,
    step: f64,
}
impl Panel {
    fn new() -> Self {
        let mut s = Self {
            step: 1. / 120.,
            ..Default::default()
        };
        for _ in 0..3 {
            s.frame(None);
        }
        s
    }
    fn frame(&mut self, event: Option<Event>) -> f32 {
        let mut events = vec![Event::PointerMoved(self.at.unwrap_or(POINTER))];
        if let Some(ev) = event {
            events.push(ev);
        }
        self.time += self.step;
        let raw = RawInput {
            screen_rect: Some(xy(0., 0., 400., 332.)),
            time: Some(self.time),
            predicted_dt: self.step as f32,
            events,
            ..Default::default()
        };
        let prior = self.ctx.options(|o| o.input_options.line_scroll_speed);
        self.adapter.before_input(&self.ctx, &raw);
        let mut offset = 0.;
        let mut out = self.ctx.run_ui(raw, |ui| {
            self.adapter.after_input(&self.ctx);
            assert_eq!(
                self.ctx.options(|o| o.input_options.line_scroll_speed),
                prior
            );
            self.adapter.begin(&self.ctx, self.motion);
            self.delta = ui.input(|i| i.smooth_scroll_delta());
            self.zoom = ui.input(|i| i.zoom_delta());
            if !self.unconsumed {
                let area = if self.horizontal {
                    ScrollArea::horizontal()
                } else {
                    ScrollArea::vertical()
                };
                let s = area.auto_shrink([false, false]).show(ui, |ui| {
                    if self.horizontal {
                        ui.set_min_size(vec2(50_000., 310.));
                    } else {
                        ui.set_min_size(vec2(320., 50_000.));
                    }
                });
                offset = if self.horizontal {
                    s.state.clamped_offset().x
                } else {
                    s.state.clamped_offset().y
                };
            }
            self.adapter.finish(&self.ctx);
        });
        out.textures_delta.clear();
        offset
    }
}
#[test]
fn off_and_speed_apply_on_first_frame_without_a_tail() {
    let mut p = Panel::new();
    p.motion.smooth = false;
    p.motion.wheel_scale = 1.5;
    assert_eq!(p.frame(Some(notch(1.))), 81.);
    for _ in 0..14 {
        assert_eq!(p.frame(None), 81.);
    }
    assert_eq!(p.frame(Some(notch(-1.))), 0.);
    assert_eq!(p.frame(Some(notch(-1.))), 0.);
    assert_eq!(p.frame(Some(notch(2.))), 162.);
    assert!(p.adapter.anchor.is_none());
}
#[test]
fn smooth_panel_matches_virtual_scroll_including_reversal() {
    let mut p = Panel::new();
    p.motion.wheel_scale = 1.7;
    p.motion.response_ms = 228.;
    let mut s = Scroll::default();
    s.resize(50_000., 332.);
    for i in 0..140 {
        let n = match i {
            0 => 10.,
            3 => 0.75,
            11 => -0.5,
            20 => 2.,
            _ => 0.,
        };
        let actual = p.frame((n != 0.).then(|| notch(n)));
        s.wheel(54. * f64::from(n), false, p.motion);
        s.advance(p.step, p.motion);
        assert!(
            (f64::from(actual) - s.offset()).abs() < 0.03,
            "frame {i}, actual {actual}, expected {}",
            s.offset()
        );
    }
    assert!(!s.moving() && p.adapter.anchor.is_none());
}

#[test]
fn non_consuming_parent_boundary_and_pointer_switch_do_not_move_a_new_panel() {
    let mut p = Panel::new();
    p.unconsumed = true;
    p.frame(Some(notch(3.)));
    assert!(p.adapter.anchor.is_none());
    p.unconsumed = false;
    assert_eq!(p.frame(None), 0.);
    assert_eq!(p.frame(Some(notch(-2.))), 0.);
    assert!(p.adapter.anchor.is_none());
    let off = p.frame(Some(notch(2.)));
    assert!(off > 0. && off < 108.);
    p.at = Some(pos2(46., 90.));
    assert_eq!(p.frame(None), off);
    assert!(p.adapter.anchor.is_none());
}

#[test]
fn trackpad_momentum_pulses_are_raw_and_zoom_stays_separate() {
    let mut p = Panel::new();
    p.motion.wheel_scale = 3.;
    for (i, source) in [
        MouseWheelSource::Trackpad,
        MouseWheelSource::Momentum,
        MouseWheelSource::Unknown,
    ]
    .into_iter()
    .enumerate()
    {
        let off = p.frame(Some(Event::MouseWheel {
            source,
            unit: MouseWheelUnit::Point,
            delta: vec2(0., -21.5),
            phase: TouchPhase::Move,
            modifiers: Modifiers::NONE,
        }));
        assert_eq!(off, 21.5 * (i + 1) as f32);
        assert!(p.adapter.anchor.is_none());
        assert_eq!(p.frame(None), off);
    }
    let mut ev = notch(1.);
    if let Event::MouseWheel { modifiers, .. } = &mut ev {
        *modifiers = Modifiers::CTRL | Modifiers::COMMAND;
    }
    assert_eq!(p.frame(Some(ev)), 64.5);
    assert_eq!(p.delta, Vec2::ZERO);
    assert_ne!(p.zoom, 1.);
}

#[test]
fn shift_and_horizontal_wheel_packets_do_not_change_axis_or_double_step() {
    let mut p = Panel::new();
    p.horizontal = true;
    p.motion.smooth = false;
    p.frame(None);
    let mut packet = notch(1.);
    if let Event::MouseWheel { modifiers, .. } = &mut packet {
        *modifiers = Modifiers::SHIFT;
    }
    assert_eq!(p.frame(Some(packet)), 54.);
    assert_eq!(p.delta, vec2(-54., 0.));
    assert_eq!(
        p.frame(Some(Event::MouseWheel {
            source: MouseWheelSource::Trackpad,
            unit: MouseWheelUnit::Point,
            phase: TouchPhase::Move,
            delta: vec2(-3.25, 0.),
            modifiers: Modifiers::NONE
        })),
        57.25
    );
    assert_eq!(p.frame(None), 57.25);
}

#[test]
fn toggling_off_and_back_between_frames_never_replays_deltas() {
    let mut p = Panel::new();
    let y = p.frame(Some(notch(4.)));
    assert!(y > 0. && y < 216.);
    p.motion.smooth = false;
    assert_eq!(p.frame(None), y);
    p.motion.smooth = true;
    for _ in 0..40 {
        assert_eq!(p.frame(None), y);
    }
    p.step = 2.;
    let next = p.frame(Some(notch(1.)));
    assert!(next > y && next - y < 8.);
}

#[test]
fn consumed_or_unconsumed_native_delta_does_not_mutate_virtual_input() {
    let ctx = Context::default();
    let mut panel = PanelWheel::default();
    let mut s = Scroll::default();
    let view = xy(0., 0., 400., 400.);
    let style = Motion {
        smooth: false,
        ..Default::default()
    };
    s.resize(2000., 400.);
    for i in 0..4 {
        let mut events = vec![Event::PointerMoved(view.center())];
        if i == 2 {
            events.push(notch(1.));
        }
        let raw = RawInput {
            screen_rect: Some(view),
            events,
            ..Default::default()
        };
        panel.before_input(&ctx, &raw);
        let mut out = ctx.run_ui(raw, |ui| {
            panel.after_input(&ctx);
            panel.begin(&ctx, style);
            if i == 2 {
                assert_eq!(take_panel_delta(&ctx), vec2(0., -54.));
            }
            scroll_input(ui, view, &mut s, style, false);
            panel.finish(&ctx);
        });
        out.textures_delta.clear();
    }
    assert_eq!(s.offset(), 54.);
    assert!(panel.anchor.is_none());
}
