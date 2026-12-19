//! Regenerate the three-second offline video message. No recording devices.
use ayurust::video::round::{FPS, SAMPLES, SIDE, encode};
use eframe::egui::{Color32, ColorImage};
use std::{f32::consts::TAU, fs};

fn blend(a: [u8; 3], b: [u8; 3], amount: f32) -> [u8; 3] {
    let t = amount.clamp(0., 1.);
    std::array::from_fn(|i| (f32::from(a[i]) * (1. - t) + f32::from(b[i]) * t) as u8)
}

fn landscape(x: f32, y: f32, t: f32) -> [u8; 3] {
    let lake = y > 0.72;
    let wave = (620. * y + (13. * x).sin() + t * 2.).cos() + (312. * y + 3. * t).sin();
    let (a, b) = if lake {
        (x + wave * 0.016, 1.44 - y + wave * 0.006)
    } else {
        (x, y)
    };
    let d = (a - 0.704).hypot(b - 0.47);
    let sky = blend([53, 43, 127], [251, 128, 138], b * 2.18);
    let mut c = blend(sky, [255, 205, 128], (b - 0.35) * 3.7);
    c = blend(c, [255, 230, 152], 0.55 - 2. * d);
    if d < 0.119 {
        c = [255, 247, 209];
    }
    for (k, shade) in [[217, 94, 126], [162, 74, 132], [97, 62, 129], [42, 40, 95]]
        .into_iter()
        .enumerate()
    {
        let i = k as f32;
        let u = a + 0.013 * i * t.sin();
        let z = 0.42 + i * 0.073 + 0.137 * (1. - (a - 0.7).abs() * 2.4).max(0.)
            - 0.054 * (u * 11. + i * 1.92).sin()
            - 0.014 * (u * 43. + i).sin()
            - 0.005 * (u * 123. + 2. * i).cos();
        if b >= z {
            c = blend(shade, [255, 171, 126], 1.8 * (b - z));
        }
    }
    if lake {
        c = blend(c, [20, 30, 87], (y - 0.64) * 2.75);
        if wave > 0.59 && (a - 0.71).abs() < 0.06 + 0.34 * (y - 0.72) {
            c = blend(c, [255, 209, 146], 0.8);
        }
    }
    c
}

fn draw(f: usize) -> ColorImage {
    let t = f as f32 * TAU / (3 * FPS) as f32;
    let mut pixels = Vec::with_capacity(SIDE * SIDE);
    let cx = 0.395 + 0.036 * t.sin();
    let cy = 0.338 + 0.022 * (t + 0.55).sin();
    for j in 0..SIDE {
        let y = (j as f32 + 0.5) / SIDE as f32;
        let v = (y - cy) / 0.20;
        let k = if v < 0.07 {
            (1. - v * v).max(0.).sqrt()
        } else {
            1. - 0.5 * (v - 0.07).powf(1.55)
        };
        for i in 0..SIDE {
            let x = (i as f32 + 0.5) / SIDE as f32;
            let u = (x - cx) / 0.184;
            let mut c = landscape(x, y, t);
            if (-1.0..1.47).contains(&v) && u.abs() < k {
                let angle = (u / k).asin();
                let panel = angle * 3.6 + t.sin() * 0.32;
                let stripe = (panel + 0.5).floor();
                let seam = (panel - stripe).abs();
                let color = if stripe as i32 % 2 == 0 {
                    [241, 48, 74]
                } else {
                    [255, 236, 170]
                };
                let shade = (0.48 - 0.48 * (angle - 0.67).cos())
                    + 0.24 * v
                    + 0.08
                    + 0.165 * seam.powi(2) * 4.;
                c = blend(color, [66, 18, 82], shade);
                c = blend(
                    c,
                    [255, 250, 185],
                    (0.79 * (angle - 0.72).cos() - 0.51 - 0.38 * (v + 0.4).abs()).max(0.),
                );
                if v > 1.41 {
                    c = [92, 37, 69];
                }
            }
            if (1.45..1.67).contains(&v) && (u.abs() - 0.153 + 0.19 * (v - 1.45)).abs() < 0.011 {
                c = [50, 36, 69];
            }
            if (1.635..1.83).contains(&v) && u.abs() < 0.15 - 0.16 * (v - 1.635) {
                c = if v < 1.68 {
                    [110, 50, 61]
                } else if u < 0.04 {
                    [180, 75, 51]
                } else {
                    [230, 138, 66]
                };
            }
            for b in 0..3 {
                let n = b as f32;
                let dx = (x - (0.72 + 0.056 * n + 0.054 * t.sin())).abs();
                let dy = y - 0.308 + n * 0.036 + 0.015 * (2. * t + n).sin();
                if dx < 0.023 && (dy - 0.45 * dx * (t * 5. + n * 2.).sin()).abs() < 0.0026 {
                    c = [66, 42, 94];
                }
            }
            pixels.push(Color32::from_rgb(c[0], c[1], c[2]));
        }
    }
    ColorImage::new([SIDE; 2], pixels)
}

fn chime(f: usize) -> Vec<i16> {
    (0..SAMPLES)
        .map(|n| {
            let t = (f * SAMPLES + n) as f32 / 48000.;
            let mut value = 0.;
            for (i, hz) in [329.63, 493.88, 659.25, 587.33, 493.88]
                .into_iter()
                .enumerate()
            {
                let x = t - 0.08 - 0.38 * i as f32;
                if x > 0. {
                    let phase = TAU * x * hz;
                    value += (phase.sin() + 0.19 * (phase * 2.01).sin())
                        * (x * 40.).min(1.)
                        * (-3.7 * x).exp();
                }
            }
            (2200. * value * ((3. - t) * 3.).min(1.)) as i16
        })
        .collect()
}

fn main() -> anyhow::Result<()> {
    let note = encode((0..3 * FPS).map(|f| (draw(f), chime(f))), true)?;
    fs::write("assets/flight.mp4", note.data.as_ref())?;
    let rgb: Vec<u8> = note
        .cover
        .pixels()
        .iter()
        .flat_map(|c| [c.r(), c.g(), c.b()])
        .collect();
    image::save_buffer(
        "assets/flight.png",
        &rgb,
        note.cover.width() as u32,
        note.cover.height() as u32,
        image::ColorType::Rgb8,
    )?;
    Ok(())
}
