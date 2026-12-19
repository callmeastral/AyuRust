//! Non-destructive attachment edits. Crop edges are integer pixel boundaries
//! in the visibly transformed photo. The inverse map is shared by preview
//! and export so no pixels outside the selection are written to the output.
use crate::model::Upload;
use anyhow::{Context, Result, ensure};
use eframe::egui::{Color32, ColorImage};
use image::ImageEncoder;
use sha2::{Digest, Sha256};
use std::io::Read;

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub(crate) struct Plan {
    original: [u32; 2],
    turns: u8,
    pub mirror: bool,
    pub area: [u32; 4], // x, y, width, height
}
impl Plan {
    pub fn full([w, h]: [u32; 2]) -> Self {
        Self {
            original: [w, h],
            turns: 0,
            mirror: false,
            area: [0, 0, w, h],
        }
    }
    pub fn reset(&self) -> Self {
        Self::full(self.original)
    }
    pub fn view(&self) -> [u32; 2] {
        let [w, h] = self.original;
        if self.turns % 2 == 1 { [h, w] } else { [w, h] }
    }
    pub fn output(&self) -> [u32; 2] {
        [self.area[2], self.area[3]]
    }
    pub fn valid(&self) -> bool {
        let [width, height] = self.view();
        let [x, y, w, h] = self.area;
        w > 0 && h > 0 && w <= width && h <= height && x <= width - w && y <= height - h
    }
    pub fn rotate(&mut self) {
        let [_, height] = self.view();
        let [x, y, w, h] = self.area;
        self.area = [height - y - h, x, h, w];
        self.turns = (self.turns + if self.mirror { 3 } else { 1 }) % 4;
    }
    pub fn flip(&mut self) {
        self.area[0] = self.view()[0] - self.area[0] - self.area[2];
        self.mirror = !self.mirror;
    }
    pub fn fit(&mut self, ratio: Option<[u32; 2]>) {
        let [w, h] = self.view();
        let [tw, th] = ratio
            .filter(|&[p, q]| p > 0 && q > 0)
            .map_or([w, h], |[p, q]| {
                let k = (w as f64 / p as f64).min(h as f64 / q as f64);
                [
                    ((p as f64 * k).round() as u32).clamp(1, w),
                    ((q as f64 * k).round() as u32).clamp(1, h),
                ]
            });
        self.area = [(w - tw) / 2, (h - th) / 2, tw, th];
    }
    // Normalized coordinates on pixel boundaries for the preview texture.
    pub fn uv(&self, [x, v]: [f32; 2]) -> [f32; 2] {
        let u = if self.mirror { 1. - x } else { x };
        match self.turns {
            0 => [u, v],
            1 => [v, 1. - u],
            2 => [1. - u, 1. - v],
            _ => [1. - v, u],
        }
    }
    // Pixel centres for the output file. In particular, a crop [x..x+w)
    // always ends at x+w-1, even after a reflection and four rotations.
    fn source(&self, i: u32, j: u32) -> [u32; 2] {
        let [w, h] = self.original;
        let x = self.area[0] + i;
        let v = self.area[1] + j;
        let u = if self.mirror {
            self.view()[0] - x - 1
        } else {
            x
        };
        match self.turns {
            0 => [u, v],
            1 => [v, h - 1 - u],
            2 => [w - 1 - u, h - 1 - v],
            _ => [w - 1 - v, u],
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Edit {
    pub plan: Plan,
    digest: Option<[u8; 32]>,
}
impl Upload {
    pub(crate) fn set_edit(&mut self, edit: Edit) {
        let edit = (edit.plan != edit.plan.reset()).then(|| Box::new(edit));
        if self.adjustment != edit {
            self.id = rand::random();
            self.adjustment = edit;
        }
    }
}

enum Pixels<'a> {
    Paste(&'a ColorImage),
    Disk(image::RgbaImage),
}
struct Source<'a> {
    pixels: Pixels<'a>,
    edit: Edit,
}
fn source_data(file: &Upload) -> Result<(Vec<u8>, [u8; 32])> {
    const MAX: u64 = 24 * 1024 * 1024;
    let f = std::fs::File::open(&file.name).context("Не удалось открыть оригинал")?;
    let meta = f.metadata()?;
    ensure!(
        meta.is_file() && (1..=MAX).contains(&meta.len()),
        "Для правки выберите фотографию до 24 МБ"
    );
    let mut data = Vec::with_capacity(meta.len() as usize);
    f.take(MAX + 1).read_to_end(&mut data)?;
    ensure!(
        data.len() == meta.len() as usize,
        "Файл изменился при чтении"
    );
    let stamp: [u8; 32] = Sha256::digest(&data).into();
    if let Some(edit) = &file.adjustment {
        ensure!(
            edit.digest == Some(stamp),
            "Оригинал изменился. Уберите вложение и выберите его заново"
        );
    }
    Ok((data, stamp))
}
// Check the frozen source before an album starts. The same digest is checked
// again on the exact bytes the encoder reads when its turn arrives.
pub(crate) fn verify(file: &Upload) -> Result<()> {
    if file.paste.is_none() {
        source_data(file)?;
    }
    Ok(())
}

impl<'a> Source<'a> {
    fn open(file: &'a Upload) -> Result<Self> {
        ensure!(file.is_photo(), "Выберите фотографию");
        let (pixels, digest, size) = if let Some(image) = file.paste.as_deref() {
            let size = [
                u32::try_from(image.width())?,
                u32::try_from(image.height())?,
            ];
            (Pixels::Paste(image), None, size)
        } else {
            let (data, stamp) = source_data(file)?;
            let img = crate::telegram::read_picture(&data)?.into_rgba8();
            let size = [img.width(), img.height()];
            (Pixels::Disk(img), Some(stamp), size)
        };
        let [w, h] = size;
        ensure!(
            w > 0 && h > 0 && w <= 12288 && h <= 12288 && w * h <= 33_554_432,
            "Недопустимые размеры фотографии"
        );
        let plan = if let Some(edit) = file.adjustment.as_ref() {
            ensure!(
                edit.digest == digest && edit.plan.original == size && edit.plan.valid(),
                "Оригинал изменился. Уберите вложение и выберите его заново"
            );
            edit.plan
        } else {
            Plan::full(size)
        };
        Ok(Self {
            pixels,
            edit: Edit { plan, digest },
        })
    }
    #[inline]
    fn rgba(&self, [x, y]: [u32; 2]) -> [u8; 4] {
        match &self.pixels {
            Pixels::Paste(img) => img[(x as usize, y as usize)].to_srgba_unmultiplied(),
            Pixels::Disk(img) => img.get_pixel(x, y).0,
        }
    }
    fn preview(&self, plan: Plan, edge: u32) -> ColorImage {
        let [w, h] = plan.output();
        let long = w.max(h);
        let [tw, th] = [w, h].map(|n| {
            if long > edge {
                ((n * edge + long / 2) / long).max(1)
            } else {
                n
            }
        });
        let mut pixels = Vec::with_capacity((tw * th) as usize);
        for j in 0..th {
            for i in 0..tw {
                let p = plan.source((2 * i + 1) * w / (2 * tw), (2 * j + 1) * h / (2 * th));
                let [r, g, b, a] = self.rgba(p);
                pixels.push(Color32::from_rgba_unmultiplied(r, g, b, a));
            }
        }
        ColorImage::new([tw as usize, th as usize], pixels)
    }
}

pub(crate) fn open(file: &Upload) -> Result<(Edit, ColorImage)> {
    let src = Source::open(file)?;
    let texture = src.preview(src.edit.plan.reset(), 1536);
    Ok((src.edit, texture))
}
pub(crate) fn thumbnail(file: &Upload) -> Result<ColorImage> {
    let src = Source::open(file)?;
    Ok(src.preview(src.edit.plan, 256))
}
pub(crate) fn encode(file: &Upload, as_media: bool) -> Result<Vec<u8>> {
    let src = Source::open(file)?;
    let plan = src.edit.plan;
    let [w, h] = plan.output();
    let mut raw = Vec::with_capacity((w * h * 4) as usize);
    for j in 0..h {
        for i in 0..w {
            raw.extend_from_slice(&src.rgba(plan.source(i, j)));
        }
    }
    // Release the decoded original before allocating the encoder buffers.
    drop(src);
    let mut bytes = Vec::new();
    if as_media {
        let img = image::RgbaImage::from_raw(w, h, raw).context("Повреждённая область фото")?;
        let mut photo = if w.max(h) > 4096 {
            image::DynamicImage::ImageRgba8(img)
                .thumbnail(4096, 4096)
                .into_rgba8()
        } else {
            img
        };
        for p in photo.pixels_mut() {
            let a = u32::from(p[3]);
            if a < 255 {
                for c in &mut p.0[..3] {
                    *c = ((u32::from(*c) * a + (255 - a) * 255 + 127) / 255) as u8;
                }
                p[3] = 255;
            }
        }
        let pixels = image::DynamicImage::ImageRgba8(photo).into_rgb8();
        for quality in [94, 85, 72] {
            bytes.clear();
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, quality)
                .encode_image(&pixels)?;
            if bytes.len() < 10_000_000 {
                break;
            }
        }
        ensure!(
            bytes.len() < 10_000_000,
            "Большое фото. Выберите «Как файлы»"
        );
    } else {
        image::codecs::png::PngEncoder::new(&mut bytes).write_image(
            &raw,
            w,
            h,
            image::ExtendedColorType::Rgba8,
        )?;
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    fn sample() -> Upload {
        let pixels = (0..35).map(|i| Color32::from_rgb(i * 5, 43, 55)).collect();
        Upload::clipboard(Arc::new(ColorImage::new([7, 5], pixels)))
    }
    #[test]
    fn every_crop_pixel_matches_texture_coordinates_after_rotation_and_flip() {
        for flipped in [false, true] {
            let mut p = Plan::full([29, 17]);
            p.area = [3, 1, 21, 14];
            if flipped {
                p.flip();
            }
            let original = p;
            for _ in 0..4 {
                assert!(p.valid());
                let [x, y, w, h] = p.area;
                let [a, b] = p.view();
                for j in 0..h {
                    for i in 0..w {
                        let [u, v] = p.uv([
                            (x + i) as f32 / a as f32 + 0.5 / a as f32,
                            (y + j) as f32 / b as f32 + 0.5 / b as f32,
                        ]);
                        let src = p.source(i, j);
                        assert_eq!([(u * 29.) as u32, (v * 17.) as u32], src);
                        assert!((3..24).contains(&src[0]) && (1..15).contains(&src[1]));
                    }
                }
                let mut twice = p;
                twice.flip();
                twice.flip();
                assert_eq!(twice, p);
                p.rotate();
            }
            assert_eq!(p, original);
        }
    }
    #[test]
    fn png_crop_loses_no_pixels_and_reset_never_mutates_clipboard() -> Result<()> {
        let mut input = sample();
        let id = input.id;
        let (mut edit, img) = open(&input)?;
        let original = edit.clone();
        edit.plan.area = [2, 1, 4, 3];
        edit.plan.rotate();
        edit.plan.flip();
        input.set_edit(edit.clone());
        assert_ne!(id, input.id);
        assert!(input.label().ends_with("-edit.png"));
        let full = image::load_from_memory(&encode(&input, false)?)?.into_rgba8();
        assert_eq!(full.dimensions(), (3, 4));
        let thumb = thumbnail(&input)?;
        for (x, y, p) in full.enumerate_pixels() {
            assert_eq!(
                p.0,
                img[(2 + y as usize, 1 + x as usize)].to_srgba_unmultiplied()
            );
            assert_eq!(thumb[(x as usize, y as usize)].to_srgba_unmultiplied(), p.0);
        }
        let jpeg = encode(&input, true)?;
        assert!(jpeg.starts_with(&[255, 216]));
        assert_eq!(
            image::load_from_memory(&jpeg)?.to_rgb8().dimensions(),
            (3, 4)
        );
        assert_eq!(open(&input)?.0, edit);
        let old = input.id;
        input.set_edit(edit);
        assert_eq!(old, input.id);
        input.set_edit(original);
        assert_ne!(old, input.id);
        assert!(input.adjustment.is_none());
        assert_eq!(input.paste.unwrap().pixels(), img.pixels());
        Ok(())
    }
    #[test]
    fn replaced_source_is_rejected_even_at_equal_dimensions() -> Result<()> {
        struct Scratch(std::path::PathBuf);
        impl Drop for Scratch {
            fn drop(&mut self) {
                let _ = std::fs::remove_file(&self.0);
            }
        }
        let path = Scratch(
            std::env::temp_dir().join(format!("ayurust-photo-{}.png", rand::random::<u64>())),
        );
        let bytes = encode(&sample(), false)?;
        std::fs::write(&path.0, &bytes)?;
        let mut input = Upload::disk(path.0.clone());
        let (mut edit, _) = open(&input)?;
        edit.plan.fit(Some([1, 1]));
        input.set_edit(edit);
        assert!(encode(&input, false).is_ok());
        assert_eq!(std::fs::read(&path.0)?, bytes);
        let mut changed = sample();
        let (mut edit, _) = open(&changed)?;
        edit.plan.flip();
        changed.set_edit(edit);
        std::fs::write(&path.0, encode(&changed, false)?)?;
        assert!(encode(&input, false).is_err());
        assert!(thumbnail(&input).is_err());
        Ok(())
    }
}
