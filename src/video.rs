//! Bounded decoding for inline animations and the media viewer. Dropping the
//! receiver releases a blocked producer without waiting for it on the UI thread.
use crate::sound::AudioData;
use anyhow::{Context as _, Result, bail, ensure};
use eframe::egui::{Color32, ColorImage, Context};
use std::{io::Cursor, sync::mpsc};
#[cfg(windows)]
pub(crate) mod camera_frame;
#[cfg(windows)]
mod mf;
pub(crate) mod screen;
#[cfg(windows)]
pub(crate) struct CallCamera(mf::camera::Camera);
#[cfg(windows)]
impl CallCamera {
    pub(crate) fn open() -> Result<Self> {
        Ok(Self(mf::camera::Camera::open(None)?))
    }
    pub(crate) fn next(&self, wait: std::time::Duration) -> Result<Option<ColorImage>> {
        self.0.next(wait)
    }
    #[cfg(test)]
    pub(crate) fn fixture() -> Result<Self> {
        Ok(Self(mf::camera::Camera::demo()?))
    }
}
#[cfg(windows)]
pub(crate) use mf::realtime::{Decoder as H264Decoder, Encoder as H264Encoder};
pub(crate) mod ebml;
pub(crate) mod mp4;
pub mod round;
mod tgs;
mod webm;
pub(crate) use webm::LIMIT as MAX_WEBM;
pub(crate) fn valid_sticker(data: &[u8]) -> bool {
    (data.starts_with(webm::MAGIC) && data.len() <= MAX_WEBM)
        || (data.starts_with(&[0x1f, 0x8b, 8]) && data.len() <= MAX_PACKED)
}
pub(crate) use tgs::MAX_PACKED;

pub const LIMIT: usize = 128 * 1024 * 1024;

pub(crate) const AUTO_BYTES: usize = 4 * 1024 * 1024;
pub(crate) const AUTO_MS: u32 = 60_000;
const AUTO_EDGE: usize = 416;

enum Target {
    Viewer(AudioData),
    Sticker(AudioData, u32),
    Inline(AudioData),
    Streaming(crate::stream::Cursor),
}

pub enum Packet {
    Info { duration: u32, audio: bool },
    Frame { timestamp: u32, image: ColorImage },
    End { duration: u32 },
    Error(String),
}

pub struct Decoder {
    rx: mpsc::Receiver<Packet>,
}
impl Decoder {
    pub fn start(ctx: &Context, input: AudioData, start_ms: u32) -> Result<Self> {
        Self::spawn(ctx, start_ms, Target::Viewer(input))
    }
    pub(crate) fn sticker(ctx: &Context, input: AudioData, edge: u32) -> Result<Self> {
        Self::spawn(ctx, 0, Target::Sticker(input, edge))
    }
    pub(crate) fn inline(ctx: &Context, input: AudioData) -> Result<Self> {
        ensure!(
            input.as_ref().len() <= AUTO_BYTES,
            "Слишком большой ролик для автовоспроизведения"
        );
        Self::spawn(ctx, 0, Target::Inline(input))
    }
    pub(crate) fn streaming(
        ctx: &Context,
        data: crate::stream::Cursor,
        start_ms: u32,
    ) -> Result<Self> {
        Self::spawn(ctx, start_ms, Target::Streaming(data))
    }
    fn spawn(ctx: &Context, start_ms: u32, target: Target) -> Result<Self> {
        let (tx, rx) = mpsc::sync_channel(2);
        let wake = ctx.clone();
        std::thread::Builder::new()
            .stack_size(8 * 1024 * 1024)
            .name("ayu-video".into())
            .spawn(move || {
                let mut post = |packet: Packet| -> Result<bool> {
                    // The consumer has a playback clock. Waking the entire window
                    // for every predecoded frame can flood the event loop.
                    let error = matches!(packet, Packet::Error(_));
                    let delivered = tx.send(packet).is_ok();
                    if delivered && error {
                        wake.request_repaint();
                    }
                    Ok(delivered)
                };
                let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match target {
                    Target::Sticker(input, edge) if input.as_ref().starts_with(webm::MAGIC) => {
                        webm::Clip::parse(input.as_ref())?.play(0, edge, &mut post)
                    }
                    Target::Sticker(input, edge) => tgs::decode(input.as_ref(), 0, edge, &mut post),
                    Target::Viewer(input) => decode(&input, start_ms, false, &mut post),
                    Target::Inline(input) => decode(&input, 0, true, &mut post),
                    #[cfg(windows)]
                    Target::Streaming(cursor) => mf::streaming(cursor, start_ms, &mut post),
                    #[cfg(not(windows))]
                    Target::Streaming(_) => bail!("Для потокового просмотра требуется Windows"),
                }));
                match r {
                    Ok(Ok(())) => (),
                    Ok(Err(e)) => {
                        let _ = post(Packet::Error(e.to_string()));
                    }
                    Err(_) => {
                        let _ = post(Packet::Error("Декодер не смог прочитать файл".into()));
                    }
                }
            })?;
        Ok(Self { rx })
    }
    pub fn poll(&self) -> Option<Packet> {
        self.rx.try_recv().ok()
    }
}

fn decode(
    data: &AudioData,
    offset: u32,
    inline: bool,
    post: &mut impl FnMut(Packet) -> Result<bool>,
) -> Result<()> {
    use image::{
        AnimationDecoder, ImageDecoder,
        codecs::{gif::GifDecoder, webp::WebPDecoder},
    };
    let bytes = data.as_ref();
    ensure!(
        !bytes.is_empty() && bytes.len() <= LIMIT,
        "Просмотр доступен для видео размером до 128 МБ"
    );
    if bytes.starts_with(webm::MAGIC)
        && bytes.len() <= MAX_WEBM
        && let Ok(clip) = webm::Clip::parse(bytes)
    {
        return clip.play(offset, if inline { AUTO_EDGE as u32 } else { 512 }, post);
    }
    let mut limits = image::Limits::default();
    let side = if inline { 1920 } else { 4096 };
    limits.max_image_width = Some(side);
    limits.max_image_height = Some(side);
    limits.max_alloc = Some(if inline {
        48 * 1024 * 1024
    } else {
        160 * 1024 * 1024
    });
    if bytes.starts_with(&[0x1f, 0x8b, 0x08]) {
        ensure!(!inline, "Для TGS нужен просмотр стикера");
        return tgs::decode(bytes, offset, 512, post);
    }
    if bytes.starts_with(b"GIF8") {
        let mut decoder = GifDecoder::new(Cursor::new(bytes)).context("Повреждённый GIF")?;
        decoder.set_limits(limits)?;
        return animation(decoder.into_frames(), offset, inline, post);
    }
    if bytes.get(8..12) == Some(b"WEBP") {
        let mut decoder = WebPDecoder::new(Cursor::new(bytes)).context("Повреждённый WebP")?;
        decoder.set_limits(limits)?;
        return animation(decoder.into_frames(), offset, inline, post);
    }
    #[cfg(windows)]
    if matches!(bytes.get(4..8), Some(b"ftyp" | b"moov" | b"mdat" | b"wide"))
        || bytes.starts_with(b"\x1a\x45\xdf\xa3")
    {
        if inline {
            return mf::inline(data, post);
        }
        return mf::decode(data, offset, post);
    }
    bail!(
        "Встроенный просмотр поддерживает TGS, MP4, WebM, GIF и WebP при наличии системного кодека"
    )
}
fn animation(
    frames: image::Frames<'_>,
    offset: u32,
    inline: bool,
    post: &mut impl FnMut(Packet) -> Result<bool>,
) -> Result<()> {
    if !post(Packet::Info {
        duration: 0,
        audio: false,
    })? {
        return Ok(());
    }
    let mut ts = 0_f64;
    let mut any = false;
    let mut due = 0.;
    for (n, frame) in frames.enumerate() {
        let frame = frame?;
        if inline {
            ensure!(ts < AUTO_MS as f64 && n < 3600, "Слишком длинная анимация");
        }
        let (num, denom) = frame.delay().numer_denom_ms();
        let next = ts + (num as f64 / denom.max(1) as f64).clamp(10., 60000.);
        if next > offset as f64 && (!inline || ts >= due) {
            due = ts + 30.;
            let img = frame.buffer();
            let (w, h) = (img.width() as usize, img.height() as usize);
            ensure!(
                w > 0 && h > 0 && w * h <= 10_000_000,
                "Слишком большой кадр анимации"
            );
            let image = if inline && w.max(h) > AUTO_EDGE {
                let scaled = image::imageops::thumbnail(
                    img,
                    (AUTO_EDGE * w / w.max(h)).max(1) as u32,
                    (AUTO_EDGE * h / w.max(h)).max(1) as u32,
                );
                ColorImage::from_rgba_unmultiplied(
                    [scaled.width() as usize, scaled.height() as usize],
                    scaled.as_raw(),
                )
            } else {
                ColorImage::from_rgba_unmultiplied([w, h], img.as_raw())
            };
            any = true;
            if !post(Packet::Frame {
                timestamp: ts.round() as u32,
                image,
            })? {
                return Ok(());
            }
        }
        ts = next;
    }
    ensure!(any, "В анимации нет кадров");
    post(Packet::End {
        duration: ts.round() as u32,
    })?;
    Ok(())
}

pub(crate) fn clip_poster(data: Vec<u8>) -> Result<ColorImage> {
    ensure!(data.len() <= AUTO_BYTES, "Слишком большой GIF");
    let mut poster = None;
    decode(&AudioData::new(data), 0, true, &mut |packet| {
        if let Packet::Frame { image, .. } = packet {
            poster = Some(image);
            return Ok(false);
        }
        Ok(true)
    })?;
    poster.context("Нет кадра GIF")
}

pub(crate) fn sticker_cover(bytes: &[u8]) -> Result<ColorImage> {
    ensure!(valid_sticker(bytes), "Неподдерживаемая обложка");
    let mut frame = None;
    let mut count = 0;
    let mut post = |packet| -> Result<bool> {
        if let Packet::Frame { image, .. } = packet {
            count += 1;
            if image.pixels().iter().any(|v| v.a() > 32) {
                frame = Some(image);
                return Ok(false);
            }
        }
        Ok(count < 6)
    };
    if bytes.starts_with(webm::MAGIC) {
        webm::Clip::parse(bytes)?.play(100, 112, &mut post)?;
    } else {
        tgs::decode(bytes, 100, 112, &mut post)?;
    }
    frame.context("Нет кадра обложки")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn silent_inline_previews_bound_gif_and_mp4_pixels_and_frame_rate() -> Result<()> {
        for bytes in [round::DEMO, include_bytes!("../assets/demo.gif").as_slice()] {
            let mut prev = None;
            let mut count = 0;
            let mut duration = 0;
            decode(&AudioData::new(bytes.to_vec()), 0, true, &mut |p| {
                match p {
                    Packet::Info { audio, .. } => assert!(!audio),
                    Packet::Frame { timestamp, image } => {
                        if let Some(last) = prev {
                            assert!(timestamp >= last + 30);
                        }
                        assert_eq!(image.width().max(image.height()), AUTO_EDGE);
                        prev = Some(timestamp);
                        count += 1;
                    }
                    Packet::End { duration: len } => duration = len,
                    Packet::Error(e) => bail!(e),
                }
                Ok(true)
            })?;
            assert!((45..=91).contains(&count), "{count}");
            assert!((2300..=3300).contains(&duration), "{duration}");
        }
        Ok(())
    }
    #[test]
    fn animated_pack_thumbnails_use_a_single_nonempty_frame() -> Result<()> {
        for bytes in [
            include_bytes!("../assets/ribbon.webm").as_slice(),
            include_bytes!("../assets/orbit.tgs").as_slice(),
        ] {
            let image = sticker_cover(bytes)?;
            assert!(image.width().max(image.height()) <= 112);
            assert!(image.pixels().iter().any(|v| v.a() > 32));
        }
        assert!(sticker_cover(b"invalid").is_err());
        Ok(())
    }
    #[test]
    fn bad_container_does_not_reach_windows() {
        assert!(
            decode(
                &AudioData::new(b"not a movie".to_vec()),
                0,
                false,
                &mut |_| Ok(true)
            )
            .is_err()
        );
    }
}
