//! Bounded WebM/VP9 sticker path. No temp file, media server or platform codec.
//! Matroska BlockAdditional with ID 1 supplies an independent VP9 luma plane.
//! https://www.matroska.org/technical/codec_specs.html#v_vp9
use super::*;
use rusty_vp9::{BitReader, DecodedFrame, Vp9Decoder, parse_uncompressed_header};

pub(super) const MAGIC: &[u8] = b"\x1a\x45\xdf\xa3";
pub(crate) const LIMIT: usize = 256 * 1024;
const MAX_FRAMES: usize = 96;
const END: u32 = 3100;
use super::ebml::{CLUSTER, Fields, SEGMENT, field, number, required, vint};

pub(super) struct Clip<'a> {
    frames: Vec<Sample<'a>>,
    track: Track,
    duration: u32,
}
struct Sample<'a> {
    ms: u32,
    color: &'a [u8],
    mask: Option<&'a [u8]>,
}
struct Track {
    number: u64,
    size: [u32; 2],
    alpha: bool,
    full: bool,
    hd: bool,
    interval: u32,
}

fn track(list: &[u8]) -> Result<Track> {
    let mut fields = Fields(list);
    let mut selected = None;
    while let Some((id, data)) = fields.pop()? {
        if id != 0xae {
            continue;
        }
        ensure!(
            selected.is_none() && number(data, 0x83, 0)? == 1 && required(data, 0x86)? == b"V_VP9",
            "Стикер должен содержать одну видеодорожку VP9"
        );
        ensure!(
            field(data, 0x6d80)?.is_none(),
            "Дополнительное кодирование WebM не поддерживается"
        );
        selected = Some(data);
    }
    let data = selected.context("Нет видеодорожки WebM")?;
    let video = required(data, 0xe0)?;
    let w = number(video, 0xb0, 0)?;
    let h = number(video, 0xba, 0)?;
    ensure!(
        (1..=512).contains(&w) && (1..=512).contains(&h),
        "Слишком большой видеостикер"
    );
    let color = field(video, 0x55b0)?.unwrap_or_default();
    let ns = number(data, 0x23e383, 0)?;
    let id = number(data, 0xd7, 0)?;
    ensure!(id > 0, "Нет номера дорожки");
    Ok(Track {
        number: id,
        size: [w as u32, h as u32],
        alpha: number(video, 0x53c0, 0)? == 1,
        full: number(color, 0x55b9, 0)? == 2,
        hd: number(color, 0x55b1, 0)? == 1,
        interval: (ns.min(3_100_000_000) / 1_000_000) as u32,
    })
}
fn coverage(group: &[u8]) -> Result<Option<&[u8]>> {
    let mut additions = Fields(field(group, 0x75a1)?.unwrap_or_default());
    while let Some((id, more)) = additions.pop()? {
        if id == 0xa6 && number(more, 0xee, 1)? == 1 {
            return Ok(Some(required(more, 0xa5)?));
        }
    }
    Ok(None)
}
impl<'a> Clip<'a> {
    pub(super) fn parse(data: &'a [u8]) -> Result<Self> {
        ensure!(
            data.len() <= LIMIT && data.starts_with(MAGIC),
            "Неподходящий размер стикера"
        );
        let header = required(data, 0x1a45dfa3)?;
        ensure!(required(header, 0x4282)? == b"webm", "Нужен контейнер WebM");
        let root = required(data, SEGMENT)?;
        let info = field(root, 0x1549a966)?.unwrap_or_default();
        let scale = number(info, 0x2ad7b1, 1_000_000)?;
        ensure!(
            (1..=1_000_000_000).contains(&scale),
            "Неверная временная шкала"
        );
        let track = track(required(root, 0x1654ae6b)?)?;
        let mut elements = Fields(root);
        let mut frames: Vec<Sample> = Vec::new();
        let mut first = None;
        let mut last_span = 0;
        while let Some((id, chunk)) = elements.pop()? {
            if id != CLUSTER {
                continue;
            }
            let base = i128::from(number(chunk, 0xe7, 0)?);
            let mut blocks = Fields(chunk);
            while let Some((id, body)) = blocks.pop()? {
                let (mut data, mask, span) = match id {
                    0xa3 => (body, None, 0),
                    0xa0 => (
                        required(body, 0xa1)?,
                        coverage(body)?,
                        number(body, 0x9b, 0)?,
                    ),
                    _ => continue,
                };
                let (stream, unknown) = vint(&mut data, false)?;
                ensure!(!unknown && stream == track.number, "Неверная дорожка WebM");
                let (head, color) = data.split_at_checked(3).context("Обрезанный кадр WebM")?;
                ensure!(
                    head[2] & 6 == 0 && !color.is_empty() && frames.len() < MAX_FRAMES,
                    "Слишком сложный видеостикер"
                );
                let tick = base + i128::from(i16::from_be_bytes([head[0], head[1]]));
                let delta = tick - *first.get_or_insert(tick);
                let ms = u32::try_from((delta * i128::from(scale) + 500000) / 1000000)?;
                ensure!(
                    delta >= 0 && ms < END && frames.last().is_none_or(|f| f.ms < ms),
                    "Ошибка времени кадра WebM"
                );
                ensure!(
                    !track.alpha || mask.is_some(),
                    "Нет прозрачности видеостикера"
                );
                last_span =
                    u32::try_from((u128::from(span) * u128::from(scale) + 500000) / 1000000)?;
                frames.push(Sample { ms, color, mask });
            }
        }
        let last = frames.last().context("В WebM нет кадров")?.ms;
        let interval = if last_span > 0 {
            last_span
        } else if track.interval > 0 {
            track.interval
        } else if frames.len() > 1 {
            last - frames[frames.len() - 2].ms
        } else {
            40
        };
        let duration = last
            .checked_add(interval)
            .filter(|d| *d <= END)
            .context("Слишком длинный видеостикер")?;
        Ok(Self {
            frames,
            track,
            duration,
        })
    }
}

// An EBML declaration is not a reliable memory bound. Check every elementary
// VP9 frame (including hidden references in a superframe) before decoding.
fn check_packet(data: &[u8], [w, h]: [u32; 2]) -> Result<()> {
    let check = |bytes: &[u8]| -> Result<()> {
        let header = parse_uncompressed_header(&mut BitReader::new(bytes), &[(w, h); 8])?;
        ensure!(
            header.profile == 0
                && (header.show_existing_frame || (header.width == w && header.height == h)),
            "Изменение размера или профиля VP9"
        );
        Ok(())
    };
    let marker = *data.last().context("Нет кадра VP9")?;
    let count = usize::from(marker & 7) + 1;
    let stride = usize::from((marker >> 3) & 3) + 1;
    let length = 2 + count * stride;
    if marker & 0xe0 != 0xc0 || data.len() < length || data[data.len() - length] != marker {
        return check(data);
    }
    let (mut payload, index) = data.split_at(data.len() - length);
    for entry in index[1..length - 1].chunks_exact(stride) {
        let n = entry
            .iter()
            .rev()
            .fold(0usize, |size, b| (size << 8) | usize::from(*b));
        let (frame, rest) = payload
            .split_at_checked(n)
            .context("Повреждённый индекс VP9")?;
        check(frame)?;
        payload = rest;
    }
    ensure!(payload.is_empty(), "Лишние байты в кадре VP9");
    Ok(())
}

fn decode_plane(
    decoder: &mut Vp9Decoder,
    packet: &[u8],
    size: [u32; 2],
    ms: u32,
) -> Result<DecodedFrame> {
    check_packet(packet, size)?;
    decoder.push(packet, Some(ms.into()))?;
    let frame = decoder.next_frame()?;
    ensure!(
        [frame.width, frame.height] == size
            && frame.bit_depth == 8
            && (frame.subsampling_x, frame.subsampling_y) == (1, 1)
            && frame.pts == Some(ms.into()),
        "Неподдерживаемый формат кадра VP9"
    );
    Ok(frame)
}
impl Track {
    fn render(&self, frame: &DecodedFrame, mask: Option<&DecodedFrame>, edge: u32) -> ColorImage {
        let [w, h] = self.size.map(|v| v as usize);
        let limit = edge.clamp(1, 512) as usize;
        let long = w.max(h);
        let scale = |v: usize| {
            if long <= limit {
                v
            } else {
                ((v * limit + long / 2) / long).max(1)
            }
        };
        let (width, height) = (scale(w), scale(h));
        let mut pixels = Vec::with_capacity(width * height);
        let (bias, y_gain, rv, gu, gv, bu) = match (self.full, self.hd) {
            (false, false) => (16, 298, 409, 100, 208, 516),
            (false, true) => (16, 298, 459, 55, 136, 541),
            (true, false) => (0, 256, 359, 88, 183, 454),
            (true, true) => (0, 256, 403, 48, 120, 475),
        };
        let y = &frame.planes[0];
        let u = &frame.planes[1];
        let v = &frame.planes[2];
        let sy = frame.strides[0];
        let su = frame.strides[1];
        let sv = frame.strides[2];
        let alpha = mask.map(|m| (&m.planes[0], m.strides[0]));
        // Average premultiplied samples. Zero-alpha color never contributes
        // to an edge, including at thumbnail resolutions on dark themes.
        let bound = |value: i32| ((value + 128) >> 8).clamp(0, 255) as u32;
        for row in 0..height {
            let top = row * h / height;
            let bottom = (row + 1) * h / height;
            for col in 0..width {
                let left = col * w / width;
                let right = (col + 1) * w / width;
                let count = ((bottom - top) * (right - left)) as u32;
                let (mut r, mut g, mut b, mut a) = (0_u64, 0_u64, 0_u64, 0_u32);
                for j in top..bottom {
                    for i in left..right {
                        let opacity = match alpha {
                            Some((bytes, stride)) => match bytes[j * stride + i] {
                                0..=4 => continue,
                                251..=255 => 255,
                                n => u32::from(n),
                            },
                            None => 255,
                        };
                        let l = (i32::from(y[j * sy + i]) - bias) * y_gain;
                        let cb = i32::from(u[(j / 2) * su + i / 2]) - 128;
                        let cr = i32::from(v[(j / 2) * sv + i / 2]) - 128;
                        r += u64::from(bound(l + rv * cr) * opacity);
                        g += u64::from(bound(l - gu * cb - gv * cr) * opacity);
                        b += u64::from(bound(l + bu * cb) * opacity);
                        a += opacity;
                    }
                }
                let pixel = if a == 0 {
                    Color32::TRANSPARENT
                } else {
                    let div = u64::from(255 * count);
                    let ch = |v: u64| ((v + div / 2) / div) as u8;
                    Color32::from_rgba_premultiplied(
                        ch(r),
                        ch(g),
                        ch(b),
                        ((a + count / 2) / count) as u8,
                    )
                };
                pixels.push(pixel);
            }
        }
        ColorImage::new([width, height], pixels)
    }
}
impl Clip<'_> {
    pub(super) fn play(
        self,
        offset: u32,
        edge: u32,
        post: &mut impl FnMut(Packet) -> Result<bool>,
    ) -> Result<()> {
        let duration = self.duration;
        if !post(Packet::Info {
            duration,
            audio: false,
        })? {
            return Ok(());
        }
        let mut color = Vp9Decoder::new();
        let mut alpha = None;
        for (i, sample) in self.frames.iter().enumerate() {
            let frame = decode_plane(&mut color, sample.color, self.track.size, sample.ms)?;
            let mask = sample
                .mask
                .map(|data| {
                    decode_plane(
                        alpha.get_or_insert_with(Vp9Decoder::new),
                        data,
                        self.track.size,
                        sample.ms,
                    )
                })
                .transpose()?;
            if self.frames.get(i + 1).is_some_and(|next| next.ms <= offset) {
                continue;
            }
            let image = self.track.render(&frame, mask.as_ref(), edge);
            if !post(Packet::Frame {
                timestamp: sample.ms,
                image,
            })? {
                return Ok(());
            }
        }
        post(Packet::End { duration })?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const ASSET: &[u8] = include_bytes!("../../assets/ribbon.webm");
    #[test]
    fn sticker_index_timing_bounds_and_headers() -> Result<()> {
        let clip = Clip::parse(ASSET)?;
        assert_eq!(clip.track.size, [512, 512]);
        assert!(clip.track.alpha);
        assert_eq!(clip.frames.len(), 28);
        assert_eq!(clip.duration, 1344);
        for (i, f) in clip.frames.iter().enumerate() {
            assert_eq!(f.ms, i as u32 * 48);
            check_packet(f.color, clip.track.size)?;
            check_packet(f.mask.unwrap(), clip.track.size)?;
        }
        let key = clip.frames[0].color;
        assert!(check_packet(key, [128, 64]).is_err());
        assert!(check_packet(&[0xc1, 0xff, 0xff, 0xc1], [512, 512]).is_err());
        for n in [0, 1, 3, 4, 8, 32, 64, 100, 400, 8192, ASSET.len() - 1] {
            assert!(Clip::parse(&ASSET[..n]).is_err());
        }
        assert!(Clip::parse(&vec![0; LIMIT + 1]).is_err());
        let mut bytes = ASSET.to_vec();
        let pos = bytes.windows(5).position(|w| w == b"V_VP9").unwrap();
        bytes[pos + 4] = b'8';
        assert!(Clip::parse(&bytes).is_err());
        let mut called = 0;
        clip.play(0, 192, &mut |packet| {
            assert!(matches!(packet, Packet::Info { audio: false, .. }));
            called += 1;
            Ok(false)
        })?;
        assert_eq!(called, 1);
        Ok(())
    }
    #[test]
    fn ribbon_transparency_scaling_seek_and_stop() -> Result<()> {
        std::thread::Builder::new()
            .stack_size(8 * 1024 * 1024)
            .spawn(|| -> Result<()> {
                let mut seen = 0;
                let mut end = false;
                let clip = Clip::parse(ASSET)?;
                clip.play(49, 192, &mut |packet| {
                    match packet {
                        Packet::Info { duration, audio } => {
                            assert_eq!((duration, audio), (1344, false))
                        }
                        Packet::Frame { timestamp, image } => {
                            seen += 1;
                            assert_eq!(timestamp, seen * 48);
                            assert_eq!([image.width(), image.height()], [192, 192]);
                            assert_eq!(image.pixels()[0], Color32::TRANSPARENT);
                            assert!(image.pixels().iter().any(|p| p.a() == 255));
                            assert!(image.pixels().iter().any(|p| (32..224).contains(&p.a())));
                            assert!(
                                image
                                    .pixels()
                                    .iter()
                                    .all(|p| p.r().max(p.g()).max(p.b()) <= p.a())
                            );
                            if cfg!(debug_assertions) {
                                return Ok(false);
                            }
                        }
                        Packet::End { duration } => {
                            assert_eq!(duration, 1344);
                            end = true;
                        }
                        Packet::Error(e) => bail!(e),
                    }
                    Ok(true)
                })?;
                if cfg!(debug_assertions) {
                    assert_eq!((seen, end), (1, false));
                } else {
                    assert_eq!((seen, end), (27, true));
                }
                Ok(())
            })?
            .join()
            .unwrap()
    }
}
