use super::*;
use zeroize::Zeroizing;

type Bytes = Zeroizing<Vec<u8>>;
type Load = Result<Option<Photo>, String>;

pub(super) struct Photo {
    source: ColorImage,
    blur: ColorImage,
    bytes: Bytes,
}
impl Photo {
    pub(super) fn encode(im: ColorImage) -> anyhow::Result<Self> {
        let [w, h] = im.resolution();
        anyhow::ensure!(
            w.min(h) >= 32 && w.max(h) <= 2048,
            "Выберите фотографию с разрешением от 32 пикселей"
        );
        let rgb = image::RgbImage::from_fn(w as u32, h as u32, |x, y| {
            let px = im[(x as usize, y as usize)];
            let base = 255 - px.a();
            image::Rgb([
                px.r().saturating_add(base),
                px.g().saturating_add(base),
                px.b().saturating_add(base),
            ])
        });
        let mut bytes = Zeroizing::new(Vec::new());
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut *bytes, 91).encode_image(&rgb)?;
        Self::decode(bytes)
    }
    fn decode(bytes: Bytes) -> anyhow::Result<Self> {
        let source = crate::telegram::decode_image(&bytes, 2048)?;
        let [w, h] = source.resolution();
        anyhow::ensure!(w.min(h) > 0, "Файл фона пуст");
        let blur = crate::telegram::blur_image(&source);
        Ok(Self {
            source,
            blur,
            bytes,
        })
    }
    pub(super) fn upload(self, ctx: &Context) -> ([TextureHandle; 2], Bytes) {
        let textures = [self.source, self.blur]
            .map(|im| ctx.load_texture("private-background", im, TextureOptions::LINEAR));
        (textures, self.bytes)
    }
}

struct Preview {
    textures: [TextureHandle; 2],
    bytes: Bytes,
    amount: u8,
    blur: bool,
}
#[derive(Default)]
pub(in crate::ui::home) struct Gallery {
    ready: bool,
    pending: Option<(bool, mpsc::Receiver<Load>)>,
    current: Option<[TextureHandle; 2]>,
    preview: Option<Preview>,
    writer: Option<crate::storage::Writer<Option<Bytes>>>,
}
impl Gallery {
    pub(in crate::ui::home) fn available(&self) -> bool {
        self.current.is_some()
    }
    pub(in crate::ui::home) fn busy(&self) -> bool {
        self.pending.is_some()
    }
    pub(super) fn active(&self, blur: bool) -> Option<&TextureHandle> {
        self.current.as_ref().map(|v| &v[usize::from(blur)])
    }
    pub(in crate::ui::home) fn finish_storage(&mut self) {
        self.writer = None;
    }
    pub(in crate::ui::home) fn discard(&mut self) {
        self.preview = None;
    }
    fn start(
        &mut self,
        ctx: &Context,
        pick: bool,
        job: impl FnOnce() -> Load + Send + 'static,
    ) -> bool {
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        let ok = std::thread::Builder::new()
            .name("wallpaper".into())
            .spawn(move || {
                let _ = tx.send(job());
                ctx.request_repaint();
            })
            .is_ok();
        if ok {
            self.pending = Some((pick, rx));
        }
        ok
    }
    fn store(&mut self, owner: ChatId, profile: Option<&Profile>, image: Option<Bytes>) -> bool {
        let Some(p) = profile.cloned() else {
            return true;
        };
        if self.writer.is_none() {
            self.writer =
                crate::storage::Writer::start("save-background", move |bytes: Option<Bytes>| {
                    p.save_wallpaper(owner, bytes.as_ref().map(|v| v.as_slice()))
                })
                .ok();
        }
        self.writer.as_ref().is_some_and(|w| w.post(image))
    }
}

impl Desk {
    pub(in crate::ui::home) fn pick_wallpaper(&mut self, ctx: &Context) {
        if self.studio.photos.busy() {
            return;
        }
        let started = self.studio.photos.start(ctx, true, || {
            account::portrait::pick()?
                .map(|image| Photo::encode(image).map_err(|e| e.to_string()))
                .transpose()
        });
        if !started {
            self.notify("Не удалось открыть выбор фотографии");
        }
    }
    pub(in crate::ui::home) fn wallpaper_tick(&mut self, ctx: &Context, prefs: &Prefs) {
        if self.obscured {
            return;
        }
        let state = &mut self.studio.photos;
        if !state.ready {
            state.ready = true;
            let owner = self.me;
            if let Some(profile) = self.profile.clone()
                && !state.start(ctx, false, move || {
                    let bytes = profile
                        .wallpaper(owner)
                        .map_err(|_| "Не удалось прочитать файл фона")?;
                    bytes
                        .map(|data| {
                            Photo::decode(data).map_err(|_| "Не удалось загрузить фон".to_owned())
                        })
                        .transpose()
                })
            {
                self.notify("Не удалось загрузить фон");
                return;
            }
        }
        if state
            .writer
            .as_ref()
            .is_some_and(crate::storage::Writer::failed)
        {
            self.notify("Не удалось сохранить фон в профиле");
            return;
        }
        let Some((pick, rx)) = &state.pending else {
            return;
        };
        let pick = *pick;
        let result = match rx.try_recv() {
            Err(mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after_secs(0.4);
                return;
            }
            Err(_) => Err("Загрузка фотографии прервана".into()),
            Ok(v) => v,
        };
        state.pending = None;
        if pick && (prefs.streamer || !matches!(self.sheet, Sheet::Settings)) {
            return;
        }
        match result {
            Err(e) => self.notify(e),
            Ok(None) => (),
            Ok(Some(photo)) => {
                let (textures, bytes) = photo.upload(ctx);
                if pick {
                    state.preview = Some(Preview {
                        textures,
                        bytes,
                        blur: prefs.blur_photo,
                        amount: prefs.strength.max(25),
                    });
                    self.sheet = Sheet::Wallpaper;
                } else {
                    state.current = Some(textures);
                }
            }
        }
    }
    pub(in crate::ui::home) fn clear_wallpaper(&mut self, prefs: &mut Prefs) {
        if !self
            .studio
            .photos
            .store(self.me, self.profile.as_ref(), None)
        {
            self.notify("Не удалось убрать фон");
            return;
        }
        self.studio.photos.current = None;
        for style in self.local.styles.values_mut() {
            if style.background == Background::Photo {
                style.background = Background::Soft;
            }
        }
        if prefs.background == Background::Photo {
            prefs.background = Background::Soft;
        }
        self.changed();
        self.settings(SettingsPage::Appearance);
    }
}

impl Desk {
    pub(in crate::ui::home) fn wallpaper_form(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        t: Theme,
        prefs: &mut Prefs,
    ) {
        let Some(photo) = &mut self.studio.photos.preview else {
            self.sheet = Sheet::None;
            return;
        };
        if prefs.streamer {
            self.sheet = Sheet::None;
            return;
        }
        let p = ui.painter().clone();
        let y = r.bottom();
        let area = Rect::from_min_max(r.min, pos2(r.right(), y - 199.));
        let texture = &photo.textures[usize::from(photo.blur)];
        p.rect_filled(area, 12, t.back);
        p.add(
            egui::epaint::RectShape::filled(
                area,
                12,
                Color32::from_white_alpha((f32::from(photo.amount) * 2.55) as u8),
            )
            .with_texture(texture.id(), cover(texture.resolution_vec2(), area.size())),
        );
        if area.height() > 110. {
            let a = xy(r.left() + 15., area.center().y - 47., 187., 39.);
            p.rect_filled(a, 15, t.incoming);
            text(
                &p,
                a.center(),
                Align2::CENTER_CENTER,
                "Как смотрится фон?",
                normal(14.),
                t.text,
            );
            let b = xy(r.right() - 164., area.center().y + 7., 149., 39.);
            p.rect_filled(b, 15, t.outgoing);
            text(
                &p,
                b.center(),
                Align2::CENTER_CENTER,
                "Всё читается",
                normal(14.),
                t.text,
            );
        }
        let row = xy(r.left(), y - 189., r.width(), 35.);
        text(
            &p,
            row.left_center(),
            Align2::LEFT_CENTER,
            "Размытие",
            normal(14.),
            t.text,
        );
        toggle(
            ui,
            "blur-new",
            centered(row.right_center() - vec2(23., 0.), 46., 35.),
            &mut photo.blur,
            t,
        );
        text(
            &p,
            pos2(r.left(), y - 134.),
            Align2::LEFT_CENTER,
            "Насыщенность фона",
            normal(14.),
            t.text,
        );
        text(
            &p,
            pos2(r.right(), y - 134.),
            Align2::RIGHT_CENTER,
            format!("{}%", photo.amount),
            bold(13.),
            t.accent,
        );
        let rect = xy(r.left(), y - 121., r.width(), 31.);
        let mut u = child(ui, "wallpaper-strength", rect);
        u.spacing_mut().slider_width = rect.width() - 3.;
        u.place(
            rect,
            Slider::new(&mut photo.amount, 0..=100)
                .show_value(false)
                .trailing_fill(true),
        );
        let label = if self.offline() {
            "В деморежиме фото хранится до закрытия."
        } else {
            "Копия останется в этом профиле на компьютере."
        };
        line(
            &p,
            pos2(r.left(), y - 69.),
            r.width(),
            label,
            normal(12.5),
            t.soft,
        );
        let back = xy(r.left(), y - 43., r.width() * 0.37, 43.);
        if button(ui, "cancel-wall", back, "Отмена", false, t).clicked() {
            self.settings(SettingsPage::Appearance);
            return;
        }
        if button(
            ui,
            "apply-wall",
            Rect::from_min_max(back.right_top() + vec2(9., 0.), r.max),
            "Применить",
            true,
            t,
        )
        .clicked()
        {
            let preview = self.studio.photos.preview.take().unwrap();
            if self
                .studio
                .photos
                .store(self.me, self.profile.as_ref(), Some(preview.bytes))
            {
                self.studio.photos.current = Some(preview.textures);
                prefs.background = Background::Photo;
                prefs.strength = preview.amount;
                prefs.blur_photo = preview.blur;
            } else {
                self.notify("Не удалось сохранить фон");
            }
            ui.ctx().request_repaint_after_secs(0.6);
            self.settings(SettingsPage::Appearance);
        }
    }
    pub(in crate::ui::home) fn demo_background(
        &mut self,
        ctx: &Context,
        show: bool,
        prefs: &mut Prefs,
    ) {
        if !self.offline() {
            return;
        }
        if let Ok(photo) = Photo::encode(pictures::lake()) {
            let (textures, bytes) = photo.upload(ctx);
            if show {
                self.studio.photos.preview = Some(Preview {
                    textures,
                    bytes,
                    blur: false,
                    amount: 72,
                });
                self.sheet = Sheet::Wallpaper;
            } else {
                self.studio.photos.current = Some(textures);
                prefs.background = Background::Photo;
                prefs.strength = 62;
            }
        }
    }
}
