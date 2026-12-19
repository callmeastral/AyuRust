use super::*;
use anyhow::{Result, ensure};
use egui::epaint::ImageData;

const WIDTH: f32 = 540.;
const PAD: f32 = 25.;
const GAP: f32 = 10.;
const INSET: f32 = 17.;

struct Block<'a> {
    msg: &'a Message,
    rect: Rect,
    image: Option<(TextureHandle, Vec2)>,
    text: Arc<Galley>,
    sent: String,
    quote: Option<String>,
    reactions: String,
}

fn design(p: &Painter, s: Design, t: Theme, prefs: &Prefs, source: &CardData, name: &str) -> f32 {
    let mut y = PAD;
    let mut items = Vec::new();
    let max_width = WIDTH - 2. * PAD - if source.messages.len() == 1 { 0. } else { 47. };
    let body_w = max_width - 2. * INSET;
    for m in &source.messages {
        let texture = source
            .images
            .get(&m.id)
            .filter(|_| s.photos && (!m.media.spoiler || s.reveal));
        let photo = texture.map(|img| {
            let ratio = (img.width() as f32 / img.height().max(1) as f32).max(0.01);
            let w = body_w.min(344. * ratio);
            (
                p.ctx().load_texture(
                    "card-photo",
                    ImageData::Color(img.clone()),
                    TextureOptions::LINEAR,
                ),
                vec2(w, w / ratio),
            )
        });
        let mut job = rich::text_job(m, body_w, prefs, t, s.reveal).0;
        if m.media.kind != MediaKind::None && photo.is_none() {
            let label = if m.media.spoiler && !s.reveal {
                "Скрытое вложение"
            } else {
                m.media.kind.label()
            };
            let mut other = text::LayoutJob::simple(label.to_owned(), normal(14.), t.dim, body_w);
            if !job.text.is_empty() {
                other.append("\n", 0., text::TextFormat::simple(normal(14.), t.dim));
            }
            if !job.text.is_empty() {
                for section in &job.sections {
                    if let Some(part) = job
                        .text
                        .get(section.byte_range.start.0..section.byte_range.end.0)
                    {
                        other.append(part, 0., section.format.clone());
                    }
                }
            }
            job = other;
        }
        job.wrap.break_anywhere = false;
        let empty = job.text.is_empty();
        let content = p.layout_job(job);
        let reply = s
            .quotes
            .then(|| {
                source
                    .messages
                    .iter()
                    .find(|old| Some(old.id) == m.reply)
                    .map(|old| old.preview())
            })
            .flatten();
        let date = if s.dates {
            local_time(m.time).format("%d.%m.%Y · %H:%M").to_string()
        } else {
            String::new()
        };
        let reactions = if s.reactions {
            m.reactions
                .iter()
                .filter(|r| r.count > 0)
                .take(6)
                .map(|r| format!("{} {}", r.key.label(), r.count))
                .collect::<Vec<_>>()
                .join("    ")
        } else {
            String::new()
        };
        let mut height = 30.;
        if s.names {
            height += 26.;
        }
        if reply.is_some() {
            height += 33.;
        }
        let mut desired = content.size().x + 2. * INSET;
        if !empty {
            height += content.size().y;
        }
        if let Some((_, size)) = &photo {
            height += size.y + if empty { 0. } else { 12. };
            desired = desired.max(size.x + INSET * 2.);
        }
        if !date.is_empty() || !reactions.is_empty() {
            height += 31.;
        }
        let width = if source.messages.len() == 1 || reply.is_some() || !reactions.is_empty() {
            max_width
        } else {
            desired.clamp(201., max_width)
        };
        let x = if m.outgoing { WIDTH - PAD - width } else { PAD };
        let rect = xy(x, y, width, height);
        y = rect.bottom() + GAP;
        items.push(Block {
            msg: m,
            rect,
            image: photo,
            text: content,
            sent: date,
            quote: reply,
            reactions,
        });
    }
    let h = (y - GAP + PAD).ceil();
    let bounds = xy(0., 0., WIDTH, h);
    if s.background {
        let first = mix(t.back, t.accent, if t.dark { 0.22 } else { 0.32 });
        let other = mix(t.back, t.action, if t.dark { 0.35 } else { 0.14 });
        gradient(p, bounds, first, t.back, other, t.back);
        for y in 0..(h / 55.) as i32 + 1 {
            for x in 0..11 {
                let point = pos2(
                    9. + (x as f32) * 55. + if y % 2 == 1 { 22. } else { 0. },
                    13. + y as f32 * 55.,
                );
                p.circle_filled(point, 1.5, alpha(t.accent, 46));
            }
        }
    }
    for item in items {
        let m = item.msg;
        let r = item.rect;
        if s.background {
            p.rect_filled(r.translate(vec2(0., 3.)), 18, alpha(Color32::BLACK, 19));
        }
        p.rect_filled(r, 18, if m.outgoing { t.outgoing } else { t.incoming });
        let mut at = r.left_top() + vec2(INSET, 15.);
        let accent = if m.outgoing && t.dark {
            rgb(0xbedeff)
        } else {
            t.accent
        };
        let soft = if m.outgoing {
            mix(t.text, t.outgoing, 0.30)
        } else {
            t.dim
        };
        let width = r.width() - INSET * 2.;
        if s.names {
            let title = if m.outgoing {
                name
            } else if m.author.is_empty() {
                "Собеседник"
            } else {
                &m.author
            };
            line(p, at + vec2(0., 9.), width, title, bold(15.), accent);
            at.y += 26.;
        }
        if let Some(q) = item.quote {
            p.rect_filled(
                Rect::from_min_size(at, vec2(width, 26.)),
                6,
                alpha(accent, 24),
            );
            p.rect_filled(Rect::from_min_size(at, vec2(3., 26.)), 2, accent);
            line(p, at + vec2(10., 13.), width - 17., q, normal(13.), soft);
            at.y += 33.;
        }
        if let Some((handle, size)) = item.image {
            pictures::picture(
                p,
                Rect::from_min_size(at + vec2((width - size.x) * 0.5, 0.), size),
                &handle,
                10,
                false,
            );
            at.y += size.y + 12.;
        }
        p.galley(at, item.text, t.text);
        let stamp = r.right_bottom() - vec2(INSET, 22.);
        let stamp_w = if !item.sent.is_empty() {
            text(
                p,
                stamp,
                Align2::RIGHT_CENTER,
                item.sent,
                normal(12.5),
                soft,
            )
            .width()
                + 11.
        } else {
            0.
        };
        if !item.reactions.is_empty() {
            line(
                p,
                pos2(at.x, stamp.y),
                width - stamp_w,
                item.reactions,
                normal(14.5),
                accent,
            );
        }
    }
    h
}
pub(super) fn render(source: &CardData, name: &str, s: Design) -> Result<ColorImage> {
    ensure!(
        !source.messages.is_empty()
            && source.messages.len() <= 12
            && source.messages.iter().all(Message::can_export),
        "Сохранение сообщения запрещено"
    );
    let prefs = Prefs {
        dark: s.dark,
        accent: s.accent,
        font_size: 17.,
        ..Prefs::default()
    };
    let t = Theme::new(&prefs);
    let ctx = Context::default();
    install_fonts(&ctx);
    let mut input = RawInput {
        screen_rect: Some(xy(0., 0., WIDTH, 20000.)),
        max_texture_side: Some(8192),
        ..Default::default()
    };
    input
        .viewports
        .entry(ViewportId::ROOT)
        .or_default()
        .native_pixels_per_point = Some(2.);
    let mut h = 0.;
    let frame = ctx.run_ui(input, |ui| {
        let p = ui
            .ctx()
            .layer_painter(LayerId::new(Order::Middle, Id::unique("card-content")));
        h = design(&p, s, t, &prefs, source, name);
    });
    let size = vec2(WIDTH, h);
    raster::paint(&ctx, frame, size)
}
