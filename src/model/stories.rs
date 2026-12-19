use anyhow::{Result, ensure};
use eframe::egui::ColorImage;
use std::sync::Arc;

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub enum StoryAudience {
    #[default]
    Close,
    Contacts,
    Everyone,
}
impl StoryAudience {
    pub fn label(self) -> &'static str {
        match self {
            Self::Close => "Близкие друзья",
            Self::Contacts => "Мои контакты",
            Self::Everyone => "Все",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StoryCrop {
    pub x: u32,
    pub y: u32,
    pub unit: u32,
}
impl StoryCrop {
    pub fn vertical(resolution: [usize; 2], zoom: f32, center: [f32; 2]) -> Option<Self> {
        let [w, h] = resolution;
        if w > 4096 || h > 4096 || !zoom.is_finite() || !center.into_iter().all(f32::is_finite) {
            return None;
        }
        let span = (w / 9).min(h / 16);
        if span < 8 {
            return None;
        }
        let unit = ((span as f32 / zoom.clamp(1., 5.)).round() as u32).max(8);
        let edge = |extent: usize, side: u32, pos: f32| {
            (pos * extent as f32 - side as f32 * 0.5)
                .round()
                .clamp(0., extent as f32 - side as f32) as u32
        };
        Some(Self {
            x: edge(w, unit * 9, center[0]),
            y: edge(h, unit * 16, center[1]),
            unit,
        })
    }
    pub fn jpeg(self, source: &ColorImage) -> Result<Vec<u8>> {
        let [w, h] = source.resolution();
        let Self { x, y, unit } = self;
        ensure!(
            (8..=256).contains(&unit)
                && u64::from(x) + u64::from(unit) * 9 <= w as u64
                && u64::from(y) + u64::from(unit) * 16 <= h as u64,
            "Проверьте границы истории"
        );
        let frame = image::RgbImage::from_fn(unit * 9, unit * 16, |i, j| {
            let c = source[((x + i) as usize, (y + j) as usize)];
            let a = 255 - c.a();
            image::Rgb([
                c.r().saturating_add(a),
                c.g().saturating_add(a),
                c.b().saturating_add(a),
            ])
        });
        let dest = if unit > 90 { 120 } else { 80 };
        let frame = if unit == dest {
            frame
        } else {
            image::imageops::resize(
                &frame,
                9 * dest,
                16 * dest,
                image::imageops::FilterType::Lanczos3,
            )
        };
        let mut buf = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buf, 92).encode_image(&frame)?;
        Ok(buf)
    }
}

#[derive(Clone)]
pub struct StoryPost {
    pub source: Arc<ColorImage>,
    pub crop: StoryCrop,
    pub caption: String,
    pub audience: StoryAudience,
    pub noforwards: bool,
    pub period: i32,
    pub random: i64,
}
impl std::fmt::Debug for StoryPost {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("StoryPost")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::Color32;
    #[test]
    fn story_crop_matches_the_preview_and_validates_both_bounds() {
        assert!(StoryCrop::vertical([43, 106], 1., [0.5; 2]).is_none());
        assert!(StoryCrop::vertical([350, 850], f32::NAN, [0.5; 2]).is_none());
        let mut source = ColorImage::new([1440, 1280], vec![Color32::RED; 1440 * 1280]);
        for y in 0..1280 {
            for x in 720..1440 {
                source[(x, y)] = Color32::BLUE;
            }
        }
        let crop = StoryCrop::vertical(source.resolution(), 1., [5., -10.]).unwrap();
        assert_eq!(
            crop,
            StoryCrop {
                x: 720,
                y: 0,
                unit: 80
            }
        );
        let data = crop.jpeg(&source).unwrap();
        let decoded = image::load_from_memory(&data).unwrap().to_rgb8();
        assert_eq!(decoded.dimensions(), (720, 1280));
        assert!(decoded.get_pixel(1, 6)[2] > 243);
        assert!(decoded.get_pixel(712, 1275)[0] < 10);
        assert!(StoryCrop { x: 721, ..crop }.jpeg(&source).is_err());
        assert!(
            StoryCrop {
                unit: u32::MAX,
                ..crop
            }
            .jpeg(&source)
            .is_err()
        );
    }
}
