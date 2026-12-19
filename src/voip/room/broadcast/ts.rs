//! MPEG-TS for a single short, self-contained programme (ITU H.222.0).
//! Only H.264 Annex B and ADTS AAC are selected. PSI tables are checked
//! before elementary packets are collected. No I/O or external resources.
use super::parts::LIMIT;
use anyhow::{Context, Result, bail, ensure};

const PACKET: usize = 188;
const WRAP: u64 = 1 << 33;
struct Payload<'a> {
    id: u16,
    start: bool,
    counter: u8,
    discontinuity: bool,
    data: &'a [u8],
}

fn be(b: &[u8]) -> usize {
    u16::from_be_bytes([b[0], b[1]]) as usize
}

fn payload(packet: &[u8]) -> Result<Option<Payload<'_>>> {
    ensure!(
        packet.len() == PACKET && packet[0] == 0x47 && packet[1] & 0x80 == 0,
        "Потеряна синхронизация MPEG-TS"
    );
    let id = (be(&packet[1..]) & 0x1fff) as u16;
    if id == 0x1fff {
        return Ok(None);
    }
    ensure!(
        packet[3] & 0xc0 == 0 && packet[3] & 0x30 != 0,
        "Неподдерживаемый пакет MPEG-TS"
    );
    let adapt = packet[3] & 0x20 != 0;
    let skip = if adapt { 5 + packet[4] as usize } else { 4 };
    let data = packet
        .get(skip..)
        .context("Слишком длинный заголовок MPEG-TS")?;
    if packet[3] & 0x10 == 0 || data.is_empty() {
        return Ok(None);
    }
    Ok(Some(Payload {
        id,
        start: packet[1] & 0x40 != 0,
        counter: packet[3] & 15,
        discontinuity: adapt && packet[4] != 0 && packet[5] & 128 != 0,
        data,
    }))
}

#[derive(Default)]
struct Continuity(Option<u8>);
impl Continuity {
    fn accept(&mut self, p: &Payload<'_>) -> Result<bool> {
        if !p.discontinuity
            && let Some(old) = self.0
        {
            if p.counter == old {
                return Ok(false);
            }
            ensure!(p.counter == (old + 1) & 15, "Пропущен пакет MPEG-TS");
        }
        self.0 = Some(p.counter);
        Ok(true)
    }
}

fn checksum(bytes: &[u8]) -> u32 {
    let mut v = u32::MAX;
    for &byte in bytes {
        v ^= (byte as u32) << 24;
        for _ in 0..8 {
            v = if v & 0x80000000 != 0 {
                (v << 1) ^ 0x04c11db7
            } else {
                v << 1
            };
        }
    }
    v
}
fn table(data: &[u8], pid: u16, kind: u8) -> Result<Vec<u8>> {
    let mut buffer = Vec::new();
    let mut sequence = Continuity::default();
    for raw in data.as_chunks::<PACKET>().0 {
        let Some(p) = payload(raw)? else { continue };
        if p.id != pid || !sequence.accept(&p)? {
            continue;
        }
        if p.start {
            let cursor = 1 + p.data[0] as usize;
            buffer.clear();
            buffer.extend_from_slice(p.data.get(cursor..).context("Неверная таблица MPEG-TS")?);
        } else if !buffer.is_empty() {
            buffer.extend_from_slice(p.data);
        }
        if buffer.len() < 3 {
            continue;
        }
        let size = 3 + (be(&buffer[1..]) & 0xfff);
        ensure!(
            buffer[0] == kind && buffer[1] & 0x80 != 0 && (12..=1024).contains(&size),
            "Неверный идентификатор MPEG-TS"
        );
        if buffer.len() >= size {
            buffer.truncate(size);
            ensure!(checksum(&buffer) == 0, "Повреждена таблица MPEG-TS");
            buffer.truncate(size - 4);
            return Ok(buffer);
        }
    }
    bail!("Не найдена таблица MPEG-TS")
}
fn streams(data: &[u8]) -> Result<(Option<u16>, Option<u16>)> {
    let pat = table(data, 0, 0)?;
    let pid = pat[8..]
        .as_chunks::<4>()
        .0
        .iter()
        .find(|s| be(*s) != 0)
        .map(|s| (be(&s[2..]) & 0x1fff) as u16)
        .context("Нет программы MPEG-TS")?;
    let pmt = table(data, pid, 2)?;
    ensure!(pmt.len() >= 12, "Неполная таблица дорожек");
    let mut at = 12 + (be(&pmt[10..]) & 0xfff);
    let (mut audio, mut video) = (None, None);
    while at < pmt.len() {
        let entry = pmt.get(at..at + 5).context("Оборвана таблица дорожек")?;
        let id = (be(&entry[1..]) & 0x1fff) as u16;
        ensure!(id > 0 && id < 0x1fff && id != pid, "Неверный номер потока");
        match entry[0] {
            0x0f if audio.is_none() => audio = Some(id),
            0x1b if video.is_none() => video = Some(id),
            _ => (),
        }
        at += 5 + (be(&entry[3..]) & 0xfff);
    }
    ensure!(
        at == pmt.len() && audio != video,
        "Нет поддерживаемых дорожек"
    );
    Ok((audio, video))
}
fn pts(bytes: &[u8]) -> Result<u64> {
    ensure!(
        bytes.len() >= 5 && bytes[0] & 1 == 1 && bytes[2] & 1 == 1 && bytes[4] & 1 == 1,
        "Неверное время PES"
    );
    Ok((((bytes[0] as u64 >> 1) & 7) << 30)
        | ((be(&bytes[1..]) as u64 >> 1) << 15)
        | (be(&bytes[3..]) as u64 >> 1))
}

#[derive(Default)]
struct Pes {
    seq: Continuity,
    pending: Vec<u8>,
    ready: Vec<(u64, Vec<u8>)>,
}
impl Pes {
    fn ingest(&mut self, p: &Payload<'_>) -> Result<()> {
        if !self.seq.accept(p)? {
            return Ok(());
        }
        if p.start {
            self.finish()?
        } else if self.pending.is_empty() {
            return Ok(());
        }
        self.pending.extend_from_slice(p.data);
        Ok(())
    }
    fn finish(&mut self) -> Result<()> {
        if self.pending.is_empty() {
            return Ok(());
        }
        let p = &self.pending;
        ensure!(
            p.len() >= 14
                && p.starts_with(&[0, 0, 1])
                && p[6] & 0xc0 == 0x80
                && p[7] & 0x80 != 0
                && p[8] >= 5,
            "Неверный заголовок PES"
        );
        let length = be(&p[4..]);
        let end = if length == 0 { p.len() } else { 6 + length };
        let timestamp = pts(&p[9..])?;
        let body = p
            .get(9 + p[8] as usize..end)
            .filter(|v| !v.is_empty())
            .context("Оборван пакет PES")?;
        ensure!(self.ready.len() < 256, "Слишком много пакетов в сегменте");
        self.ready.push((timestamp, body.to_vec()));
        self.pending.clear();
        Ok(())
    }
}

// Signed distance across a 33-bit PTS wrap, in samples of the 90 kHz clock.
fn delta(pts: u64, base: u64) -> i64 {
    let v = pts.wrapping_sub(base) & (WRAP - 1);
    if v >= WRAP / 2 {
        v as i64 - WRAP as i64
    } else {
        v as i64
    }
}

pub(super) fn demux(data: &[u8]) -> Result<super::media::Tracks> {
    ensure!(
        !data.is_empty() && data.len() <= LIMIT && data.len().is_multiple_of(PACKET),
        "Неполный сегмент MPEG-TS"
    );
    let (a, v) = streams(data)?;
    let (mut audio, mut video) = (Pes::default(), Pes::default());
    for raw in data.as_chunks::<PACKET>().0 {
        let Some(p) = payload(raw)? else { continue };
        if Some(p.id) == a {
            audio.ingest(&p)?
        }
        if Some(p.id) == v {
            video.ingest(&p)?
        }
    }
    audio.finish()?;
    video.finish()?;
    let base = audio
        .ready
        .first()
        .or_else(|| video.ready.first())
        .context("Пустой сегмент эфира")?
        .0;
    let mut tracks = super::media::Tracks::default();
    for (t, p) in audio.ready {
        if tracks.aac.is_empty() {
            tracks.audio_start = delta(t, base) / 90;
        }
        tracks.aac.extend_from_slice(&p);
    }
    for (t, p) in video.ready {
        tracks.push(delta(t, base) / 90, p)?;
    }
    Ok(tracks)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn broadcast_ts_rejects_bad_programmes_and_handles_clock_wrap() {
        assert_eq!(checksum(b"123456789"), 0x0376e6e7);
        assert_eq!(delta(30, WRAP - 90), 120);
        assert_eq!(delta(WRAP - 17, 3), -20);
        assert!(demux(&[0; 188]).is_err());
        assert!(demux(&[0x47; 189]).is_err());
        let mut raw = [0xFF; 188];
        raw[..5].copy_from_slice(&[0x47, 0x40, 0, 0x30, 185]);
        assert!(payload(&raw).is_err());
        raw[4] = 0;
        let mut p = payload(&raw).unwrap().unwrap();
        let mut seq = Continuity::default();
        assert!(seq.accept(&p).unwrap());
        assert!(!seq.accept(&p).unwrap());
        p.counter = 3;
        assert!(seq.accept(&p).is_err());
        p.discontinuity = true;
        assert!(seq.accept(&p).unwrap());
    }
}
