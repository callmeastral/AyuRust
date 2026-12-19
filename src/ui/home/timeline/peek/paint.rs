use super::*;
use crate::ui::home::{reactions::quick_key, stickers::demo};

pub(in crate::ui::home::timeline) struct Scope<'a> {
    pub chat: &'a Chat,
    pub prefs: &'a Prefs,
    pub local: &'a Local,
    pub history: &'a History,
    pub t: Theme,
}

fn frame(ctx: &Context, images: &mut Pictures, m: &Message) -> (Option<TextureHandle>, bool) {
    if let Some(animated) = images.clips.enlarged(ctx, m) {
        return (Some(animated), true);
    }
    if let Some(doc) = m.media.animation_id()
        && let Some(texture) = images.animations.get(
            ctx,
            doc,
            crate::telegram::StickerSource::Message(m.chat, m.id),
        )
    {
        return (Some(texture), true);
    }
    if m.media.sample_sticker.is_some() {
        return (None, false);
    }
    // Reuse any full picture already opened in the gallery. Otherwise only
    // request the bounded thumbnail in response to an explicit press.
    let image = images
        .get(ImageKey::Photo(m.chat, m.id), false)
        .or_else(|| images.get(ImageKey::Preview(m.chat, m.id), true));
    (image, false)
}

impl Scope<'_> {
    pub(super) fn reaction_box(&self, ctx: &Context, m: &Message, origin: Pos2) -> Option<Rect> {
        if !self.prefs.peek_react
            || !self.prefs.show_reactions[self.chat.kind.reaction_slot()]
            || !quick_key(self.local, self.prefs).ordinary()
            || !allowed(m)
        {
            return None;
        }
        let screen = ctx.content_rect();
        if screen.width() < 320. || screen.height() < 360. {
            return None;
        }
        let w = (screen.width() * 0.45).clamp(136., 188.);
        let dx = 0.5 * w + 8.;
        let center = screen.center_bottom() - vec2(0., 43.);
        let mut target = centered(center + vec2(dx, 0.), w, 46.);
        if target.expand(DEAD_ZONE).contains(origin) {
            target = target.translate(vec2(-2. * dx, 0.));
        }
        #[cfg(test)]
        ctx.data_mut(|d| d.insert_temp(Id::unique("peek-reaction-box"), target));
        Some(target)
    }
    pub(super) fn draw(
        &self,
        ctx: &Context,
        images: &mut Pictures,
        m: &Message,
        hold: Press,
        target: Option<Rect>,
        now: f64,
    ) {
        let screen = ctx.content_rect();
        let mut p = ctx.layer_painter(LayerId::new(Order::Foreground, Id::unique("held-media")));
        let elapsed = (now - hold.opened.unwrap_or(now)).max(0.) as f32;
        let progress = if self.prefs.animate {
            1. - (1. - (elapsed / 0.135).min(1.)).powi(3)
        } else {
            1.
        };
        if progress < 1. {
            crate::ui::launch::request_animation(ctx)
        }
        p.set_opacity(progress);
        let shade = rgb(0x090f19);
        p.rect_filled(screen, 0, alpha(shade, 218));
        fade(&p, screen, shade);
        let bounds = Rect::from_min_max(screen.min + vec2(17., 73.), screen.max - vec2(17., 87.));
        if bounds.width() < 10. || bounds.height() < 10. {
            return;
        }
        let size = bounds.size().min(vec2(1100., 940.)) * (0.94 + progress * 0.06);
        let room = Rect::from_center_size(bounds.center(), size);
        let (texture, animated) = frame(ctx, images, m);
        let circle = m.media.kind == MediaKind::Round;
        let sticker = m.media.kind == MediaKind::Sticker;
        let compact = if sticker { 510. } else { 650. };
        let content = if circle || sticker {
            let side = room.width().min(room.height()).min(compact);
            centered(room.center(), side, side)
        } else {
            room
        };
        if let Some(image) = texture {
            let rect = pictures::fit(content, &image);
            if circle {
                pictures::round(&p, content, &image);
            } else {
                if !sticker {
                    p.rect_filled(
                        rect.translate(vec2(0., 5.)).expand(2.),
                        19,
                        alpha(Color32::BLACK, 58),
                    );
                }
                pictures::picture(&p, rect, &image, if sticker { 0 } else { 18 }, false);
                if !sticker {
                    p.rect_stroke(
                        rect,
                        18,
                        Stroke::new(1., alpha(Color32::WHITE, 35)),
                        StrokeKind::Inside,
                    );
                }
            }
        } else if let Some(id) = m.media.sample_sticker {
            demo::paint(&p, content, id);
        } else {
            let failed = images.unavailable(ImageKey::Preview(m.chat, m.id));
            icon(
                &p,
                if failed { Icon::Image } else { Icon::Clock },
                room.center() - vec2(0., 19.),
                32.,
                Color32::WHITE,
            );
            text(
                &p,
                room.center() + vec2(0., 20.),
                Align2::CENTER_CENTER,
                if failed {
                    "Миниатюра недоступна"
                } else {
                    "Загрузка…"
                },
                normal(14.),
                Color32::WHITE,
            );
        }
        let name = if m.outgoing {
            "Вы"
        } else if self.chat.kind == Kind::Group && !m.author.is_empty() {
            m.author.as_ref()
        } else {
            self.local
                .aliases
                .get(&m.chat)
                .unwrap_or(&self.chat.title)
                .as_str()
        };
        let clip = matches!(
            m.media.kind,
            MediaKind::Round | MediaKind::Animation | MediaKind::Video
        );
        let label = if clip && animated {
            "Без звука"
        } else if clip {
            "Миниатюра"
        } else {
            m.media.kind.label()
        };
        let heading = xy(
            screen.left() + 24.,
            screen.top() + 12.,
            screen.width() - 48.,
            42.,
        );
        let muted = alpha(Color32::WHITE, 190);
        let glyph = if sticker {
            Icon::Emoji
        } else if clip {
            if animated {
                Icon::VolumeOff
            } else {
                Icon::Play
            }
        } else {
            Icon::Image
        };
        let badge = heading.left_center() + vec2(17., 0.);
        p.circle_filled(badge, 18., alpha(Color32::WHITE, 26));
        icon(&p, glyph, badge, 19., Color32::WHITE);
        line(
            &p,
            heading.left_center() + vec2(46., -8.),
            heading.width() - 116.,
            name,
            bold(15.),
            Color32::WHITE,
        );
        line(
            &p,
            heading.left_center() + vec2(46., 12.),
            heading.width() - 116.,
            format!("{}  ·  {}", label, local_time(m.time).format("%H:%M")),
            normal(12.5),
            muted,
        );
        let esc = centered(heading.right_center() - vec2(23., 0.), 46., 27.);
        soft_rect(
            &p,
            esc,
            8,
            alpha(Color32::BLACK, 75),
            alpha(Color32::WHITE, 60),
        );
        text(
            &p,
            esc.center(),
            Align2::CENTER_CENTER,
            "Esc",
            bold(12.5),
            Color32::WHITE,
        );
        let at = screen.center_bottom() - vec2(0., 43.);
        if let Some(button) = target {
            self.reaction(&p, images, m, hold, button, now);
            let short = screen.width() < 410.;
            let hint = match (hold.armed, short) {
                (true, true) => "Esc для отмены",
                (true, false) => "Отведите для отмены",
                (false, true) => "Отпустите мышь",
                (false, false) => "Отпустите, чтобы закрыть",
            };
            let width = (screen.width() - button.width() - 55.).min(199.);
            let x = if button.center().x > at.x {
                button.left() - width * 0.5 - 14.
            } else {
                button.right() + width * 0.5 + 14.
            };
            text(
                &p,
                pos2(x, at.y),
                Align2::CENTER_CENTER,
                hint,
                normal(13.),
                muted,
            );
        } else {
            text(
                &p,
                at,
                Align2::CENTER_CENTER,
                "Отпустите кнопку мыши, чтобы закрыть",
                normal(13.5),
                muted,
            );
        }
    }
}

impl Scope<'_> {
    fn reaction(
        &self,
        p: &Painter,
        images: &mut Pictures,
        m: &Message,
        hold: Press,
        button: Rect,
        now: f64,
    ) {
        let key = quick_key(self.local, self.prefs);
        let chosen = m
            .reactions
            .iter()
            .any(|v| v.key == key && v.order.is_some());
        let elapsed = hold
            .target_since
            .map_or(0., |t| ((now - t) / ARM_REACTION).clamp(0., 1.) as f32);
        let fill = mix(rgb(0x263549), self.t.action, elapsed);
        soft_rect(
            p,
            button,
            16,
            fill,
            alpha(Color32::WHITE, if elapsed > 0. { 125 } else { 54 }),
        );
        let point = button.left_center() + vec2(25., 0.);
        if let ReactionKey::Custom(id) = key {
            if !images.draw_emoji(p, centered(point, 24., 24.), id, Color32::WHITE, self.prefs) {
                text(
                    p,
                    point,
                    Align2::CENTER_CENTER,
                    images.emoji_alt(id).unwrap_or("✦"),
                    normal(21.),
                    Color32::WHITE,
                );
            }
        } else {
            text(
                p,
                point,
                Align2::CENTER_CENTER,
                key.label(),
                normal(21.),
                Color32::WHITE,
            );
        }
        let label = match (hold.armed, chosen) {
            (true, true) => "Убрать реакцию",
            (true, false) => "Отправить",
            (false, true) => "Снять реакцию",
            (false, false) => "Быстрая реакция",
        };
        let x = button.left() + 45.;
        let width = button.width() - 54.;
        line(
            p,
            pos2(x, point.y - 8.),
            width,
            label,
            bold(13.),
            Color32::WHITE,
        );
        line(
            p,
            pos2(x, point.y + 9.),
            width,
            if hold.armed {
                "Отпустите мышь"
            } else if hold.target_since.is_some() {
                "Задержитесь"
            } else {
                "Перетащите сюда"
            },
            normal(11.5),
            alpha(Color32::WHITE, 199),
        );
    }
}

fn fade(p: &Painter, screen: Rect, c: Color32) {
    let mut mesh = Mesh::default();
    let top = screen.top();
    let bottom = screen.bottom();
    let mut edge = |a: f32, b: f32, from: u8, to: u8| {
        let n = mesh.vertices.len() as u32;
        mesh.colored_vertex(pos2(screen.left(), a), alpha(c, from));
        mesh.colored_vertex(pos2(screen.right(), a), alpha(c, from));
        mesh.colored_vertex(pos2(screen.left(), b), alpha(c, to));
        mesh.colored_vertex(pos2(screen.right(), b), alpha(c, to));
        mesh.add_triangle(n, n + 1, n + 2);
        mesh.add_triangle(n + 1, n + 3, n + 2);
    };
    edge(top, top + 62., 247, 220);
    edge(top + 62., top + 136., 220, 0);
    edge(bottom - 142., bottom - 70., 0, 225);
    edge(bottom - 70., bottom, 225, 247);
    p.add(Shape::mesh(mesh));
}
