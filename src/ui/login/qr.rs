//! Draw in physical pixels even on fractional DPI monitors. A single mesh
//! avoids antialiasing internal seams and keeps the quiet zone uniform.
use super::*;

const BORDER: usize = 4;

struct Layout {
    square: Rect,
    unit: f32,
}
impl Layout {
    fn new(area: Rect, modules: usize, scale: f32) -> Self {
        let count = (modules + 2 * BORDER) as f32;
        let size = area.width().min(area.height());
        let pitch = (size * scale / count).floor().max(1.);
        let side = pitch * count;
        let origin = (area.center().to_vec2() * scale - Vec2::splat(side * 0.5)).round() / scale;
        Self {
            square: Rect::from_min_size(origin.to_pos2(), Vec2::splat(side / scale)),
            unit: pitch / scale,
        }
    }
}

fn draw(p: &Painter, area: Rect, modules: usize, bits: &[bool]) {
    let Layout { square, unit } = Layout::new(area, modules, p.pixels_per_point());
    p.rect_filled(square, 12, Color32::WHITE);
    let mut mesh = Mesh::default();
    let start = square.min + Vec2::splat(BORDER as f32 * unit);
    for (row, line) in bits.chunks_exact(modules).enumerate() {
        let mut j = 0;
        while j < line.len() {
            if !line[j] {
                j += 1;
                continue;
            }
            let left = j;
            while j < line.len() && line[j] {
                j += 1
            }
            let from = start + vec2(left as f32, row as f32) * unit;
            let to = start + vec2(j as f32, (row + 1) as f32) * unit;
            mesh.add_colored_rect(Rect::from_min_max(from, to), Color32::BLACK);
        }
    }
    p.add(mesh);
}

pub(super) fn panel(
    ui: &mut Ui,
    area: Rect,
    modules: usize,
    bits: &[bool],
    expires: i64,
    sample: bool,
    t: Theme,
) {
    let p = ui.painter().clone();
    let left = expires.saturating_sub(chrono::Utc::now().timestamp());
    let status = if left > 0 {
        draw(&p, area, modules, bits);
        if sample {
            "Проверка сканирования · без входа".into()
        } else {
            format!("Обновление через {left} с")
        }
    } else {
        ui.place(
            centered(area.center(), 42., 42.),
            Spinner::new().size(30.).color(t.accent),
        );
        "Обновляем QR-код…".into()
    };
    text(
        &p,
        area.center_bottom() + vec2(0., 13.),
        Align2::CENTER_CENTER,
        status,
        normal(13.),
        t.dim,
    );
    ui.ctx().request_repaint_after_secs(0.5);
}

pub(super) fn space(ui: &Ui) -> bool {
    !Popup::is_any_open(ui.ctx()) && ui.input(|i|i.events.iter().any(|e|matches!(e,Event::Key{key:Key::Space,pressed:true,repeat:false,modifiers,..} if modifiers.is_none())))
}
impl Access {
    pub(super) fn zoomed_qr(&mut self, ui: &mut Ui, r: Rect, t: Theme) -> UserAction {
        let Step::Qr {
            modules,
            bits,
            expires,
        } = &self.step
        else {
            return UserAction::None;
        };
        let side = (r.width() - 40.).min(r.height() - 162.).max(80.);
        let center = r.center() + vec2(0., -22.);
        let area = centered(center, side, side);
        text(
            ui.painter(),
            area.center_top() - vec2(0., 29.),
            Align2::CENTER_CENTER,
            "Вход по QR-коду",
            bold(21.),
            t.text,
        );
        panel(ui, area, *modules, bits, *expires, self.qr_sample, t);
        let zoom = hit(ui, "qr-restore", area).on_hover_cursor(CursorIcon::ZoomOut);
        let back = icon_button(
            ui,
            "qr-exit",
            r.right_top() + vec2(-34., 31.),
            Icon::RestoreView,
            "Обычный размер · Esc",
            t,
        );
        if zoom.clicked() || back.clicked() || space(ui) || ui.input(|i| i.key_pressed(Key::Escape))
        {
            self.qr_large = false;
        }
        if button(
            ui,
            "zoom-phone",
            centered(
                area.center_bottom() + vec2(0., 61.),
                (r.width() - 48.).min(336.),
                43.,
            ),
            "Войти по номеру телефона",
            false,
            t,
        )
        .clicked()
        {
            self.by_phone = true;
            self.qr_large = false;
            return UserAction::Cancel;
        }
        UserAction::None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn square_and_module_edges_land_on_device_pixel_boundaries() {
        for side in [208., 232., 256., 272.] {
            for scale in [1., 1.1, 1.25, 1.5, 1.75, 2., 2.25, 2.5, 3.] {
                for n in [21, 29, 33, 37, 41, 53, 177] {
                    let rect = xy(57.31, 18.67, side, side);
                    let Layout { square, unit } = Layout::new(rect, n, scale);
                    assert!(rect.expand(0.6).contains_rect(square));
                    assert!(unit * scale >= 0.99);
                    for x in [
                        square.left(),
                        square.top(),
                        square.right(),
                        square.bottom(),
                        unit,
                    ] {
                        assert!((x * scale - (x * scale).round()).abs() < 0.001);
                    }
                    assert!((square.width() - (n + 8) as f32 * unit).abs() < 0.001);
                }
            }
        }
    }
}
