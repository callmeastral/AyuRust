//! Shared by the timeline and the settings preview. Reserve the time first.
//! The icon always fits even on a narrow bubble with seconds enabled.
use super::*;
use std::sync::Arc;

#[derive(Default)]
pub(in crate::ui::home) struct DeletedMark(Option<Arc<Galley>>);

impl DeletedMark {
    pub(in crate::ui::home) fn layout(p: &Painter, value: &str, space: f32) -> Self {
        let label = value.trim();
        if label.is_empty() {
            return Self::default();
        }
        let mut job = eframe::egui::text::LayoutJob::default();
        crate::ui::emoji::runs::append(
            &mut job,
            label,
            TextFormat {
                font_id: normal(12.),
                color: Color32::PLACEHOLDER,
                ..Default::default()
            },
        );
        let galley = p.layout_job(job);
        let width = galley.size().x;
        Self((width >= 1. && width + 5. <= space && galley.rows.len() == 1).then_some(galley))
    }

    pub(in crate::ui::home) fn width(&self) -> f32 {
        self.0.as_ref().map_or(17., |g| g.size().x + 5.)
    }

    pub(in crate::ui::home) fn paint(&self, p: &Painter, start: Pos2, color: Color32) {
        if let Some(g) = &self.0 {
            p.galley(start - vec2(0., g.size().y / 2.), Arc::clone(g), color);
        } else {
            icon(p, Icon::Trash, start + vec2(6., 0.), 13., color);
        }
    }
}
