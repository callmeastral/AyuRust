use super::*;
use bar::pressed;

const HIDE: Duration = Duration::from_millis(2200);

fn resize(r: Rect, at: Pos2) -> Option<(ResizeDirection, CursorIcon)> {
    use ResizeDirection::*;
    if !r.contains(at) {
        return None;
    }
    let left = at.x - r.left();
    let right = r.right() - at.x;
    let top = at.y - r.top();
    let bottom = r.bottom() - at.y;
    Some(if top < 11. && left < 11. {
        (NorthWest, CursorIcon::ResizeNorthWest)
    } else if top < 11. && right < 11. {
        (NorthEast, CursorIcon::ResizeNorthEast)
    } else if bottom < 11. && left < 11. {
        (SouthWest, CursorIcon::ResizeSouthWest)
    } else if bottom < 11. && right < 11. {
        (SouthEast, CursorIcon::ResizeSouthEast)
    } else if top < 5. {
        (North, CursorIcon::ResizeNorth)
    } else if bottom < 5. {
        (South, CursorIcon::ResizeSouth)
    } else if left < 5. {
        (West, CursorIcon::ResizeWest)
    } else if right < 5. {
        (East, CursorIcon::ResizeEast)
    } else {
        return None;
    })
}

fn shade(p: &Painter, r: Rect, top: bool) {
    let clear = Color32::TRANSPARENT;
    let black = alpha(Color32::BLACK, 211);
    let (a, b) = if top { (black, clear) } else { (clear, black) };
    let mut mesh = Mesh::default();
    mesh.colored_vertex(r.left_top(), a);
    mesh.colored_vertex(r.right_top(), a);
    mesh.colored_vertex(r.left_bottom(), b);
    mesh.colored_vertex(r.right_bottom(), b);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 2, 3);
    p.add(Shape::mesh(mesh));
}

impl Window {
    fn switch(&mut self, ctx: &Context, native: bool) {
        self.return_to_mini = true;
        self.mode = match self.mode {
            Mode::Full => Mode::Mini,
            Mode::Mini => Mode::Full,
        };
        self.awake = Instant::now();
        if native {
            let full = self.mode == Mode::Full;
            ctx.send_viewport_cmd(ViewportCommand::Fullscreen(full));
            ctx.send_viewport_cmd(ViewportCommand::WindowLevel(if full {
                WindowLevel::Normal
            } else {
                WindowLevel::AlwaysOnTop
            }));
            ctx.request_repaint_of(ViewportId::ROOT);
        }
    }
    fn escape(&mut self, ctx: &Context, native: bool) {
        if self.mode == Mode::Full && self.return_to_mini {
            self.switch(ctx, native);
        } else {
            self.action = Some(Action::Return);
        }
    }
    pub(super) fn show(&mut self, ui: &mut Ui, t: Theme, native: bool) {
        let r = ui.max_rect();
        let p = ui.painter().clone();
        p.rect_filled(r, 0, Color32::BLACK);
        let Some(m) = self.player.as_mut() else {
            return;
        };
        if !r.is_finite() || r.width() < 160. || r.height() < 90. {
            return;
        }
        let moving = ui.input(|i| {
            i.pointer.any_down()
                || i.events.iter().any(|e| {
                    matches!(
                        e,
                        egui::Event::PointerMoved(_)
                            | egui::Event::PointerButton { .. }
                            | egui::Event::Key { pressed: true, .. }
                            | egui::Event::MouseWheel { .. }
                    )
                })
        });
        if moving || Popup::is_any_open(ui.ctx()) {
            self.awake = Instant::now();
        }
        m.advance(ui.ctx());
        let always = m.paused || !m.error.is_empty();
        let controls = always || self.awake.elapsed() < HIDE;
        if controls && !always {
            ui.ctx()
                .request_repaint_after(HIDE.saturating_sub(self.awake.elapsed()));
        }
        let full = self.mode == Mode::Full;
        if !m.error.is_empty() {
            let g = p.layout(
                m.error.clone(),
                normal(14.),
                Color32::WHITE,
                r.width() - 48.,
            );
            p.galley(r.center() - g.size() / 2., g, Color32::WHITE);
        } else {
            m.paint(&p, r, self.round);
        }
        let canvas = ui.interact(r, ui.scope_id().with("canvas"), Sense::click_and_drag());
        if canvas.clicked() && m.error.is_empty() {
            m.toggle(ui.ctx());
        }
        let mut switch = canvas.double_clicked();
        m.keyboard(ui);
        if controls {
            shade(&p, xy(r.left(), r.top(), r.width(), 77.), true);
            shade(&p, xy(r.left(), r.bottom() - 96., r.width(), 96.), false);
            let t = Theme {
                soft: Color32::WHITE,
                surface: alpha(Color32::WHITE, 65),
                selected: alpha(rgb(0x182435), 225),
                ..t
            };
            let y = r.top() + 27.;
            if icon_button(
                ui,
                "restore-in-chat",
                pos2(r.left() + 27., y),
                Icon::RestoreView,
                "Вернуть в клиент",
                t,
            )
            .clicked()
            {
                self.action = Some(Action::Return);
            }
            switch |= icon_button(
                ui,
                "toggle-mode",
                pos2(r.right() - 71., y),
                if full {
                    Icon::PictureInPicture
                } else {
                    Icon::FullView
                },
                if full {
                    "Поверх окон   P"
                } else {
                    "На весь экран   F"
                },
                t,
            )
            .clicked();
            if icon_button(
                ui,
                "close-player",
                pos2(r.right() - 27., y),
                Icon::Close,
                "Закрыть видео",
                t,
            )
            .clicked()
            {
                self.action = Some(Action::Close);
            }
            let inset = (r.width() * 0.035).clamp(14., 45.);
            m.controls(ui, r.shrink2(vec2(inset, 9.)), t, false);
        } else if full && ui.rect_contains_pointer(r) {
            ui.ctx().set_cursor_icon(CursorIcon::None);
        }
        if !full && native && !Popup::is_any_open(ui.ctx()) {
            if let Some((direction, cursor)) = ui
                .input(|i| i.pointer.hover_pos())
                .and_then(|pt| resize(r, pt))
            {
                ui.ctx().set_cursor_icon(cursor);
                if ui.input(|i| i.pointer.primary_pressed()) {
                    ui.ctx()
                        .send_viewport_cmd(ViewportCommand::BeginResize(direction));
                }
            } else if canvas.drag_started_by(PointerButton::Primary) {
                ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
            }
        }
        if pressed(ui, Key::Escape) {
            self.escape(ui.ctx(), native);
        } else if switch || pressed(ui, Key::F) || (full && pressed(ui, Key::P)) {
            self.switch(ui.ctx(), native);
        } else if !full && pressed(ui, Key::P) {
            self.action = Some(Action::Return);
        }
    }
}

#[cfg(test)]
#[test]
fn resize_corners_take_priority_over_edges_and_playback() {
    use ResizeDirection::*;
    let r = xy(0., 0., 320., 212.);
    for (x, y, dir) in [
        (4., 3., NorthWest),
        (319., 5., NorthEast),
        (319., 211., SouthEast),
        (4., 205., SouthWest),
        (50., 0., North),
        (320., 110., East),
        (211., 210., South),
        (0., 88., West),
    ] {
        assert!(resize(r, pos2(x, y)).is_some_and(|(d, _)| d == dir));
    }
    assert!(resize(r, r.center()).is_none());
    assert!(resize(r, pos2(-2., -4.)).is_none());
}
