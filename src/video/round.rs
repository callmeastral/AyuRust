//! Round messages are square H.264 videos with no camera information outside
//! the circle. Use the same crop when producing the message and its poster.
//! https://core.telegram.org/tdlib/docs/classtd_1_1td__api_1_1input_message_video_note.html
use super::*;
use std::sync::Arc;
#[cfg(windows)]
mod record;
#[cfg(windows)]
pub use record::{Recorder, Source};
pub(crate) const DEMO: &[u8] = include_bytes!("../../assets/flight.mp4");

pub const SIDE: usize = 512;
pub const FPS: usize = 30;
pub const SAMPLES: usize = 48_000 / FPS;
pub const FRAMES: usize = FPS * 60 - 2;
pub const MAX_BYTES: usize = 24 * 1024 * 1024;
pub const MIN_FRAMES: usize = FPS / 2;

#[derive(Clone, PartialEq, Eq)]
pub struct Device {
    pub name: String,
    // Kept in memory only, never passed to Telegram or written to preferences.
    pub(in crate::video) key: Vec<u16>,
}

#[cfg(windows)]
pub fn enumerate(ctx: &Context) -> Result<mpsc::Receiver<Result<Vec<Device>>>> {
    let ctx = ctx.clone();
    let (tx, rx) = mpsc::channel();
    std::thread::Builder::new()
        .name("ayu-camera-list".into())
        .spawn(move || {
            let result = super::mf::camera::list();
            let _ = tx.send(result);
            ctx.request_repaint();
        })?;
    Ok(rx)
}

#[derive(Clone, Debug)]
pub struct Note {
    pub data: AudioData,
    pub cover: Arc<ColorImage>,
    pub duration: u32,
    pub sound: bool,
    pub streaming: bool,
}
impl Note {
    pub(crate) fn demo() -> Result<Self> {
        let img = image::load_from_memory(include_bytes!("../../assets/flight.png"))?.into_rgb8();
        let cover = ColorImage::from_rgb([img.width() as usize, img.height() as usize], &img);
        Ok(Self {
            data: AudioData::new(DEMO.to_vec()),
            cover: Arc::new(cover),
            duration: 3000,
            sound: true,
            streaming: true,
        })
    }
    pub fn valid(&self) -> bool {
        (500..=60_000).contains(&self.duration)
            && self.data.as_ref().len() <= MAX_BYTES
            && self.data.as_ref().get(4..8) == Some(b"ftyp")
            && self.cover.width() == self.cover.height()
            && self.cover.width() <= 320
            && self.cover.width() > 0
    }
}

/// Encode a sequence at 30 fps. Supply SAMPLES mono 48 kHz samples per
/// frame, or an empty buffer for a message without an audio track.
#[cfg(windows)]
pub fn encode(
    input: impl IntoIterator<Item = (ColorImage, Vec<i16>)>,
    sound: bool,
) -> Result<Note> {
    let mut writer = super::mf::writer::Writer::start(sound)?;
    for (frame, pcm) in input {
        writer.push(&frame, false, &pcm)?;
    }
    writer.finish()
}

pub(crate) fn circle(src: &ColorImage, mirror: bool) -> Result<ColorImage> {
    let (w, h) = (src.width(), src.height());
    let side = w.min(h);
    ensure!(side > 0 && w.max(h) <= 8192, "Нет кадра для видеосообщения");
    let (left, top) = ((w - side) / 2, (h - side) / 2);
    let mut pixels = vec![Color32::BLACK; SIDE * SIDE];
    let pos = |i: usize| (2 * i + 1) * side / (2 * SIDE);
    let mut col = [0; SIDE];
    for (i, x) in col.iter_mut().enumerate() {
        *x = left + pos(if mirror { SIDE - 1 - i } else { i });
    }
    for (row, output) in pixels.as_chunks_mut::<SIDE>().0.iter_mut().enumerate() {
        let j = top + pos(row);
        let v = ((2 * row + 1) as i32 - SIDE as i32).unsigned_abs() as usize;
        let half = (SIDE * SIDE - v * v).isqrt() / 2;
        let input = &src.pixels()[j * w..(j + 1) * w];
        for i in (SIDE / 2 - half)..(SIDE / 2 + half) {
            output[i] = input[col[i]];
        }
    }
    Ok(ColorImage::new([SIDE, SIDE], pixels))
}

pub(super) fn nv12(frame: &ColorImage, out: &mut Vec<u8>) -> Result<()> {
    ensure!(
        frame.width() == SIDE && frame.height() == SIDE,
        "Нужен квадратный кадр"
    );
    to_nv12(frame, out)
}
pub(super) fn to_nv12(frame: &ColorImage, out: &mut Vec<u8>) -> Result<()> {
    let [width, height] = frame.resolution();
    ensure!(
        width > 0
            && height > 0
            && width <= 4096
            && height <= 4096
            && width.is_multiple_of(2)
            && height.is_multiple_of(2),
        "Неверный размер NV12"
    );
    out.resize(width * height * 3 / 2, 128);
    let (y, uv) = out.split_at_mut(width * height);
    let pixels = frame.pixels();
    for j in (0..height).step_by(2) {
        for i in (0..width).step_by(2) {
            let k = j * width + i;
            let mut sum = [0i32; 3];
            for at in [k, k + 1, k + width, k + width + 1] {
                let p = pixels[at];
                let (r, g, b) = (i32::from(p.r()), i32::from(p.g()), i32::from(p.b()));
                y[at] = (16 + ((66 * r + 129 * g + 25 * b + 128) >> 8)) as u8;
                sum[0] += r;
                sum[1] += g;
                sum[2] += b;
            }
            let [r, g, b] = sum;
            let pos = (j / 2) * width + i;
            uv[pos] = (128 + ((-38 * r - 74 * g + 112 * b + 512) >> 10)) as u8;
            uv[pos + 1] = (128 + ((112 * r - 94 * g - 18 * b + 512) >> 10)) as u8;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn corners_and_widescreen_margins_never_reach_the_encoder() -> Result<()> {
        let mut rgb = vec![Color32::RED; 160 * 100];
        for j in 0..100 {
            for i in 30..130 {
                rgb[j * 160 + i] = if i < 80 {
                    Color32::GREEN
                } else {
                    Color32::BLUE
                };
            }
        }
        let src = ColorImage::new([160, 100], rgb);
        for flip in [false, true] {
            let frame = circle(&src, flip)?;
            assert_eq!(
                frame[(128, 256)],
                if flip { Color32::BLUE } else { Color32::GREEN }
            );
            assert!(!frame.pixels().contains(&Color32::RED));
            for y in 0..SIDE {
                for x in 0..SIDE {
                    let dx = (2 * x + 1) as i32 - SIDE as i32;
                    let dy = (2 * y + 1) as i32 - SIDE as i32;
                    if dx * dx + dy * dy >= (SIDE * SIDE) as i32 {
                        assert_eq!(frame[(x, y)], Color32::BLACK);
                    }
                }
            }
            let mut data = Vec::new();
            nv12(&frame, &mut data)?;
            assert_eq!(data[0], 16);
            assert_eq!(&data[SIDE * SIDE..][..2], &[128, 128]);
            assert_eq!(data.len(), SIDE * SIDE * 3 / 2);
        }
        Ok(())
    }
}
