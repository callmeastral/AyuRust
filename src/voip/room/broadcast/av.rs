//! AVCDecoderConfigurationRecord and AudioSpecificConfig are shared by
//! ISO BMFF, FLV and Matroska. Produce the same access units as MPEG-TS.
use super::{media::Tracks, parts::LIMIT};
use anyhow::{Context, Result, ensure};
const PREFIX: &[u8] = &[0, 0, 0, 1];

fn take<'a>(data: &mut &'a [u8], n: usize) -> Result<&'a [u8]> {
    let (part, rest) = data.split_at_checked(n).context("Неполный видеопакет")?;
    *data = rest;
    Ok(part)
}
fn nalu<'a>(data: &mut &'a [u8], width: usize) -> Result<&'a [u8]> {
    let length = take(data, width)?
        .iter()
        .fold(0usize, |size, b| size << 8 | usize::from(*b));
    ensure!(length > 0 && length <= LIMIT, "Неверная длина блока AVC");
    let nal = take(data, length)?;
    ensure!(nal[0] & 0x80 == 0, "Неизвестный формат AVC");
    Ok(nal)
}
pub(super) struct Avc {
    width: usize,
    prefix: Vec<u8>,
}
impl Avc {
    pub(super) fn config(mut b: &[u8]) -> Result<Self> {
        ensure!(b.len() <= 16 * 1024, "Превышен размер параметров AVC");
        let header = take(&mut b, 6)?;
        let width = usize::from((header[4] & 3) + 1);
        ensure!(header[0] == 1 && width != 3, "Неизвестная конфигурация AVC");
        let mut prefix = Vec::new();
        let mut n = header[5] & 31;
        for kind in [7, 8] {
            if kind == 8 {
                n = take(&mut b, 1)?[0];
            }
            ensure!((1..=32).contains(&n), "Неверное число параметров AVC");
            for _ in 0..n {
                let v = nalu(&mut b, 2)?;
                ensure!(v[0] & 31 == kind, "Неверный тип параметра AVC");
                prefix.extend_from_slice(PREFIX);
                prefix.extend_from_slice(v);
            }
        }
        Ok(Self { width, prefix })
    }
    pub(super) fn submit(&mut self, dest: &mut Tracks, t: i64, mut bytes: &[u8]) -> Result<()> {
        ensure!(
            !bytes.is_empty() && bytes.len() <= LIMIT,
            "Неверная длина AVC"
        );
        let mut out = std::mem::take(&mut self.prefix);
        out.reserve(bytes.len());
        let mut count = 0;
        while !bytes.is_empty() {
            count += 1;
            ensure!(count <= 1024, "Слишком много блоков AVC");
            let v = nalu(&mut bytes, self.width)?;
            out.extend_from_slice(PREFIX);
            out.extend_from_slice(v);
        }
        dest.push(t, out)
    }
}

#[derive(Clone, Copy)]
pub(super) struct Aac {
    profile: u8,
    frequency: u8,
    channels: u8,
}
impl Aac {
    pub(super) fn config(b: &[u8]) -> Result<Self> {
        ensure!(b.len() >= 2, "Нет настроек аудиопотока");
        let object = b[0] >> 3;
        let frequency = ((b[0] & 7) << 1) | (b[1] >> 7);
        let channels = (b[1] >> 3) & 15;
        ensure!(
            object == 2 && frequency < 13 && matches!(channels, 1 | 2),
            "Требуется моно или стерео AAC-LC"
        );
        Ok(Self {
            profile: object - 1,
            frequency,
            channels,
        })
    }
    pub(super) fn submit(self, dest: &mut Tracks, t: i64, data: &[u8]) -> Result<()> {
        let n = data.len() + 7;
        ensure!(
            (8..=8191).contains(&n) && dest.aac.len() + n <= LIMIT,
            "Неверная длина AAC"
        );
        if dest.aac.is_empty() {
            dest.audio_start = t;
        }
        dest.aac.extend_from_slice(&[
            0xff,
            0xf1,
            self.profile << 6 | self.frequency << 2 | self.channels >> 2,
            ((self.channels & 3) << 6) | ((n >> 11) as u8),
            (n >> 3) as u8,
            ((n & 7) as u8) << 5 | 31,
            0xfc,
        ]);
        dest.aac.extend_from_slice(data);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn broadcast_codec_initialization_is_only_attached_to_first_unit() {
        let mut config =
            Avc::config(&[1, 66, 0, 12, 255, 225, 0, 2, 103, 1, 1, 0, 2, 104, 2]).unwrap();
        let mut t = Tracks::default();
        let body = [0, 0, 0, 2, 101, 77];
        config.submit(&mut t, 0, &body).unwrap();
        config.submit(&mut t, 40, &body).unwrap();
        assert_eq!(t.pictures[0].1.len(), 18);
        assert_eq!(t.pictures[1].1, [0, 0, 0, 1, 101, 77]);
        assert!(config.submit(&mut t, 80, &body[..5]).is_err());
        assert!(Avc::config(&[1, 2]).is_err());
        let aac = Aac::config(&[0x11, 0x90]).unwrap();
        aac.submit(&mut t, 17, &[1, 2]).unwrap();
        assert_eq!(t.aac, [255, 241, 0x4c, 128, 1, 63, 252, 1, 2]);
        assert_eq!(t.audio_start, 17);
        assert!(Aac::config(&[0, 0]).is_err());
    }
}
