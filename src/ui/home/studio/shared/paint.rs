use super::*;
/// A tiny one-dimensional texture can be shared by all outgoing bubbles.
/// The renderer clips it to the same radii as a regular painted rectangle.
impl Theme {
    pub(in crate::ui::home) fn outgoing_rect(
        self,
        p: &Painter,
        r: Rect,
        corners: impl Into<CornerRadius>,
    ) {
        if let Some(id) = self.bubble_gradient {
            let uv = Rect::from_min_max(pos2(0., 0.125), pos2(1., 0.875));
            p.add(egui::epaint::RectShape::filled(r, corners, Color32::WHITE).with_texture(id, uv));
        } else {
            p.rect_filled(r, corners, self.outgoing);
        }
    }
}
fn stops(raw: &[u32], fallback: Color32) -> [Color32; 4] {
    match raw {
        [] => [fallback; 4],
        [a] => [rgb(*a); 4],
        [a, b] => {
            let (x, y) = (rgb(*a), rgb(*b));
            [x, mix(x, y, 0.333), mix(x, y, 0.667), y]
        }
        [a, b, c] => [
            rgb(*a),
            mix(rgb(*a), rgb(*b), 0.667),
            mix(rgb(*b), rgb(*c), 0.333),
            rgb(*c),
        ],
        [a, b, c, d, ..] => [rgb(*a), rgb(*b), rgb(*c), rgb(*d)],
    }
}
fn paper(colors: &SharedColors, fallback: Color32) -> [Color32; 4] {
    let mut out = stops(&colors.paper, fallback);
    if let [a, b] = &colors.paper[..] {
        let (s, c) = (colors.rotation as f32).to_radians().sin_cos();
        let n = c.abs() + s.abs();
        for (v, (x, y)) in out
            .iter_mut()
            .zip([(-1., -1.), (1., -1.), (1., 1.), (-1., 1.)])
        {
            *v = mix(rgb(*a), rgb(*b), 0.5 + 0.5 * (x * s + y * c) / n);
        }
    } else if colors.paper.len() == 3 {
        out = [
            rgb(colors.paper[0]),
            rgb(colors.paper[1]),
            rgb(colors.paper[2]),
            mix(out[0], out[3], 0.5),
        ];
    }
    out
}
#[derive(Clone, Copy)]
pub(super) struct Surface {
    pub(super) theme: Theme,
    ramp: [Color32; 4],
    wall: [Color32; 4],
    intensity: i32,
}
impl Surface {
    pub(super) fn default_skin(t: Theme) -> Self {
        Self {
            theme: t,
            ramp: [t.outgoing; 4],
            wall: [t.back; 4],
            intensity: 0,
        }
    }
    pub(super) fn new(colors: &SharedColors, dark: bool) -> Self {
        let [_, r, g, b] = colors.accent.to_be_bytes();
        let mut t = Theme::styled(
            dark,
            ChatStyle {
                tint: Some([r, g, b]),
                ..Default::default()
            },
        );
        // Telegram may supply an extremely bright outbox for a dark base,
        // or omit one of the two base themes. Keep the app's text legible.
        let ramp = stops(&colors.outgoing, t.outgoing).map(|c| {
            if dark {
                tune(c, false, 0.080)
            } else {
                mix(tune(c, true, 0.55), Color32::WHITE, 0.26)
            }
        });
        let wall = paper(colors, t.back).map(|c| {
            if dark {
                tune(mix(c, t.back, 0.09), false, 0.18)
            } else {
                tune(mix(c, t.back, 0.10), true, 0.42)
            }
        });
        t.outgoing = ramp[3];
        t.back = mix(wall[0], wall[2], 0.5);
        t.incoming = mix(t.incoming, t.back, if dark { 0.19 } else { 0.08 });
        Self {
            theme: t,
            ramp,
            wall,
            intensity: colors.intensity,
        }
    }
    pub(super) fn show(self, p: &Painter, r: Rect, mini: bool) {
        let p = &p.with_clip_rect(p.clip_rect().intersect(r));
        if mini {
            let [a, b, c, d] = self.wall;
            gradient(p, r, a, b, c, d);
        }
        if self.intensity == 0 || mini {
            return;
        }
        let ink = if self.intensity < 0 {
            Color32::BLACK
        } else {
            Color32::WHITE
        };
        let col = alpha(ink, (self.intensity.abs().min(100) as f32 * 0.49) as u8);
        motif::draw(p, r, col, true);
    }
}
pub(super) struct Skin {
    pub(super) chat: ChatId,
    pub(super) surface: Surface,
    _handle: Option<TextureHandle>,
    wallpaper: TextureHandle,
}
impl Skin {
    pub(super) fn make(ctx: &Context, chat: ChatId, mut surface: Surface) -> Self {
        let mut handle = None;
        if !surface.ramp.iter().all(|c| *c == surface.ramp[0]) {
            let image = ColorImage::new([1, 4], surface.ramp.to_vec());
            let h = ctx.load_texture("chat-bubble", image, TextureOptions::LINEAR);
            surface.theme.bubble_gradient = Some(h.id());
            handle = Some(h);
        }
        Self {
            chat,
            surface,
            _handle: handle,
            wallpaper: {
                let [a, b, c, d] = surface.wall;
                ctx.load_texture(
                    "theme-paper",
                    ColorImage::new([2, 2], vec![a, b, d, c]),
                    TextureOptions::LINEAR,
                )
            },
        }
    }
    pub(super) fn preview(&self, p: &Painter, r: Rect) {
        self.gradient(p, r, 14);
    }
    fn gradient(&self, p: &Painter, r: Rect, radius: u8) {
        let uv = Rect::from_min_max(pos2(0.25, 0.25), pos2(0.75, 0.75));
        p.add(
            egui::epaint::RectShape::filled(r, radius, Color32::WHITE)
                .with_texture(self.wallpaper.id(), uv),
        );
    }
}
impl Studio {
    pub(in crate::ui::home) fn shared_backdrop(
        &mut self,
        p: &Painter,
        r: Rect,
        chat: ChatId,
        base: Theme,
    ) -> Option<Theme> {
        let dark = base.dark;
        let state = &mut self.shared;
        if state
            .skin
            .as_ref()
            .is_none_or(|v| v.chat != chat || v.surface.theme.dark != dark)
        {
            let page = &state.cache.get(&chat)?.page;
            let palette = page.get(&page.current).and_then(|v| v.colors(dark));
            let surface = if let Some(c) = palette {
                Surface::new(c, dark)
            } else if page.wall.current.is_some() {
                state
                    .papers
                    .backdrop(p, r, page.wall.current.as_ref()?, page, base);
                return Some(base);
            } else {
                return None;
            };
            state.skin = Some(Skin::make(p.ctx(), chat, surface));
        }
        let skin = state.skin.as_ref()?;
        let page = &state.cache.get(&chat)?.page;
        if let Some(paper) = &page.wall.current {
            state.papers.backdrop(p, r, paper, page, skin.surface.theme);
        } else {
            skin.gradient(p, r, 0);
            skin.surface.show(p, r, false);
        }
        Some(skin.surface.theme)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn luminance(v: Color32) -> f32 {
        fn l(a: u8) -> f32 {
            let u = a as f32 / 255.;
            if u <= 0.04045 {
                u / 12.92
            } else {
                ((u + 0.055) / 1.055).powf(2.4)
            }
        }
        0.2126 * l(v.r()) + 0.7152 * l(v.g()) + 0.0722 * l(v.b())
    }
    fn contrast(a: Color32, b: Color32) -> f32 {
        let (x, y) = (luminance(a), luminance(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }
    #[test]
    fn edge_colors_keep_fallback_day_and_night_text_readable() {
        for dark in [false, true] {
            for tint in [0, 0xffffff, 0xff0000, 0xffff00, 0x00fffc, 0x8a61d7] {
                let colors = SharedColors {
                    accent: tint,
                    outgoing: vec![tint, 0, 0xffffff, 0xe21],
                    paper: vec![tint, 0xffffff],
                    rotation: 315,
                    intensity: -55,
                };
                let s = Surface::new(&colors, dark);
                for ink in s.ramp.into_iter().chain([s.theme.incoming]) {
                    assert!(contrast(s.theme.text, ink) > 4.5);
                }
            }
        }
    }
    #[test]
    fn repeated_frames_reuse_uploaded_bubble_and_backdrop() {
        let mut d = Desk::demo(&Options::parse(["--demo".into()].into_iter()));
        let ctx = Context::default();
        let p = ctx.layer_painter(LayerId::background());
        let chat = d.active.unwrap();
        d.preview_theme("themed", &Prefs::default());
        let mut sample = |dark| {
            d.studio
                .shared_backdrop(
                    &p,
                    xy(0., 0., 530., 470.),
                    chat,
                    Theme::styled(dark, ChatStyle::default()),
                )
                .unwrap()
                .bubble_gradient
                .unwrap()
        };
        let id = sample(true);
        for _ in 0..20 {
            assert_eq!(sample(true), id);
        }
        assert_ne!(id, sample(false));
    }
}
