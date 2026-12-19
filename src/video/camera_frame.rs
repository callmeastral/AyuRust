//! Bound realtime frame sizes while preserving the field of view.
//! The H.264 encoder receives full macroblocks. Alignment crops only
//! the surplus border, never stretching a landscape source into a square.
use super::*;
#[derive(Clone, Copy)]
struct Axis {
    a: usize,
    b: usize,
    t: u32,
}
fn axis(src: usize, dst: usize, scale: f64) -> Vec<Axis> {
    let pad = (src as f64 - dst as f64 * scale) * 0.5;
    (0..dst)
        .map(|i| {
            let x = (pad + (i as f64 + 0.5) * scale - 0.5).clamp(0., (src - 1) as f64);
            Axis {
                a: x as usize,
                b: (x as usize + 1).min(src - 1),
                t: (x.fract() * 256.) as u32,
            }
        })
        .collect()
}
fn shape(w: usize, h: usize) -> Result<[usize; 2]> {
    ensure!(
        (48..=4096).contains(&w) && (48..=4096).contains(&h),
        "Кадр камеры вне диапазона"
    );
    let factor = (w.max(h) as f64 / 1024.)
        .max((w as f64 * h as f64 / (1024. * 576.)).sqrt())
        .max(1.);
    let size = [w, h].map(|v| ((v as f64 / factor).floor() as usize) & !15);
    ensure!(
        *size.iter().min().unwrap() >= 48,
        "Неверные пропорции видео"
    );
    Ok(size)
}
pub(crate) fn fit(frame: ColorImage) -> Result<ColorImage> {
    let [width, height] = frame.resolution();
    let size = shape(width, height)?;
    if size == [width, height] {
        return Ok(frame);
    }
    let [w, h] = size;
    let factor = (width as f64 / w as f64).min(height as f64 / h as f64);
    let xx = axis(width, w, factor);
    let yy = axis(height, h, factor);
    let src = frame.pixels();
    let mut dst = Vec::with_capacity(w * h);
    for y in yy {
        let a = &src[width * y.a..][..width];
        let b = &src[width * y.b..][..width];
        for x in &xx {
            let (p, q, r, s) = (a[x.a], a[x.b], b[x.a], b[x.b]);
            let blend = |i: usize| {
                let u = u32::from(p[i]) * (256 - x.t) + u32::from(q[i]) * x.t;
                let v = u32::from(r[i]) * (256 - x.t) + u32::from(s[i]) * x.t;
                ((u * (256 - y.t) + v * y.t + 32768) >> 16) as u8
            };
            dst.push(Color32::from_rgb(blend(0), blend(1), blend(2)))
        }
    }
    Ok(ColorImage::new(size, dst))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn camera_modes_stay_aligned_and_preserve_orientation() -> Result<()> {
        for (w, h, expected) in [
            (1920, 1080, [1024, 576]),
            (1280, 720, [1024, 576]),
            (640, 480, [640, 480]),
            (512, 512, [512, 512]),
            (720, 1280, [576, 1024]),
            (1080, 1080, [768, 768]),
        ] {
            assert_eq!(shape(w, h)?, expected);
        }
        assert!(shape(16, 100).is_err());
        for (width, height) in [(1280, 720), (720, 1280), (640, 480)] {
            let frame = ColorImage::new(
                [width, height],
                (0..width * height)
                    .map(|i| {
                        if i % width < width / 2 {
                            Color32::from_rgb(222, 28, 88)
                        } else {
                            Color32::from_rgb(16, 170, 244)
                        }
                    })
                    .collect(),
            );
            let img = fit(frame)?;
            let size = img.resolution();
            let mut enc = H264Encoder::new(size)?;
            let mut dec = H264Decoder::new()?;
            let mut shown = 0;
            for _ in 0..5 {
                if let Some(packet) = enc.frame(&img, false)?
                    && let Some(out) = dec.frame(&packet)?
                {
                    assert_eq!(out.resolution(), size);
                    assert!(out[(22, 12)].r() > 165 && out[(size[0] - 22, size[1] - 11)].b() > 174);
                    shown += 1;
                }
            }
            println!("{width} x {height} => {size:?}, {shown} frames");
            assert!(shown >= 3);
        }
        Ok(())
    }
}
