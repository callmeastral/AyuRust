use super::*;
mod adjust;
pub(super) use adjust::Cropper;
use std::{io::Read, sync::Arc};

#[derive(Default)]
pub(super) struct Preview {
    pub image: Option<ColorImage>,
    pub movie: Option<crate::video::mp4::Details>,
}
fn prepare(file: &Upload) -> Preview {
    if file.is_movie() {
        return match crate::video::mp4::open(&file.name) {
            Ok(local) => Preview {
                image: local.poster,
                movie: Some(local.details),
            },
            Err(_) => Preview::default(),
        };
    }
    Preview {
        image: thumbnail(file),
        movie: None,
    }
}
#[derive(Default)]
pub(super) struct Thumbnails {
    movies: HashMap<u64, crate::video::mp4::Details>,
    cache: HashMap<u64, Option<TextureHandle>>,
    order: VecDeque<u64>,
    busy: HashSet<u64>,
}
impl Thumbnails {
    pub(super) fn demo_media(
        &self,
        file: &Upload,
        media: bool,
        spoiler: bool,
    ) -> (Media, Option<TextureHandle>) {
        let texture = self.cache.get(&file.id).and_then(Clone::clone);
        let kind = if !media {
            MediaKind::File
        } else if file.is_movie() {
            MediaKind::Video
        } else {
            MediaKind::Photo
        };
        let mut item = Media {
            title: file.label(),
            kind,
            spoiler: media && spoiler,
            ..Default::default()
        };
        if media {
            if let Some(movie) = self.movies.get(&file.id) {
                item.seconds = Some(movie.duration_ms.div_ceil(1000));
                item.resolution = movie.size.map(|x| x as u16);
            } else if let Some(img) = texture.as_ref() {
                item.resolution = img.resolution().map(|x| x.min(65535) as u16);
            }
        }
        (item, texture)
    }
    pub(super) fn get(
        &mut self,
        file: &Upload,
        ctx: &Context,
        tx: &mpsc::Sender<LocalEvent>,
        hidden: bool,
    ) -> Option<TextureHandle> {
        if hidden || !(file.is_photo() || file.is_movie()) {
            return None;
        }
        let id = file.id;
        if let Some(v) = self.cache.get(&id) {
            return v.clone();
        }
        if self.busy.len() >= 2 || !self.busy.insert(id) {
            return None;
        }
        let file = file.clone();
        let ctx = ctx.clone();
        let tx = tx.clone();
        std::thread::spawn(move || {
            let result = std::panic::catch_unwind(|| prepare(&file)).unwrap_or_default();
            let _ = tx.send(LocalEvent::Thumbnail(id, result));
            ctx.request_repaint();
        });
        None
    }
    pub(super) fn ready(&mut self, ctx: &Context, id: u64, Preview { image, movie }: Preview) {
        self.busy.remove(&id);
        if self.order.len() >= 24
            && let Some(old) = self.order.pop_front()
        {
            self.cache.remove(&old);
            self.movies.remove(&old);
        }
        if let Some(info) = movie {
            self.movies.insert(id, info);
        }
        self.order.push_back(id);
        self.cache.insert(
            id,
            image.map(|img| ctx.load_texture("local-preview", img, TextureOptions::LINEAR)),
        );
    }
}
fn thumbnail(file: &Upload) -> Option<ColorImage> {
    if file.adjustment.is_some() {
        return crate::photo::thumbnail(file).ok();
    }
    if let Some(src) = &file.paste {
        let (w, h) = (src.width(), src.height());
        if w == 0 || h == 0 {
            return None;
        }
        let size = w.max(h).max(256);
        let (x, y) = ((256 * w / size).max(1), (256 * h / size).max(1));
        let mut pixels = Vec::with_capacity(x * y);
        for j in 0..y {
            for i in 0..x {
                pixels.push(src[(i * w / x, j * h / y)]);
            }
        }
        Some(ColorImage::new([x, y], pixels))
    } else {
        let f = std::fs::File::open(&file.name).ok()?;
        let meta = f.metadata().ok()?;
        const MAX: u64 = 24 * 1024 * 1024;
        if !meta.is_file() || meta.len() > MAX {
            return None;
        }
        let mut buf = Vec::new();
        f.take(MAX).read_to_end(&mut buf).ok()?;
        crate::telegram::decode_image(&buf, 256).ok()
    }
}

impl Desk {
    pub(super) fn paste_image(&mut self, ctx: &Context) -> bool {
        let mut pictures = Vec::new();
        ctx.input_mut(|i| {
            i.events.retain(|event| {
                if let egui::Event::PasteImage(picture) = event {
                    pictures.push(Arc::clone(picture));
                    false
                } else {
                    true
                }
            })
        });
        if pictures.is_empty() {
            return false;
        }
        if self.draft.edit.is_some() {
            self.notify("Во время редактирования можно вставлять только текст");
            return true;
        }
        let pixels = |d: &Draft| {
            d.files
                .iter()
                .filter_map(|f| f.paste.as_ref())
                .map(|p| p.pixels().len())
                .sum::<usize>()
        };
        let mut total = pixels(&self.draft)
            + self
                .drafts
                .values()
                .chain(self.failures.values())
                .map(pixels)
                .sum::<usize>();
        for photo in pictures {
            if self.draft.files.len() >= 10 {
                self.notify("Можно прикрепить до 10 файлов");
                break;
            }
            if photo.width() > 12288
                || photo.height() > 12288
                || photo.pixels().is_empty()
                || photo.pixels().len() > 32_000_000
            {
                self.notify("Слишком большое изображение. Прикрепите его как файл");
                continue;
            }
            total += photo.pixels().len();
            if total > 48_000_000 {
                self.notify("Освободите место в черновиках или добавьте изображение файлом");
                break;
            }
            self.draft.files.push(Upload::clipboard(photo));
            self.changed();
        }
        ctx.request_repaint();
        true
    }

    fn caption_panel(&mut self, ui: &mut Ui, r: Rect, t: Theme, prefs: &Prefs) {
        let count = self.draft.text.chars().count();
        let media = self.draft.send_media();
        let y = r.top() + 14.;
        let w = r.width() - if media { 132. } else { 0. };
        let heading = if self.draft.files.len() > 1 && media && w > 231. {
            "Подпись к альбому"
        } else {
            "Подпись"
        };
        line(
            ui.painter(),
            pos2(r.left(), y),
            w - 78.,
            heading,
            bold(13.),
            t.text,
        );
        if !prefs.streamer && w >= 152. {
            let left = r.left()
                + if w > 231. && media && self.draft.files.len() > 1 {
                    143.
                } else {
                    79.
                };
            text(
                ui.painter(),
                pos2(left, y),
                Align2::LEFT_CENTER,
                format!("{count} / 1024"),
                normal(12.),
                if count > 1024 { t.red } else { t.dim },
            );
        }
        if media {
            line(
                ui.painter(),
                pos2(r.right() - 129., y),
                78.,
                "Сверху",
                normal(13.),
                t.soft,
            );
            if toggle(
                ui,
                "caption-above",
                centered(pos2(r.right() - 24., y), 42., 28.),
                &mut self.draft.caption_above,
                t,
            ) {
                self.changed();
            }
        }
        let area = Rect::from_min_max(r.min + vec2(0., 32.), r.max);
        ui.painter().rect_filled(area, 12, t.surface);
        let input = area.shrink2(vec2(12., 7.));
        let mut inner = child(ui, "caption-box", input);
        let key = self.draft.files.first().map(|v| v.id);
        let id = Id::unique(("album-caption", self.active, key));
        let spans = self.draft.entities.clone();
        let mut layouter = |ui: &Ui, buf: &dyn TextBuffer, width: f32| {
            editor::compose_layout(
                ui,
                buf.as_str(),
                &spans,
                fonts::Letters::new(&prefs.lettering, 14.),
                width,
                t,
                None,
            )
        };
        let mut changed = false;
        ScrollArea::vertical()
            .id_salt(id.with("scroll"))
            .auto_shrink([false, false])
            .max_height(input.height())
            .show(&mut inner, |ui| {
                let edit = TextEdit::multiline(&mut self.draft)
                    .id(id)
                    .font(fonts::Letters::new(&prefs.lettering, 14.).regular())
                    .char_limit(8192)
                    .frame(Frame::NONE)
                    .margin(0.)
                    .desired_width(ui.available_width())
                    .desired_rows(2)
                    .hint_text(RichText::new("Добавить подпись…").color(t.dim));
                let edit = if prefs.streamer {
                    edit.password(true)
                } else if !spans.is_empty() || prefs.lettering != Default::default() {
                    edit.layouter(&mut layouter)
                } else {
                    edit
                };
                let output = edit.show(ui);
                changed = output.response.changed();
            });
        if changed {
            self.editor = Default::default();
            self.draft.check_preview();
            self.draft_input(ui.ctx(), prefs);
            self.changed();
        }
    }

    pub(super) fn attachments(&mut self, ui: &mut Ui, r: Rect, t: Theme, prefs: &Prefs) {
        let caption_h = (r.height() - 259.).clamp(72., 92.);
        let panel = xy(
            r.left(),
            r.bottom() - 111. - caption_h,
            r.width(),
            caption_h,
        );
        let area = Rect::from_min_max(r.min, pos2(r.right(), panel.top() - 7.));
        let y = r.bottom() - 82.;
        let selectable = self.draft.can_group_media();
        let mut dirty = false;
        let label = if selectable {
            "Как файлы"
        } else if self.draft.spoiler {
            "Снимите спойлер"
        } else {
            "Отправка файлами без сжатия"
        };
        line(
            ui.painter(),
            pos2(r.left(), y),
            if selectable {
                93.
            } else if self.draft.spoiler {
                r.width() - 142.
            } else {
                r.width()
            },
            label,
            normal(13.),
            if self.draft.spoiler && !selectable {
                t.red
            } else {
                t.soft
            },
        );
        if selectable {
            dirty |= toggle(
                ui,
                "as-document",
                centered(pos2(r.left() + 113., y), 42., 32.),
                &mut self.draft.as_files,
                t,
            );
        }
        if self.draft.send_media() || self.draft.spoiler {
            let conflict = !self.draft.send_media();
            line(
                ui.painter(),
                pos2(r.right() - 129., y),
                78.,
                "Спойлер",
                normal(13.),
                if conflict { t.red } else { t.soft },
            );
            dirty |= toggle(
                ui,
                "media-spoiler",
                centered(pos2(r.right() - 24., y), 42., 32.),
                &mut self.draft.spoiler,
                t,
            );
        }
        if dirty {
            self.changed();
        }
        self.caption_panel(ui, panel, t, prefs);
        let media = self.draft.send_media();
        let mut list = child(ui, "attachment-list", area);
        let mut change = None;
        let mut adjust = None;
        let n = self.draft.files.len();
        ScrollArea::vertical().show(&mut list, |ui| {
            for (i, file) in self.draft.files.iter().enumerate() {
                let (row, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 78.), Sense::hover());
                let p = ui.painter();
                let at = row.left_center() + vec2(31., 0.);
                if let Some(texture) =
                    self.previews
                        .get(file, ui.ctx(), &self.io_tx, prefs.streamer)
                {
                    pictures::picture(p, centered(at, 61., 61.), &texture, 10, true);
                } else {
                    p.rect_filled(centered(at, 61., 61.), 10, t.surface);
                    icon(p, Icon::File, at, 23., t.accent);
                }
                if media && file.is_movie() && !prefs.streamer {
                    p.circle_filled(at, 13., alpha(Color32::BLACK, 121));
                    icon(p, Icon::Play, at, 13., Color32::WHITE);
                }
                if file.is_photo() && !prefs.streamer {
                    let area = centered(at, 61., 61.);
                    let resp = hit(ui, ("crop-photo", file.id), area)
                        .on_hover_text("Обрезать, повернуть или отразить");
                    let c = area.right_bottom() - vec2(10., 10.);
                    p.circle_filled(
                        c,
                        12.,
                        if resp.hovered() || file.adjustment.is_some() {
                            t.action
                        } else {
                            alpha(Color32::BLACK, 160)
                        },
                    );
                    icon(p, Icon::Crop, c, 15., Color32::WHITE);
                    if resp.clicked() {
                        adjust = Some(file.id);
                    }
                }
                let name = if prefs.streamer {
                    "Вложение".into()
                } else {
                    file.label()
                };
                let desc = if prefs.streamer {
                    "Скрыто".into()
                } else if let Some(edit) = &file.adjustment {
                    let [w, h] = edit.plan.output();
                    format!("{} · {w} × {h}", if media { "Фото" } else { "PNG" })
                } else if !media {
                    "Файл · без сжатия".into()
                } else if file.is_movie() {
                    if let Some(v) = self.previews.movies.get(&file.id) {
                        let s = v.duration_ms.div_ceil(1000);
                        format!(
                            "{}:{:02} · {} × {}{}",
                            s / 60,
                            s % 60,
                            v.size[0],
                            v.size[1],
                            if v.audio { "" } else { " · без звука" }
                        )
                    } else if self.previews.cache.contains_key(&file.id) {
                        "Проверьте MP4 или выберите «Как файлы»".into()
                    } else {
                        "Читаю видео…".into()
                    }
                } else if let Some(pic) = &file.paste {
                    format!("Фото · {} × {}", pic.width(), pic.height())
                } else {
                    "Фотография".into()
                };
                line(
                    p,
                    at + vec2(45., -10.),
                    row.width() - 193.,
                    name,
                    bold(14.),
                    t.text,
                );
                line(
                    p,
                    at + vec2(45., 11.),
                    row.width() - 193.,
                    desc,
                    normal(12.5),
                    t.dim,
                );
                for (j, (glyph, tip)) in [
                    (Icon::Trash, "Убрать"),
                    (Icon::Down, "Ниже"),
                    (Icon::Up, "Выше"),
                ]
                .into_iter()
                .enumerate()
                {
                    if (j == 1 && i + 1 == n) || (j == 2 && i == 0) {
                        continue;
                    }
                    if icon_button(
                        ui,
                        ("edit-file", i, j),
                        row.right_center() - vec2(20. + 36. * j as f32, 0.),
                        glyph,
                        tip,
                        t,
                    )
                    .clicked()
                    {
                        change = Some((i, j));
                    }
                }
            }
        });
        if let Some(id) = adjust {
            self.sheet = Sheet::AdjustPhoto(id);
        }
        let add = xy(r.left(), r.bottom() - 43., 49., 43.);
        if icon_button(
            ui,
            "add-attachments",
            add.center(),
            Icon::Plus,
            "Добавить файлы",
            t,
        )
        .clicked()
        {
            self.pick(ui.ctx());
        }
        if button(
            ui,
            "done-attachments",
            Rect::from_min_max(add.right_top() + vec2(10., 0.), r.max),
            "Готово",
            true,
            t,
        )
        .clicked()
        {
            self.sheet = Sheet::None;
        }
        if let Some((i, j)) = change {
            match j {
                0 => {
                    self.draft.files.remove(i);
                }
                1 => self.draft.files.swap(i, i + 1),
                _ => self.draft.files.swap(i, i - 1),
            }
            self.changed();
        }
        if self.draft.files.is_empty() {
            self.draft.as_files = false;
            self.draft.caption_above = false;
            self.draft.spoiler = false;
            self.sheet = Sheet::None;
        }
    }
}
