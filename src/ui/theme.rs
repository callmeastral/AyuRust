use crate::settings::{ChatStyle, Palette, Prefs};
use eframe::egui::*;
use std::path::Path;
use std::sync::Arc;

pub fn rgb(c: u32) -> Color32 {
    Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}
pub fn alpha(c: Color32, a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), a)
}
pub fn mix(x: Color32, y: Color32, t: f32) -> Color32 {
    let m = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t.clamp(0., 1.)).round() as u8;
    Color32::from_rgb(m(x.r(), y.r()), m(x.g(), y.g()), m(x.b(), y.b()))
}
pub fn normal(size: f32) -> FontId {
    FontId::proportional(size)
}
/// Only for whole emoji clusters. A UI font may contain a monochrome heart
/// or arrow, which otherwise wins even for a joined color sequence.
pub(crate) fn emoji_font(size: f32) -> FontId {
    static FAMILY: std::sync::OnceLock<Arc<str>> = std::sync::OnceLock::new();
    FontId::new(
        size,
        FontFamily::Name(FAMILY.get_or_init(|| "Ayu Emoji".into()).clone()),
    )
}
pub fn bold(size: f32) -> FontId {
    static FAMILY: std::sync::OnceLock<Arc<str>> = std::sync::OnceLock::new();
    FontId::new(
        size,
        FontFamily::Name(FAMILY.get_or_init(|| "Semibold".into()).clone()),
    )
}

pub const ACCENTS: [(u32, u32); 6] = [
    (0x65acff, 0x246ed1),
    (0xa397fc, 0x7155ce),
    (0x39d1ae, 0x087e70),
    (0xff87ae, 0xc34272),
    (0xf6b860, 0xb6670c),
    (0x62c7ed, 0x087ea7),
];

/// Readable foreground at both ends of a short reply stripe.
/// Reuse a small deterministic palette instead of storing colors per peer.
pub fn peer_accent(id: i64, background: Color32) -> Color32 {
    const HUES: [u32; 7] = [
        0xc44945, 0xc87325, 0x9250c5, 0x328547, 0x138a97, 0x376ddd, 0xc54278,
    ];
    let mixed = (id as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    let color = rgb(HUES[((mixed as u128 * 7) >> 64) as usize]);
    legible(color, background)
}
pub(super) fn legible(color: Color32, background: Color32) -> Color32 {
    let base = luminance(background);
    if base < 0.179 {
        tune(color, true, ((base + 0.05) * 4.55 - 0.05).min(1.))
    } else {
        tune(color, false, ((base + 0.05) / 4.55 - 0.05).max(0.))
    }
}
fn luminance(color: Color32) -> f32 {
    static LINEAR: std::sync::OnceLock<[f32; 256]> = std::sync::OnceLock::new();
    let linear = LINEAR.get_or_init(|| {
        std::array::from_fn(|i| {
            let c = i as f32 / 255.;
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        })
    });
    linear[color.r() as usize] * 0.2126
        + linear[color.g() as usize] * 0.7152
        + linear[color.b() as usize] * 0.0722
}
pub(super) fn tune(color: Color32, lighten: bool, limit: f32) -> Color32 {
    let valid = |value| {
        if lighten {
            luminance(value) >= limit
        } else {
            luminance(value) <= limit
        }
    };
    if valid(color) {
        return color;
    }
    let to = if lighten {
        Color32::WHITE
    } else {
        Color32::BLACK
    };
    let (mut low, mut high) = (0., 1.);
    for _ in 0..9 {
        let mid = (low + high) * 0.5;
        if valid(mix(color, to, mid)) {
            high = mid;
        } else {
            low = mid;
        }
    }
    mix(color, to, high)
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Theme {
    pub dark: bool,
    pub rail: Color32,
    pub panel: Color32,
    pub back: Color32,
    pub surface: Color32,
    pub border: Color32,
    pub hover: Color32,
    pub selected: Color32,
    pub accent: Color32,
    pub action: Color32,
    pub text: Color32,
    pub soft: Color32,
    pub dim: Color32,
    pub incoming: Color32,
    pub outgoing: Color32,
    pub bubble_gradient: Option<TextureId>,
    pub green: Color32,
    pub red: Color32,
}
impl Theme {
    pub fn new(p: &Prefs) -> Self {
        Self::styled(p.dark, p.style())
    }
    pub fn styled(dark: bool, p: ChatStyle) -> Self {
        let c = |d, l| rgb(if dark { d } else { l });
        let (d, l) = ACCENTS[p.accent.min(ACCENTS.len() - 1)];
        let (accent, action) = if let Some([r, g, b]) = p.tint {
            let raw = Color32::from_rgb(r, g, b);
            let action = tune(raw, false, 0.174);
            (if dark { tune(raw, true, 0.394) } else { action }, action)
        } else {
            (c(d, l), rgb(l))
        };
        let (rail, panel, back, surface, incoming) = match p.palette {
            Palette::Classic => (
                c(0x141a24, 0xf4f6fa),
                c(0x1a202c, 0xffffff),
                c(0x101721, 0xe9eff6),
                c(0x252d3b, 0xeff2f6),
                c(0x242f3f, 0xffffff),
            ),
            Palette::Stone => (
                c(0x101010, 0xeeeeef),
                c(0x19191b, 0xfcfcfc),
                c(0x09090a, 0xe2e3e5),
                c(0x28282b, 0xeeeeef),
                c(0x252529, 0xffffff),
            ),
            Palette::Fjord => (
                c(0x0b1926, 0xe4f1f8),
                c(0x102433, 0xfafefe),
                c(0x081927, 0xd5e9f5),
                c(0x1d3445, 0xe5f2f9),
                c(0x1a3446, 0xffffff),
            ),
            Palette::Pine => (
                c(0x0b1b19, 0xe8f2eb),
                c(0x122622, 0xfafffc),
                c(0x0c1918, 0xdbeae5),
                c(0x233a35, 0xe8f3ef),
                c(0x1f3833, 0xffffff),
            ),
            Palette::Iris => (
                c(0x1a1629, 0xf0ecfa),
                c(0x231e32, 0xfefcff),
                c(0x151123, 0xe9e3f6),
                c(0x332e45, 0xeee9f8),
                c(0x312b46, 0xffffff),
            ),
            Palette::Clay => (
                c(0x211a16, 0xf6ede3),
                c(0x2b211d, 0xfffcf7),
                c(0x1a1413, 0xf4e4d6),
                c(0x40332e, 0xf6ece4),
                c(0x3b2e2a, 0xffffff),
            ),
        };
        let text = c(0xf1f4fa, 0x18202e);
        let neutral = p.palette == Palette::Classic;
        Self {
            dark,
            rail,
            panel,
            back,
            surface,
            border: if neutral {
                c(0x2b3341, 0xe0e5ec)
            } else {
                mix(panel, text, if dark { 0.10 } else { 0.12 })
            },
            hover: if neutral {
                c(0x222b39, 0xf5f7fa)
            } else {
                mix(panel, surface, 0.72)
            },
            selected: mix(panel, accent, if dark { 0.19 } else { 0.12 }),
            accent,
            action,
            text,
            soft: if neutral {
                c(0xb2bdcf, 0x546377)
            } else {
                mix(panel, text, 0.76)
            },
            dim: if neutral {
                c(0x8d9bb1, 0x718096)
            } else {
                mix(panel, text, 0.61)
            },
            incoming,
            bubble_gradient: None,
            outgoing: if dark {
                mix(if neutral { rgb(0x1c2738) } else { panel }, action, 0.67)
            } else {
                mix(rgb(0xffffff), accent, 0.14)
            },
            green: c(0x4bd6a0, 0x13836a),
            red: c(0xff828b, 0xc53948),
        }
    }
    pub fn apply(&self, ctx: &Context) {
        ctx.set_theme(if self.dark {
            ThemePreference::Dark
        } else {
            ThemePreference::Light
        });
        let mut s = (*ctx.global_style()).clone();
        let mut v = if self.dark {
            Visuals::dark()
        } else {
            Visuals::light()
        };
        v.panel_fill = self.panel;
        v.window_fill = self.panel;
        v.window_stroke = Stroke::new(1., self.border);
        v.window_corner_radius = CornerRadius::same(16);
        v.menu_corner_radius = CornerRadius::same(12);
        v.extreme_bg_color = self.surface;
        v.faint_bg_color = self.hover;
        v.hyperlink_color = self.accent;
        v.override_text_color = Some(self.text);
        v.selection.bg_fill = alpha(self.accent, 90);
        v.selection.stroke = Stroke::new(1., self.accent);
        v.widgets.noninteractive.fg_stroke.color = self.soft;
        v.widgets.inactive.bg_fill = self.surface;
        v.widgets.inactive.weak_bg_fill = self.surface;
        v.widgets.inactive.fg_stroke.color = self.soft;
        v.widgets.hovered.bg_fill = self.selected;
        v.widgets.hovered.weak_bg_fill = self.selected;
        v.widgets.active.bg_fill = self.action;
        v.widgets.active.weak_bg_fill = self.action;
        s.visuals = v;
        s.spacing.item_spacing = vec2(8., 6.);
        s.spacing.button_padding = vec2(10., 7.);
        s.spacing.interact_size = vec2(34., 30.);
        s.spacing.slider_width = 148.;
        s.text_styles.insert(TextStyle::Body, normal(14.));
        s.text_styles.insert(TextStyle::Button, normal(14.));
        s.text_styles.insert(TextStyle::Heading, bold(20.));
        s.text_styles.insert(TextStyle::Small, normal(12.));
        ctx.set_global_style(s);
    }
}

pub fn install_fonts(ctx: &Context) {
    ctx.set_fonts(fonts::base())
}
pub(crate) mod fonts;
fn base_fonts() -> FontDefinitions {
    let mut f = FontDefinitions::default();
    let folder = std::env::var_os("WINDIR").map(|d| Path::new(&d).join("Fonts"));
    let read = |options: &[&str]| -> Option<FontData> {
        let dir = folder.as_ref()?;
        options
            .iter()
            .find_map(|name| std::fs::read(dir.join(name)).ok())
            .map(FontData::from_owned)
    };
    let mut base = f
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    if let Some(font) = read(&["Inter-Regular.ttf", "segoeui.ttf", "arial.ttf"]) {
        f.font_data.insert("Ayu Regular".into(), font.into());
        base.insert(0, "Ayu Regular".into());
    }
    f.families.insert(FontFamily::Proportional, base.clone());
    let mut emoji = base.clone();
    if let Some(font) = folder.as_deref().and_then(fonts::windows_emoji) {
        f.font_data.insert("Ayu Emoji".into(), font.into());
        emoji.insert(0, "Ayu Emoji".into());
    }
    f.families.insert(emoji_font(16.).family, emoji);
    if let Some(font) = read(&[
        "Inter-SemiBold.ttf",
        "seguisb.ttf",
        "segoeuib.ttf",
        "arialbd.ttf",
    ]) {
        f.font_data.insert("Ayu Semibold".into(), font.into());
        base.insert(0, "Ayu Semibold".into());
    }
    f.families.insert(FontFamily::Name("Semibold".into()), base);
    if let Some(font) = read(&["CascadiaMono.ttf", "consola.ttf"]) {
        f.font_data.insert("Ayu Code".into(), font.into());
        f.families
            .entry(FontFamily::Monospace)
            .or_default()
            .insert(0, "Ayu Code".into());
    }
    f
}

pub fn gradient(p: &Painter, r: Rect, tl: Color32, tr: Color32, br: Color32, bl: Color32) {
    let mut mesh = Mesh::default();
    for (pos, col) in [
        (r.left_top(), tl),
        (r.right_top(), tr),
        (r.right_bottom(), br),
        (r.left_bottom(), bl),
    ] {
        mesh.colored_vertex(pos, col);
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    p.add(Shape::mesh(mesh));
}

pub fn soft_rect(p: &Painter, r: Rect, radius: u8, fill: Color32, border: Color32) {
    p.rect_filled(r, radius, fill);
    p.rect_stroke(r, radius, Stroke::new(1., border), StrokeKind::Inside);
}

pub fn text(
    p: &Painter,
    pos: Pos2,
    align: Align2,
    txt: impl ToString,
    font: FontId,
    color: Color32,
) -> Rect {
    p.text(pos, align, txt, font, color)
}

pub fn line(
    p: &Painter,
    pos: Pos2,
    available: f32,
    txt: impl Into<String>,
    font: FontId,
    color: Color32,
) {
    if available < 4. {
        return;
    }
    let mut job = text::LayoutJob::simple_singleline(txt.into(), font, color);
    job.wrap.max_width = available;
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    let g = p.layout_job(job);
    p.galley(pos - vec2(0., g.size().y * 0.5), g, color);
}

pub fn xy(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(pos2(x, y), vec2(w.max(0.), h.max(0.)))
}
pub fn centered(c: Pos2, w: f32, h: f32) -> Rect {
    Rect::from_center_size(c, vec2(w, h))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn custom_accents_keep_buttons_and_messages_readable() {
        let contrast = |a, b| {
            let x = luminance(a);
            let y = luminance(b);
            (x.max(y) + 0.05) / (x.min(y) + 0.05)
        };
        for (palette, _, _) in Palette::ALL {
            for dark in [true, false] {
                for tint in [
                    [0, 0, 0],
                    [255, 255, 255],
                    [255, 0, 0],
                    [0, 255, 0],
                    [0, 0, 255],
                    [240, 230, 1],
                    [32, 23, 56],
                ] {
                    let t = Theme::styled(
                        dark,
                        ChatStyle {
                            palette,
                            tint: Some(tint),
                            ..Default::default()
                        },
                    );
                    assert!(contrast(t.action, Color32::WHITE) >= 4.5);
                    assert!(contrast(t.accent, t.panel) >= 4.);
                    assert!(contrast(t.text, t.incoming) >= 4.5);
                    assert!(contrast(t.text, t.outgoing) >= 4.5);
                    for bg in [t.incoming, t.outgoing] {
                        for peer in 1..=16 {
                            let raw = peer_accent(peer, bg);
                            let caption = peer_accent(peer, mix(bg, raw, 0.09));
                            let actual = contrast(caption, mix(bg, caption, 0.09));
                            assert!(
                                actual >= 4.4,
                                "{palette:?} dark={dark} {bg:?} {caption:?}: {actual}"
                            );
                        }
                    }
                }
            }
        }
    }
}
