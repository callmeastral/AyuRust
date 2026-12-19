use super::*;
use crate::telegram::CardData;
use std::sync::Arc;

mod layout;
mod raster;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
struct Design {
    names: bool,
    dates: bool,
    photos: bool,
    quotes: bool,
    reactions: bool,
    reveal: bool,
    background: bool,
    dark: bool,
    accent: usize,
}
impl Design {
    fn initial(p: &Prefs) -> Self {
        Self {
            names: true,
            dates: true,
            photos: p.auto_photos,
            quotes: true,
            reactions: true,
            reveal: false,
            background: true,
            dark: p.dark,
            accent: p.accent,
        }
    }
}
struct Output {
    full: Arc<ColorImage>,
    texture: TextureHandle,
    revision: u64,
}
struct Work {
    style: Design,
    rx: mpsc::Receiver<Result<ColorImage, String>>,
}
#[derive(Default)]
pub(super) struct Snapshot {
    requested: Option<Ticket>,
    data: Option<Arc<CardData>>,
    design: Design,
    work: Option<Work>,
    ready: Option<Output>,
    problem: Option<String>,
    zoom: bool,
    picking: bool,
}

fn png_bytes(image: &ColorImage) -> image::ImageResult<Vec<u8>> {
    use image::ImageEncoder;
    let mut png = Vec::new();
    let pixels: Vec<u8> = image
        .pixels()
        .iter()
        .flat_map(|v| v.to_srgba_unmultiplied())
        .collect();
    image::codecs::png::PngEncoder::new(&mut png).write_image(
        &pixels,
        image.width() as u32,
        image.height() as u32,
        image::ExtendedColorType::Rgba8,
    )?;
    Ok(png)
}
fn preview_texture(ctx: &Context, image: Arc<ColorImage>) -> TextureHandle {
    let max = ctx.input(|i| i.max_texture_side).min(6000);
    let preview = if image.height() > max {
        let width = (max * image.width() / image.height()).max(1);
        let mut out = Vec::with_capacity(width * max);
        for y in 0..max {
            for x in 0..width {
                out.push(image[(x * image.width() / width, y * image.height() / max)]);
            }
        }
        Arc::new(ColorImage::new([width, max], out))
    } else {
        image
    };
    ctx.load_texture(
        "snapshot-preview",
        ImageData::Color(preview),
        TextureOptions::LINEAR,
    )
}
impl Snapshot {
    pub(super) fn live(&self) -> bool {
        self.requested.is_some() || self.data.is_some() || self.problem.is_some()
    }
    fn paint(&mut self, ctx: &Context, name: &str) {
        if let Some(work) = &self.work {
            let result = match work.rx.try_recv() {
                Ok(r) => r,
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after_secs(0.15);
                    return;
                }
                Err(mpsc::TryRecvError::Disconnected) => Err("Не удалось отрисовать снимок".into()),
            };
            if work.style == self.design {
                match result {
                    Ok(img) => {
                        let full = Arc::new(img);
                        let texture = preview_texture(ctx, full.clone());
                        self.ready = Some(Output {
                            full,
                            texture,
                            revision: rand::random(),
                        });
                    }
                    Err(e) => self.problem = Some(e),
                }
            }
            self.work = None;
        }
        if self.ready.is_some() || self.problem.is_some() {
            return;
        }
        let Some(data) = self.data.clone() else {
            return;
        };
        let style = self.design;
        let (tx, rx) = mpsc::channel();
        let name = name.to_owned();
        let repaint = ctx.clone();
        let task = std::thread::Builder::new()
            .name("ayu-card".into())
            .spawn(move || {
                let r = layout::render(&data, &name, style).map_err(|e| e.to_string());
                let _ = tx.send(r);
                repaint.request_repaint();
            });
        if task.is_ok() {
            self.work = Some(Work { style, rx });
        } else {
            self.problem = Some("Недостаточно ресурсов для создания снимка".into());
        }
    }
    fn options(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        t: Theme,
        spoiler: bool,
        photos: bool,
        multiple: bool,
    ) {
        let panel_width = r.width();
        let d = &mut self.design;
        let mut list = child(ui, "snapshot-style", r);
        ScrollArea::vertical().show(&mut list, |ui| {
            let w = ui.available_width().min(panel_width - 5.);
            let (label, _) = ui.allocate_exact_size(vec2(w, 25.), Sense::hover());
            line(
                ui.painter(),
                label.left_center(),
                w,
                "Оформление",
                bold(14.),
                t.text,
            );
            let (colors, _) = ui.allocate_exact_size(vec2(w, 41.), Sense::hover());
            for (i, (light, dark)) in ACCENTS.iter().copied().enumerate() {
                let at = colors.left_center() + vec2((i as f32 + 0.5) * w / 6., 0.);
                let color = rgb(if d.dark { light } else { dark });
                ui.painter().circle_filled(at, 10., color);
                if d.accent == i {
                    ui.painter().circle_stroke(at, 13., Stroke::new(1.5, color));
                }
                if hit(ui, ("card-accent", i), centered(at, 29., 30.)).clicked() {
                    d.accent = i;
                }
            }
            for (title, value, show) in [
                ("Тёмная тема", &mut d.dark, true),
                ("Фон", &mut d.background, true),
                ("Имена", &mut d.names, true),
                ("Дата и время", &mut d.dates, true),
                ("Фотографии", &mut d.photos, photos),
                ("Ответы", &mut d.quotes, multiple),
                ("Реакции", &mut d.reactions, true),
                ("Открыть спойлеры", &mut d.reveal, spoiler),
            ] {
                if !show {
                    continue;
                }
                let (row, _) = ui.allocate_exact_size(vec2(w, 36.), Sense::hover());
                line(
                    ui.painter(),
                    row.left_center(),
                    w - 53.,
                    title,
                    normal(14.),
                    t.soft,
                );
                if hit(
                    ui,
                    ("card-label", title),
                    xy(row.left(), row.top(), w - 49., 36.),
                )
                .clicked()
                {
                    *value = !*value;
                }
                toggle(
                    ui,
                    ("card-value", title),
                    centered(row.right_center() - vec2(24., 0.), 46., 31.),
                    value,
                    t,
                );
            }
        });
    }
}

impl Desk {
    fn shot_allowed(&self, chat: ChatId, ids: &[MsgId], prefs: &Prefs) -> bool {
        !self.obscured
            && !prefs.streamer
            && self.active == Some(chat)
            && self.chats.get(&chat).is_some_and(|c| !c.protected)
            && (1..=12).contains(&ids.len())
            && self.histories.get(&chat).is_some_and(|h| {
                ids.iter()
                    .all(|&id| h.get(id).is_some_and(Message::can_export))
            })
    }
    pub(super) fn clear_shot(&mut self) {
        if let Some(ticket) = self.snapshot.requested.take() {
            self.cancel_read(ticket);
        }
        self.snapshot = Snapshot::default();
    }
    pub(super) fn begin_shot(&mut self, chat: ChatId, mut ids: Vec<MsgId>, prefs: &Prefs) {
        ids.sort_unstable();
        ids.dedup();
        if ids.len() > 12 {
            self.notify("Для одного снимка выберите до 12 сообщений");
            return;
        }
        if !self.shot_allowed(chat, &ids, prefs) {
            self.notify("Снимок этих сообщений недоступен");
            return;
        }
        self.clear_shot();
        self.snapshot.design = Design::initial(prefs);
        self.sheet = Sheet::Export(chat, ids.clone());
        self.fetch_shot(chat, &ids);
    }
    fn fetch_shot(&mut self, chat: ChatId, ids: &[MsgId]) {
        if let Some(ticket) = self.snapshot.requested.take() {
            self.cancel_read(ticket);
        }
        self.snapshot.ready = None;
        self.snapshot.problem = None;
        self.snapshot.data = None;
        self.snapshot.work = None;
        let Design { photos, reveal, .. } = self.snapshot.design;
        self.snapshot.requested = Some(self.request(Request::Card {
            chat,
            ids: ids.to_vec(),
            photos,
            reveal,
        }));
    }
    pub(super) fn shot_result(
        &mut self,
        ticket: Ticket,
        result: Result<Reply, String>,
        prefs: &Prefs,
    ) {
        if self.snapshot.requested != Some(ticket) {
            return;
        }
        self.snapshot.requested = None;
        let Sheet::Export(chat, ids) = &self.sheet else {
            return;
        };
        if !self.shot_allowed(*chat, ids, prefs) {
            self.clear_shot();
            self.sheet = Sheet::None;
            return;
        }
        match result {
            Ok(Reply::Card(data))
                if data.messages.len() == ids.len()
                    && data
                        .messages
                        .iter()
                        .zip(ids)
                        .all(|(m, id)| m.chat == *chat && m.id == *id && m.can_export()) =>
            {
                self.snapshot.data = Some(Arc::new(data));
            }
            Err(e) => self.snapshot.problem = Some(e),
            _ => self.snapshot.problem = Some("Часть сообщений недоступна".into()),
        }
    }
    pub(super) fn shot_changed(&mut self, chat: ChatId, id: MsgId) {
        if matches!(&self.sheet,Sheet::Export(c,ids) if *c==chat&&ids.contains(&id)) {
            self.clear_shot();
            self.sheet = Sheet::None;
            self.notify("Сообщение изменилось. Откройте снимок заново");
        }
    }
    pub(super) fn save_shot(
        &mut self,
        ctx: &Context,
        prefs: &Prefs,
        revision: u64,
        path: Option<PathBuf>,
    ) {
        self.snapshot.picking = false;
        let (Some(path), Sheet::Export(chat, ids)) = (path, &self.sheet) else {
            return;
        };
        if !self.shot_allowed(*chat, ids, prefs) {
            return;
        }
        let Some(view) = self
            .snapshot
            .ready
            .as_ref()
            .filter(|v| v.revision == revision)
        else {
            self.notify("Снимок изменился. Выберите файл заново");
            return;
        };
        if !path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("png"))
        {
            self.notify("Файл должен иметь расширение .png");
            return;
        }
        let image = view.full.clone();
        let tx = self.io_tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let ok = png_bytes(&image)
                .is_ok_and(|data| crate::storage::atomic_write(&path, &data).is_ok());
            let _ = tx.send(LocalEvent::Notice(
                if ok {
                    "Снимок сохранён"
                } else {
                    "Не удалось сохранить PNG"
                }
                .into(),
            ));
            ctx.request_repaint();
        });
    }
}

impl Desk {
    pub(super) fn shot(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        t: Theme,
        prefs: &Prefs,
        chat: ChatId,
        ids: &[MsgId],
    ) {
        if !self.shot_allowed(chat, ids, prefs) {
            self.sheet = Sheet::None;
            return;
        }
        let p = ui.painter().clone();
        let small = r.width() < 580.;
        let controls = if small {
            xy(r.left(), r.bottom() - 184., r.width(), 125.)
        } else {
            xy(r.right() - 213., r.top() + 1., 213., r.height() - 65.)
        };
        let area = if small {
            xy(
                r.left(),
                r.top(),
                r.width(),
                (controls.top() - r.top() - 10.).max(28.),
            )
        } else {
            xy(r.left(), r.top(), r.width() - 235., r.height() - 57.)
        };
        let history = &self.histories[&chat];
        let mut spoiler = false;
        let mut photos = false;
        let mut picture_spoiler = false;
        let mut replies = false;
        for &id in ids {
            if let Some(m) = history.get(id) {
                replies |= m.reply.is_some_and(|k| ids.contains(&k));
                spoiler |=
                    m.media.spoiler || m.entities.iter().any(|v| v.kind == EntityType::Spoiler);
                picture_spoiler |= m.media.spoiler && m.media.kind == MediaKind::Photo;
                photos |= m.media.kind == MediaKind::Photo;
            }
        }
        let before = self.snapshot.design;
        self.snapshot
            .options(ui, controls, t, spoiler, photos, replies);
        let after = self.snapshot.design;
        if before != after {
            self.snapshot.ready = None;
            if photos
                && (before.photos != after.photos
                    || picture_spoiler && before.reveal != after.reveal && after.photos)
            {
                self.fetch_shot(chat, ids);
            } else if self.snapshot.data.is_some() {
                self.snapshot.problem = None;
            }
        }
        self.snapshot.paint(ui.ctx(), &self.name);
        p.rect_filled(area, 12, t.rail);
        if let Some(reason) = &self.snapshot.problem {
            let g = p.layout(
                reason.clone(),
                normal(14.),
                t.soft,
                (area.width() - 26.).max(40.),
            );
            p.galley(area.center() - g.size() * 0.5 - vec2(0., 21.), g, t.soft);
            if button(
                ui,
                "retry",
                centered(area.center() + vec2(0., 38.), 141., 36.),
                "Повторить",
                false,
                t,
            )
            .clicked()
            {
                self.fetch_shot(chat, ids);
            }
            return;
        }
        let Some(view) = &self.snapshot.ready else {
            text(
                &p,
                area.center(),
                Align2::CENTER_CENTER,
                if self.snapshot.requested.is_some() {
                    "Проверяем сообщения…"
                } else {
                    "Создаём снимок…"
                },
                normal(14.),
                t.soft,
            );
            return;
        };
        let image = &view.texture;
        let size = image.resolution_vec2();
        let bound = area.shrink(7.);
        let fit = (bound.width() / size.x).min(bound.height() / size.y);
        let zoom = bound.width() / size.x;
        if self.snapshot.zoom && zoom > fit * 1.03 {
            let mut child = child(ui, "card-zoom", bound);
            ScrollArea::vertical().show(&mut child, |u| {
                let ratio = u.available_width() / size.x;
                let (row, res) = u.allocate_exact_size(size * ratio, Sense::click());
                pictures::picture(u.painter(), row, image, 4, false);
                if res.clicked() {
                    self.snapshot.zoom = false;
                }
            });
        } else {
            pictures::picture(
                &p,
                Rect::from_center_size(bound.center(), size * fit),
                image,
                6,
                false,
            );
            if zoom > fit * 1.03
                && hit(ui, "enlarge", bound)
                    .on_hover_text("Развернуть по ширине")
                    .clicked()
            {
                self.snapshot.zoom = true;
            }
        }
        let w = if small { (r.width() - 10.) * 0.5 } else { 153. };
        let y = r.bottom() - 41.;
        if !small {
            let label = format!("{} × {}  ·  PNG", view.full.width(), view.full.height());
            line(
                &p,
                pos2(r.left(), y + 20.),
                r.width() - w * 2. - 26.,
                label,
                normal(13.),
                t.dim,
            );
        }
        if button(
            ui,
            "write",
            xy(r.right() - 2. * w - 10., y, w, 41.),
            "Сохранить PNG",
            false,
            t,
        )
        .clicked()
            && !self.snapshot.picking
        {
            self.snapshot.picking = true;
            let tx = self.io_tx.clone();
            let repaint = ui.ctx().clone();
            let revision = view.revision;
            std::thread::spawn(move || {
                let path = rfd::FileDialog::new()
                    .set_title("Сохранить снимок переписки")
                    .add_filter("PNG", &["png"])
                    .set_file_name(format!(
                        "AyuRust-{}.png",
                        chrono::Local::now().format("%Y%m%d-%H%M%S")
                    ))
                    .save_file();
                let _ = tx.send(LocalEvent::Snapshot(revision, path));
                repaint.request_repaint();
            });
        }
        if button(
            ui,
            "card-copy",
            xy(r.right() - w, y, w, 41.),
            "Скопировать",
            true,
            t,
        )
        .clicked()
        {
            ui.ctx().copy_image((*view.full).clone());
            self.notify("Снимок скопирован");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn input(text: &str) -> CardData {
        CardData {
            messages: vec![Message {
                id: 4,
                chat: 101,
                text: text.into(),
                time: 1764590400,
                author: "Первая".into(),
                ..Default::default()
            }],
            images: HashMap::new(),
        }
    }
    #[test]
    fn transparent_card_and_long_text_roundtrip_through_png() {
        let style = Design {
            dark: true,
            ..Default::default()
        };
        let source =
            input("Длинное сообщение в несколько строк\nВторой абзац. Часы и автор выключены.");
        let result = layout::render(&source, "Name", style).unwrap();
        assert_eq!(result.width(), 1080);
        assert_eq!(result[(1, 1)].a(), 0);
        assert_eq!(result[(540, 100)].a(), 255);
        let png = png_bytes(&result).unwrap();
        let decoded = image::load_from_memory(&png).unwrap().into_rgba8();
        assert_eq!(decoded.get_pixel(1, 1).0, [0, 0, 0, 0]);
        assert_eq!(decoded.width(), 1080);
        let tall =
            layout::render(&input(&"Я проверяю отрисовку 😊\n".repeat(32)), "?", style).unwrap();
        assert!(tall.height() > 1400);
        assert!(
            tall.pixels()
                .as_chunks::<1080>()
                .0
                .iter()
                .rev()
                .skip(65)
                .take(90)
                .flatten()
                .any(|c| c.r() > 180 && c.a() > 240)
        );
    }
    #[test]
    fn hidden_names_spoilers_and_timestamps_cannot_change_anonymous_pixels() {
        let mut data = input("Мама");
        data.messages[0].push_entity(Entity {
            kind: EntityType::Spoiler,
            start: 0,
            end: 8,
        });
        let style = Design::default();
        let before = layout::render(&data, "1", style).unwrap();
        data.messages[0].text = "Дело".into();
        data.messages[0].author = "Другая".into();
        data.messages[0].time += 86400;
        let after = layout::render(&data, "2", style).unwrap();
        assert!(before.pixels() == after.pixels());
        data.messages[0].protected = true;
        assert!(layout::render(&data, "2", style).is_err());
    }
    #[test]
    fn stale_file_picker_is_dropped_after_deletion() {
        let ctx = Context::default();
        let opts = Options::parse(["--demo".to_owned()].into_iter());
        let p = Prefs::default();
        let mut d = Desk::demo(&opts);
        d.begin_shot(101, vec![535], &p);
        let out = Arc::new(ColorImage::new([2, 2], vec![Color32::BLUE; 4]));
        d.snapshot.ready = Some(Output {
            texture: preview_texture(&ctx, out.clone()),
            full: out,
            revision: 78,
        });
        d.event(Wire::Deleted(Some(101), vec![535]), &ctx, &p);
        assert!(!d.sheet.open());
        let path =
            std::env::temp_dir().join(format!("ayu-no-export-{}.png", rand::random::<u64>()));
        d.save_shot(&ctx, &p, 78, Some(path.clone()));
        assert!(!path.exists());
        assert!(!d.shot_allowed(101, &[535], &p));
    }
}
