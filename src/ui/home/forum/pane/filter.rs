//! Temporary view of the loaded topics. Applying the filter is entirely
//! local: it must not select a thread or page through a large forum on its own.
use super::*;

#[derive(Default)]
pub(super) struct Filter {
    pub(super) unread: bool,
    restore: Option<f64>,
}
impl Filter {
    pub(super) fn forget(&mut self) {
        self.restore = None;
    }
    pub(super) fn restore(&mut self, scroll: &mut Scroll) {
        if !self.unread
            && let Some(y) = self.restore.take()
        {
            scroll.jump(y);
        }
    }
}
pub(super) fn listed(v: &Topic, unread: bool) -> bool {
    !v.hidden && (!unread || v.unread > 0 || v.alerts.any())
}
impl Pane {
    pub(super) fn set_filter(&mut self, unread: bool) {
        if self.filter.unread == unread {
            return;
        }
        if unread {
            self.filter.restore = Some(self.scroll.offset());
        }
        self.filter.unread = unread;
        self.keys.reset();
        self.scroll.jump(0.);
    }
    pub(super) fn filter_bar(&mut self, ui: &Ui, r: Rect, t: Theme, top: &mut f32) {
        if !self.filter.unread {
            return;
        }
        let bar = xy(r.left() + 10., *top + 2., r.width() - 20., 33.);
        let res = hit(ui, "all-topics", bar)
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text("Показать все темы");
        let p = ui.painter();
        p.rect_filled(bar, 10, if res.hovered() { t.hover } else { t.selected });
        icon(
            p,
            Icon::Filter,
            bar.left_center() + vec2(17., 0.),
            16.,
            t.accent,
        );
        line(
            p,
            bar.left_center() + vec2(32., 0.),
            bar.width() - 61.,
            "Непрочитанные",
            bold(13.),
            t.accent,
        );
        icon(
            p,
            Icon::Close,
            bar.right_center() - vec2(16., 0.),
            14.,
            t.soft,
        );
        *top += 41.;
        if res.clicked() {
            self.set_filter(false);
            ui.ctx().request_repaint();
        }
    }
}
#[cfg(test)]
impl Control {
    pub(in crate::ui::home) fn unread_topics(&self) -> bool {
        self.pane.filter.unread
    }
}
