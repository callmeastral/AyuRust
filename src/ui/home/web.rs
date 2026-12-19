//! Link metadata and thumbnails come exclusively from Telegram. Displaying
//! a message does not contact the linked host or embed third-party content.
use super::*;
use std::sync::Arc;
mod picker;
pub(super) use picker::Picker;

pub(super) struct Card {
    pub height: f32,
    rows: Vec<(Vec2, Arc<Galley>)>,
    photo: Option<Rect>,
}

impl Card {
    pub fn layout(
        p: &Painter,
        t: Theme,
        media: &Media,
        page: &WebCard,
        width: f32,
        font: f32,
    ) -> Self {
        let mut rows = Vec::with_capacity(3);
        let inner = (width - 24.).max(24.);
        let large = page.large() && inner >= 157.;
        let thumb = if page.photo.is_some() && !large && inner >= 166. {
            (inner * 0.28).min(81.)
        } else {
            0.
        };
        let wrap = inner - if thumb > 0. { thumb + 10. } else { 0. };
        let mut y = 9.;
        let mut row = |s: &str, face: FontId, color: Color32, max: usize, indent: f32| {
            if s.is_empty() {
                return;
            }
            let mut job =
                text::LayoutJob::simple(s.to_owned(), face, color, (wrap - indent).max(16.));
            job.wrap.max_rows = max;
            job.wrap.break_anywhere = max == 1;
            let g = p.layout_job(job);
            rows.push((vec2(13. + indent, y), g.clone()));
            y += g.size().y + 4.;
        };
        let primary = font.clamp(13., 20.);
        row(
            if page.host.is_empty() {
                "Ссылка"
            } else {
                &page.host
            },
            bold(12.5),
            t.accent,
            1,
            18.,
        );
        row(&media.title, bold(primary), t.text, 2, 0.);
        row(
            &page.description,
            normal((primary - 1.).max(12.)),
            t.text,
            if large { 3 } else { 4 },
            0.,
        );
        let photo = if large {
            let h = inner / media.aspect().unwrap_or(1.91).clamp(1.18, 2.4);
            let rect = xy(13., y + 4., inner, h);
            y = rect.bottom() + 4.;
            Some(rect)
        } else if thumb > 0. {
            y = y.max(thumb + 13.);
            Some(xy(width - thumb - 9., 9., thumb, thumb))
        } else {
            None
        };
        Self {
            height: y + 5.,
            rows,
            photo,
        }
    }
    pub fn wants_image(&self) -> bool {
        self.photo.is_some()
    }
    pub fn paint(
        &self,
        p: &Painter,
        rect: Rect,
        t: Theme,
        hover: bool,
        texture: Option<&TextureHandle>,
        brush: accents::Brush,
    ) {
        let p = &p.with_clip_rect(rect.intersect(p.clip_rect()));
        p.rect_filled(rect, 9, alpha(t.accent, if hover { 34 } else { 19 }));
        brush.stripe(p, rect);
        icon(p, Icon::Link, rect.min + vec2(20., 16.5), 14., t.accent);
        for (i, (pos, g)) in self.rows.iter().enumerate() {
            if i == 0 {
                p.galley_with_override_text_color(rect.min + *pos, g.clone(), t.accent)
            } else {
                p.galley(rect.min + *pos, g.clone(), t.text)
            }
        }
        if let Some(photo) = self.photo {
            let r = photo.translate(rect.min.to_vec2());
            if let Some(tex) = texture {
                pictures::picture(p, r, tex, 7, true);
            } else {
                p.rect_filled(r, 7, alpha(t.rail, 65));
                icon(p, Icon::Image, r.center(), 22., t.soft);
            }
        }
    }
}

pub(super) fn theme(mut theme: Theme, outgoing: bool) -> Theme {
    if outgoing && theme.dark {
        theme.accent = mix(theme.accent, theme.text, 0.56);
    }
    theme
}

pub(super) fn demo_map() -> ColorImage {
    let mut image = ColorImage::filled([244, 244], rgb(0xece7d8));
    let points = [
        pos2(12., 202.),
        pos2(82., 163.),
        pos2(84., 127.),
        pos2(149., 99.),
        pos2(140., 52.),
        pos2(203., 31.),
    ];
    for y in 0..244 {
        for x in 0..244 {
            let a = x as f32;
            let b = y as f32;
            let p = pos2(a, b);
            let water = a < 36. + (b * 0.033).sin() * 30. || p.distance(pos2(255., 208.)) < 91.;
            let park = p.distance(pos2(119., 132.)) < 72. || b < 36.;
            let mut color = if water {
                0x80c9df
            } else if park {
                0xa5d19e
            } else {
                0xefe6d6
            };
            if !water && ((a + 0.26 * b) % 55. < 6. || (b - 0.26 * a).rem_euclid(76.) < 6.) {
                color = 0xfffdf6;
            }
            for pair in points.windows(2) {
                let step = pair[1] - pair[0];
                let q = pair[0] + step * ((p - pair[0]).dot(step) / step.length_sq()).clamp(0., 1.);
                if p.distance(q) < 5. {
                    color = 0x426bd4;
                }
            }
            for (q, tint) in [(points[0], 0x3670d4), (points[5], 0xd84d50)] {
                let d = p.distance(q);
                if d < 15. {
                    color = if d > 11. { 0xffffff } else { tint };
                }
            }
            image[(x, y)] = rgb(color);
        }
    }
    image
}

impl Desk {
    pub(super) fn refresh_web(&mut self, update: WebRefresh) {
        self.link_options.update(&update);
        let mut dirty = Vec::new();
        let mut changed = Vec::new();
        for (&id, h) in &mut self.histories {
            if !update.includes(id) {
                continue;
            }
            changed.clear();
            h.refresh_web(&update, &mut changed);
            if changed.is_empty() {
                continue;
            }
            changed.sort_unstable();
            changed.dedup();
            if let Some(m) = h.latest()
                && changed.binary_search(&m.id).is_ok()
                && let Some(chat) = self.chats.get_mut(&id)
                && chat.last_id == m.id
            {
                chat.apply_preview(m);
            }
            dirty.extend(changed.iter().map(|&msg| (id, msg)));
        }
        for (chat, id) in dirty {
            self.images.remove(chat, id);
            self.shot_changed(chat, id);
        }
        self.directory.web(&update);
        for m in &mut self.find.results {
            if update.apply(m) {
                self.find.snippets.remove(&m.id);
            }
        }
    }
}

pub(super) fn sample(url: &str, size: WebSize, above: bool) -> Media {
    if !matches!(url, "https://example.org/map" | "https://example.org/lake") {
        let mut page = WebCard {
            above,
            size,
            description: "В деморежиме внешние данные не загружаются".into(),
            ..Default::default()
        };
        if !page.set_address(url) {
            return Media::default();
        }
        return Media {
            kind: MediaKind::Web,
            title: "Пример карточки".into(),
            web: Some(Box::new(page)),
            ..Default::default()
        };
    }
    let map = url.ends_with("/map");
    let mut page=WebCard{ id:if map {539}else{540},above,size,large_default:!map,
        photo:Some(if map{616}else{617}),can_resize:true,
        description: if map {"Карта троп, расписание катеров и прокат велосипедов."}else{"Небольшой маршрут через сосновый лес с остановкой у воды. Подойдёт для первой прогулки."}.into(),
        ..Default::default()};
    if !page.set_address(url) {
        return Media::default();
    }
    Media {
        kind: MediaKind::Web,
        title: if map {
            "Парк у озера"
        } else {
            "К озеру за полтора часа"
        }
        .into(),
        web: Some(Box::new(page)),
        resolution: [900, 470],
        ..Default::default()
    }
}
