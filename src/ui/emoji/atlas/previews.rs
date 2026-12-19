//! Exact, optional prefiltered sprites for the first screen of each picker
//! category. No scaling of a thumbnail and no dependency on a particular DPI.
//! A missing, stale or damaged preview always falls back to the original.
use super::*;
use crate::ui::emoji::{self, COUNT};
use eframe::egui::ColorImage;
use std::sync::OnceLock;

const PREVIEWS: &str = "emoji/quick-d4b7546e.rgba";
const MARK: &[u8] = b"AyuRust/quick/d4b7546e/1\n";
const HEADER: usize = MARK.len() + 32;
// 15 pt message text, then the 9-column picker at 100, 125, 150 and 200%.
const SIZES: [usize; 5] = [17, 29, 36, 43, 57];
const ROWS: usize = 8;
const COLS: usize = 9;

struct Layout {
    slots: Vec<usize>,
    positions: Vec<usize>,
    header: Vec<u8>,
    length: usize,
}
impl Layout {
    fn offset(&self, index: usize, n: usize) -> Option<usize> {
        let pos = *self.positions.get(index)?;
        if pos == usize::MAX {
            return None;
        }
        let mut base = HEADER;
        for side in SIZES {
            let step = side * side * 4 + TAG;
            if n == side {
                return Some(base + pos * step);
            }
            base += step * self.slots.len();
        }
        None
    }
}
fn layout() -> &'static Layout {
    static ALL: OnceLock<Layout> = OnceLock::new();
    ALL.get_or_init(|| {
        let mut slots = vec![];
        let mut positions = vec![usize::MAX; COUNT];
        let mut seen = [0; 8];
        let mut push = |i: usize| {
            if positions[i] == usize::MAX {
                positions[i] = slots.len();
                slots.push(i);
            }
        };
        for face in emoji::DEFAULTS {
            if let Some(i) = emoji::find(face) {
                push(i);
            }
        }
        for (idx, e) in emoji::entries().iter().enumerate() {
            if let Some(count) = seen.get_mut(e.category as usize)
                && *count < ROWS * COLS
            {
                push(idx);
                *count += 1;
            }
        }
        let mut h = Sha256::new();
        for x in SIZES.iter().chain(&slots) {
            h.update((*x as u32).to_le_bytes());
        }
        let mut header = MARK.to_vec();
        header.extend_from_slice(&h.finalize());
        let length = HEADER + slots.len() * SIZES.iter().map(|n| n * n * 4 + TAG).sum::<usize>();
        Layout {
            slots,
            positions,
            header,
            length,
        }
    })
}
pub(super) fn prepare(root: &Path, data: &[u8]) -> Result<()> {
    let plan = layout();
    let mut out = Vec::with_capacity(plan.length);
    out.extend_from_slice(&plan.header);
    for n in SIZES {
        for &slot in &plan.slots {
            let start = MAGIC.len() + slot * RECORD;
            let pixels = scale::render(data[start..start + BYTES].try_into()?, n);
            let bytes = pixels.as_raw();
            out.extend_from_slice(bytes);
            out.extend_from_slice(&Sha256::digest(bytes)[..TAG]);
        }
    }
    ensure!(
        out.len() == plan.length,
        "Неверный размер кеша быстрых эмодзи"
    );
    storage::atomic_write(&root.join(PREVIEWS), &out)
}

pub(super) struct Previews(Mutex<File>);
impl Previews {
    pub(super) fn open(root: &Path) -> Option<Self> {
        let mut f = File::open(root.join(PREVIEWS)).ok()?;
        let plan = layout();
        if f.metadata().ok()?.len() != plan.length as u64 {
            return None;
        }
        let mut header = [0; HEADER];
        f.read_exact(&mut header).ok()?;
        (header.as_slice() == plan.header).then(|| Self(Mutex::new(f)))
    }
    pub(super) fn image(&self, idx: usize, n: usize) -> Option<ColorImage> {
        let start = layout().offset(idx, n)?;
        let len = n * n * 4;
        let mut buf = vec![0; len + TAG];
        {
            let mut f = self.0.lock().ok()?;
            f.seek(SeekFrom::Start(start as u64)).ok()?;
            f.read_exact(&mut buf).ok()?;
        }
        let (bytes, tag) = buf.split_at(len);
        if &Sha256::digest(bytes)[..TAG] != tag {
            return None;
        }
        Some(ColorImage::from_rgba_premultiplied([n, n], bytes))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn first_visible_categories_have_exact_non_overlapping_previews() {
        let p = layout();
        assert!(p.length < 18 * 1024 * 1024);
        assert!(p.offset(COUNT, 29).is_none());
        assert!(p.offset(0, 56).is_none());
        assert!(p.offset(emoji::find("👍🏽").unwrap(), 29).is_none());
        let mut next = HEADER;
        for side in SIZES {
            for &idx in &p.slots {
                assert_eq!(p.offset(idx, side), Some(next));
                next += side * side * 4 + TAG;
            }
            for cat in 0..8 {
                for i in emoji::search("", Some(cat)).into_iter().take(72) {
                    assert!(p.offset(i, side).is_some());
                }
            }
            for face in emoji::DEFAULTS {
                assert!(p.offset(emoji::find(face).unwrap(), side).is_some());
            }
        }
        assert_eq!(next, p.length);
    }

    #[test]
    fn corrupted_preview_uses_verified_original_and_stale_index_is_ignored() {
        let root = std::env::temp_dir().join(format!(
            "ayu-quick-{}-{}",
            std::process::id(),
            rand::random::<u64>()
        ));
        std::fs::create_dir_all(root.join("emoji")).unwrap();
        let mut master = File::create_new(root.join(NAME)).unwrap();
        master.write_all(MAGIC).unwrap();
        let source = vec![163; BYTES];
        master.write_all(&source).unwrap();
        master.write_all(&Sha256::digest(&source)[..TAG]).unwrap();
        master.set_len(SIZE as u64).unwrap();
        drop(master);

        let spec = layout();
        let mut cache = File::create_new(root.join(PREVIEWS)).unwrap();
        cache.set_len(spec.length as u64).unwrap();
        assert!(Previews::open(&root).is_none());
        cache.write_all(&spec.header).unwrap();
        let off = spec.offset(0, 29).unwrap() as u64;
        cache.seek(SeekFrom::Start(off)).unwrap();
        let fake = vec![81; 29 * 29 * 4];
        cache.write_all(&fake).unwrap();
        cache.write_all(&Sha256::digest(&fake)[..TAG]).unwrap();
        let atlas = Atlas::open(&root).unwrap();
        let sample = || atlas.glyph(0, 24.806667).unwrap().bitmap.image.pixels()[0].to_array();
        assert_eq!(sample(), [81; 4]);
        cache.seek(SeekFrom::Start(off)).unwrap();
        cache.write_all(&[7]).unwrap();
        assert_eq!(sample(), [163; 4]);
        assert!(atlas.glyph(0, f32::NAN).is_none());
        assert!(atlas.glyph(1, 24.8).is_none());
        drop(cache);
        drop(atlas);
        for name in [NAME, PREVIEWS] {
            std::fs::remove_file(root.join(name)).unwrap();
        }
        std::fs::remove_dir(root.join("emoji")).unwrap();
        std::fs::remove_dir(root).unwrap();
    }
}
