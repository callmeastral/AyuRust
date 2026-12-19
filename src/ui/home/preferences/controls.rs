use super::*;

pub(in crate::ui::home) struct Form<'a> {
    pub ui: &'a mut Ui,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub t: Theme,
    pub anchor: Option<&'static str>,
    pub found: Option<Rect>,
    pub parent: Option<Rect>,
    index: usize,
}
impl<'a> Form<'a> {
    pub fn new(ui: &'a mut Ui, r: Rect, top: f32, t: Theme) -> Self {
        Self {
            ui,
            x: r.left() + 23.,
            y: top + 8.,
            w: r.width() - 46.,
            t,
            anchor: None,
            found: None,
            parent: None,
            index: 0,
        }
    }
    fn next(&mut self) -> usize {
        self.index += 1;
        self.index
    }
    pub(super) fn mark(&mut self, label: &str, row: Rect) {
        if self.anchor == Some(label) && self.found.is_none() {
            self.found = Some(row);
        } else if let Some(target) = self.anchor.and_then(catalog::parent)
            && (target == label
                || (self.parent.is_none() && catalog::parent(target) == Some(label)))
        {
            self.parent = Some(row);
        }
    }
    pub fn header(&mut self, s: &str) {
        self.mark(s, xy(self.x, self.y, self.w, 36.));
        text(
            self.ui.painter(),
            pos2(self.x, self.y + 17.),
            Align2::LEFT_CENTER,
            s,
            bold(13.),
            self.t.accent,
        );
        self.y += 38.;
    }
    pub fn note(&mut self, s: &str) {
        let p = self.ui.painter();
        let g = p.layout(s.into(), normal(13.), self.t.dim, self.w);
        let h = g.size().y;
        p.galley(pos2(self.x, self.y + 5.), g, self.t.dim);
        self.y += h + 16.;
    }
    pub fn row(&mut self, h: f32) -> Rect {
        let r = xy(self.x, self.y, self.w, h);
        self.y += h + 5.;
        r
    }
    pub fn switch(&mut self, title: &str, subtitle: &str, value: &mut bool) -> bool {
        let id = self.next();
        let t = self.t;
        let row = self.row(if subtitle.is_empty() { 44. } else { 61. });
        self.mark(title, row);
        let p = self.ui.painter();
        let right = row.right_center() - vec2(24., 0.);
        if self.ui.rect_contains_pointer(row) {
            p.rect_filled(row.expand2(vec2(7., 0.)), 9, t.hover);
        }
        let w = row.width() - 54.;
        let primary = row.left_center() - vec2(0., if subtitle.is_empty() { 0. } else { 10. });
        line(p, primary, w, title, normal(14.5), t.text);
        if !subtitle.is_empty() {
            line(
                p,
                row.left_center() + vec2(0., 11.),
                w,
                subtitle,
                normal(12.),
                t.dim,
            );
        }
        let response = hit(
            self.ui,
            ("pref", id),
            xy(row.left(), row.top(), w, row.height()),
        );
        if response.clicked() {
            *value = !*value;
        }
        let changed = toggle(self.ui, ("switch", id), centered(right, 48., 38.), value, t);
        response.clicked() || changed
    }
    pub fn slider(
        &mut self,
        label: &str,
        number: String,
        v: &mut f32,
        range: std::ops::RangeInclusive<f32>,
        step: f64,
    ) {
        let t = self.t;
        let r = self.row(66.);
        self.mark(label, r);
        text(
            self.ui.painter(),
            r.left_top() + vec2(0., 14.),
            Align2::LEFT_CENTER,
            label,
            normal(14.5),
            t.text,
        );
        text(
            self.ui.painter(),
            r.right_top() + vec2(0., 14.),
            Align2::RIGHT_CENTER,
            number,
            bold(13.),
            t.accent,
        );
        let slider_rect = xy(r.left(), r.top() + 28., r.width(), 32.);
        let id = self.next();
        let mut ui = child(self.ui, ("slider", id), slider_rect);
        ui.spacing_mut().slider_width = slider_rect.width();
        ui.spacing_mut().interact_size.y = 25.;
        // Retain egui's focus, keyboard steps, pointer capture and accessibility.
        // Only the rail and thumb are drawn by this form.
        ui.set_opacity(0.);
        let response = ui
            .place(
                slider_rect,
                Slider::new(v, range.clone())
                    .step_by(step)
                    .handle_shape(egui::style::HandleShape::Circle)
                    .show_value(false),
            )
            .on_hover_cursor(CursorIcon::PointingHand);
        if response.is_pointer_button_down_on() || response.drag_stopped() {
            response.request_focus();
        }
        response.widget_info(|| WidgetInfo::slider(ui.is_enabled(), *v as f64, label));
        if response.changed() {
            self.ui.ctx().request_repaint();
        }
        if !self.ui.is_rect_visible(response.rect) {
            return;
        }
        let p = self.ui.painter();
        let radius = response.rect.height() / 2.5;
        let start = response.rect.left() + radius;
        let end = response.rect.right() - radius;
        let x = egui::remap_clamp(*v, range, start..=end);
        let center = pos2(x, response.rect.center().y);
        let rail = xy(start, center.y - 2.5, (end - start).max(1.), 5.);
        p.rect_filled(rail, 3, mix(t.panel, t.soft, 0.27));
        if x > start {
            p.rect_filled(xy(start, rail.top(), x - start, 5.), 3, t.action);
        }
        let hot = response.dragged() || response.hovered();
        let size = if hot { 10. } else { 9. };
        if hot || response.has_focus() {
            p.circle_filled(center, size + 4., alpha(t.accent, 39));
        }
        p.circle_filled(
            center + vec2(0., 1.25),
            size + 0.7,
            Color32::from_black_alpha(32),
        );
        p.circle(
            center,
            size,
            Color32::WHITE,
            Stroke::new(
                1.,
                if hot || response.has_focus() {
                    t.accent
                } else {
                    mix(t.border, t.soft, 0.24)
                },
            ),
        );
    }
    pub fn choice(&mut self, label: &str, names: &[&str], selected: usize) -> Option<usize> {
        let id = self.next();
        let t = self.t;
        let r = self.row(70.);
        self.mark(label, r);
        text(
            self.ui.painter(),
            r.left_top() + vec2(0., 14.),
            Align2::LEFT_CENTER,
            label,
            normal(14.5),
            t.text,
        );
        let base = xy(r.left(), r.top() + 29., r.width(), 36.);
        self.ui.painter().rect_filled(base, 10, t.surface);
        let size = (base.width() - 4.) / names.len() as f32;
        let mut result = None;
        for (i, title) in names.iter().enumerate() {
            let item = xy(
                base.left() + 2. + size * i as f32,
                base.top() + 2.,
                size,
                base.height() - 4.,
            );
            let res = hit(self.ui, ("choice", id, i), item);
            if i == selected || res.hovered() {
                self.ui.painter().rect_filled(
                    item,
                    8,
                    if i == selected { t.action } else { t.hover },
                );
            }
            text(
                self.ui.painter(),
                item.center(),
                Align2::CENTER_CENTER,
                title,
                bold(if size < 96. { 11.8 } else { 13. }),
                if i == selected {
                    Color32::WHITE
                } else {
                    t.soft
                },
            );
            if res.clicked() {
                result = Some(i);
            }
        }
        result
    }
    pub fn show_when(&mut self, title: &str, v: &mut Visibility) {
        let values = [Visibility::Always, Visibility::Shift, Visibility::Never];
        let i = values.iter().position(|a| a == v).unwrap_or_default();
        if let Some(s) = self.choice(title, &["Всегда", "С Shift", "Скрыть"], i) {
            *v = values[s];
        }
    }
    pub fn item(&mut self, g: Icon, label: &str, danger: bool) -> bool {
        let anchor = self.anchor.take();
        let clicked = self.action(g, label, danger);
        self.anchor = anchor;
        clicked
    }
    pub fn action(&mut self, g: Icon, label: &str, danger: bool) -> bool {
        let id = self.next();
        let r = self.row(44.);
        self.mark(label, r);
        let res = hit(self.ui, ("action", id), r);
        let p = self.ui.painter();
        let t = self.t;
        if res.hovered() {
            p.rect_filled(r.expand2(vec2(7., 0.)), 10, t.hover);
        }
        icon(
            p,
            g,
            r.left_center() + vec2(11., 0.),
            19.,
            if danger { t.red } else { t.accent },
        );
        line(
            p,
            r.left_center() + vec2(33., 0.),
            r.width() - 57.,
            label,
            normal(14.3),
            if danger { t.red } else { t.text },
        );
        icon(p, Icon::Next, r.right_center() - vec2(10., 0.), 15., t.dim);
        res.clicked()
    }
    pub fn divider(&mut self) {
        self.y += 6.;
        self.ui.painter().hline(
            self.x..=self.x + self.w,
            self.y,
            Stroke::new(1., self.t.border),
        );
        self.y += 9.;
    }
}
