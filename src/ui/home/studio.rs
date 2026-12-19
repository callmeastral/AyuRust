use super::*;
pub(super) mod motif;
mod shared;
mod typeface;
mod wallpaper;

#[derive(Default)]
pub(super) struct Studio {
    pub(super) room: ChatStyle,
    shared: shared::Shared,
    typeface: typeface::Library,
    pub(super) scroll: Scroll,
    pub(super) photos: wallpaper::Gallery,
}

impl Desk {
    pub(super) fn style_room(&mut self, chat: ChatId, prefs: &Prefs) {
        if self.active != Some(chat) {
            return;
        }
        self.studio.room = self
            .local
            .styles
            .get(&chat)
            .copied()
            .map(ChatStyle::sanitize)
            .unwrap_or_else(|| prefs.style());
        self.studio.scroll.jump(0.);
        self.sheet = Sheet::RoomStyle(chat);
    }
}

impl Studio {
    pub(super) fn backdrop(
        &self,
        p: &Painter,
        r: Rect,
        t: Theme,
        style: ChatStyle,
        obscured: bool,
    ) {
        if r.width() <= 1. || r.height() <= 1. {
            return;
        }
        let p = &p.with_clip_rect(p.clip_rect().intersect(r));
        let amount = style.strength as f32 / 100.;
        let base = t.back;
        match style.background {
            Background::Plain => {
                p.rect_filled(r, 0, base);
            }
            Background::Soft | Background::Pattern => {
                let a = mix(base, t.accent, amount * if t.dark { 0.09 } else { 0.14 });
                let b = mix(
                    base,
                    if t.dark { rgb(0x36586c) } else { rgb(0xabe0d7) },
                    amount * 0.38,
                );
                gradient(p, r, a, base, b, base);
                if style.background == Background::Pattern {
                    let color = alpha(t.dim, (amount * if t.dark { 40. } else { 50. }) as u8);
                    motif::draw(p, r, color, false);
                }
            }
            Background::Mountains => ridges(p, r, t, amount),
            Background::Tides => tides(p, r, t, amount),
            Background::Photo => {
                p.rect_filled(r, 0, base);
                if !obscured && let Some(img) = self.photos.active(style.blur_photo) {
                    let uv = cover(img.resolution_vec2(), r.size());
                    p.image(
                        img.id(),
                        r,
                        uv,
                        Color32::from_white_alpha((amount * 255.) as u8),
                    );
                }
            }
        }
    }
}
fn cover(size: Vec2, area: Vec2) -> Rect {
    let scale = (area.x / size.x).max(area.y / size.y).max(0.0001);
    Rect::from_center_size(pos2(0.5, 0.5), area / (size * scale))
}

fn ridges(p: &Painter, r: Rect, t: Theme, amount: f32) {
    let sky = if t.dark { rgb(0x19375a) } else { rgb(0x9cc6ef) };
    let horizon = if t.dark { rgb(0x94537b) } else { rgb(0xffdab4) };
    let edge = mix(t.back, mix(sky, t.accent, 0.35), amount * 0.81);
    let glow = mix(t.back, horizon, amount * 0.96);
    gradient(
        p,
        r,
        mix(t.back, sky, amount * 0.6),
        edge,
        glow,
        mix(glow, t.accent, amount * 0.35),
    );
    let body = r.min + vec2(r.width() * 0.71, r.height() * 0.34);
    let factor = (r.width().min(r.height()) / 600.).min(2.);
    let moon = if t.dark { rgb(0xc9e3ff) } else { rgb(0xfff8ca) };
    for (radius, opacity) in [(91., 14.), (68., 20.), (45., 28.), (34., 165.)] {
        p.circle_filled(body, radius * factor, alpha(moon, (opacity * amount) as u8));
    }
    if t.dark {
        let mut seed = 991_u32;
        let mut rand = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 8) as f32 / 16_777_216.
        };
        for _ in 0..72 {
            let at = r.min + vec2(r.width() * rand(), r.height() * 0.49 * rand());
            if at.distance(body) > 45. * factor {
                p.circle_filled(
                    at,
                    (0.5 + rand()) * factor,
                    alpha(moon, (amount * 155.) as u8),
                );
            }
        }
    }
    for layer in 0..5 {
        let l = layer as f32;
        let high = mix(edge, glow, 0.5);
        let near = if t.dark {
            mix(t.back, Color32::BLACK, 0.40)
        } else {
            mix(t.back, t.action, amount * 0.44)
        };
        let tone = mix(high, near, 0.18 + l * 0.18);
        let dark = mix(tone, t.back, 0.31);
        let mut mesh = Mesh::default();
        for i in 0..=96 {
            let f = i as f32 / 96.;
            let x = f * 8.7 + l * 4.3;
            let noise =
                ((x * 9.7).sin() + (x * 4.23).cos() + (x * 23.1).sin()) * (0.009 - l * 0.0017);
            let y = 0.48 + l * 0.097 + 0.079 * x.cos() + 0.032 * (x * 2.21).sin() + noise;
            mesh.colored_vertex(r.min + vec2(r.width() * f, r.height() * y), tone);
            mesh.colored_vertex(r.left_bottom() + vec2(r.width() * f, 0.), dark);
            if i > 0 {
                let j = i * 2;
                mesh.add_triangle(j - 2, j - 1, j);
                mesh.add_triangle(j - 1, j, j + 1);
            }
        }
        p.add(Shape::mesh(mesh));
    }
}

fn tides(p: &Painter, r: Rect, t: Theme, amount: f32) {
    let cool = mix(t.back, t.accent, amount * if t.dark { 0.46 } else { 0.34 });
    let warm = mix(
        t.back,
        if t.dark { rgb(0xbf74c9) } else { rgb(0xf09898) },
        amount * 0.34,
    );
    gradient(p, r, cool, t.back, warm, t.back);
    let mut mesh = Mesh::default();
    for row in 0..22 {
        let u = row as f32 / 21.;
        let tone = mix(t.accent, t.green, u);
        for i in 0..=60 {
            let f = i as f32 / 60.;
            let y = 0.05
                + u * 0.98
                + 0.19 * (f * 5.4 + u * 2.1).sin()
                + 0.045 * (f * 8.9 - u * 7.).cos();
            let point = r.min + vec2(f * r.width(), y * r.height());
            let a = amount * (0.6 + (u * 12.6).cos() * 0.35);
            let from = mesh.vertices.len() as u32;
            mesh.colored_vertex(point, alpha(tone, (a * 68.) as u8));
            mesh.colored_vertex(point + vec2(0., r.height() / 15.), alpha(tone, 0));
            if i > 0 {
                mesh.add_triangle(from - 2, from - 1, from);
                mesh.add_triangle(from - 1, from, from + 1);
            }
        }
    }
    p.add(Shape::mesh(mesh));
}
