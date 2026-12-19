//! The bundled set in AyuGram Desktop v7.2.9 is set zero ("Mac").
//! Do all WebP decoding once, outside the render thread. Each visible glyph
//! then costs a single bounded read on a miss in the egui glyph cache.
mod previews;
mod scale;
use crate::storage;
use anyhow::{Context as _, Result, ensure};
use eframe::egui::{ColorImage, GlyphBitmap, RasterizedGlyph, vec2};
use image::{ImageFormat, RgbaImage};
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::Path,
    sync::Mutex,
};

const PAGES: [&str; 8] = [
    "fd9ff5d677aa3ca5a57f34c8ae7617d8240b3186514947a90c679e8195b499db",
    "5c852fe23494e04ae57e46016507545b6d885a9c3e4b05c4ec1cc42b87543530",
    "1dc23b58fcca5404ee78bc4f22728aaad335941ba352ca0380922bd3d07ec093",
    "a72f75ba85ce841101dc31699793bc3da92316834d4ffc4af60ad435951669b4",
    "f13b2a057a15692ed1d77f87c9bcec3c3f798e729d0c38ee4a3f04a0324fa36a",
    "c39496a7227723a6bc2946e62b53e7bde606134d007f863c694b7c68b8ed9eac",
    "410e7209cf8b5204aa0104d98472ac95b6d059b1251f4c1fa1c14e18854b220d",
    "3cdf54e242c785d09b07e0830108ddfa8eedb368ef89aab861a8e1607ec43cb2",
];
const EDGE: usize = 72;
const WIDTH: usize = 32;
const PAGE: usize = 16 * WIDTH;
const BYTES: usize = EDGE * EDGE * 4;
const TAG: usize = 8;
const RECORD: usize = BYTES + TAG;
const MAGIC: &[u8] = b"AyuRust/Mac/d4b7546e/72/1\n";
const NAME: &str = "emoji/mac-d4b7546e.rgba";
const SIZE: usize = MAGIC.len() + RECORD * super::COUNT;

pub(super) const MAX_PAGE: usize = 2 * 1024 * 1024;
pub(super) const N_PAGES: usize = PAGES.len();

fn decode(file: &[u8], page: usize) -> Result<RgbaImage> {
    ensure!(
        Sha256::digest(file)
            .iter()
            .enumerate()
            .all(|(i, b)| u8::from_str_radix(&PAGES[page][i * 2..i * 2 + 2], 16) == Ok(*b)),
        "Другая версия файла эмодзи"
    );
    let img = image::load_from_memory_with_format(file, ImageFormat::WebP)?.into_rgba8();
    let rows = (super::COUNT - page * PAGE).min(PAGE).div_ceil(WIDTH);
    ensure!(
        img.dimensions() == ((EDGE * WIDTH) as u32, (EDGE * rows) as u32),
        "Другая сетка эмодзи"
    );
    Ok(img)
}
pub fn install_from(folder: &Path) -> Result<()> {
    let root = storage::user_root()?;
    prepare(folder, &root)
}
fn prepare(folder: &Path, root: &Path) -> Result<()> {
    prepare_from(
        root,
        |page| {
            let path = folder.join(format!("emoji_{}.webp", page + 1));
            storage::read_limited(&path, MAX_PAGE as u64)?.context("Нет файла эмодзи")
        },
        || Ok(()),
    )
}

pub(super) fn prepare_from(
    root: &Path,
    mut read: impl FnMut(usize) -> Result<Vec<u8>>,
    before_write: impl FnOnce() -> Result<()>,
) -> Result<()> {
    let mut data = Vec::with_capacity(SIZE);
    data.extend_from_slice(MAGIC);
    for page in 0..PAGES.len() {
        let img = decode(&read(page)?, page)?;
        for slot in 0..(super::COUNT - PAGE * page).min(PAGE) {
            let start = data.len();
            let x = slot % WIDTH * EDGE;
            let y = slot / WIDTH * EDGE;
            for row in y..y + EDGE {
                let from = (row * WIDTH * EDGE + x) * 4;
                data.extend_from_slice(&img.as_raw()[from..from + EDGE * 4]);
            }
            // Premultiply before filtering so transparent WebP edges cannot bleed.
            let pixels = &mut data[start..];
            ensure!(
                pixels.as_chunks::<4>().0.iter().any(|p| p[3] > 0),
                "Пустая ячейка {}",
                page * PAGE + slot
            );
            for pixel in pixels.as_chunks_mut::<4>().0 {
                let alpha = u16::from(pixel[3]);
                for v in &mut pixel[..3] {
                    *v = ((u16::from(*v) * alpha + 127) / 255) as u8;
                }
            }
            let tag = Sha256::digest(pixels);
            data.extend_from_slice(&tag[..TAG]);
        }
    }
    ensure!(data.len() == SIZE, "Повреждён набор эмодзи");
    before_write()?;
    storage::atomic_write(&root.join(NAME), &data)?;
    // The master set is all the renderer needs. Allow low-disk installations.
    let _ = previews::prepare(root, &data);
    Ok(())
}

pub(super) struct Atlas(Mutex<File>, Option<previews::Previews>);
impl Atlas {
    pub(super) fn open(root: &Path) -> Option<Self> {
        let mut file = File::open(root.join(NAME)).ok()?;
        if file.metadata().ok()?.len() != SIZE as u64 {
            return None;
        }
        let mut magic = [0; MAGIC.len()];
        file.read_exact(&mut magic).ok()?;
        (magic == MAGIC).then(|| Self(Mutex::new(file), previews::Previews::open(root)))
    }
    pub(super) fn glyph(&self, index: usize, em: f32) -> Option<RasterizedGlyph> {
        if index >= super::COUNT || !em.is_finite() || em <= 0. {
            return None;
        }
        let n = (em * 1.15).round().clamp(2., scale::MAX as f32) as usize;
        let image = self
            .1
            .as_ref()
            .and_then(|p| p.image(index, n))
            .or_else(|| self.original(index, n))?;
        let size = n as f32;
        let padding = (size * 0.035).round();
        Some(RasterizedGlyph {
            bitmap: GlyphBitmap {
                image,
                offset_px: vec2(padding, -(size * 0.5 + em * 0.35).round()),
                is_color: true,
            },
            advance_px: size + 2. * padding,
        })
    }
    fn original(&self, index: usize, n: usize) -> Option<ColorImage> {
        let mut rgba = [0; RECORD];
        {
            let mut file = self.0.lock().ok()?;
            file.seek(SeekFrom::Start((MAGIC.len() + RECORD * index) as u64))
                .ok()?;
            file.read_exact(&mut rgba).ok()?;
        }
        if Sha256::digest(&rgba[..BYTES])[..TAG] != rgba[BYTES..] {
            return None;
        }
        Some(scale::render(rgba[..BYTES].try_into().ok()?, n))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wrong_version_or_truncated_set_falls_back_without_overwriting() {
        let temp = std::env::temp_dir().join(format!("ayu-emoji-test-{}", std::process::id()));
        let target = temp.join(NAME);
        std::fs::create_dir_all(target.parent().unwrap()).unwrap();
        std::fs::write(&target, b"existing").unwrap();
        let page = temp.join("emoji_1.webp");
        std::fs::write(&page, b"other").unwrap();
        assert!(prepare(&temp, &temp).is_err());
        assert_eq!(std::fs::read(&target).unwrap(), b"existing");
        assert!(Atlas::open(&temp).is_none());
        for f in [page, target] {
            std::fs::remove_file(f).unwrap();
        }
        let _ = std::fs::remove_dir(temp.join("emoji"));
        let _ = std::fs::remove_dir(temp);
    }
}
