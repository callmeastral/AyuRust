//! Build the two wallpaper symbol rows from the same vector paths as the UI.
//! The mask is packed at three resolutions and tinted by the renderer.
use ayurust::ui::icons::{Icon::*, icon};
use eframe::egui::{epaint::tessellator::Tessellator, *};
use image::{
    GrayImage, Luma,
    imageops::{FilterType, resize},
};

fn main() -> anyhow::Result<()> {
    const SAMPLE: u32 = 8;
    let ctx = Context::default();
    let layer = LayerId::new(Order::Middle, Id::unique("symbols"));
    let p = Painter::new(ctx.clone(), layer, Rect::EVERYTHING);
    for (row, list) in [
        [Moon, Star, Sun, Cloud, Heart, Paperclip, Emoji],
        [Star, Chat, Moon, Paperclip, Camera, Emoji, Cloud],
    ]
    .into_iter()
    .enumerate()
    {
        for (i, glyph) in list.into_iter().enumerate() {
            icon(
                &p,
                glyph,
                pos2(16. + 32. * i as f32, 16. + 32. * row as f32),
                if row == 0 { 27. } else { 23. },
                Color32::WHITE,
            );
        }
    }
    p.circle_stroke(pos2(240., 16.), 3.4, Stroke::new(1.4, Color32::WHITE));
    p.circle_filled(pos2(240., 48.), 1.85, Color32::WHITE);
    let mut tess = Tessellator::new(SAMPLE as f32, Default::default(), [1, 1], Vec::new());
    let mut mesh = Mesh::default();
    ctx.graphics(|g| {
        for entry in g.get(layer).unwrap().all_entries() {
            tess.tessellate_shape(entry.shape.clone(), &mut mesh);
        }
    });
    let mut mask = GrayImage::new(256 * SAMPLE, 64 * SAMPLE);
    let cross = |a: Vec2, b: Vec2| a.x * b.y - a.y * b.x;
    for idx in mesh.indices.as_chunks::<3>().0 {
        let [a, b, c] = [0, 1, 2].map(|i| mesh.vertices[idx[i] as usize].pos * SAMPLE as f32);
        let bounds = Rect::from_points(&[a, b, c]);
        let det = cross(b - a, c - a);
        if det.abs() < 1e-8 {
            continue;
        }
        for y in bounds.min.y as u32..(bounds.max.y.ceil() as u32).min(mask.height()) {
            for x in bounds.min.x as u32..(bounds.max.x.ceil() as u32).min(mask.width()) {
                let sample = pos2(x as f32 + 0.5, y as f32 + 0.5);
                let v = cross(sample - a, c - a) / det;
                let w = cross(b - a, sample - a) / det;
                let u = 1. - v - w;
                if u.min(v).min(w) >= -0.0001 {
                    let col = |i: usize| mesh.vertices[idx[i] as usize].color.a() as f32;
                    let coverage = (u * col(0) + v * col(1) + w * col(2)).round() as u8;
                    let prev = mask.get_pixel(x, y).0[0];
                    mask.put_pixel(x, y, Luma([prev.max(coverage)]));
                }
            }
        }
    }
    std::fs::create_dir_all("assets")?;
    for scale in 1..=3 {
        let level = resize(&mask, 256 * scale, 64 * scale, FilterType::Lanczos3);
        level.save(format!("assets/motif{scale}.png"))?;
    }
    Ok(())
}
