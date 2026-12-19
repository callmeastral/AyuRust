//! Sharing an OS-selected window is always initiated and reviewed by its user.
//! Selection does not start the session. Raw frames remain on a worker thread.
use anyhow::{Result, ensure};
use eframe::egui::{Color32, ColorImage};
#[cfg(windows)]
pub(crate) enum Sample {
    Idle,
    Resize,
    Fresh(ColorImage),
}
#[cfg(windows)]
mod capture;
#[cfg(windows)]
mod picker;
#[cfg(windows)]
pub(crate) use capture::Stream;
#[cfg(windows)]
pub(crate) use picker::{Picker, Target};
#[cfg(not(windows))]
pub(crate) struct Target;
#[cfg(not(windows))]
pub(crate) struct Picker;

#[cfg(not(windows))]
impl Picker {
    pub fn start(_: isize) -> Result<Self> {
        anyhow::bail!("Нужна Windows")
    }
    pub fn poll(&self) -> Result<Option<Target>> {
        anyhow::bail!("Нужна Windows")
    }
}
#[cfg(not(windows))]
impl Target {
    pub fn label(&self) -> String {
        String::new()
    }
}

#[cfg(any(windows, test))]
fn dimensions(w: usize, h: usize) -> Result<[usize; 2]> {
    ensure!(
        w > 0 && h > 0 && w <= 8192 && h <= 8192 && w * h <= 35_389_440,
        "Размер окна не поддерживается"
    );
    let scale = (1280. / w as f64).min(720. / h as f64).min(1.);
    let aligned = |n: usize| {
        let ideal = (n as f64 * scale).round() as usize;
        (ideal + 8) / 16 * 16
    };
    let result = [aligned(w), aligned(h)];
    ensure!(result.iter().all(|&n| n >= 48), "Окно слишком маленькое");
    Ok(result)
}
#[cfg(any(windows, test))]
pub(super) struct Scaler {
    size: [usize; 2],
    cols: Vec<(usize, usize)>,
    rows: Vec<(usize, usize)>,
}
#[cfg(any(windows, test))]
impl Scaler {
    fn new(w: usize, h: usize) -> Result<Self> {
        let [width, height] = dimensions(w, h)?;
        // Two positions per axis, clamped inside the *content*, never in
        // unused texture borders or the mapped row padding.
        let samples = |from: usize, to: usize, step: usize| {
            (0..to)
                .map(|x| {
                    let offset = |n: usize| ((4 * x + n) * from / (4 * to)).min(from - 1) * step;
                    (offset(1), offset(3))
                })
                .collect()
        };
        Ok(Self {
            size: [w, h],
            cols: samples(w, width, 4),
            rows: samples(h, height, 1),
        })
    }
    fn read<'a>(&self, row: impl Fn(usize) -> &'a [u8]) -> Result<ColorImage> {
        let shape = [self.cols.len(), self.rows.len()];
        let mut pixels = Vec::with_capacity(shape[0] * shape[1]);
        for &(top, bottom) in &self.rows {
            let (a, b) = (row(top), row(bottom));
            ensure!(
                a.len() >= self.size[0] * 4 && b.len() >= self.size[0] * 4,
                "Неполная строка кадра"
            );
            for &(l, r) in &self.cols {
                let channel = |j: usize| {
                    ((u16::from(a[l + j])
                        + u16::from(a[r + j])
                        + u16::from(b[l + j])
                        + u16::from(b[r + j])
                        + 2)
                        / 4) as u8
                };
                pixels.push(Color32::from_rgb(channel(2), channel(1), channel(0)));
            }
        }
        Ok(ColorImage::new(shape, pixels))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_bgra_only_reads_the_selected_rectangle() -> Result<()> {
        for (source, expected) in [
            ([3840, 2160], [1280, 720]),
            ([1080, 1920], [400, 720]),
            ([1600, 900], [1280, 720]),
            ([512, 512], [512, 512]),
        ] {
            assert_eq!(dimensions(source[0], source[1])?, expected);
        }
        for bad in [[0, 800], [8192, 8192], [1280, 8], [usize::MAX, usize::MAX]] {
            assert!(dimensions(bad[0], bad[1]).is_err());
        }
        let scale = Scaler::new(648, 321)?;
        let mut content = vec![0xF9; 648 * 4 + 512];
        for p in content[..648 * 4].as_chunks_mut::<4>().0 {
            p.copy_from_slice(&[227, 131, 60, 0]);
        }
        let pic = scale.read(|row| {
            assert!(row < 321);
            &content
        })?;
        assert!(
            pic.pixels()
                .iter()
                .all(|p| *p == Color32::from_rgb(60, 131, 227))
        );
        assert!(scale.read(|_| &content[..300]).is_err());
        Ok(())
    }
}
