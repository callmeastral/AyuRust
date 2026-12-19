use super::*;
use crate::ui::home::studio::cover;

pub(super) struct Textures {
    pub(super) normal: TextureHandle,
    pub(super) alt: Option<TextureHandle>,
}
impl Textures {
    pub(super) fn upload(ctx: &Context, source: ColorImage, alt: Option<ColorImage>) -> Self {
        let handle = |i| ctx.load_texture("chat-wallpaper", i, TextureOptions::LINEAR);
        Self {
            normal: handle(source),
            alt: alt.map(handle),
        }
    }
    fn get(&self, variant: bool) -> &TextureHandle {
        if variant && let Some(v) = &self.alt {
            v
        } else {
            &self.normal
        }
    }
}
pub(super) struct Entry {
    pub(super) key: PaperFile,
    pub(super) image: Textures,
}
#[derive(Default)]
pub(super) struct Canvas {
    pub(super) full: VecDeque<Entry>,
    pub(super) small: VecDeque<Entry>,
    pub(super) failed: HashSet<(PaperFile, bool)>,
    fill: VecDeque<(Vec<u32>, i32, TextureHandle)>,
}
fn linear(colors: &[u32], angle: i32) -> [Color32; 4] {
    let (s, c) = (angle as f32).to_radians().sin_cos();
    let n = c.abs() + s.abs();
    [(-1., -1.), (1., -1.), (1., 1.), (-1., 1.)].map(|(x, y)| {
        mix(
            rgb(colors[0]),
            rgb(colors[1]),
            0.5 + 0.5 * (y * c - x * s) / n,
        )
    })
}

fn field<const EDGE: usize>(colors: &[u32]) -> ColorImage {
    // Three or four soft color fields. Only generated when the swatch changes.

    let knots = if colors.len() == 3 {
        [(0.13, 0.21), (0.91, 0.24), (0.55, 0.89), (0., 0.)]
    } else {
        [(0.18, 0.13), (0.87, 0.25), (0.66, 0.93), (0.05, 0.74)]
    };
    let mut buffer = Vec::with_capacity(EDGE * EDGE);
    let inks = colors.iter().copied().map(rgb).collect::<Vec<_>>();
    for y in 0..EDGE {
        let b = (y as f32 + 0.5) / EDGE as f32;
        for x in 0..EDGE {
            let a = (x as f32 + 0.5) / EDGE as f32;
            let (dx, dy) = (a - 0.5, b - 0.5);
            let bend = 1.38 * (0.41 - dx * dx - dy * dy).max(0.);
            let u = a - dy * bend;
            let v = b + dx * bend;
            let mut sum = [0f32; 4];
            for (ink, (cx, cy)) in inks.iter().zip(knots) {
                let r = 0.092 + (u - cx) * (u - cx) + (v - cy) * (v - cy);
                let weight = 1. / (r * r);
                sum[0] += ink.r() as f32 * weight;
                sum[1] += ink.g() as f32 * weight;
                sum[2] += ink.b() as f32 * weight;
                sum[3] += weight;
            }
            let ch = |i: usize| (sum[i] / sum[3]).round() as u8;
            buffer.push(Color32::from_rgb(ch(0), ch(1), ch(2)));
        }
    }
    ColorImage::new([EDGE, EDGE], buffer)
}
fn texture(p: &Painter, r: Rect, tex: &TextureHandle, uv: Rect, radius: u8, color: Color32) {
    p.add(egui::epaint::RectShape::filled(r, radius, color).with_texture(tex.id(), uv));
}
impl Canvas {
    pub(super) fn insert(&mut self, key: PaperFile, thumb: bool, image: Textures) {
        let (cache, limit) = if thumb {
            (&mut self.small, 36)
        } else {
            (&mut self.full, 2)
        };
        cache.retain(|v| v.key != key);
        cache.push_back(Entry { key, image });
        while cache.len() > limit {
            cache.pop_front();
        }
        self.failed.remove(&(key, thumb));
    }
    pub(super) fn has(&self, key: PaperFile, thumb: bool) -> bool {
        self.full.iter().any(|v| v.key == key) || thumb && self.small.iter().any(|v| v.key == key)
    }
    pub(super) fn wants(&self, key: PaperFile, thumb: bool) -> bool {
        !self.failed.contains(&(key, thumb)) && !self.has(key, thumb)
    }
    fn background(
        &mut self,
        p: &Painter,
        r: Rect,
        colors: &[u32],
        rotation: i32,
        t: Theme,
        mode: &Mode<'_>,
    ) {
        let radius = mode.radius();
        let mini = matches!(mode, Mode::Tile);
        if colors.len() < 2 {
            p.rect_filled(r, radius, colors.first().map_or(t.back, |v| rgb(*v)));
            return;
        }
        let cache_id = rotation + if mini && colors.len() > 2 { 360 } else { 0 };
        if !self
            .fill
            .iter()
            .any(|(c, a, _)| c == colors && *a == cache_id)
        {
            let image = if colors.len() == 2 {
                let [a, b, c, d] = linear(colors, rotation);
                ColorImage::new([2, 2], vec![a, b, d, c])
            } else if mini {
                field::<24>(colors)
            } else {
                field::<96>(colors)
            };
            let handle = p
                .ctx()
                .load_texture("paper-fill", image, TextureOptions::LINEAR);
            if self.fill.len() >= 48 {
                self.fill.pop_front();
            }
            self.fill.push_back((colors.to_vec(), cache_id, handle));
        }
        if let Some((_, _, tex)) = self
            .fill
            .iter()
            .find(|(c, a, _)| c == colors && *a == cache_id)
        {
            let border = 0.5 / tex.resolution_vec2().x;
            let uv = Rect::from_min_max(pos2(border, border), pos2(1. - border, 1. - border));
            texture(p, r, tex, uv, radius, Color32::WHITE);
        }
    }
    pub(super) fn draw(&mut self, p: &Painter, r: Rect, view: View<'_>) {
        let View {
            paper,
            page,
            t,
            mode,
        } = view;
        let mini = matches!(mode, Mode::Tile);
        let radius = mode.radius();
        let palette = if let PaperSource::Channel(e) = &paper.source {
            page.themes
                .iter()
                .find(|v| matches!(&v.key,SharedKey::Emoji(s)if s==e))
                .and_then(|v| v.colors(t.dark))
        } else {
            None
        };
        let (colors, rotation) =
            palette.map_or((&paper.colors, paper.rotation), |v| (&v.paper, v.rotation));
        self.background(p, r, colors, rotation, t, &mode);
        let source = match mode {
            Mode::Preview(Some(image)) if paper.source == PaperSource::Upload => Some(image),
            _ => paper.file().and_then(|key| {
                self.full
                    .iter()
                    .chain(self.small.iter())
                    .find(|v| v.key == key)
                    .map(|v| &v.image)
            }),
        };
        if let Some(images) = source {
            let pattern = paper.pattern();
            let intensity = paper.intensity.unwrap_or(45).clamp(-100, 100);
            let inverted = pattern && intensity < 0;
            let tex = images.get(if pattern { inverted } else { paper.blur });
            let uv = cover(tex.resolution_vec2(), r.size());
            let alpha = if pattern && !inverted {
                (intensity * 255 / 100) as u8
            } else {
                255
            };
            if inverted {
                p.rect_filled(
                    r,
                    radius,
                    Color32::from_black_alpha(((100 + intensity) * 255 / 100) as u8),
                );
            }
            texture(p, r, tex, uv, radius, Color32::from_white_alpha(alpha));
            if paper.photo()
                && t.dark
                && let Some(n) = paper.intensity.filter(|&v| v > 0)
            {
                p.rect_filled(
                    r,
                    radius,
                    Color32::from_black_alpha((n.min(100) * 255 / 100) as u8),
                );
            }
        } else if palette.is_some() && !mini {
            let p = &p.with_clip_rect(p.clip_rect().intersect(r.shrink(radius as f32 * 0.55)));
            motif::draw(
                p,
                r,
                alpha(
                    if t.dark {
                        Color32::WHITE
                    } else {
                        Color32::BLACK
                    },
                    18,
                ),
                true,
            );
        }
    }
}
pub(super) enum Mode<'a> {
    Room,
    Preview(Option<&'a Textures>),
    Tile,
}
impl Mode<'_> {
    fn radius(&self) -> u8 {
        match self {
            Mode::Room => 0,
            Mode::Preview(_) => 14,
            Mode::Tile => 8,
        }
    }
}
pub(super) struct View<'a> {
    pub(super) paper: &'a ChatPaper,
    pub(super) page: &'a ThemePage,
    pub(super) t: Theme,
    pub(super) mode: Mode<'a>,
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn linear_angle_rotates_clockwise_and_fields_reuse_solid_colors() {
        let ab = [0x000000, 0xffffff];
        let (b, w) = (Color32::BLACK, Color32::WHITE);
        assert_eq!(linear(&ab, 0), [b, b, w, w]);
        for (v, expected) in linear(&ab, 90).iter().zip([w, b, b, w]) {
            assert!(v.r().abs_diff(expected.r()) <= 1);
        }
        assert!(
            field::<96>(&[0x2dabe3; 4])
                .pixels()
                .iter()
                .all(|c| *c == rgb(0x2dabe3))
        );
    }
}
