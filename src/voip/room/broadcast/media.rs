//! Convert a bounded media part to audio access units and H.264 Annex B.
//! A segment's timestamp can be absolute, so rebase both tracks together.
use super::{parts, ts};
use anyhow::{Context, Result, bail, ensure};

#[derive(Default)]
pub(super) struct Tracks {
    pub aac: Vec<u8>,
    pub audio_start: i64,
    pub pictures: Vec<(i64, Vec<u8>)>,
    video_bytes: usize,
}

impl Tracks {
    pub fn push(&mut self, offset: i64, frame: Vec<u8>) -> Result<()> {
        ensure!(
            self.pictures.len() < 96 && !frame.is_empty() && frame.len() <= 768 * 1024,
            "Слишком большой видеопоток"
        );
        self.video_bytes += frame.len();
        ensure!(
            self.video_bytes <= parts::LIMIT + 65536,
            "Слишком большой видеосегмент"
        );
        self.pictures.push((offset, frame));
        Ok(())
    }
    fn rebase(&mut self) -> Result<()> {
        let mut start = self.pictures.iter().map(|x| x.0).min();
        if !self.aac.is_empty() {
            start = Some(start.map_or(self.audio_start, |t| t.min(self.audio_start)));
        }
        let start = start.context("В сегменте нет поддерживаемых дорожек")?;
        let relative = |t: i64| {
            t.checked_sub(start)
                .filter(|v| (0..=2200).contains(v))
                .context("Неверная длительность сегмента")
        };
        if !self.aac.is_empty() {
            self.audio_start = relative(self.audio_start)?;
        }
        for (t, _) in &mut self.pictures {
            *t = relative(*t)?;
        }
        Ok(())
    }
}
pub(super) fn read(part: &parts::Part<'_>) -> Result<Tracks> {
    let data = part.bytes;
    ensure!(
        (1..=parts::LIMIT).contains(&data.len()),
        "Неверный размер видео"
    );
    let mut tracks = match part.container {
        "mpegts" | "mpegtsraw" => ts::demux(data)?,
        "matroska" | "webm" | "matroska,webm" => super::files::matroska(data)?,
        "mov" | "mp4" | "mov,mp4,m4a,3gp,3g2,mj2" => super::files::mp4(data)?,
        "flv" => super::files::flv(data)?,
        _ => bail!("Формат трансляции пока не поддерживается"),
    };
    tracks.rebase()?;
    Ok(tracks)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn common_segment_clock_preserves_lead_and_rejects_separate_timelines() {
        let mut t = Tracks {
            audio_start: 1000000000,
            aac: vec![1],
            ..Default::default()
        };
        t.push(999999980, vec![1]).unwrap();
        t.push(1000000200, vec![1]).unwrap();
        t.rebase().unwrap();
        assert_eq!(t.audio_start, 20);
        assert_eq!(t.pictures[0].0, 0);
        assert_eq!(t.pictures[1].0, 220);
        t.audio_start = i64::MIN;
        assert!(t.rebase().is_err());
        assert!(
            read(&parts::Part {
                container: "mpegts",
                endpoint: "",
                rotation: 0,
                bytes: &[0; 188]
            })
            .is_err()
        );
    }
}
