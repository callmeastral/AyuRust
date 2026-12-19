use super::*;
use crate::photo::{Edit, Plan};

pub(in crate::ui::home) struct Cropper {
    id: u64,
    chat: ChatId,
    stage: Stage,
}
type Loaded = Result<(Edit, ColorImage), String>;
enum Stage {
    Reading(mpsc::Receiver<Loaded>),
    Ready(Box<Canvas>),
}
const PRESETS: [(&str, Option<[u32; 2]>); 6] = [
    ("Всё", None),
    ("1:1", Some([1, 1])),
    ("4:3", Some([4, 3])),
    ("3:4", Some([3, 4])),
    ("16:9", Some([16, 9])),
    ("9:16", Some([9, 16])),
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct State {
    plan: Plan,
    ratio: usize,
}

#[derive(Clone, Copy)]
struct Drag {
    anchor: Pos2,
    start: State,
    grip: [i32; 2],
}

struct Canvas {
    edit: Edit,
    tex: TextureHandle,
    current: State,
    undo: VecDeque<State>,
    redo: Vec<State>,
    drag: Option<Drag>,
}
impl Cropper {
    #[cfg(test)]
    pub(in crate::ui::home) fn preview(&self) -> Option<Plan> {
        if let Stage::Ready(editor) = &self.stage {
            Some(editor.current.plan)
        } else {
            None
        }
    }
    fn load(ctx: &Context, chat: ChatId, file: Upload) -> Result<Self, String> {
        let (tx, rx) = mpsc::channel();
        let wake = ctx.clone();
        let id = file.id;
        std::thread::Builder::new()
            .name("ayu-photo".into())
            .spawn(move || {
                let result = std::panic::catch_unwind(|| crate::photo::open(&file))
                    .map_err(|_| "Не удалось прочитать фотографию".to_owned())
                    .and_then(|v| v.map_err(|e| e.to_string()));
                if tx.send(result).is_ok() {
                    wake.request_repaint();
                }
            })
            .map_err(|_| "Не удалось открыть редактор")?;
        Ok(Self {
            id,
            chat,
            stage: Stage::Reading(rx),
        })
    }
    fn poll(&mut self, ctx: &Context) -> Result<(), String> {
        if let Stage::Reading(rx) = &self.stage {
            let (edit, pixels) = match rx.try_recv() {
                Ok(v) => v?,
                Err(mpsc::TryRecvError::Empty) => return Ok(()),
                Err(_) => return Err("Открытие прервано".into()),
            };
            let current = State {
                plan: edit.plan,
                ratio: 0,
            };
            self.stage = Stage::Ready(Box::new(Canvas {
                edit,
                tex: ctx.load_texture("attachment-original", pixels, TextureOptions::LINEAR),
                current,
                undo: VecDeque::new(),
                redo: vec![],
                drag: None,
            }));
        }
        Ok(())
    }
}
fn grip(area: Rect, p: Pos2) -> [i32; 2] {
    let edge = |v: f32, lo: f32, hi: f32| {
        let radius = ((hi - lo) * 0.25).clamp(4., 15.);
        if v < lo + radius {
            -1
        } else if v > hi - radius {
            1
        } else {
            0
        }
    };
    [
        edge(p.x, area.left(), area.right()),
        edge(p.y, area.top(), area.bottom()),
    ]
}
fn drag_to(start: State, [gx, gy]: [i32; 2], delta: Vec2) -> Plan {
    let mut plan = start.plan;
    let [width, height] = plan.view().map(|n| n as i32);
    let [x, y, w, h] = plan.area.map(|n| n as i32);
    let (dx, dy) = (
        delta.x.clamp(-1.0e6, 1.0e6).round() as i32,
        delta.y.clamp(-1.0e6, 1.0e6).round() as i32,
    );
    if gx == 0 && gy == 0 {
        plan.area[0] = (x + dx).clamp(0, width - w) as u32;
        plan.area[1] = (y + dy).clamp(0, height - h) as u32;
        return plan;
    }
    // With a fixed aspect ratio, anchor the opposite corner (or the middle
    // of the opposite side). The effective limits are the original bounds.
    let anchor = |v: i32, z: i32, g: i32| {
        if g < 0 {
            v + z
        } else if g > 0 {
            v
        } else {
            v + z / 2
        }
    };
    let max_len = |a: i32, total: i32, g: i32| {
        if g < 0 {
            a
        } else if g > 0 {
            total - a
        } else {
            (a * 2 + 1).min((total - a) * 2).min(total)
        }
    };
    let ax = anchor(x, w, gx);
    let ay = anchor(y, h, gy);
    let max_w = max_len(ax, width, gx).max(1);
    let max_h = max_len(ay, height, gy).max(1);
    let mut sx = (w + dx * gx).clamp(1, max_w);
    let mut sy = (h + dy * gy).clamp(1, max_h);
    if let Some([a, b]) = PRESETS[start.ratio].1 {
        let a = a as f32;
        let b = b as f32;
        let k = if gx == 0 {
            sy as f32 / b
        } else if gy == 0 {
            sx as f32 / a
        } else {
            (sx as f32 * a + sy as f32 * b) / (a * a + b * b)
        };
        let k = k
            .max(1. / a.min(b))
            .min(max_w as f32 / a)
            .min(max_h as f32 / b);
        sx = ((k * a).round() as i32).clamp(1, max_w);
        sy = ((k * b).round() as i32).clamp(1, max_h);
    }
    let place = |a: i32, z: i32, g: i32, total: i32| {
        let p = if g < 0 {
            a - z
        } else if g > 0 {
            a
        } else {
            a - z / 2
        };
        p.clamp(0, total - z) as u32
    };
    plan.area = [
        place(ax, sx, gx, width),
        place(ay, sy, gy, height),
        sx as u32,
        sy as u32,
    ];
    plan
}
impl Canvas {
    fn remember(&mut self, old: State) {
        if old == self.current {
            return;
        }
        if self.undo.len() == 48 {
            self.undo.pop_front();
        }
        self.undo.push_back(old);
        self.redo.clear();
    }
    fn back(&mut self) {
        if let Some(item) = self.undo.pop_back() {
            self.redo.push(self.current);
            self.current = item;
        }
    }
    fn forward(&mut self) {
        if let Some(item) = self.redo.pop() {
            self.undo.push_back(self.current);
            self.current = item;
        }
    }
    fn picture(&mut self, ui: &mut Ui, viewport: Rect, t: Theme) {
        let p = ui.painter();
        p.rect_filled(
            viewport,
            14,
            if t.dark { rgb(0x101520) } else { rgb(0xdde5f0) },
        );
        let dims = self.current.plan.view().map(|n| n as f32);
        let size = vec2(dims[0], dims[1]);
        let room = viewport.shrink(11.);
        let k = (room.width() / size.x)
            .min(room.height() / size.y)
            .max(0.0001);
        let image = Rect::from_center_size(room.center(), size * k);
        let mut mesh = Mesh::with_texture(self.tex.id());
        for (pos, coord) in [
            (image.left_top(), [0., 0.]),
            (image.right_top(), [1., 0.]),
            (image.right_bottom(), [1., 1.]),
            (image.left_bottom(), [0., 1.]),
        ] {
            let [u, v] = self.current.plan.uv(coord);
            mesh.vertices.push(epaint::Vertex {
                pos,
                uv: pos2(u, v),
                color: Color32::WHITE,
            });
        }
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(0, 2, 3);
        p.add(Shape::mesh(mesh));
        let rect = |plan: Plan| {
            let [x, y, w, h] = plan.area.map(|n| n as f32);
            Rect::from_min_size(image.min + vec2(x, y) * k, vec2(w, h) * k)
        };
        let mut cut = rect(self.current.plan);
        let resp = ui.interact(
            image.expand(9.),
            ui.scope_id().with("move-crop"),
            Sense::drag(),
        );
        if let Some(pos) = resp.hover_pos() {
            let cursor = match grip(cut, pos) {
                [0, 0] => CursorIcon::Move,
                [0, _] => CursorIcon::ResizeVertical,
                [_, 0] => CursorIcon::ResizeHorizontal,
                [a, b] if a == b => CursorIcon::ResizeNwSe,
                _ => CursorIcon::ResizeNeSw,
            };
            ui.ctx().set_cursor_icon(cursor);
        }
        if resp.drag_started()
            && let Some(anchor) = ui.input(|i| i.pointer.press_origin())
        {
            self.drag = Some(Drag {
                start: self.current,
                anchor,
                grip: grip(cut, anchor),
            });
        }
        if let Some(drag) = self.drag {
            if let Some(pos) = ui.input(|i| i.pointer.interact_pos()) {
                self.current.plan = drag_to(drag.start, drag.grip, (pos - drag.anchor) / k);
                cut = rect(self.current.plan);
            }
            if resp.drag_stopped() || !ui.input(|i| i.pointer.primary_down()) {
                self.remember(drag.start);
                self.drag = None;
            }
        }
        for r in [
            Rect::from_min_max(image.min, pos2(image.right(), cut.top())),
            Rect::from_min_max(pos2(image.left(), cut.bottom()), image.max),
            Rect::from_min_max(pos2(image.left(), cut.top()), cut.left_bottom()),
            Rect::from_min_max(cut.right_top(), pos2(image.right(), cut.bottom())),
        ] {
            if r.is_positive() {
                p.rect_filled(r, 0, alpha(Color32::BLACK, 150));
            }
        }
        let white = Color32::WHITE;
        let border = Stroke::new(1., alpha(white, 217));
        if cut.width().min(cut.height()) >= 50. {
            let guide = Stroke::new(1., alpha(white, if self.drag.is_some() { 144 } else { 74 }));
            for q in [1. / 3., 2. / 3.] {
                p.hline(cut.x_range(), cut.top() + cut.height() * q, guide);
                p.vline(cut.left() + cut.width() * q, cut.y_range(), guide);
            }
        }
        p.rect_stroke(cut, 1, border, StrokeKind::Middle);
        let len = (cut.width().min(cut.height()) * 0.28).min(17.);
        for x in [-1., 1.] {
            for y in [-1., 1.] {
                let pt = cut.center() + cut.size() * vec2(x, y) * 0.5;
                let points = vec![pt - vec2(x * len, 0.), pt, pt - vec2(0., y * len)];
                p.add(Shape::line(
                    points.clone(),
                    Stroke::new(5., alpha(Color32::BLACK, 84)),
                ));
                p.add(Shape::line(points, Stroke::new(3., white)));
            }
        }
        let [w, h] = self.current.plan.output();
        let at = pos2(
            viewport.center().x,
            (image.bottom() - 24.).max(viewport.top() + 23.),
        );
        p.rect_filled(centered(at, 116., 25.), 12, alpha(Color32::BLACK, 155));
        text(
            p,
            at,
            Align2::CENTER_CENTER,
            format!("{w} × {h}"),
            bold(12.),
            white,
        );
    }
}

#[derive(PartialEq)]
enum Choice {
    Cancel,
    Apply,
    Keep,
}
impl Canvas {
    fn controls(&mut self, ui: &mut Ui, r: Rect, t: Theme) -> Choice {
        let viewport = Rect::from_min_max(r.min, r.max - vec2(0., 148.));
        self.picture(ui, viewport, t);
        let top = viewport.bottom() + 9.;
        let cell = (r.width() + 5.) / (PRESETS.len() as f32);
        let old = self.current;
        for (i, (name, aspect)) in PRESETS.iter().enumerate() {
            let card = xy(r.left() + i as f32 * cell, top, cell - 5., 34.);
            let resp = hit(ui, ("ratio", i), card);
            let active = self.current.ratio == i
                && (i != 0 || self.current.plan.output() == self.current.plan.view());
            let bg = if active {
                t.selected
            } else if resp.hovered() {
                t.hover
            } else {
                t.surface
            };
            ui.painter().rect_filled(card, 9, bg);
            text(
                ui.painter(),
                card.center(),
                Align2::CENTER_CENTER,
                *name,
                bold(13.),
                if active { t.accent } else { t.soft },
            );
            if resp.clicked() {
                self.current.ratio = i;
                self.current.plan.fit(*aspect);
            }
        }
        let at = pos2(r.left() + 19., top + 60.);
        if icon_button(ui, "rotate", at, Icon::Rotate, "Повернуть на 90°", t).clicked()
        {
            self.current.plan.rotate();
            self.current.ratio = match self.current.ratio {
                2 => 3,
                3 => 2,
                4 => 5,
                5 => 4,
                v => v,
            };
        }
        if icon_button(
            ui,
            "flip",
            at + vec2(41., 0.),
            Icon::Reflect,
            "Отразить по горизонтали",
            t,
        )
        .clicked()
        {
            self.current.plan.flip();
        }
        if button(
            ui,
            "clear",
            centered(pos2(r.center().x, at.y), 98., 32.),
            "Сбросить",
            false,
            t,
        )
        .clicked()
        {
            self.current.plan = self.current.plan.reset();
            self.current.ratio = 0;
        }
        self.remember(old);
        let ctrl = Modifiers::COMMAND;
        let mut undo = ui.input_mut(|i| i.consume_key(ctrl, Key::Z));
        let mut redo = ui.input_mut(|i| {
            i.consume_key(ctrl, Key::Y) || i.consume_key(ctrl | Modifiers::SHIFT, Key::Z)
        });
        for (id, x, glyph, hint, empty) in [
            (
                "undo",
                60.,
                Icon::Undo,
                "Отменить · Ctrl+Z",
                self.undo.is_empty(),
            ),
            (
                "redo",
                19.,
                Icon::Redo,
                "Повторить · Ctrl+Y",
                self.redo.is_empty(),
            ),
        ] {
            let c = pos2(r.right() - x, at.y);
            if empty {
                icon(ui.painter(), glyph, c, 19., alpha(t.dim, 100));
            } else if icon_button(ui, id, c, glyph, hint, t).clicked() {
                if id == "undo" {
                    undo = true;
                } else {
                    redo = true;
                }
            }
        }
        if self.drag.is_none() {
            if redo {
                self.forward();
            } else if undo {
                self.back();
            }
        }
        let cancel = xy(r.left(), r.bottom() - 43., r.width() * 0.36, 43.);
        if button(ui, "cancel", cancel, "Отмена", false, t).clicked() {
            return Choice::Cancel;
        }
        let submit = Rect::from_min_max(cancel.right_top() + vec2(10., 0.), r.max);
        if button(ui, "apply", submit, "Применить", true, t).clicked() {
            return Choice::Apply;
        }
        Choice::Keep
    }
}
impl Desk {
    pub(in crate::ui::home) fn adjust_photo(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        t: Theme,
        prefs: &Prefs,
        id: u64,
    ) {
        let Some(chat) = self.active else {
            self.sheet = Sheet::None;
            self.cropper = None;
            return;
        };
        let index = self
            .draft
            .files
            .iter()
            .position(|f| f.id == id && f.is_photo());
        let Some(index) = index.filter(|_| !prefs.streamer && !self.obscured) else {
            self.cropper = None;
            self.sheet = Sheet::Attachments;
            return;
        };
        let state = self.cropper.take().filter(|c| c.chat == chat && c.id == id);
        let prepared = state
            .map_or_else(
                || Cropper::load(ui.ctx(), chat, self.draft.files[index].clone()),
                Ok,
            )
            .and_then(|mut c| {
                c.poll(ui.ctx())?;
                Ok(c)
            });
        let mut cropper = match prepared {
            Err(e) => {
                self.sheet = Sheet::Attachments;
                self.notify(e);
                return;
            }
            Ok(c) => c,
        };
        match &mut cropper.stage {
            Stage::Reading(_) => {
                text(
                    ui.painter(),
                    r.center(),
                    Align2::CENTER_CENTER,
                    "Открываю фото…",
                    normal(14.),
                    t.soft,
                );
                ui.ctx().request_repaint_after_secs(0.18);
            }
            Stage::Ready(canvas) => match canvas.controls(ui, r, t) {
                Choice::Apply => {
                    if canvas.current.plan.valid() {
                        canvas.edit.plan = canvas.current.plan;
                        self.draft.files[index].set_edit(canvas.edit.clone());
                        self.changed();
                    }
                    self.sheet = Sheet::Attachments;
                    return;
                }
                Choice::Cancel => {
                    self.sheet = Sheet::Attachments;
                    return;
                }
                Choice::Keep => (),
            },
        }
        self.cropper = Some(cropper);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_handle_is_bounded_on_landscape_panorama_and_one_pixel_images() {
        for dim in [
            [1600, 930],
            [1, 1],
            [5, 1],
            [1, 9],
            [47, 1870],
            [1920, 1080],
        ] {
            for (i, (_, ratio)) in PRESETS.iter().enumerate() {
                let mut plan = Plan::full(dim);
                plan.fit(*ratio);
                for turn in 0..4 {
                    for gx in -1..=1 {
                        for gy in -1..=1 {
                            let ratio = if turn % 2 == 1 {
                                match i {
                                    2 => 3,
                                    3 => 2,
                                    4 => 5,
                                    5 => 4,
                                    _ => i,
                                }
                            } else {
                                i
                            };
                            for dx in [-9999., -90., 0., 27., 3333.] {
                                for dy in [-9999., -3., 0., 1800.] {
                                    let next =
                                        drag_to(State { plan, ratio }, [gx, gy], vec2(dx, dy));
                                    assert!(
                                        next.valid(),
                                        "{plan:?} {gx} {gy} {dx} {dy} => {next:?}"
                                    );
                                    if gx == 0 && gy == 0 {
                                        assert_eq!(next.output(), plan.output());
                                    }
                                    if let Some([a, b]) = PRESETS[ratio].1 {
                                        let [w, h] = next.output();
                                        assert!((w * b).abs_diff(h * a) <= a + b);
                                    }
                                }
                            }
                        }
                    }
                    plan.rotate();
                }
            }
        }
    }
}
