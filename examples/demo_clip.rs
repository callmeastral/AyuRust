//! Regenerates the original synthetic video used by the offline viewer.
use image::{
    Delay, Frame, Rgba, RgbaImage,
    codecs::gif::{GifEncoder, Repeat},
};
use std::{f32::consts::TAU, fs::File};

fn color(a: [u8; 3], b: [u8; 3], u: f32) -> Rgba<u8> {
    let mut c = [0, 0, 0, 255];
    let u = (u.clamp(0., 1.) * 40.).round() / 40.;
    for i in 0..3 {
        c[i] = (a[i] as f32 + (b[i] as f32 - a[i] as f32) * u) as u8;
    }
    Rgba(c)
}
fn frame(n: u32) -> RgbaImage {
    let t = n as f32 / 60. * TAU;
    let mut image = RgbaImage::new(432, 244);
    for (i, j, p) in image.enumerate_pixels_mut() {
        let (x, y) = (i as f32 / 244., j as f32 / 244.);
        let lake = y >= 0.63;
        let dy = (y * 460. + (x * 7.).cos() + t * 2.).sin() * 0.005 + (y * 230. + t).sin() * 0.002;
        let (sx, sy) = if lake {
            (x + dy * (2. + 8. * (y - 0.63)), 1.26 - y + dy)
        } else {
            (x, y)
        };
        let mut v = color([50, 77, 144], [255, 186, 152], sy * 1.8);
        if (sx - 1.14).hypot(sy - 0.39) < 0.151 {
            v = Rgba([255, 237, 191, 255]);
        }
        for (layer, shade) in [
            [154, 122, 149],
            [117, 99, 141],
            [77, 79, 123],
            [46, 63, 104],
        ]
        .iter()
        .enumerate()
        {
            let h = layer as f32;
            let ridge = 0.344 + h * 0.061
                - (sx * (7. + h * 2.) + h).cos() * (0.072 - h * 0.011)
                - 0.014 * (sx * 29. + h * 5.).sin()
                - 0.003 * (sx * 188. + h * 2.).cos();
            let gap = 0.21 * (1. - (sx - 1.1 + h * 0.036).abs() * 1.82).max(0.);
            if sy > ridge + gap {
                v = Rgba([shade[0], shade[1], shade[2], 255]);
            }
        }
        for bird in 0..6 {
            let b = bird as f32;
            let bx = 0.7 + (t + b * 0.29).sin() * 0.4;
            let by = 0.235 - 0.024 * b + 0.04 * (t * 2. + b).cos();
            let u = (sx - bx).abs();
            if u < 0.025 && (sy - by + (u * 0.36) * (t * 4. + b * 3.).sin()).abs() < 0.0035 {
                v = Rgba([37, 47, 81, 255]);
            }
        }
        if lake {
            v = color(
                [48, 81, 135],
                [196, 154, 154],
                (v[0] as f32 / 203.) - (y - 0.63) * 0.94,
            );
            let shines = (x * 13. + y * 200. + t).sin() + (x * 1.3 + y * 429. + t * 2.).sin();
            if shines > 1.13 && (x - 1.14).abs() < 0.08 + (y - 0.63) * 0.18 {
                v = Rgba([255, 219, 168, 255]);
            }
            if (y * 113. + t).cos() > 0.83 && (x * 18. + y * 78. + t * 2.).sin() > 0.27 {
                v = Rgba([137, 146, 176, 255]);
            }
        }
        let dx = x - (0.67 + 0.085 * t.sin());
        let dy = 0.826 + 0.006 * (t * 2.).sin() - y;
        if (0.0..=0.022).contains(&dy) && dx.abs() < 0.085 + dy {
            v = Rgba([23, 40, 73, 255]);
        }
        if dy > 0.032 && dy < 0.219 && dx.abs() < 0.004 {
            v = Rgba([37, 47, 77, 255]);
        }
        if (0.030..=0.21).contains(&dy) && dx < -0.009 && -dx < 0.009 + (0.21 - dy) * 0.43 {
            v = Rgba([255, 225, 199, 255]);
        }
        if (0.030..=0.185).contains(&dy) && dx > 0.009 && dx < 0.009 + (0.185 - dy) * 0.39 {
            v = Rgba([244, 144, 117, 255]);
        }
        *p = v;
    }
    image
}
fn main() -> anyhow::Result<()> {
    std::fs::create_dir_all("assets")?;
    let mut gif = GifEncoder::new_with_speed(File::create("assets/demo.gif")?, 20);
    gif.set_repeat(Repeat::Infinite)?;
    for n in 0..60 {
        gif.encode_frame(Frame::from_parts(
            frame(n),
            0,
            0,
            Delay::from_numer_denom_ms(50, 1),
        ))?;
    }
    Ok(())
}
