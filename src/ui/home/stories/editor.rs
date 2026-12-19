use super::*;

struct Canvas {
    image: Arc<ColorImage>,
    texture: TextureHandle,
    zoom: f32,
    center: Vec2,
}
impl Canvas {
    fn crop(&self) -> Option<StoryCrop> {
        StoryCrop::vertical(
            self.image.resolution(),
            self.zoom,
            [self.center.x, self.center.y],
        )
    }
    fn paint(&mut self, ui: &mut Ui, rect: Rect, editable: bool) {
        let [w, h] = self.image.resolution();
        let scale = vec2(1. / w as f32, 1. / h as f32);
        let Some(mut crop) = self.crop() else {
            return;
        };
        if editable {
            let drag = ui
                .interact(rect, ui.scope_id().with("story-crop"), Sense::drag())
                .on_hover_cursor(CursorIcon::Grab);
            if drag.dragged() {
                self.center -= drag.drag_delta() * scale * (crop.unit as f32 * 9. / rect.width());
                if let Some(updated) = self.crop() {
                    crop = updated;
                }
            }
        }
        let uv = Rect::from_min_size(
            pos2(crop.x as f32 * scale.x, crop.y as f32 * scale.y),
            vec2(9., 16.) * scale * crop.unit as f32,
        );
        self.center = uv.center().to_vec2();
        let p = ui.painter();
        p.rect_filled(rect, 0, Color32::WHITE);
        p.image(self.texture.id(), rect, uv, Color32::WHITE);
        p.rect_stroke(
            rect,
            0,
            Stroke::new(0.8, alpha(Color32::BLACK, 65)),
            StrokeKind::Inside,
        );
    }
}

pub(super) struct Composer {
    pending: Option<Ticket>,
    picker: Option<mpsc::Receiver<Result<Option<ColorImage>, String>>>,
    canvas: Option<Canvas>,
    caption: String,
    remaining: i32,
    limit: usize,
    period: i32,
    audience: StoryAudience,
    protect: bool,
    review: bool,
    random: i64,
    error: Option<String>,
}

impl Composer {
    fn set(&mut self, ctx: &Context, image: ColorImage) -> Result<(), String> {
        if StoryCrop::vertical(image.resolution(), 1., [0.5; 2]).is_none() {
            return Err("Фото должно быть не меньше 72 × 128".into());
        }
        let image = Arc::new(image);
        let texture = ctx.load_texture(
            "story-preview",
            ImageData::Color(image.clone()),
            TextureOptions::LINEAR,
        );
        self.canvas = Some(Canvas {
            texture,
            image,
            zoom: 1.,
            center: Vec2::splat(0.5),
        });
        self.review = false;
        self.random = rand::random();
        Ok(())
    }
    fn pick(&mut self, ctx: &Context) {
        let (tx, rx) = mpsc::channel();
        let wake = ctx.clone();
        if std::thread::Builder::new()
            .name("ayu-story-source".into())
            .spawn(move || {
                let result = super::super::account::portrait::pick();
                let _ = tx.send(result);
                wake.request_repaint();
            })
            .is_ok()
        {
            self.picker = Some(rx);
        } else {
            self.error = Some("Не удалось открыть выбор файла".into());
        }
    }
    fn poll(&mut self, ctx: &Context) -> Result<bool, String> {
        let Some(rx) = &self.picker else {
            return Ok(false);
        };
        let result = rx.try_recv();
        if matches!(result, Err(mpsc::TryRecvError::Empty)) {
            ctx.request_repaint_after_secs(0.35);
            return Ok(true);
        }
        self.picker = None;
        if let Some(image) = result.map_err(|_| "Выбор файла прерван".to_owned())??
        {
            self.set(ctx, image)?;
        }
        Ok(false)
    }
    fn post(&self) -> Option<StoryPost> {
        if !self.review
            || self.remaining <= 0
            || self.pending.is_some()
            || self.caption.trim().encode_utf16().count() > self.limit
        {
            return None;
        }
        let canvas = self.canvas.as_ref()?;
        Some(StoryPost {
            source: canvas.image.clone(),
            crop: canvas.crop()?,
            caption: self.caption.trim().into(),
            audience: self.audience,
            noforwards: self.protect,
            period: self.period,
            random: self.random,
        })
    }
}

impl Desk {
    pub(in crate::ui::home) fn clear_story_editor(&mut self) {
        if let Some(d) = self.stories.editor.take()
            && let Some(ticket) = d.pending
        {
            self.cancel_read(ticket);
        }
    }
    pub(in crate::ui::home) fn demo_story_editor(&mut self, ctx: &Context, review: bool) {
        if let Some(editor) = self.stories.editor.as_mut() {
            let _ = editor.set(ctx, pictures::landscape(0));
            editor.caption = "Суббота у озера".into();
            editor.review = review;
        }
    }
    pub(in crate::ui::home) fn new_story_editor(&mut self) {
        if self.stories.outgoing.is_some() {
            self.notify("Дождитесь публикации истории");
            return;
        }
        self.clear_story_editor();
        let premium = self.chats.get(&self.me).is_some_and(|v| v.premium);
        let ticket = self.request(Request::Story(StoryOp::Limits { premium }));
        self.stories.editor = Some(Box::new(Composer {
            pending: Some(ticket),
            picker: None,
            canvas: None,
            caption: String::new(),
            remaining: 0,
            limit: 0,
            period: 86400,
            audience: StoryAudience::Close,
            protect: true,
            review: false,
            random: rand::random(),
            error: None,
        }));
        self.sheet = Sheet::StoryCreate;
    }
    pub(super) fn publish_result(
        &mut self,
        op: StoryOp,
        ticket: Ticket,
        result: Result<Reply, String>,
        ctx: &Context,
    ) {
        match op {
            StoryOp::Limits { .. } => {
                let Some(d) = self
                    .stories
                    .editor
                    .as_mut()
                    .filter(|d| d.pending == Some(ticket))
                else {
                    return;
                };
                d.pending = None;
                match result {
                    Ok(Reply::Story(StoryReply::Limits { caption, remaining })) => {
                        d.limit = caption;
                        d.remaining = remaining;
                    }
                    Err(msg) => d.error = Some(msg),
                    _ => d.error = Some("Нет данных об ограничениях Telegram".into()),
                }
            }
            StoryOp::Post(data) if self.stories.outgoing == Some(ticket) => {
                self.stories.outgoing = None;
                match result {
                    Ok(Reply::Story(StoryReply::Posted(mark))) => {
                        self.clear_story_editor();
                        if matches!(self.sheet, Sheet::StoryCreate) {
                            self.sheet = Sheet::None;
                        }
                        let feed = &mut self.stories.feeds[0];
                        feed.updated = None;
                        feed.state = None;
                        if let Some(mark) = mark
                            && let Some(me) = self.chats.get(&self.me)
                        {
                            if !feed.peers.iter().any(|v| v.peer.id == self.me) {
                                feed.peers.insert(
                                    0,
                                    StoryPeer {
                                        peer: Arc::new(me.clone()),
                                        posts: vec![mark],
                                        seen: mark.id,
                                    },
                                );
                            }
                            self.story_event(StoryEvent::Post(self.me, mark), ctx);
                            if self.offline() {
                                self.stories
                                    .samples
                                    .insert(mark.id, (data.source, data.crop, data.caption));
                            }
                        }
                        self.notify(if self.offline() {
                            "История добавлена только в демо"
                        } else {
                            "История опубликована"
                        });
                    }
                    Err(e) => self.notify(e),
                    _ => self.notify("Проверьте историю перед повторной отправкой"),
                }
            }
            StoryOp::RemoveMine(id) if self.stories.deleted == Some((ticket, id)) => {
                self.stories.deleted = None;
                match result {
                    Ok(Reply::Done) => {
                        self.stories.samples.remove(&id);
                        self.story_event(StoryEvent::Removed(StoryKey { chat: self.me, id }), ctx);
                        self.notify("История удалена");
                    }
                    Err(e) => self.notify(e),
                    _ => self.notify("Удаление не подтверждено"),
                }
            }
            _ => (),
        }
    }

    pub(in crate::ui::home) fn story_editor(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        t: Theme,
        prefs: &Prefs,
    ) {
        if !prefs.stories || prefs.streamer || self.obscured {
            self.sheet = Sheet::None;
            return;
        }
        let demo = self.offline();
        let sending = self.stories.outgoing.is_some();
        let premium = self.chats.get(&self.me).is_some_and(|v| v.premium);
        let Some(d) = self.stories.editor.as_mut() else {
            self.sheet = Sheet::None;
            return;
        };
        let ctx = ui.ctx().clone();
        let p = ui.painter().clone();
        let busy = d.poll(&ctx).unwrap_or_else(|e| {
            d.error = Some(e);
            false
        });
        if d.pending.is_some() || sending || busy {
            let status = if sending {
                "Публикация…"
            } else if busy {
                "Выбор файла…"
            } else {
                "Проверка лимита Telegram…"
            };
            text(
                &p,
                r.center(),
                Align2::CENTER_CENTER,
                status,
                normal(14.),
                t.soft,
            );
            return;
        }
        if let Some(error) = d.error.as_ref() {
            let g = p.layout(error.clone(), normal(14.), t.text, r.width() - 28.);
            p.galley(r.center() - g.size() * 0.5 - vec2(0., 50.), g, t.text);
            if button(
                ui,
                "retry-story",
                centered(r.center() + vec2(0., 24.), 185., 40.),
                "Повторить",
                false,
                t,
            )
            .clicked()
            {
                if d.remaining == 0 {
                    self.new_story_editor();
                } else {
                    d.error = None;
                }
            }
            return;
        }
        if d.canvas.is_none() {
            let c = r.center() - vec2(0., 70.);
            p.circle_filled(c, 50., t.selected);
            icon(&p, Icon::Image, c, 45., t.accent);
            text(
                &p,
                c + vec2(0., 83.),
                Align2::CENTER_CENTER,
                "Фото для истории",
                bold(18.),
                t.text,
            );
            text(
                &p,
                c + vec2(0., 111.),
                Align2::CENTER_CENTER,
                "Вертикальный кадр 9 × 16",
                normal(14.),
                t.soft,
            );
            if button(
                ui,
                "pick-story",
                centered(c + vec2(0., 173.), 208., 44.),
                "Выбрать фото",
                true,
                t,
            )
            .clicked()
            {
                d.pick(&ctx);
            }
            return;
        }
        let mut inner = child(
            ui,
            "story-settings",
            Rect::from_min_max(r.min, r.max - vec2(0., 76.)),
        );
        let mut proceed = false;
        ScrollArea::vertical()
            .id_salt(("post", d.review))
            .show(&mut inner, |u| {
                let narrow = u.available_width() < 351.;
                let frame_w = if narrow {
                    135.
                } else {
                    (u.available_width() * 0.382).min(187.)
                };
                let frame_h = frame_w * 16. / 9.;
                let size = vec2(u.available_width(), if narrow { 684. } else { 442. });
                let (area, _) = u.allocate_exact_size(size, Sense::hover());
                let p = u.painter().clone();
                let frame = xy(
                    if narrow {
                        area.center().x - frame_w * 0.5
                    } else {
                        area.left()
                    },
                    area.top() + 7.,
                    frame_w,
                    frame_h,
                );
                let canvas = d.canvas.as_mut().unwrap();
                canvas.paint(u, frame, !d.review);
                let x = if narrow {
                    area.left()
                } else {
                    frame.right() + 23.
                };
                let y = if narrow {
                    frame.bottom() + 60.
                } else {
                    area.top() + 12.
                };
                let width = area.right() - x;
                let sub = |dy, h| xy(x, y + dy, width, h);
                let label = |dy, label: &str| {
                    line(&p, pos2(x, y + dy), width, label, bold(14.), t.text);
                };
                if d.review {
                    label(10., "Видимость");
                    line(
                        &p,
                        pos2(x, y + 36.),
                        width,
                        d.audience.label(),
                        bold(16.),
                        if d.audience == StoryAudience::Everyone {
                            t.red
                        } else {
                            t.accent
                        },
                    );
                    label(81., "Срок публикации");
                    line(
                        &p,
                        pos2(x, y + 107.),
                        width,
                        format!("{} ч", d.period / 3600),
                        normal(15.),
                        t.soft,
                    );
                    label(153., "Пересылка и сохранение");
                    line(
                        &p,
                        pos2(x, y + 179.),
                        width,
                        if d.protect {
                            "Запрещены"
                        } else {
                            "Разрешены"
                        },
                        normal(15.),
                        t.soft,
                    );
                    label(223., "Подпись");
                    let mut content = child(
                        u,
                        "story-caption-text",
                        sub(243., if narrow { 69. } else { 100. }),
                    );
                    ScrollArea::vertical().show(&mut content, |u| {
                        u.label(if d.caption.trim().is_empty() {
                            "Без подписи"
                        } else {
                            d.caption.trim()
                        });
                    });
                } else {
                    let mut scale = child(
                        u,
                        "story-scale",
                        xy(frame.left(), frame.bottom() + 6., frame.width(), 32.),
                    );
                    scale.spacing_mut().slider_width = frame.width() - 40.;
                    scale.horizontal_centered(|ui| {
                        ui.add(Slider::new(&mut canvas.zoom, 1.0..=5.).show_value(false));
                    });
                    if icon_button(
                        u,
                        "reset-story",
                        frame.right_bottom() + vec2(-15., 23.),
                        Icon::Refresh,
                        "Сбросить кадр",
                        t,
                    )
                    .clicked()
                    {
                        canvas.center = Vec2::splat(0.5);
                        canvas.zoom = 1.;
                    }
                    label(10., "Кто увидит историю");
                    for (i, opt) in [
                        StoryAudience::Close,
                        StoryAudience::Contacts,
                        StoryAudience::Everyone,
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        let rect = sub(31. + i as f32 * 39., 34.);
                        if button(u, ("audience", i), rect, opt.label(), d.audience == opt, t)
                            .clicked()
                        {
                            d.audience = opt;
                        }
                    }
                    label(176., "Срок публикации");
                    if premium {
                        let width = (width - 15.) / 4.;
                        for (i, hours) in [6, 12, 24, 48].into_iter().enumerate() {
                            let opt = hours * 3600;
                            if button(
                                u,
                                ("hours", i),
                                xy(x + (width + 5.) * i as f32, y + 196., width, 34.),
                                &format!("{hours} ч"),
                                d.period == opt,
                                t,
                            )
                            .clicked()
                            {
                                d.period = opt;
                            }
                        }
                    } else {
                        line(
                            &p,
                            pos2(x, y + 211.),
                            width,
                            format!("24 ч  ·  Осталось {}", d.remaining),
                            normal(14.),
                            t.soft,
                        );
                    }
                    let mut protect = child(u, "story-lock", sub(240., 35.));
                    protect.checkbox(&mut d.protect, "Запретить сохранение");
                    if button(u, "another-story", sub(286., 38.), "Другое фото", false, t).clicked()
                    {
                        d.pick(&ctx);
                    }
                    let line = area.bottom() - 50.;
                    field(
                        u,
                        "story-caption",
                        xy(area.left(), line, area.width(), 41.),
                        &mut d.caption,
                        "Добавить подпись",
                        false,
                        t,
                    );
                }
            });
        let status = if d.review {
            if demo {
                "Публикация только в деморежиме".to_owned()
            } else {
                format!(
                    "{}  ·  {} ч  ·  {}",
                    d.audience.label(),
                    d.period / 3600,
                    self.name
                )
            }
        } else {
            format!(
                "Перетащите фото для обрезки  ·  {} / {}",
                d.caption.trim().encode_utf16().count(),
                d.limit
            )
        };
        let exceeds = d.caption.trim().encode_utf16().count() > d.limit;
        line(
            &p,
            r.left_bottom() - vec2(0., 62.),
            r.width(),
            status,
            normal(12.5),
            if exceeds { t.red } else { t.dim },
        );
        let bar = xy(r.left(), r.bottom() - 43., r.width(), 43.);
        if d.review {
            let back = xy(bar.left(), bar.top(), 92., bar.height());
            if button(ui, "edit-story", back, "Назад", false, t).clicked() {
                d.review = false;
                d.random = rand::random();
            }
            let label = if demo {
                "Добавить в демо"
            } else if d.audience == StoryAudience::Everyone {
                "Опубликовать для всех"
            } else {
                "Опубликовать"
            };
            if button(
                ui,
                "confirm-story",
                Rect::from_min_max(back.right_top() + vec2(10., 0.), bar.max),
                label,
                true,
                t,
            )
            .clicked()
            {
                proceed = true;
            }
        } else if button(ui, "review-story", bar, "Далее", !exceeds, t).clicked() && !exceeds {
            d.review = true;
        }
        if proceed && let Some(data) = d.post() {
            self.stories.outgoing =
                Some(self.request(Request::Story(StoryOp::Post(Box::new(data)))));
        }
    }
}

#[test]
fn limits_review_and_confirmation_must_precede_a_story_post() {
    let ctx = Context::default();
    let p = Prefs::default();
    let mut d = Desk::demo(&Options::parse(["--demo".into()].into_iter()));
    d.new_story_editor();
    d.demo_story_editor(&ctx, false);
    assert!(d.stories.editor.as_ref().unwrap().post().is_none());
    d.dispatch(&ctx, &p, None);
    let edit = d.stories.editor.as_mut().unwrap();
    assert!(edit.post().is_none());
    assert_eq!(edit.audience, StoryAudience::Close);
    assert!(edit.protect);
    edit.review = true;
    edit.caption = "😀".repeat(100);
    let post = edit.post().unwrap();
    assert_eq!(post.audience, StoryAudience::Close);
    assert!(post.noforwards);
    assert_eq!(post.period, 86400);
    edit.caption.push('a');
    assert!(edit.post().is_none());
    let ticket = d.request(Request::Story(StoryOp::Post(Box::new(post))));
    d.stories.outgoing = Some(ticket);
    d.dispatch(&ctx, &p, None);
    assert!(!d.sheet.open());
    let id = d.stories.feeds[0].peers[0].posts[0].id;
    d.open_story(StoryKey { chat: d.me, id });
    d.dispatch(&ctx, &p, None);
    let own = d.stories.viewer.as_ref().unwrap();
    assert!(own.own && own.photo.is_some() && own.mark.close);
    assert_eq!(own.caption, "😀".repeat(100));
    let ticket = d.request(Request::Story(StoryOp::RemoveMine(id)));
    d.stories.deleted = Some((ticket, id));
    d.dispatch(&ctx, &p, None);
    assert!(!d.sheet.open());
    assert!(d.stories.samples.is_empty());
    assert!(d.stories.feeds[0].peers.is_empty());
}
