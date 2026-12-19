//! Drive the real input adapter. A 60 Hz mouse reports one notch before
//! every 60 Hz frame, or once every two frames at 120 Hz, and so on.
use super::*;

struct Wheel {
    ctx: Context,
    scroll: Scroll,
    time: f64,
}
impl Wheel {
    fn new() -> Self {
        let mut wheel = Self {
            ctx: Context::default(),
            scroll: Scroll::default(),
            time: 0.,
        };
        wheel.scroll.resize(100_000., 400.);
        wheel.frame(0., 0.);
        wheel
    }
    fn frame(&mut self, dt: f64, amount: f32) -> f64 {
        self.time += dt;
        let view = xy(0., 0., 400., 400.);
        let mut events = vec![Event::PointerMoved(view.center())];
        if amount != 0. {
            events.push(Event::MouseWheel {
                unit: MouseWheelUnit::Line,
                delta: vec2(0., -amount),
                source: MouseWheelSource::Wheel,
                phase: TouchPhase::Move,
                modifiers: Modifiers::NONE,
            });
        }
        let raw = RawInput {
            screen_rect: Some(view),
            time: Some(self.time),
            predicted_dt: 1. / 60.,
            events,
            ..Default::default()
        };
        let mut output = self.ctx.run_ui(raw, |ui| {
            scroll_input(ui, view, &mut self.scroll, Motion::default(), false);
        });
        output.textures_delta.clear();
        self.scroll.offset()
    }
}

#[test]
fn continued_wheel_uses_the_same_wall_time_at_60_120_180_and_240_hz() {
    let mut final_offsets = Vec::new();
    for multiple in [1, 2, 3, 4] {
        let mut wheel = Wheel::new();
        let rate = 60 * multiple;
        for frame in 0..24 * multiple {
            wheel.frame(
                1. / f64::from(rate),
                if frame % multiple == 0 { 1. } else { 0. },
            );
        }
        let position = wheel.scroll.offset();
        eprintln!("{rate} Hz after 400 ms: {position:.3}");
        final_offsets.push(position);
        assert!((900.0..1296.).contains(&position));
        assert_eq!(wheel.frame(1., 0.), 1296.);
    }
    for offsets in final_offsets.windows(2) {
        assert!((offsets[0] - offsets[1]).abs() < 0.01, "{final_offsets:?}");
    }
}

#[test]
fn wheel_after_idle_starts_smoothly_without_consuming_the_pause() {
    let mut wheel = Wheel::new();
    let start = wheel.frame(1.5, 1.);
    assert!(start > 0. && start < 8., "{start}");
    let next = wheel.frame(1. / 60., 0.);
    assert!(next > start && next < 54.);
    assert_eq!(wheel.frame(1., 0.), 54.);
}

#[test]
fn wheel_after_a_long_stall_settles_the_previous_step_before_the_new_one() {
    let mut wheel = Wheel::new();
    assert!(wheel.frame(1. / 120., 1.) < 8.);
    let after = wheel.frame(1.75, 1.);
    assert!(after > 54. && after < 62., "{after}");
    assert_eq!(wheel.frame(1., 0.), 108.);
}
