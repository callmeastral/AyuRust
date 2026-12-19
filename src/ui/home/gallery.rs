use super::*;
use crate::telegram::Portrait;

#[derive(Default)]
pub(super) struct Gallery {
    owner: Option<ChatId>,
    photos: Vec<MsgId>,
    profiles: Vec<Portrait>,
    idx: usize,
    next: Option<i32>,
    pages: Option<Ticket>,
    loading: Option<Ticket>,
    error: Option<String>,
    thumbs: HashMap<i64, TextureHandle>,
    cache: VecDeque<(i64, TextureHandle)>,
    view: View,
}
#[derive(Default)]
struct View {
    scale: f32,
    pan: Vec2,
}
impl View {
    fn zoom(&mut self, scale: f32, from_center: Vec2) {
        let next = scale.clamp(1., 8.);
        self.pan = from_center - (from_center - self.pan) * (next / self.scale.max(1.));
        self.scale = next;
        if self.scale <= 1. {
            self.pan = Vec2::ZERO;
        }
    }
    fn paint(&mut self, ui: &mut Ui, r: Rect, t: Theme, texture: &TextureHandle) {
        let p = ui.painter().with_clip_rect(r);
        let frame = ui.interact(r, ui.scope_id().with("canvas"), Sense::click_and_drag());
        let src = texture.resolution_vec2();
        let fit = (r.width() / src.x).min(r.height() / src.y).min(2.);
        self.scale = self.scale.max(1.);
        let pointer = frame.hover_pos().map_or(Vec2::ZERO, |p| p - r.center());
        if frame.hovered() {
            let step = crate::ui::widgets::take_panel_delta(ui.ctx()).y;
            if step != 0. {
                self.zoom(self.scale * (step * 0.004).exp(), pointer);
            }
        }
        if frame.double_clicked() {
            self.zoom(if self.scale > 1.05 { 1. } else { 2.5 }, pointer);
        }
        if frame.dragged() {
            self.pan += frame.drag_delta();
        }
        let size = src * (fit * self.scale);
        let max = ((size - r.size()) * 0.5).max(Vec2::ZERO);
        self.pan = self.pan.clamp(-max, max);
        let pos = Rect::from_center_size(r.center() + self.pan, size);
        pictures::picture(
            &p,
            pos,
            texture,
            if self.scale == 1. { 8 } else { 0 },
            false,
        );
        let change = ui.input(|i| {
            if i.key_pressed(Key::Plus) || i.key_pressed(Key::Equals) {
                1.25
            } else if i.key_pressed(Key::Minus) {
                0.8
            } else {
                1.
            }
        });
        if change != 1. {
            self.zoom(self.scale * change, Vec2::ZERO);
            ui.ctx().request_repaint();
        }
        if self.scale > 1.01 {
            let label = centered(pos2(r.center().x, r.bottom() - 24.), 88., 31.);
            p.rect_filled(label, 12, alpha(Color32::BLACK, 165));
            text(
                &p,
                label.center(),
                Align2::CENTER_CENTER,
                format!("{}%", (self.scale * 100.).round()),
                bold(13.),
                Color32::WHITE,
            );
            if hit(ui, "reset-view", label)
                .on_hover_text("Вписать в окно")
                .clicked()
            {
                self.zoom(1., Vec2::ZERO);
            }
        }
        frame.on_hover_cursor(if self.scale > 1. {
            CursorIcon::Grab
        } else {
            CursorIcon::ZoomIn
        });
        let _ = t;
    }
}

impl Gallery {
    pub fn active(&self) -> bool {
        self.owner.is_some()
    }
    pub fn purge(&mut self, chat: ChatId, ids: &[MsgId]) {
        if self.owner != Some(chat) || self.photos.is_empty() {
            return;
        }
        let selected = self.photos.get(self.idx).copied();
        self.photos.retain(|item| !ids.contains(item));
        self.idx = selected
            .and_then(|id| self.photos.iter().position(|&v| v == id))
            .unwrap_or(0);
    }
    #[cfg(test)]
    pub fn state(&self) -> (usize, usize, usize, usize) {
        (
            self.idx,
            self.photos.len(),
            self.cache.len(),
            self.thumbs.len(),
        )
    }
    fn step(&mut self, ui: &mut Ui, r: Rect, t: Theme, n: usize, more: bool) -> i32 {
        if n < 2 && !more {
            return 0;
        }
        let p = ui.painter();
        let page = if more {
            format!("{} / {n}+", self.idx + 1)
        } else {
            format!("{} / {n}", self.idx + 1)
        };
        let tag = centered(pos2(r.center().x, r.top() + 23.), 84., 29.);
        p.rect_filled(tag, 13, alpha(Color32::BLACK, 161));
        text(
            p,
            tag.center(),
            Align2::CENTER_CENTER,
            page,
            bold(13.),
            Color32::WHITE,
        );
        for (dir, x, key, glyph, name) in [
            (
                -1,
                r.left() + 26.,
                Key::ArrowLeft,
                Icon::Back,
                "Предыдущая  ←",
            ),
            (
                1,
                r.right() - 26.,
                Key::ArrowRight,
                Icon::Next,
                "Следующая  →",
            ),
        ] {
            if dir < 0 && self.idx == 0 || dir > 0 && self.idx + 1 == n && !more {
                continue;
            }
            let at = pos2(x, r.center().y);
            let button = hit(ui, ("step", dir), centered(at, 38., 54.)).on_hover_text(name);
            p.circle_filled(
                at,
                18.,
                if button.hovered() {
                    t.action
                } else {
                    alpha(Color32::BLACK, 151)
                },
            );
            icon(p, glyph, at, 21., Color32::WHITE);
            if button.clicked() || ui.input_mut(|i| i.consume_key(Modifiers::NONE, key)) {
                return dir;
            }
        }
        0
    }
}
fn can_show(
    m: &Message,
    kind: Kind,
    local: &Local,
    prefs: &Prefs,
    revealed: &HashSet<MsgId>,
) -> bool {
    m.media.kind == MediaKind::Photo
        && m.meta.pending.is_none()
        && !m.media.expiring
        && !prefs.streamer
        && local.accepts(m, kind, prefs)
        && (!m.media.spoiler || revealed.contains(&m.id))
        && m.expires.is_none_or(|v| v > chrono::Utc::now().timestamp())
}
impl Desk {
    pub(super) fn clear_gallery(&mut self) {
        if let Some(v) = self.gallery.loading.take() {
            self.cancel_read(v);
        }
        if let Some(v) = self.gallery.pages.take() {
            self.cancel_read(v);
        }
        self.gallery = Gallery::default();
    }
    pub(super) fn begin_gallery(&mut self, chat: ChatId, id: MsgId, prefs: &Prefs) {
        self.clear_gallery();
        let (Some(c), Some(h)) = (self.chats.get(&chat), self.histories.get(&chat)) else {
            return;
        };
        let photos = h
            .visible()
            .iter()
            .filter(|m| can_show(m, c.kind, &self.local, prefs, &self.viewport.revealed))
            .map(|m| m.id)
            .collect::<Vec<_>>();
        let Some(idx) = photos.iter().position(|&v| v == id) else {
            return;
        };
        self.gallery = Gallery {
            owner: Some(chat),
            photos,
            idx,
            ..Default::default()
        };
        self.sheet = Sheet::Photo(chat, id);
    }
    pub(super) fn photo(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        t: Theme,
        prefs: &Prefs,
        chat: ChatId,
        id: MsgId,
    ) {
        let Some(c) = self.chats.get(&chat) else {
            self.sheet = Sheet::None;
            return;
        };
        let Some(h) = self.histories.get(&chat) else {
            self.sheet = Sheet::None;
            return;
        };
        let Some(m) = h
            .get(id)
            .filter(|m| can_show(m, c.kind, &self.local, prefs, &self.viewport.revealed))
        else {
            self.sheet = Sheet::None;
            return;
        };
        let area = xy(r.left(), r.top(), r.width(), r.height() - 54.);
        let p = ui.painter().clone();
        p.rect_filled(area, 12, t.back);
        let key = ImageKey::Photo(chat, id);
        let handle = self
            .images
            .get(key, true)
            .or_else(|| self.images.get(ImageKey::Preview(chat, id), false));
        if let Some(handle) = handle {
            self.gallery.view.paint(ui, area, t, &handle);
        } else if !self.images.unavailable(key) {
            text(
                &p,
                area.center(),
                Align2::CENTER_CENTER,
                "Загрузка изображения…",
                normal(14.),
                t.soft,
            );
        }
        if self.images.unavailable(key)
            && button(
                ui,
                "retry-photo",
                centered(area.center(), 184., 40.),
                "Загрузить ещё раз",
                false,
                t,
            )
            .clicked()
        {
            self.images.retry(key);
        }
        let dir = self
            .gallery
            .step(ui, area, t, self.gallery.photos.len(), false);
        if dir != 0 {
            let mut i = self.gallery.idx as i32 + dir;
            while i >= 0 && i < self.gallery.photos.len() as i32 {
                let target = self.gallery.photos[i as usize];
                if h.get(target).is_some_and(|item| {
                    can_show(item, c.kind, &self.local, prefs, &self.viewport.revealed)
                }) {
                    self.gallery.idx = i as usize;
                    self.gallery.view = View::default();
                    self.sheet = Sheet::Photo(chat, target);
                    ui.ctx().request_repaint();
                    return;
                }
                i += dir;
            }
        }
        let allow = m.can_export() && !c.protected && !self.offline();
        let right = if allow { 158. } else { 0. };
        let caption = if m.entities.iter().any(|e| e.kind == EntityType::Spoiler)
            && !self.viewport.revealed.contains(&id)
        {
            "Скрытая подпись"
        } else if m.text.is_empty() {
            "Перейти к сообщению"
        } else {
            &m.text
        };
        line(
            &p,
            r.left_bottom() - vec2(0., 29.),
            r.width() - right,
            caption,
            normal(14.),
            t.text,
        );
        line(
            &p,
            r.left_bottom() - vec2(0., 10.),
            r.width() - right,
            local_time(m.time).format("%d.%m.%Y · %H:%M").to_string(),
            normal(12.),
            t.dim,
        );
        if hit(
            ui,
            "photo-return",
            xy(r.left(), r.bottom() - 44., r.width() - right, 44.),
        )
        .on_hover_text("К сообщению")
        .clicked()
        {
            self.sheet = Sheet::None;
            self.jump(chat, id);
            return;
        }
        if allow
            && button(
                ui,
                "save-image",
                xy(r.right() - 145., r.bottom() - 39., 145., 39.),
                "Сохранить как…",
                false,
                t,
            )
            .clicked()
        {
            self.save_dialog(ui.ctx(), chat, id);
        }
    }
    pub(super) fn open_portraits(&mut self, chat: ChatId) {
        self.clear_gallery();
        let Some(c) = self.chats.get(&chat) else {
            return;
        };
        let profiles = c
            .photo_id
            .map(|id| vec![Portrait::current(chat, id)])
            .unwrap_or_default();
        let pages = Some(self.request(Request::Portraits { chat, offset: 0 }));
        self.gallery = Gallery {
            owner: Some(chat),
            profiles,
            pages,
            ..Default::default()
        };
        self.sheet = Sheet::Portraits(chat);
    }
    pub(super) fn portrait_result(
        &mut self,
        req: &Request,
        ticket: Ticket,
        result: Result<Reply, String>,
        ctx: &Context,
        prefs: &Prefs,
    ) {
        if prefs.streamer || self.obscured {
            return;
        }
        let Sheet::Portraits(chat) = self.sheet else {
            return;
        };
        let g = &mut self.gallery;
        if g.owner != Some(chat) {
            return;
        }
        if g.pages == Some(ticket) {
            g.pages = None;
            match result {
                Ok(Reply::Portraits { pictures, more }) => {
                    for item in pictures.into_iter().filter(|p| p.chat == chat) {
                        if let Some(old) = g.profiles.iter_mut().find(|v| v.id == item.id) {
                            *old = item;
                        } else {
                            g.profiles.push(item);
                        }
                    }
                    g.next = more;
                }
                Err(err) => {
                    if g.profiles.is_empty() {
                        g.error = Some(err);
                    } else {
                        self.notify(err);
                    }
                }
                _ => (),
            }
        } else if g.loading == Some(ticket)
            && let Request::Portrait(item) = req
        {
            g.loading = None;
            if g.profiles
                .get(g.idx)
                .is_none_or(|v| v.chat != chat || v.id != item.id)
            {
                return;
            }
            match result {
                Ok(Reply::Portrait(image)) => {
                    if g.cache.len() >= 3 {
                        g.cache.pop_front();
                    }
                    g.cache.push_back((
                        item.id,
                        ctx.load_texture("portrait-full", image, TextureOptions::LINEAR),
                    ));
                }
                Err(err) => g.error = Some(err),
                _ => (),
            }
        }
        ctx.request_repaint();
    }
}

impl Desk {
    pub(super) fn portraits_form(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        t: Theme,
        prefs: &Prefs,
        chat: ChatId,
    ) {
        if prefs.streamer || self.gallery.owner != Some(chat) || !self.chats.contains_key(&chat) {
            self.sheet = Sheet::None;
            return;
        }
        let p = ui.painter().clone();
        let Some(item) = self.gallery.profiles.get(self.gallery.idx).cloned() else {
            let busy = self.gallery.pages.is_some();
            let title = self.gallery.error.as_deref().unwrap_or(if busy {
                "Загружаем фотографии…"
            } else {
                "Нет доступных фотографий"
            });
            line(
                &p,
                r.left_center() - vec2(0., 25.),
                r.width(),
                title,
                normal(14.),
                t.soft,
            );
            if !busy
                && button(
                    ui,
                    "profile-reload",
                    centered(r.center() + vec2(0., 32.), 153., 40.),
                    "Обновить",
                    false,
                    t,
                )
                .clicked()
            {
                self.open_portraits(chat);
            }
            return;
        };
        let area = xy(r.left(), r.top(), r.width(), r.height() - 65.);
        p.rect_filled(area, 12, t.back);
        let caption = self.title(&self.chats[&chat], prefs);
        let g = &mut self.gallery;
        if let Some((_, image)) = g.cache.iter().find(|(id, _)| *id == item.id) {
            g.view.paint(ui, area, t, image);
        } else if let Some(reason) = g.error.as_ref() {
            line(
                &p,
                area.left_center() + vec2(62., -29.),
                area.width() - 124.,
                reason,
                normal(14.),
                t.soft,
            );
            if button(
                ui,
                "try-portrait",
                centered(area.center() + vec2(0., 22.), 168., 40.),
                "Загрузить снова",
                false,
                t,
            )
            .clicked()
            {
                g.error = None;
            }
        } else {
            if let Some(thumb) = self.images.get(ImageKey::Avatar(chat, item.id), false) {
                pictures::picture(&p, centered(area.center(), 134., 134.), &thumb, 17, true);
            }
            text(
                &p,
                area.center() + vec2(0., 90.),
                Align2::CENTER_CENTER,
                "Загрузка…",
                normal(13.),
                t.dim,
            );
        }
        let count = g.profiles.len();
        let dir = g.step(ui, area, t, count, g.next.is_some());
        let date = if item.time > 0 {
            local_time(item.time).format("%d.%m.%Y").to_string()
        } else {
            "Текущее фото".into()
        };
        let nav = r.bottom() - 25.;
        let visible = ((r.width() / 2. / 42.).floor().clamp(1., 7.) as usize).min(count);
        let label_width = r.width() - 42. * visible as f32 - 14.;
        line(
            &p,
            pos2(r.left() + 5., nav - 11.),
            label_width,
            caption,
            bold(15.),
            t.text,
        );
        line(
            &p,
            pos2(r.left() + 5., nav + 11.),
            label_width,
            date,
            normal(13.),
            t.dim,
        );
        let mut index = if dir == 0 {
            g.idx
        } else {
            (g.idx as i32 + dir).clamp(0, count as i32 - 1) as usize
        };
        let start = g
            .idx
            .saturating_sub(visible / 2)
            .min(count.saturating_sub(visible));
        if g.thumbs.len() > 24 {
            g.thumbs.retain(|id, _| {
                g.profiles[start..start + visible]
                    .iter()
                    .any(|p| p.id == *id)
            });
        }
        for i in start..start + visible {
            let at = pos2(
                r.right() - 19. - 42. * ((start + visible).min(count) - 1 - i) as f32,
                nav,
            );
            let box_r = centered(at, 34., 34.);
            if let Some((_, image)) = g.cache.iter().find(|(id, _)| *id == g.profiles[i].id) {
                pictures::picture(&p, box_r, image, 8, true);
            } else if let Some(tiny) = g.profiles[i].tiny.as_ref() {
                let thumb = g.thumbs.entry(g.profiles[i].id).or_insert_with(|| {
                    ui.ctx().load_texture(
                        "portrait-tiny",
                        ImageData::Color(tiny.clone()),
                        TextureOptions::LINEAR,
                    )
                });
                pictures::picture(&p, box_r, thumb, 8, true);
            } else {
                p.rect_filled(box_r, 8, t.surface);
                text(&p, at, Align2::CENTER_CENTER, i + 1, normal(13.), t.dim);
            }
            if i == g.idx {
                p.rect_stroke(
                    box_r.expand(2.),
                    10,
                    Stroke::new(1.5, t.accent),
                    StrokeKind::Outside,
                );
            }
            if hit(ui, ("portrait", i), box_r).clicked() {
                index = i;
            }
        }
        if index != g.idx {
            g.view = View::default();
            g.idx = index;
            g.error = None;
            if let Some(ticket) = g.loading.take() {
                self.cancel_read(ticket);
            }
            ui.ctx().request_repaint();
            return;
        }
        if g.loading.is_none() && g.error.is_none() && !g.cache.iter().any(|(id, _)| *id == item.id)
        {
            self.gallery.loading = Some(self.request(Request::Portrait(item)));
        }
        if self.gallery.idx + 3 >= count
            && self.gallery.pages.is_none()
            && let Some(offset) = self.gallery.next.take()
        {
            self.gallery.pages = Some(self.request(Request::Portraits { chat, offset }));
        }
    }
}

#[test]
fn zoom_preserves_the_source_point_under_the_pointer() {
    let mut v = View::default();
    v.zoom(2., vec2(6., 11.));
    assert_eq!(v.pan, vec2(-6., -11.));
    v.zoom(15., vec2(6., 11.));
    assert_eq!(v.scale, 8.);
    assert_eq!(v.pan, vec2(-42., -77.));
    v.zoom(0., vec2(3., 6.));
    assert_eq!(v.scale, 1.);
    assert_eq!(v.pan, Vec2::ZERO);
}
