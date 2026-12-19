use super::*;
use std::io::Read;

pub(super) struct Photo {
    texture: TextureHandle,
    image: Arc<ColorImage>,
    offset: Vec2,
    zoom: f32,
}

pub(in crate::ui::home) fn pick() -> Result<Option<ColorImage>, String> {
    const MAX: u64 = 24 * 1024 * 1024;
    let Some(path) = rfd::FileDialog::new()
        .set_title("Выберите фотографию")
        .add_filter("Изображение", &["jpg", "jpeg", "png", "webp", "bmp"])
        .pick_file()
    else {
        return Ok(None);
    };
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .map_err(|_| "Не удалось открыть изображение")?
        .take(MAX + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "Ошибка чтения изображения")?;
    if bytes.len() as u64 > MAX {
        return Err("Выберите изображение размером до 24 МБ".into());
    }
    crate::telegram::decode_image(&bytes, 2048)
        .map(Some)
        .map_err(|_| "Не удалось открыть изображение. Выберите JPEG, PNG или WebP".into())
}

fn corners(p: &Painter, r: Rect) {
    let mut mesh = Mesh::default();
    let color = alpha(Color32::BLACK, 139);
    for i in 0..=96 {
        let a = Vec2::angled(i as f32 * std::f32::consts::TAU / 96.);
        let edge = a * (r.width() / 2.);
        mesh.colored_vertex(r.center() + edge, color);
        mesh.colored_vertex(r.center() + edge / a.x.abs().max(a.y.abs()), color);
        if i > 0 {
            let j = i * 2;
            mesh.add_triangle(j - 2, j - 1, j);
            mesh.add_triangle(j, j - 1, j + 1);
        }
    }
    p.add(Shape::mesh(mesh));
    p.circle_stroke(
        r.center(),
        r.width() / 2.,
        Stroke::new(1.4, alpha(Color32::WHITE, 185)),
    );
}
impl Photo {
    fn crop(&self) -> Crop {
        let [w, h] = self.image.resolution();
        Crop::square(w, h, self.zoom, [self.offset.x, self.offset.y])
    }
    fn clamp(&mut self) {
        let [width, height] = self.image.resolution();
        let side = self.crop().size as f32;
        let max = (vec2(width as f32, height as f32) / side - Vec2::splat(1.)) * 0.5;
        self.offset = self.offset.clamp(-max, max);
    }
}

impl Desk {
    pub(in crate::ui::home) fn photo_loaded(&mut self, ctx: &Context, image: ColorImage) {
        if image.width().min(image.height()) < 32 {
            self.notify("Фотография слишком маленькая");
            return;
        }
        let texture = ctx.load_texture("avatar-preview", image.clone(), TextureOptions::LINEAR);
        self.account.photo = Some(Photo {
            image: Arc::new(image),
            texture,
            zoom: 1.,
            offset: Vec2::ZERO,
        });
    }
    fn browse(&mut self, ctx: &Context) {
        let (tx, rx) = mpsc::channel();
        let context = ctx.clone();
        if std::thread::Builder::new()
            .name("ayu-choose-portrait".into())
            .spawn(move || {
                let result = pick();
                let _ = tx.send(result);
                context.request_repaint();
            })
            .is_ok()
        {
            self.account.picker = Some(rx);
        } else {
            self.notify("Не удалось открыть выбор файла");
        }
    }
    pub(super) fn portrait_form(&mut self, ui: &mut Ui, r: Rect, t: Theme) {
        let ctx = ui.ctx().clone();
        let p = ui.painter().clone();
        if let Some(rx) = &self.account.picker {
            let result = rx.try_recv();
            if matches!(result, Err(mpsc::TryRecvError::Empty)) {
                text(
                    &p,
                    r.center(),
                    Align2::CENTER_CENTER,
                    "Выбор файла…",
                    normal(14.),
                    t.dim,
                );
                ctx.request_repaint_after_secs(0.4);
                return;
            }
            self.account.picker = None;
            match result {
                Ok(Ok(Some(im))) => self.photo_loaded(&ctx, im),
                Ok(Ok(None)) => (),
                Ok(Err(e)) => self.notify(e),
                Err(_) => self.notify("Выбор файла прерван"),
            }
        }
        let chat = self.account.chat;
        let me = chat == self.me;
        let target = if me {
            self.name.clone()
        } else {
            self.chats
                .get(&chat)
                .map_or_else(String::new, |c| c.title.clone())
        };
        line(
            &p,
            r.min + vec2(0., 10.),
            r.width(),
            format!("Фото  ·  {target}"),
            bold(14.),
            t.text,
        );
        let Some(photo) = &mut self.account.photo else {
            let center = r.center() - vec2(0., 76.);
            p.circle_filled(center, 52., t.selected);
            icon(&p, Icon::Camera, center, 44., t.accent);
            text(
                &p,
                center + vec2(0., 83.),
                Align2::CENTER_CENTER,
                "JPEG, PNG, WebP или BMP до 24 МБ",
                normal(14.),
                t.dim,
            );
            if button(
                ui,
                "browse",
                centered(center + vec2(0., 140.), 235., 44.),
                "Выбрать файл",
                true,
                t,
            )
            .clicked()
            {
                self.browse(&ctx);
            }
            return;
        };
        let side = (r.height() - 204.).min(r.width()).min(366.);
        let image = xy(
            (r.center().x - side * 0.5).round(),
            (r.top() + 34.).round(),
            side.round(),
            side.round(),
        );
        let response = ui
            .interact(image, ui.scope_id().with("drag-avatar"), Sense::drag())
            .on_hover_cursor(CursorIcon::Grab);
        if response.dragged() {
            photo.offset -= response.drag_delta() / side;
            photo.clamp();
        }
        let max_zoom = (photo.image.width().min(photo.image.height()) as f32 / 32.).clamp(1., 6.);
        let controls = xy(r.left(), image.bottom() + 9., r.width(), 38.);
        let mut slider = child(ui, "zoom-controls", controls.shrink2(vec2(6., 2.)));
        slider.spacing_mut().slider_width = controls.width() - 100.;
        slider.horizontal_centered(|ui| {
            ui.add(Slider::new(&mut photo.zoom, 1.0..=max_zoom).show_value(false));
            ui.label(format!("{:.0} %", photo.zoom * 100.));
        });
        if icon_button(
            ui,
            "restore-zoom",
            controls.right_center() - vec2(18., 0.),
            Icon::Refresh,
            "В центр",
            t,
        )
        .clicked()
        {
            photo.offset = Vec2::ZERO;
            photo.zoom = 1.;
        }
        photo.clamp();
        let [w, h] = photo.image.resolution();
        let crop = photo.crop();
        let scaled = vec2(1. / w as f32, 1. / h as f32);
        let uv = Rect::from_min_size(
            pos2(crop.x as f32 * scaled.x, crop.y as f32 * scaled.y),
            scaled * crop.size as f32,
        );
        p.rect_filled(image, 0, Color32::WHITE);
        p.image(photo.texture.id(), image, uv, Color32::WHITE);
        corners(&p, image);
        text(
            &p,
            controls.center_bottom() + vec2(0., 14.),
            Align2::CENTER_CENTER,
            "Перетащите фото, чтобы выбрать область",
            normal(13.),
            t.dim,
        );
        let bottom = xy(r.left(), r.bottom() - 42., r.width(), 42.);
        let label = if self.profile.is_none() {
            "Применить в деморежиме"
        } else if me {
            "Установить в профиле"
        } else {
            "Изменить для всех"
        };
        if button(ui, "set-avatar", bottom, label, true, t).clicked() {
            let source = photo.image.clone();
            self.edit_request(Request::SetPhoto { chat, source, crop });
            return;
        }
        if button(
            ui,
            "another",
            bottom.translate(vec2(0., -51.)),
            "Выбрать другой файл",
            false,
            t,
        )
        .clicked()
        {
            self.browse(&ctx);
        }
    }
}
