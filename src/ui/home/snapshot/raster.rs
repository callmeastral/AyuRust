//! Minimal software painter used only for offscreen message cards. The input
//! comes from a fresh egui context, so no application or desktop pixels ever
//! enter the result. The only textures are fonts and explicitly selected media.
use super::*;
use anyhow::{Context as _, Result, ensure};
use egui::epaint::{Primitive, Vertex};

type Pixel = [f32; 4];
fn texel(tex: &ColorImage, x: usize, y: usize) -> Pixel {
    tex.pixels()[y * tex.width() + x].to_array().map(f32::from)
}
fn sample(tex: &ColorImage, u: f32, v: f32) -> Pixel {
    let x = (u * tex.width() as f32 - 0.5).clamp(0., (tex.width() - 1) as f32);
    let y = (v * tex.height() as f32 - 0.5).clamp(0., (tex.height() - 1) as f32);
    let l = x as usize;
    let t = y as usize;
    let r = (l + 1).min(tex.width() - 1);
    let b = (t + 1).min(tex.height() - 1);
    let dx = x - l as f32;
    let dy = y - t as f32;
    let a = texel(tex, l, t);
    let b1 = texel(tex, r, t);
    let c = texel(tex, l, b);
    let d = texel(tex, r, b);
    std::array::from_fn(|i| {
        ((a[i] * (1. - dx) + b1[i] * dx) * (1. - dy)) + (c[i] * (1. - dx) + d[i] * dx) * dy
    })
}
fn cross(a: Vec2, b: Vec2) -> f32 {
    a.x * b.y - a.y * b.x
}
fn top_left(v: Vec2) -> bool {
    v.y < 0. || (v.y == 0. && v.x > 0.)
}
fn inside(edge: f32, inclusive: bool) -> bool {
    edge > 0. || edge == 0. && inclusive
}
fn byte(f: f32) -> u8 {
    (f + 0.5).clamp(0., 255.) as u8
}

fn triangle(target: &mut ColorImage, tex: &ColorImage, clip: Rect, scale: f32, mut v: [Vertex; 3]) {
    for item in &mut v {
        item.pos = (item.pos.to_vec2() * scale).to_pos2();
    }
    let area = cross(v[1].pos - v[0].pos, v[2].pos - v[0].pos);
    if !area.is_finite() || area.abs() < 1e-5 {
        return;
    }
    if area < 0. {
        v.swap(1, 2);
    }
    let [a, b, c] = v;
    let bounds = Rect::from_min_max(a.pos.min(b.pos).min(c.pos), a.pos.max(b.pos).max(c.pos))
        .intersect(clip);
    if !bounds.is_positive() {
        return;
    }
    let x0 = bounds.min.x.floor() as usize;
    let x1 = (bounds.max.x.ceil() as usize).min(target.width());
    let y0 = bounds.min.y.floor() as usize;
    let y1 = (bounds.max.y.ceil() as usize).min(target.height());
    let ca = a.color.to_array().map(f32::from);
    let cb = b.color.to_array().map(f32::from);
    let cc = c.color.to_array().map(f32::from);
    let ab = b.pos - a.pos;
    let bc = c.pos - b.pos;
    let ac = a.pos - c.pos;
    let edges = [top_left(bc), top_left(ac), top_left(ab)];
    let inv = 1. / area.abs();
    let uv = a.uv == b.uv && b.uv == c.uv;
    let uniform = a.color == b.color && b.color == c.color;
    let solid = uv && uniform && a.color.a() == 255;
    let width = target.width();
    let pixels = target.pixels_mut();
    for y in y0..y1 {
        let py = y as f32 + 0.5;
        for x in x0..x1 {
            let pt = pos2(x as f32 + 0.5, py);
            let e0 = cross(bc, pt - b.pos);
            if !inside(e0, edges[0]) {
                continue;
            }
            let e1 = cross(ac, pt - c.pos);
            if !inside(e1, edges[1]) {
                continue;
            }
            let e2 = cross(ab, pt - a.pos);
            if !inside(e2, edges[2]) {
                continue;
            }
            let out = &mut pixels[y * width + x];
            if solid {
                *out = a.color;
                continue;
            }
            let [u, v, w] = [e0 * inv, e1 * inv, e2 * inv];
            let mut color = if uniform {
                ca
            } else {
                std::array::from_fn(|i| ca[i] * u + cb[i] * v + cc[i] * w)
            };
            if !uv {
                let rgba = sample(
                    tex,
                    a.uv.x * u + b.uv.x * v + c.uv.x * w,
                    a.uv.y * u + b.uv.y * v + c.uv.y * w,
                );
                for i in 0..4 {
                    color[i] *= rgba[i] * (1. / 255.);
                }
            }
            if color[3] < 0.49 {
                continue;
            }
            let background = out.to_array();
            let k = 1. - color[3] * (1. / 255.);
            let component = |i: usize| byte(color[i] + (background[i] as f32) * k);
            *out = Color32::from_rgba_premultiplied(
                component(0),
                component(1),
                component(2),
                component(3),
            );
        }
    }
}
pub(super) fn paint(ctx: &Context, mut frame: FullOutput, logical: Vec2) -> Result<ColorImage> {
    let d = frame.pixels_per_point;
    let w = (logical.x * d).ceil() as usize;
    let h = (logical.y * d).ceil() as usize;
    ensure!(
        h > 0 && w > 0 && w.saturating_mul(h) <= 16_000_000,
        "Слишком длинный фрагмент. Выберите меньше сообщений"
    );
    let mut target = ColorImage::new([w, h], vec![Color32::TRANSPARENT; w * h]);
    let mut textures: HashMap<TextureId, Arc<ColorImage>> = HashMap::new();
    for (id, batch) in frame.textures_delta.set.drain() {
        for delta in batch {
            let ImageData::Color(image) = delta.image;
            if let Some([x, y]) = delta.pos {
                let dest = Arc::make_mut(textures.get_mut(&id).context("Нет основы текстуры")?);
                let width = dest.width();
                ensure!(
                    x + image.width() <= width && y + image.height() <= dest.height(),
                    "Некорректный размер текстуры"
                );
                for (j, row) in image.pixels().chunks_exact(image.width()).enumerate() {
                    let start = (y + j) * width + x;
                    dest.pixels_mut()[start..start + row.len()].copy_from_slice(row);
                }
            } else {
                textures.insert(id, image);
            }
        }
    }
    frame.textures_delta.clear();
    for command in ctx.tessellate(frame.shapes, d) {
        let Primitive::Mesh(mesh) = command.primitive else {
            continue;
        };
        let tex = textures
            .get(&mesh.texture_id)
            .context("Не удалось отобразить текстуру")?;
        let rect = command.clip_rect;
        let clip = Rect::from_min_max(
            (rect.min.to_vec2() * d).to_pos2(),
            (rect.max.to_vec2() * d).to_pos2(),
        );
        for indices in mesh.indices.as_chunks::<3>().0 {
            let at = |i: usize| mesh.vertices[indices[i] as usize];
            triangle(&mut target, tex, clip, d, [at(0), at(1), at(2)]);
        }
    }
    Ok(target)
}
