//! Decode wallpapers off the UI thread. Patterns contain only vector shapes or a PNG mask.
use super::*;
use eframe::egui::{Color32, ColorImage};
use resvg::{tiny_skia, usvg};
use std::io::Read;

const SVG_LIMIT: u64 = 2 * 1024 * 1024;
fn vector(data: &[u8], edge: u32) -> Result<ColorImage> {
    let mut svg = Vec::new();
    flate2::read::GzDecoder::new(data)
        .take(SVG_LIMIT + 1)
        .read_to_end(&mut svg)?;
    ensure!(svg.len() as u64 <= SVG_LIMIT, "Узор слишком сложный");
    let xml = std::str::from_utf8(&svg)?;
    let doc = usvg::roxmltree::Document::parse_with_options(
        xml,
        usvg::roxmltree::ParsingOptions {
            allow_dtd: false,
            nodes_limit: 20000,
            ..Default::default()
        },
    )?;
    // A chat pattern has no embedded images, remote fonts, effects or recursive references.
    for n in doc.descendants().filter(|v| v.is_element()) {
        ensure!(
            matches!(
                n.tag_name().name(),
                "svg"
                    | "path"
                    | "rect"
                    | "ellipse"
                    | "circle"
                    | "g"
                    | "line"
                    | "polygon"
                    | "polyline"
                    | "title"
                    | "desc"
                    | "defs"
                    | "clipPath"
                    | "style"
                    | "metadata"
                    | "symbol"
                    | "use"
            ),
            "Неподдерживаемый элемент узора"
        );
        if n.has_tag_name("use") {
            ensure!(
                n.ancestors().skip(1).all(|p| !p.has_tag_name("symbol")
                    && !p.has_tag_name("defs")
                    && !p.has_tag_name("use"))
                    && n.attributes()
                        .filter(|a| a.name() == "href")
                        .all(|a| a.value().starts_with('#')),
                "Некорректный элемент узора"
            );
        }
    }
    let opt = usvg::Options {
        max_depth: 48,
        ..Default::default()
    };
    let resolvers = usvg::Resolvers {
        image_href: usvg::ImageHrefResolver {
            resolve_data: Box::new(|_, _, _, _| None),
            resolve_string: Box::new(|_, _, _| None),
        },
    };
    let tree = usvg::Tree::from_xmltree(&doc, &opt, &resolvers)?;
    let (w, h) = (tree.size().width(), tree.size().height());
    ensure!(
        w.is_finite() && h.is_finite() && w.min(h) >= 1. && w.max(h) <= 32768.,
        "Некорректный размер узора"
    );
    let scale = edge as f32 / w.max(h);
    let width = (w * scale).round().clamp(1., edge as f32) as u32;
    let height = (h * scale).round().clamp(1., edge as f32) as u32;
    let mut dst = tiny_skia::Pixmap::new(width, height).context("Не удалось создать фон")?;
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut dst.as_mut(),
    );
    let pixels = dst
        .data()
        .as_chunks::<4>()
        .0
        .iter()
        .map(|c| Color32::from_black_alpha(c[3]))
        .collect();
    Ok(ColorImage::new([width as usize, height as usize], pixels))
}

/// Downsample to a 450px edge, then a separable 25x25 box, clamping the border pixels.
pub(crate) fn blur_image(image: &ColorImage) -> ColorImage {
    let [w, h] = image.resolution();
    let scale = (450. / w.max(h) as f32).min(1.);
    let (tw, th) = (
        ((w as f32 * scale).round() as usize).max(1),
        ((h as f32 * scale).round() as usize).max(1),
    );
    let mut bins = vec![[0u32; 4]; tw * th];
    for (y, row) in image.pixels().chunks_exact(w).enumerate() {
        let out = &mut bins[y * th / h * tw..][..tw];
        for (x, p) in row.iter().enumerate() {
            let v = &mut out[x * tw / w];
            v[0] += p.r() as u32;
            v[1] += p.g() as u32;
            v[2] += p.b() as u32;
            v[3] += 1;
        }
    }
    let mut pixels: Vec<_> = bins
        .into_iter()
        .map(|[r, g, b, n]| {
            Color32::from_rgb(
                (r / n.max(1)) as u8,
                (g / n.max(1)) as u8,
                (b / n.max(1)) as u8,
            )
        })
        .collect();
    let mut temp = vec![Color32::BLACK; pixels.len()];
    axis(tw, th, &pixels, &mut temp);
    axis(th, tw, &temp, &mut pixels);
    ColorImage::new([tw, th], pixels)
}
fn axis(width: usize, height: usize, src: &[Color32], dst: &mut [Color32]) {
    for y in 0..height {
        let line = &src[y * width..(y + 1) * width];
        let mut sum = [0u32; 3];
        for i in 0usize..25 {
            let c = line[i.saturating_sub(12).min(width - 1)];
            sum[0] += c.r() as u32;
            sum[1] += c.g() as u32;
            sum[2] += c.b() as u32;
        }
        for x in 0..width {
            dst[x * height + y] = Color32::from_rgb(
                ((sum[0] + 12) / 25) as u8,
                ((sum[1] + 12) / 25) as u8,
                ((sum[2] + 12) / 25) as u8,
            );
            let a = line[x.saturating_sub(12)];
            let b = line[(x + 13).min(width - 1)];
            sum[0] = sum[0] + b.r() as u32 - a.r() as u32;
            sum[1] = sum[1] + b.g() as u32 - a.g() as u32;
            sum[2] = sum[2] + b.b() as u32 - a.b() as u32;
        }
    }
}
pub(super) fn render(data: &[u8], pattern: bool, thumb: bool) -> Result<Reply> {
    let edge = if thumb {
        200
    } else if pattern {
        1400
    } else {
        2048
    };
    let mut image = if pattern && data.starts_with(&[31, 139]) {
        vector(data, edge)?
    } else {
        decode(data, edge)?
    };
    if pattern {
        for pixel in image.pixels_mut() {
            *pixel = Color32::from_black_alpha(pixel.a());
        }
    }
    let blur = if pattern {
        let mut inv = image.clone();
        for c in inv.pixels_mut() {
            *c = Color32::from_black_alpha(255 - c.a());
        }
        Some(Box::new(inv))
    } else {
        (!thumb).then(|| Box::new(blur_image(&image)))
    };
    Ok(Reply::PaperPixels(Box::new(image), blur))
}
#[cfg(test)]
mod tests {
    use super::*;
    fn gzip(xml: &str) -> Vec<u8> {
        use std::io::Write;
        let mut z = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        z.write_all(xml.as_bytes()).unwrap();
        z.finish().unwrap()
    }
    #[test]
    fn renders_tgv_and_rejects_external_resources() {
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="100"><path d="M0 0h100v100H0z"/></svg>"#;
        let im = vector(&gzip(svg), 200).unwrap();
        assert_eq!(im.resolution(), [200, 100]);
        assert_eq!(im[(12, 41)], Color32::BLACK);
        assert_eq!(im[(130, 10)].a(), 0);
        for part in ["<image href=\"test\"/>", "<filter/>", "<script/>"] {
            assert!(vector(&gzip(&svg.replace("</svg>", &format!("{part}</svg>"))), 200).is_err());
        }
        assert!(vector(&gzip(&" ".repeat(SVG_LIMIT as usize + 1)), 200).is_err());
        assert!(vector(&[0, 1], 200).is_err());
    }
    #[test]
    fn blur_preserves_solids_dimension_and_radius() {
        for size in [[1, 1], [325, 87], [1200, 600], [10, 680]] {
            let im = blur_image(&ColorImage::filled(size, Color32::from_rgb(32, 45, 160)));
            assert_eq!(
                *im.resolution().iter().max().unwrap(),
                (*size.iter().max().unwrap()).min(450)
            );
            assert!(
                im.pixels()
                    .iter()
                    .all(|p| *p == Color32::from_rgb(32, 45, 160))
            );
        }
        let mut img = ColorImage::filled([81, 42], Color32::BLACK);
        for y in 0..42 {
            img[(40, y)] = Color32::WHITE
        }
        let out = blur_image(&img);
        for x in 0..81 {
            assert_eq!(
                out[(x, 22)].r(),
                if (28..=52).contains(&x) { 10 } else { 0 }
            );
        }
    }
}
