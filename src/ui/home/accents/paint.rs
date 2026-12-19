use super::*;
#[derive(Clone, Copy)]
pub(in crate::ui::home) struct Brush {
    pub(in crate::ui::home) main: Color32,
    colors: [Color32; 3],
    pattern: Option<i64>,
}
impl Brush {
    pub(in crate::ui::home) fn solid(main: Color32) -> Self {
        Self {
            main,
            colors: [main; 3],
            pattern: None,
        }
    }
    pub(in crate::ui::home) fn stripe(self, p: &Painter, r: Rect) {
        let x = r.left();
        let a = r.top() + 2.;
        let b = r.bottom() - 2.;
        let thick = 3.5;
        p.rect_filled(xy(x, a, thick, b - a), 2, self.main);
        if self.colors[0] != self.colors[1] || self.colors[0] != self.colors[2] {
            let mut y = a + 7.;
            let mut n = 1;
            while y + 8. < b {
                let tint = self.colors[n % 3];
                p.add(Shape::convex_polygon(
                    vec![
                        pos2(x, y),
                        pos2(x + thick, y - 2.5),
                        pos2(x + thick, y + 3.),
                        pos2(x, y + 5.5),
                    ],
                    tint,
                    Stroke::NONE,
                ));
                y += 6.;
                n += 1;
            }
        }
    }
    pub(in crate::ui::home) fn decor(
        self,
        p: &Painter,
        r: Rect,
        images: &mut Pictures,
        load: bool,
    ) {
        if let Some(id) = self.pattern {
            let clip = p.with_clip_rect(r.shrink(2.).intersect(p.clip_rect()));
            for (x, y, d, a) in [
                (25., 0., 32., 53),
                (48., -11., 17., 39),
                (58., 9., 20., 32),
                (78., -7., 17., 23),
                (90., 10., 15., 18),
            ] {
                if x + d * 0.5 < r.width() - 14. {
                    images.stamp(
                        &clip,
                        centered(r.right_center() + vec2(-x, y), d, d),
                        id,
                        alpha(self.main, a),
                        load,
                    );
                }
            }
        }
    }
}
impl State {
    pub(in crate::ui::home) fn brush(
        &self,
        peer: ChatId,
        ink: Option<&PeerInk>,
        dark: bool,
        bg: Color32,
    ) -> Brush {
        let Some(ink) = ink else {
            return Brush::solid(replies::colored_author(peer, bg));
        };
        let colors = self
            .resolve(false, ink, dark)
            .map_or_else(|| [peer_accent(peer, bg); 3], |s| s.sample.map(rgb));
        let raw = legible(colors[0], bg);
        let main = legible(colors[0], mix(bg, raw, 0.09));
        Brush {
            main,
            colors,
            pattern: ink.pattern,
        }
    }
    pub(in crate::ui::home) fn ring(&self, chat: &Chat, dark: bool) -> Option<[Color32; 2]> {
        self.resolve(true, chat.ink(true)?, dark)
            .map(|v| v.ring.map(rgb))
    }
}

pub(in crate::ui::home) struct Banner {
    pub(super) bg: [Color32; 2],
    pub(super) pattern: Option<i64>,
    tint: Color32,
}
impl State {
    pub(super) fn backdrop(&self, ink: &PeerInk, t: Theme) -> Banner {
        let colors = self.resolve(true, ink, t.dark);
        let raw = colors.map_or([t.accent; 2], |v| v.bg.map(rgb));
        Banner {
            bg: raw,
            pattern: ink.pattern,
            tint: Color32::WHITE,
        }
    }
    pub(in crate::ui::home) fn profile(&self, chat: &Chat, t: Theme) -> Option<Banner> {
        if let Some(status) = chat.emoji_status.as_ref()
            && status.visible(chrono::Utc::now().timestamp())
            && let Some(gift) = status.gift.as_ref()
        {
            let [inner, outer, tint, _] = gift.backdrop.map(rgb);
            return Some(Banner {
                bg: [inner, outer],
                pattern: Some(gift.pattern),
                tint,
            });
        }
        Some(self.backdrop(chat.ink(true)?, t))
    }
}
impl Banner {
    pub(in crate::ui::home) fn draw(
        &self,
        p: &Painter,
        r: Rect,
        images: &mut Pictures,
        t: Theme,
        load: bool,
    ) -> Theme {
        if !r.intersects(p.clip_rect()) {
            return t;
        }
        let [a, b] = self.bg.map(|v| tune(v, false, 0.164));
        let mut mesh = Mesh::default();
        let corner = 16_f32.min(r.height() * 0.45).min(r.width() * 0.45);
        let inside = r.shrink(corner);
        mesh.colored_vertex(r.center(), a);
        for (i, c) in [
            inside.right_bottom(),
            inside.left_bottom(),
            inside.left_top(),
            inside.right_top(),
        ]
        .into_iter()
        .enumerate()
        {
            for n in 0..=8 {
                let theta = std::f32::consts::FRAC_PI_2 * (i as f32 + n as f32 / 8.);
                mesh.colored_vertex(c + Vec2::angled(theta) * corner, b);
            }
        }
        for n in 1..=36 {
            mesh.add_triangle(0, n, 1 + n % 36)
        }
        p.add(Shape::mesh(mesh));
        if let Some(id) = self.pattern {
            for side in [-1., 1.] {
                for (i, (dx, dy, d, opacity)) in [
                    (0.23, 0.19, 29_f32, 75),
                    (0.38, 0.14, 21., 52),
                    (0.32, 0.44, 32., 60),
                    (0.438, 0.36, 18., 47),
                    (0.41, 0.64, 23., 39),
                    (0.245, 0.64, 16., 43),
                    (0.13, 0.07, 16., 57),
                ]
                .into_iter()
                .enumerate()
                {
                    let offset = if side > 0. && i % 2 == 0 { 4. } else { 0. };
                    let at = r.center_top() + vec2(dx * r.width() * side, dy * r.height() + offset);
                    let d = d.min(r.height() * 0.2);
                    let rect = centered(at, d, d);
                    if r.shrink(1.).contains_rect(rect) {
                        images.stamp(p, rect, id, alpha(self.tint, opacity), load);
                    }
                }
            }
        }
        let mut front = t;
        front.text = Color32::WHITE;
        front.accent = Color32::WHITE;
        front.dim = Color32::WHITE;
        front.panel = a;
        front.red = rgb(0xffedd1);
        front
    }
}
