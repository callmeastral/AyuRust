//! One Telegram stream location returns at most 1 MiB. Split the small
//! outer index before attempting to open any media. Offsets count from
//! the end of the index, not from the beginning of the network response.
//! https://core.telegram.org/api/group-calls#downloading-media-chunks
use anyhow::{Context, Result, ensure};

pub(super) const LIMIT: usize = 1024 * 1024;
const MAGIC: u32 = 0xa12e810d;

struct Cursor<'a>(&'a [u8]);
impl<'a> Cursor<'a> {
    fn take(&mut self, size: usize) -> Result<&'a [u8]> {
        let (head, tail) = self
            .0
            .split_at_checked(size)
            .context("Сегмент эфира оборван")?;
        self.0 = tail;
        Ok(head)
    }
    fn word(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into()?))
    }
    fn string(&mut self, max: usize) -> Result<&'a str> {
        let start = self.take(1)?[0];
        let (length, prefix) = match start {
            0..=253 => (start as usize, 1),
            254 => {
                let v = self.take(3)?;
                (u32::from_le_bytes([v[0], v[1], v[2], 0]) as usize, 4)
            }
            _ => anyhow::bail!("Повреждена строка сегмента"),
        };
        ensure!(length <= max, "Слишком длинное поле эфира");
        let value = std::str::from_utf8(self.take(length)?)?;
        self.take((4 - ((length + prefix) % 4)) % 4)?;
        Ok(value)
    }
}
#[derive(Debug)]
pub(super) struct Part<'a> {
    pub container: &'a str,
    pub endpoint: &'a str,
    pub rotation: u16,
    pub bytes: &'a [u8],
}

pub(super) fn split(data: &[u8]) -> Result<Vec<Part<'_>>> {
    ensure!(data.len() <= LIMIT, "Превышен размер фрагмента эфира");
    let mut c = Cursor(data);
    ensure!(c.word()? == MAGIC, "Неизвестный заголовок эфира");
    let container = c.string(64)?;
    ensure!(
        !container.is_empty()
            && container
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b',' | b'_' | b'-')),
        "Некорректное название формата"
    );
    let _mask = c.word()?;
    let n = c.word()? as usize;
    ensure!((1..=32).contains(&n), "Нет доступных частей эфира");
    let mut events = Vec::with_capacity(n);
    for _ in 0..n {
        let start = c.word()? as usize;
        let endpoint = c.string(160)?;
        ensure!(
            endpoint.bytes().all(|b| b.is_ascii_graphic()),
            "Некорректный источник эфира"
        );
        let angle = c.word()?;
        ensure!(
            matches!(angle, 0 | 90 | 180 | 270),
            "Неизвестный поворот видео"
        );
        let _reserved = c.word()?;
        events.push((start, endpoint, angle as u16));
    }
    events
        .iter()
        .enumerate()
        .map(|(i, &(start, endpoint, rotation))| {
            let end = events.get(i + 1).map_or(c.0.len(), |v| v.0);
            let bytes =
                c.0.get(start..end)
                    .filter(|b| !b.is_empty())
                    .context("Неверное смещение сегмента эфира")?;
            Ok(Part {
                container,
                endpoint,
                rotation,
                bytes,
            })
        })
        .collect()
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Sources(Vec<(String, i32)>);
impl Sources {
    pub(crate) fn channel(&self, endpoint: &str) -> Option<i32> {
        self.0
            .iter()
            .find_map(|(k, n)| (k == endpoint).then_some(*n))
    }
    fn parse(mask: u32, names: &str) -> Option<Self> {
        let mut names = names.split_ascii_whitespace();
        let mut pairs = Vec::with_capacity(mask.count_ones() as usize);
        for channel in 1..=32 {
            if mask & (1u32 << (channel - 1)) == 0 {
                continue;
            }
            let name = names.next()?;
            if name.len() > 160
                || !name.bytes().all(|b| b.is_ascii_graphic())
                || pairs.iter().any(|(k, _)| k == name)
            {
                return None;
            }
            pairs.push((name.to_string(), channel));
        }
        names.next().is_none().then_some(Self(pairs))
    }
    pub(crate) fn audio(bytes: &[u8]) -> Self {
        comments(bytes)
            .and_then(|packet| read_names(&packet).ok())
            .unwrap_or_default()
    }
}

// Both Opus and Vorbis put the comments in the second packet. Read the
// lacing values so arbitrary packet data cannot be mistaken for metadata.
fn comments(data: &[u8]) -> Option<Vec<u8>> {
    if data.len() > LIMIT {
        return None;
    }
    let mut c = Cursor(data);
    let mut packet = Vec::new();
    let mut serial = None;
    let mut next = None;
    let mut first = true;
    let mut prefix: &[u8] = &[];
    for _ in 0..32 {
        let header = c.take(27).ok()?;
        if !header.starts_with(b"OggS\0") {
            return None;
        }
        let track = &header[14..18];
        let seq = u32::from_le_bytes(header[18..22].try_into().ok()?);
        if serial.is_some_and(|s| s != track)
            || next.is_some_and(|n| n != seq)
            || (header[5] & 1 != 0) == packet.is_empty()
        {
            return None;
        }
        serial = Some(track);
        next = Some(seq.wrapping_add(1));
        let lace = c.take(header[26] as usize).ok()?;
        for &size in lace {
            if packet.len() + size as usize > 65536 {
                return None;
            }
            packet.extend_from_slice(c.take(size as usize).ok()?);
            if size == 255 {
                continue;
            }
            if first {
                prefix = if packet.starts_with(b"OpusHead") {
                    b"OpusTags"
                } else if packet.starts_with(b"\x01vorbis") {
                    b"\x03vorbis"
                } else {
                    return None;
                };
                packet.clear();
                first = false
            } else {
                return Some(packet.strip_prefix(prefix)?.to_vec());
            }
        }
    }
    None
}
fn read_names(data: &[u8]) -> Result<Sources> {
    let mut c = Cursor(data);
    let vendor = c.word()? as usize;
    c.take(vendor)?;
    let n = c.word()?;
    ensure!(n <= 512, "Слишком много полей метаданных");
    let (mut names, mut mask) = (None, None);
    for _ in 0..n {
        let length = c.word()? as usize;
        let Ok(value) = std::str::from_utf8(c.take(length)?) else {
            continue;
        };
        let Some((key, value)) = value.split_once('=') else {
            continue;
        };
        if key.eq_ignore_ascii_case("ENDPOINTS") {
            ensure!(
                names.replace(value).is_none(),
                "Дублирование источников эфира"
            );
        } else if key.eq_ignore_ascii_case("ACTIVE_MASK") {
            let v = value
                .parse::<u32>()
                .or_else(|_| value.parse::<i32>().map(|i| i as u32))?;
            ensure!(mask.replace(v).is_none(), "Дублирование списка каналов");
        }
    }
    Sources::parse(mask.unwrap_or_default(), names.unwrap_or_default())
        .context("Нет соответствия каналов эфира")
}

#[cfg(test)]
pub(super) fn wrap(container: &str, items: &[(&str, u16, &[u8])]) -> Vec<u8> {
    fn text(out: &mut Vec<u8>, s: &str) {
        assert!(s.len() < 254);
        out.push(s.len() as u8);
        out.extend(s.as_bytes());
        out.resize(out.len().next_multiple_of(4), 0);
    }
    let mut output = MAGIC.to_le_bytes().to_vec();
    text(&mut output, container);
    output.extend(1u32.to_le_bytes());
    output.extend((items.len() as u32).to_le_bytes());
    let mut at = 0u32;
    for &(id, rot, b) in items {
        output.extend(at.to_le_bytes());
        text(&mut output, id);
        output.extend(u32::from(rot).to_le_bytes());
        output.extend(0u32.to_le_bytes());
        at += b.len() as u32;
    }
    for (_, _, b) in items {
        output.extend(*b);
    }
    output
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_broadcast_offsets_and_rotation() {
        let data = wrap("mpegts", &[("left", 90, b"ab"), ("right", 270, b"def")]);
        let parts = split(&data).unwrap();
        assert_eq!(
            (
                parts[0].container,
                parts[0].endpoint,
                parts[0].rotation,
                parts[0].bytes
            ),
            ("mpegts", "left", 90, &b"ab"[..])
        );
        assert_eq!(parts[1].bytes, b"def");
        for i in 0..data.len() - 2 {
            assert!(split(&data[..i]).is_err());
        }
        for i in 0..data.len() {
            let mut bad = data.clone();
            bad[i] = 255;
            if let Ok(parts) = split(&bad) {
                assert!(parts.iter().map(|p| p.bytes.len()).sum::<usize>() <= data.len());
            }
        }
        assert!(split(&wrap("mp4", &[("a", 41, b"a")])).is_err());
        assert!(split(&wrap("mp4", &[("a", 0, b""), ("b", 0, b"d")])).is_err());
        assert!(split(&vec![0; LIMIT + 1]).is_err());
    }
    #[test]
    fn broadcast_map_is_one_based_and_does_not_shift_disabled_sources() {
        let names = Sources::parse(0x80000005, "front screen camera").unwrap();
        assert_eq!(names.channel("front"), Some(1));
        assert_eq!(names.channel("screen"), Some(3));
        assert_eq!(names.channel("camera"), Some(32));
        assert_eq!(names.channel("other"), None);
        assert!(Sources::parse(7, "a b").is_none());
        assert!(Sources::parse(5, "a a").is_none());
        assert_eq!(Sources::audio(b"bad"), Sources::default());
    }
}
