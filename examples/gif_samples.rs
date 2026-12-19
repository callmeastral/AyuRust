//! Six hand-drawn looping reactions for exercising the local GIF gallery.
use image::{
    Delay, Frame, Rgba, RgbaImage,
    codecs::gif::{GifEncoder, Repeat},
};
use std::{f32::consts::TAU, fs::File};

fn rgba(c: u32) -> Rgba<u8> {
    Rgba([(c >> 16) as u8, (c >> 8) as u8, c as u8, 255])
}
fn heart(x: f32, y: f32) -> bool {
    let y = -y;
    (x * x + y * y - 1.).powi(3) < x * x * y.powi(3)
}
fn draw(k: usize, n: usize) -> RgbaImage {
    let t = n as f32 * TAU / 30.;
    let (width, height) = match k {
        0 => (156, 196),
        2 | 5 => (300, 168),
        4 => (154, 190),
        _ => (240, 168),
    };
    let star_x = 85_f32.min(width as f32 * 0.5 - 16.);
    let mut im = RgbaImage::new(width, height);
    let (bg, mid, light, shade, ink) = [
        (0x483863, 0x644e8a, 0xffcf5c, 0xf49645, 0x472541),
        (0x174361, 0x225d7c, 0x9fe9ff, 0x53b4e2, 0x222652),
        (0xeea39c, 0xfaafa7, 0xfff1cf, 0xf6c99c, 0x702f4c),
        (0x203f44, 0x25565b, 0x8ce8b7, 0x4cc6a3, 0x163952),
        (0x4165b0, 0x5681cb, 0xefa5f9, 0xd781e1, 0x44205c),
        (0xffca83, 0xffdf96, 0xff826a, 0xf35861, 0x4b2444),
    ][k];
    let bounce = (0.5 + 0.5 * t.sin()).powf(0.56);
    let tilt = (t + 0.3).sin() * 0.16;
    let squash = 0.92 + bounce * 0.13;
    let blink = 1. - (t * 2.).cos().max(0.).powi(28) * 0.87;
    for (i, j, p) in im.enumerate_pixels_mut() {
        let xx = i as f32 - width as f32 * 0.5;
        let yy = j as f32 - height as f32 * 0.5;
        let mut col = if xx * xx * 0.38 + yy * yy < 6900. {
            mid
        } else {
            bg
        };
        if (xx / (47. - bounce * 12.)).powi(2) + ((yy - 64.) / 5.).powi(2) < 1. {
            col = ink;
        }
        for l in -1..=1 {
            let u = l as f32;
            let sx = (xx.abs() - star_x - (u * 11. + t).sin() * 7.).abs();
            let sy = (yy - u * 46. + (t * 2. + u * 4. + xx.signum()).cos() * 6.).abs();
            let s = 6. + 3. * (t + u * 4. + xx.signum()).sin();
            if sx + sy < s && sx.min(sy) < 1.8 {
                col = 0xfff1ca;
            }
        }
        let y0 = yy - 11. + bounce * 23.;
        let x = (xx * tilt.cos() + y0 * tilt.sin()) * squash;
        let y = (-xx * tilt.sin() + y0 * tilt.cos()) / squash;
        let d = (x / 57.).powi(2) + (y / 53.).powi(2);
        let circle = |a: f32, b: f32, r: f32| (x - a).powi(2) + (y - b).powi(2) < r * r;
        if d < 1.08 {
            col = if d > 1. {
                ink
            } else if (x / 57.).powi(2) + ((y + 9.) / 54.).powi(2) > 1. {
                shade
            } else {
                light
            };
            if circle(-24., -34., 5.) || circle(-15., -38., 2.7) {
                col = 0xfff7df;
            }
            if ((x.abs() - 33.) / 9.).powi(2) + ((y - 10.) / 4.5).powi(2) < 1. {
                col = 0xff8193;
            }
            let a = x.abs() - 21.;
            let b = y + 7.;
            if k == 2 {
                let r = 10. + 2. * (t * 2.).sin();
                if heart(a / r, b / r) {
                    col = 0xe93460;
                }
            } else if k == 3 {
                if b.abs() < 10. && x.abs() < 38. && (a.abs() < 16. || b < -5.) {
                    col = ink;
                }
                if a.abs() < 12. && (a + b + 5.).abs() < 2. && b.abs() < 7. {
                    col = 0x95c7ec;
                }
            } else if k == 0 || k == 4 && x > 0. {
                if a.abs() < 10. && (b + 6. - 0.06 * a * a).abs() < 2.6 {
                    col = ink;
                }
            } else if (a / 6.).powi(2) + (b / (10. * blink)).powi(2) < 1. {
                col = if a < 0. && (b + 4.).abs() < 2. && a > -4. {
                    0xffffef
                } else {
                    ink
                };
            }
            if k == 1 {
                if circle(0., 19., 7. + 2. * (2. * t).sin()) {
                    col = ink;
                }
            } else if k == 5 {
                if x.abs() < 16. && (y - 15. - (x * 0.55).sin() * 2.).abs() < 2.2 {
                    col = ink;
                }
            } else if k == 0 || k == 4 {
                if y > 11. && (x / 19.).powi(2) + ((y - 12.) / 18.).powi(2) < 1. {
                    col = if circle(1., 33., 12.) {
                        0xf87185
                    } else if y < 16. {
                        0xffffef
                    } else {
                        ink
                    };
                }
            } else if x.abs() < 13. && (y - 18. + 0.036 * x * x).abs() < 2.2 {
                col = ink;
            }
        }
        *p = rgba(col);
    }
    im
}
fn main() -> anyhow::Result<()> {
    std::fs::create_dir_all("assets")?;
    for k in 0..6 {
        let mut gif = GifEncoder::new_with_speed(File::create(format!("assets/smile{k}.gif"))?, 15);
        gif.set_repeat(Repeat::Infinite)?;
        for n in 0..30 {
            gif.encode_frame(Frame::from_parts(
                draw(k, n),
                0,
                0,
                Delay::from_numer_denom_ms(50, 1),
            ))?;
        }
    }
    Ok(())
}
