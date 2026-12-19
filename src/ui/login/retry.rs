use super::*;
use std::time::{Duration, Instant};

#[derive(Default)]
pub(super) struct Timer(Option<Instant>);

impl Timer {
    pub(super) fn start(&mut self, at: Instant) {
        self.0 = Some(at)
    }
    pub(super) fn active(&self) -> bool {
        self.0.is_some_and(|at| at > Instant::now())
    }
    pub(super) fn remaining(&mut self, ctx: &Context) -> Option<String> {
        let left = self.0?.saturating_duration_since(Instant::now());
        if left.is_zero() {
            self.0 = None;
            return None;
        }
        ctx.request_repaint_after(left.min(Duration::from_secs(1)));
        Some(format!("Повторить через {}", duration_label(left)))
    }
}

pub(super) fn duration_label(d: Duration) -> String {
    let s = d.as_secs() + u64::from(d.subsec_nanos() != 0);
    match s {
        0..60 => format!("{s} с"),
        60..3600 => format!("{}:{:02}", s / 60, s % 60),
        _ => format!("{}:{:02}:{:02}", s / 3600, (s / 60) % 60, s % 60),
    }
}

/// A passive countdown has no click target. An Enter key pressed during
/// the wait must be released before it can trigger another attempt.
pub(super) fn control(
    ui: &Ui,
    id: &str,
    r: Rect,
    label: &str,
    wait: Option<&str>,
    t: Theme,
) -> bool {
    if let Some(caption) = wait {
        let p = ui.painter();
        p.rect_filled(r, 11, t.surface);
        icon(p, Icon::Clock, r.left_center() + vec2(21., 0.), 17., t.soft);
        text(
            p,
            r.center(),
            Align2::CENTER_CENTER,
            caption,
            bold(14.),
            t.soft,
        );
        return false;
    }
    button(ui, id, r, label, true, t).clicked()
}

pub(super) fn enter(ui: &Ui) -> bool {
    ui.input(|i| {
        i.events.iter().any(|e| {
            matches!(
                e,
                Event::Key {
                    key: Key::Enter,
                    pressed: true,
                    repeat: false,
                    ..
                }
            )
        })
    })
}

#[test]
fn countdown_rounds_up_without_skipping_minutes() {
    for (ms, s) in [
        (1, "1 с"),
        (59_001, "1:00"),
        (60_400, "1:01"),
        (3_599_001, "1:00:00"),
        (86_400_000, "24:00:00"),
    ] {
        assert_eq!(duration_label(Duration::from_millis(ms)), s)
    }
}
