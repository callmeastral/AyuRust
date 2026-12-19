//! In-memory demultiplexing of short broadcast parts. Unknown tags and
//! metadata are skipped. No external stream or script is followed.
use super::{
    av::{Aac, Avc},
    media::Tracks,
};
use anyhow::{Context, Result, ensure};

pub(super) fn mp4(data: &[u8]) -> Result<Tracks> {
    use symphonia::core::{
        codecs::{
            audio::well_known::CODEC_ID_AAC,
            video::well_known::extra_data::VIDEO_EXTRA_DATA_ID_AVC_DECODER_CONFIG,
        },
        formats::{TrackType, probe::Hint},
        io::MediaSourceStream,
    };
    let input = MediaSourceStream::new(
        Box::new(std::io::Cursor::new(data.to_vec())),
        Default::default(),
    );
    let mut reader = symphonia::default::get_probe().probe(
        &Hint::new(),
        input,
        Default::default(),
        Default::default(),
    )?;
    let mut video = reader.default_track(TrackType::Video).and_then(|t| {
        let v = t.codec_params.as_ref()?.video()?;
        let config = v
            .extra_data
            .iter()
            .find(|v| v.id == VIDEO_EXTRA_DATA_ID_AVC_DECODER_CONFIG)?;
        Some((t.id, t.time_base?, Avc::config(&config.data).ok()?))
    });
    let audio = reader.default_track(TrackType::Audio).and_then(|t| {
        let a = t.codec_params.as_ref()?.audio()?;
        if a.codec != CODEC_ID_AAC {
            return None;
        }
        Some((
            t.id,
            t.time_base?,
            Aac::config(a.extra_data.as_deref()?).ok()?,
        ))
    });
    ensure!(
        video.is_some() || audio.is_some(),
        "В MP4 нет дорожек H.264 или AAC-LC"
    );
    let mut tracks = Tracks::default();
    for _ in 0..512 {
        let Some(packet) = reader.next_packet()? else {
            return Ok(tracks);
        };
        if let Some((id, base, avc)) = &mut video
            && packet.track_id == *id
        {
            let at = base
                .calc_time(packet.pts)
                .context("Неверное время видео MP4")?;
            avc.submit(&mut tracks, i64::try_from(at.as_millis())?, &packet.data)?;
        }
        if let Some((id, base, aac)) = audio
            && packet.track_id == id
        {
            let at = base
                .calc_time(packet.pts)
                .context("Неверное время звука MP4")?;
            aac.submit(&mut tracks, i64::try_from(at.as_millis())?, &packet.data)?;
        }
    }
    anyhow::bail!("Превышено число пакетов MP4")
}

fn u24(data: &[u8]) -> u32 {
    u32::from_be_bytes([0, data[0], data[1], data[2]])
}

pub(super) fn flv(data: &[u8]) -> Result<Tracks> {
    ensure!(
        data.len() >= 13 && data.starts_with(b"FLV\x01"),
        "Нет заголовка FLV"
    );
    let mut tracks = Tracks::default();
    let mut offset = u32::from_be_bytes(data[5..9].try_into()?) as usize;
    ensure!(
        offset >= 9 && offset <= data.len() - 4,
        "Неверная длина FLV"
    );
    let mut prev = 0;
    let (mut avc, mut aac) = (None, None);
    for _ in 0..512 {
        let n = data
            .get(offset..offset + 4)
            .context("Неполный индекс FLV")?;
        ensure!(
            u32::from_be_bytes(n.try_into()?) as usize == prev,
            "Не совпадает длина пакета FLV"
        );
        offset += 4;
        if offset == data.len() {
            return Ok(tracks);
        }
        let header = data
            .get(offset..offset + 11)
            .context("Оборванный заголовок FLV")?;
        let size = u24(&header[1..]) as usize;
        let time = i64::from(u24(&header[4..]) | (u32::from(header[7]) << 24));
        let tag = data
            .get(offset + 11..offset + 11 + size)
            .context("Оборванный пакет FLV")?;
        prev = 11 + size;
        offset += prev;
        match header[0] {
            9 if tag.len() >= 5 && tag[0] & 15 == 7 => match tag[1] {
                0 => avc = Some(Avc::config(&tag[5..])?),
                1 => {
                    let shift = (u24(&tag[2..]) << 8) as i32 >> 8;
                    avc.as_mut().context("Нет параметров AVC в FLV")?.submit(
                        &mut tracks,
                        time + i64::from(shift),
                        &tag[5..],
                    )?;
                }
                _ => (),
            },
            8 if tag.len() >= 2 && tag[0] >> 4 == 10 => match tag[1] {
                0 => aac = Aac::config(&tag[2..]).ok(),
                1 => {
                    if let Some(config) = aac {
                        config.submit(&mut tracks, time, &tag[2..])?
                    }
                }
                _ => (),
            },
            _ => (),
        }
    }
    anyhow::bail!("Превышено число тегов FLV")
}

pub(super) fn matroska(data: &[u8]) -> Result<Tracks> {
    use crate::video::ebml::{CLUSTER, Fields, SEGMENT, field, number, required, vint};
    let ebml = required(data, 0x1a45dfa3)?;
    ensure!(
        matches!(required(ebml, 0x4282)?, b"matroska" | b"webm"),
        "Неизвестный формат EBML"
    );
    let segment = required(data, SEGMENT)?;
    let info = field(segment, 0x1549a966)?.unwrap_or_default();
    let scale = number(info, 0x2ad7b1, 1_000_000)?;
    ensure!(
        (1..=1_000_000_000).contains(&scale),
        "Неверная шкала времени Matroska"
    );
    let mut entries = Fields(required(segment, 0x1654ae6b)?);
    let (mut video, mut audio) = (None, None);
    while let Some((id, value)) = entries.pop()? {
        if id != 0xae || field(value, 0x6d80)?.is_some() {
            continue;
        }
        let n = number(value, 0xd7, 0)?;
        ensure!(n > 0, "Не задан номер дорожки");
        let info = field(value, 0x63a2)?.unwrap_or_default();
        match required(value, 0x86)? {
            b"V_MPEG4/ISO/AVC" if video.is_none() => video = Some((n, Avc::config(info)?)),
            b"A_AAC" if audio.is_none() => audio = Aac::config(info).ok().map(|c| (n, c)),
            _ => (),
        }
    }
    let mut contents = Fields(segment);
    let mut tracks = Tracks::default();
    let mut blocks = 0;
    while let Some((key, body)) = contents.pop()? {
        if key != CLUSTER {
            continue;
        }
        let base = number(body, 0xe7, 0)?;
        let mut cluster = Fields(body);
        while let Some((key, data)) = cluster.pop()? {
            let mut payload = match key {
                0xa3 => data,
                0xa0 => required(data, 0xa1)?,
                _ => continue,
            };
            blocks += 1;
            ensure!(blocks <= 512, "Превышено число блоков Matroska");
            let (n, _) = vint(&mut payload, false)?;
            ensure!(
                payload.len() >= 4 && payload[2] & 6 == 0,
                "Неподдерживаемый блок Matroska"
            );
            let shift = i16::from_be_bytes(payload[..2].try_into()?);
            let t = i64::try_from(
                (i128::from(base) + i128::from(shift)) * i128::from(scale) / 1_000_000,
            )?;
            let raw = &payload[3..];
            if let Some((id, avc)) = &mut video
                && *id == n
            {
                avc.submit(&mut tracks, t, raw)?;
            }
            if let Some((id, aac)) = audio
                && id == n
            {
                aac.submit(&mut tracks, t, raw)?;
            }
        }
    }
    Ok(tracks)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn short_wrapped_chunks_never_reach_media_decoders() {
        for n in 0..60 {
            let mut truncated = b"FLV\x01\x05\0\0\0\x09".to_vec();
            truncated.resize(n, 255);
            assert!(flv(&truncated).is_err());
            assert!(matroska(&truncated).is_err());
        }
        assert!(mp4(&[0; 28]).is_err());
    }
}
