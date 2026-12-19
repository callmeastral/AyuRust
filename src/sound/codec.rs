use super::*;
mod opus;
use opus_pure::{
    Application, MAX_PACKET_BYTES, MAX_PACKET_SAMPLES, OggOpusReader, OggOpusWriter, OpusEncoder,
    OpusHead, Trim,
};
use std::io::Cursor;

const RATE: usize = 48_000;
const BLOCK: usize = 960;

/// Fractional source position expressed in output sample units. Carry
/// the remainder across callbacks without long-term floating-point drift.
#[derive(Clone, Copy)]
pub(crate) struct MonoConverter {
    rate: u32,
    target: u32,
    prev: Option<f32>,
    phase: u32,
}
impl MonoConverter {
    pub(crate) fn new(rate: u32) -> Result<Self> {
        Self::between(rate, RATE as u32)
    }
    pub(crate) fn between(rate: u32, target: u32) -> Result<Self> {
        ensure!(
            (8000..=384_000).contains(&rate) && (8000..=384_000).contains(&target),
            "Частота звука не поддерживается"
        );
        Ok(Self {
            rate,
            target,
            prev: None,
            phase: 0,
        })
    }
    pub(crate) fn process(
        &mut self,
        mono: &[f32],
        mut emit: impl FnMut(f32) -> Result<()>,
    ) -> Result<()> {
        for &value in mono {
            let v = if value.is_finite() {
                value.clamp(-1., 1.)
            } else {
                0.
            };
            if self.rate == self.target {
                emit(v)?;
                continue;
            }
            let last = self.prev.replace(v).unwrap_or(v);
            while self.phase < self.target {
                emit(last + (v - last) * (self.phase as f32 / self.target as f32))?;
                self.phase += self.rate;
            }
            self.phase -= self.target;
        }
        Ok(())
    }
}

/// Keep at most one PCM frame and its encoded packet uncommitted. The last
/// Ogg granule depends on the actual sample count, including encoder delay.
pub(super) struct VoiceEncoder {
    encoder: OpusEncoder,
    writer: OggOpusWriter<Vec<u8>>,
    packet: Vec<u8>,
    held: usize,
    pcm: Zeroizing<Vec<f32>>,
    peaks: Vec<f32>,
    samples: usize,
    skip: usize,
    converter: MonoConverter,
}
impl VoiceEncoder {
    pub fn new(rate: u32) -> Result<Self> {
        let converter = MonoConverter::new(rate)?;
        let mut encoder = OpusEncoder::new(RATE as i32, 1, Application::Voip)?;
        encoder.bitrate_bps = 32_000;
        let head = OpusHead::for_encoder(&encoder, RATE as u32);
        let skip = head.pre_skip as usize;
        let writer = OggOpusWriter::new(Vec::new(), head)?;
        Ok(Self {
            encoder,
            writer,
            packet: vec![0; MAX_PACKET_BYTES],
            held: 0,
            pcm: Zeroizing::new(Vec::with_capacity(BLOCK)),
            peaks: Vec::new(),
            samples: 0,
            skip,
            converter,
        })
    }
    pub fn length(&self) -> u32 {
        (self.samples / 48) as u32
    }
    fn frame(&mut self) -> Result<()> {
        if self.held > 0 {
            self.writer.write_packet(&self.packet[..self.held])?;
        }
        let peak = self.pcm.iter().map(|s| s.abs()).fold(0., f32::max);
        self.peaks.push(peak);
        self.held = self.encoder.encode(&self.pcm, BLOCK, &mut self.packet)?;
        self.pcm.clear();
        Ok(())
    }
    fn sample(&mut self, s: f32) -> Result<()> {
        self.pcm.push(s);
        self.samples += 1;
        if self.pcm.len() == BLOCK {
            self.frame()?;
        }
        Ok(())
    }
    pub fn push(&mut self, mono: &[f32]) -> Result<()> {
        let mut converter = self.converter;
        converter.process(mono, |s| self.sample(s))?;
        self.converter = converter;
        Ok(())
    }
    pub fn finish(mut self) -> Result<VoiceNote> {
        let length_ms = self.length();
        ensure!(length_ms >= 300, "Слишком короткая запись");
        let granule = self.samples + self.skip;
        let frames = granule.div_ceil(BLOCK);
        while self.peaks.len() < frames {
            self.pcm.resize(BLOCK, 0.);
            self.frame()?;
        }
        let duration = granule.saturating_sub(self.writer.granule() as usize);
        ensure!(
            (1..=BLOCK).contains(&duration) && self.held > 0,
            "Ошибка длины аудио"
        );
        self.writer
            .write_packet_with_duration(&self.packet[..self.held], duration as u32)?;
        let data = AudioData::new(self.writer.finish()?);
        Ok(VoiceNote {
            data,
            length_ms,
            waveform: waveform(&self.peaks),
        })
    }
}

fn waveform(peaks: &[f32]) -> Vec<u8> {
    let mut bytes = vec![0u8; 63];
    let peak = peaks.iter().copied().fold(0.02, f32::max);
    for i in 0..100 {
        let from = i * peaks.len() / 100;
        let to = ((i + 1) * peaks.len()).div_ceil(100);
        let value = peaks[from..to].iter().copied().fold(0., f32::max);
        let bin = ((value / peak).sqrt() * 31.).round().clamp(0., 31.) as u16;
        let bits = bin << (i * 5 % 8);
        let pos = i * 5 / 8;
        bytes[pos] |= bits as u8;
        if pos + 1 < bytes.len() {
            bytes[pos + 1] |= (bits >> 8) as u8;
        }
    }
    bytes
}

pub fn tone() -> Result<VoiceNote> {
    let mut voice = VoiceEncoder::new(48_000)?;
    for block in 0..85 {
        let freq = [330., 415., 494., 659., 494.][block / 17];
        let data: [f32; BLOCK] = std::array::from_fn(|i| {
            let time = ((block % 17) * BLOCK + i) as f32 / 48_000.;
            (time * freq * std::f32::consts::TAU).sin()
                * 0.095
                * (time * std::f32::consts::PI / 0.34).sin()
        });
        voice.push(&data)?;
    }
    voice.finish()
}

pub(crate) fn decode(
    data: AudioData,
    seek_ms: u32,
    mut sink: impl FnMut(f64, u32, usize, &[f32]) -> Result<bool>,
) -> Result<()> {
    ensure!(data.as_ref().len() <= MAX_AUDIO, "Аудиофайл больше 64 МБ");
    if data.as_ref().starts_with(b"OggS")
        && data.as_ref()[..data.as_ref().len().min(96)]
            .windows(8)
            .any(|w| w == b"OpusHead")
    {
        let mut reader = OggOpusReader::new(Cursor::new(data))?;
        let channels = reader.head().channel_count as usize;
        let mut decoder = opus::Decoder::open(reader.head())?;
        let rendered = decoder.channels(channels);
        let mut trim = Trim::new(reader.head(), 48_000, channels)?;
        let mut out = Zeroizing::new(vec![0.; MAX_PACKET_SAMPLES * channels]);
        // RFC 7845 §4.6 needs >=80 ms of decoded history. Walk the
        // compressed packet headers up to 100 ms before the target, keeping
        // the Ogg trim state synchronized even across the encoder pre-skip.
        let pre_roll = u64::from(seek_ms.saturating_sub(100)) * 48;
        let mut skipped = 0_u64;
        let mut scan = pre_roll != 0;
        for (index, packet) in reader.packets().enumerate() {
            let p = packet?;
            if scan {
                let frames = opus_pure::packet::samples_48k(&p.data)?;
                if skipped + frames as u64 <= pre_roll {
                    let kept = trim.keep_range(&p, frames * channels);
                    skipped += (kept.len() / channels) as u64;
                    // An empty slice only polls for a superseding seek/stop.
                    if index.is_multiple_of(128) && !sink(0., 48000, rendered, &[])? {
                        return Ok(());
                    }
                    continue;
                }
                scan = false;
            }
            let n = decoder.decode(&p.data, &mut out)?;
            let kept = trim.keep_range(&p, n * channels);
            let pcm = decoder.fold(&mut out[kept]);
            if !pcm.is_empty() && !sink(skipped as f64 / 48., 48_000, rendered, pcm)? {
                break;
            }
        }
        return Ok(());
    }
    decode_file(Cursor::new(data), seek_ms, true, &mut sink)
}

pub(crate) fn decode_stream(
    data: crate::stream::Cursor,
    seek_ms: u32,
    mut sink: impl FnMut(f64, u32, usize, &[f32]) -> Result<bool>,
) -> Result<()> {
    decode_file(data, seek_ms, seek_ms <= 8000, &mut sink)
}

fn decode_file<T: symphonia::core::io::MediaSource + Clone + 'static>(
    data: T,
    seek_ms: u32,
    linear: bool,
    sink: &mut impl FnMut(f64, u32, usize, &[f32]) -> Result<bool>,
) -> Result<()> {
    use symphonia::core::{
        formats::{SeekMode, SeekTo, TrackType, probe::Hint},
        io::MediaSourceStream,
        units::{Time, Timestamp},
    };
    let stream = MediaSourceStream::new(Box::new(data.clone()), Default::default());
    let mut format = symphonia::default::get_probe()
        .probe(&Hint::new(), stream, Default::default(), Default::default())
        .context("Неизвестный аудиоформат")?;
    let track = format
        .default_track(TrackType::Audio)
        .context("Звуковая дорожка не найдена")?;
    let params = track
        .codec_params
        .as_ref()
        .and_then(|v| v.audio())
        .context("Формат аудио не поддерживается")?;
    let mut decoder =
        symphonia::default::get_codecs().make_audio_decoder(params, &Default::default())?;
    let id = track.id;
    let mut start_ms = 0.;
    if seek_ms > 500
        && track.start_ts == Timestamp::ZERO
        && let Some(base) = track.time_base
    {
        let target = seek_ms - 200;
        let result = format.seek(
            SeekMode::Accurate,
            SeekTo::Time {
                time: Time::from_millis(i64::from(target)),
                track_id: Some(id),
            },
        );
        let found = result
            .ok()
            .filter(|s| s.track_id == id)
            .and_then(|s| base.calc_time(s.actual_ts))
            .map(|time| time.as_secs_f64() * 1000.)
            .filter(|t| *t >= 0. && *t <= target as f64 + 0.01);
        let Some(position) = found else {
            // A failed seek may have repositioned the source. Reopen the
            // immutable input once and allow the resampler to discard PCM.
            ensure!(linear, "Звуковая дорожка не поддерживает быструю перемотку");
            return decode_file(data, 0, true, sink);
        };
        start_ms = position;
    }
    ensure!(
        linear || start_ms > 0.,
        "Не удалось перемотать звуковую дорожку"
    );
    let mut delivered = false;
    let mut buffer = Zeroizing::new(Vec::<f32>::new());
    while let Some(packet) = format.next_packet()? {
        if packet.track_id != id {
            continue;
        }
        let out = match decoder.decode(&packet) {
            Ok(decoded) => decoded,
            Err(_) if start_ms > 0. && !delivered && linear => {
                return decode_file(data, 0, true, sink);
            }
            Err(e) => return Err(e.into()),
        };
        let n = out.samples_interleaved();
        if n == 0 {
            continue;
        }
        ensure!(n <= 4 * 1024 * 1024, "Слишком большой звуковой блок");
        buffer.resize(n, 0.);
        out.copy_to_slice_interleaved(&mut buffer);
        delivered = true;
        if !sink(
            start_ms,
            out.spec().rate(),
            out.spec().channels().count(),
            &buffer,
        )? {
            break;
        }
    }
    if !delivered && start_ms > 0. {
        ensure!(linear, "Звуковая дорожка не поддерживает быструю перемотку");
        return decode_file(data, 0, true, sink);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn voice_round_trip_keeps_timing_and_encodes_waveform() -> Result<()> {
        std::thread::Builder::new()
            .stack_size(10 * 1024 * 1024)
            .spawn(|| -> Result<()> {
                let voice = tone()?;
                assert!(voice.data.as_ref().starts_with(b"OggS"));
                assert_eq!(voice.waveform.len(), 63);
                assert_ne!(voice.waveform, vec![0u8; 63]);
                let mut samples = 0;
                let mut peak = 0_f32;
                decode(voice.data, 0, |origin, rate, ch, pcm| {
                    assert_eq!(origin, 0.);
                    assert_eq!((rate, ch), (48_000, 1));
                    samples += pcm.len();
                    peak = pcm.iter().copied().map(f32::abs).fold(peak, f32::max);
                    Ok(true)
                })?;
                assert_eq!(samples, voice.length_ms as usize * 48);
                assert!(peak > 0.01 && peak < 1.1);
                Ok(())
            })?
            .join()
            .expect("codec worker")
    }
    #[test]
    fn voice_seek_skips_packet_decoding_but_keeps_preroll_and_exact_duration() -> Result<()> {
        std::thread::Builder::new()
            .stack_size(10 * 1024 * 1024)
            .spawn(|| -> Result<()> {
                let note = tone()?;
                let mut first = None;
                let mut frames = 0;
                decode(note.data.clone(), 1400, |origin, rate, ch, pcm| {
                    if !pcm.is_empty() {
                        assert_eq!((rate, ch), (48000, 1));
                        assert_eq!(*first.get_or_insert(origin), origin);
                        frames += pcm.len();
                    }
                    Ok(true)
                })?;
                let start = first.unwrap();
                assert!((1270.0..=1300.0).contains(&start), "{start}");
                assert_eq!(
                    (start * 48.).round() as usize + frames,
                    note.length_ms as usize * 48
                );
                let mut n = 0;
                decode(note.data, 1450, |_, _, _, _| {
                    n += 1;
                    Ok(false)
                })?;
                assert_eq!(n, 1);
                Ok(())
            })?
            .join()
            .expect("seek worker")
    }
    #[test]
    fn pcm_seek_decodes_only_the_suffix_and_keeps_its_exact_samples() -> Result<()> {
        let rate = 48000_u32;
        let count = rate * 20;
        let mut wav = b"RIFF".to_vec();
        wav.extend_from_slice(&(count * 2 + 36).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16_u32.to_le_bytes());
        for v in [1_u16, 1] {
            wav.extend_from_slice(&v.to_le_bytes());
        }
        for v in [rate, rate * 2] {
            wav.extend_from_slice(&v.to_le_bytes());
        }
        for v in [2_u16, 16] {
            wav.extend_from_slice(&v.to_le_bytes());
        }
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&(count * 2).to_le_bytes());
        for i in 0..count {
            wav.extend_from_slice(&(i as i16).to_le_bytes());
        }
        let data = AudioData::new(wav);
        let mut start = None;
        let mut length = 0;
        decode(data.clone(), 18523, |ms, hz, ch, pcm| {
            assert_eq!((hz, ch), (rate, 1));
            assert_eq!(*start.get_or_insert(ms), ms);
            let at = (ms * 48.).round() as u32 + length;
            assert!((pcm[0] - at as i16 as f32 / 32768.).abs() < 1e-6);
            length += pcm.len() as u32;
            Ok(true)
        })?;
        assert!(start.unwrap() > 17000.);
        assert!((start.unwrap() * 48. + length as f64 - count as f64).abs() < 0.001);
        let mut back = 0;
        decode(data, u32::MAX, |ms, _, _, pcm| {
            assert_eq!(ms, 0.);
            back += pcm.len();
            Ok(true)
        })?;
        assert_eq!(back, count as usize);
        Ok(())
    }
    #[test]
    fn malformed_file_is_rejected() {
        assert!(decode(AudioData::new(vec![4; 120]), 0, |_, _, _, _| Ok(true)).is_err());
    }
}
