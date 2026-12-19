//! The masks come from examples/pattern.rs. Each row fits in one draw call,
//! with no individual icon tessellation while scrolling or resizing.
use super::*;
const SOURCE: [&[u8]; 3] = [
    include_bytes!("../../../../assets/motif1.png"),
    include_bytes!("../../../../assets/motif2.png"),
    include_bytes!("../../../../assets/motif3.png"),
];
fn texture(ctx: &Context) -> Option<TextureHandle> {
    let scale = ctx.pixels_per_point().round().clamp(1., 3.) as usize;
    let key = Id::unique(("wallpaper-icons", scale));
    if let Some(tex) = ctx.data(|d| d.get_temp::<TextureHandle>(key)) {
        return Some(tex);
    }
    let raw = image::load_from_memory(SOURCE[scale - 1])
        .ok()?
        .into_luma8();
    let pixels = raw
        .as_raw()
        .iter()
        .map(|a| Color32::from_white_alpha(*a))
        .collect();
    let image = ColorImage::new([raw.width() as usize, raw.height() as usize], pixels);
    let handle = ctx.load_texture("theme-icons", image, TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(key, handle.clone()));
    Some(handle)
}
pub(super) fn draw(p: &Painter, r: Rect, tint: Color32, large: bool) {
    let rclip = p.clip_rect().intersect(r);
    if !rclip.is_positive() || tint.a() == 0 {
        return;
    }
    let Some(handle) = texture(p.ctx()) else {
        return;
    };
    let (dx, dy, sx, sy, row) = if large {
        (142., 122., 71., 28., 0)
    } else {
        (88., 84., 46., 13., 1)
    };
    let columns = (r.width() / dx).ceil().min(256.) as usize + 1;
    let rows = (r.height() / dy).ceil().min(256.) as usize + 1;
    let mut mesh = Mesh::with_texture(handle.id());
    let count = columns * rows * if large { 3 } else { 2 };
    mesh.vertices.reserve(count * 4);
    mesh.indices.reserve(count * 6);
    let mut stamp = |at: Pos2, col: usize, row: usize| {
        let slot = centered(at, 32., 32.);
        if slot.intersects(rclip) {
            let uv = xy(col as f32 / 8., row as f32 / 2., 1. / 8., 1. / 2.);
            mesh.add_rect_with_uv(slot, uv, tint);
        }
    };
    for j in 0..rows {
        for i in 0..columns {
            let at = r.min + vec2(i as f32 * dx + (j % 2) as f32 * sx, j as f32 * dy + sy);
            stamp(at, (i * 3 + j * 4) % 7, row);
            if large {
                stamp(at + vec2(44., 44.), 7, 0);
                stamp(at + vec2(81., -7.), 7, 1);
            } else {
                stamp(at + vec2(43., 33.), 7, 1);
            }
        }
    }
    p.with_clip_rect(rclip).add(Shape::mesh(mesh));
}
pub(in crate::ui::home) fn sample(p: &Painter, r: Rect, n: usize, tint: Color32) {
    if let Some(tex) = texture(p.ctx()) {
        let uv = xy(
            (n % 8) as f32 / 8.,
            (n / 8 % 2) as f32 / 2.,
            1. / 8.,
            1. / 2.,
        );
        p.image(tex.id(), r, uv, tint);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_sixteen_symbols_have_coverage_and_transparent_gutters() {
        for (i, bytes) in SOURCE.into_iter().enumerate() {
            let edge = 32 * (i + 1) as u32;
            let raw = image::load_from_memory(bytes).unwrap().into_luma8();
            assert_eq!(raw.dimensions(), (edge * 8, edge * 2));
            for i in 0..16 {
                let mut n = 0;
                for y in 0..edge {
                    for x in 0..edge {
                        let a = raw.get_pixel(i % 8 * edge + x, i / 8 * edge + y).0[0];
                        if x == 0 || y == 0 || x == edge - 1 || y == edge - 1 {
                            assert!(a < 12);
                        }
                        n += usize::from(a > 127);
                    }
                }
                assert!(n > 5);
            }
        }
    }
}
