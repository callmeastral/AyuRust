//! Windows encoder used only by the dedicated recording worker.
//! No path is passed to Media Foundation. Both tracks go to an in-memory MP4.
mod index;
use super::*;
use crate::video::round::{self, FPS, Note, SAMPLES, SIDE};
use windows::Win32::System::Com::{IStream, STREAM_SEEK_END, STREAM_SEEK_SET};
use zeroize::Zeroizing;

pub(in crate::video) struct Writer {
    writer: IMFSinkWriter,
    memory: IStream,
    video: u32,
    audio: Option<u32>,
    frames: usize,
    nv12: Zeroizing<Vec<u8>>,
    pcm: Zeroizing<Vec<u8>>,
    poster: Option<ColorImage>,
    // COM resources must be released before the runtime on this thread.
    _runtime: Runtime,
}
pub(super) fn video_type(format: &GUID) -> Result<IMFMediaType> {
    // SAFETY: all attributes are copied, and all frames have the stated
    // width, height and planar packing.
    unsafe {
        let t = MFCreateMediaType()?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        t.SetGUID(&MF_MT_SUBTYPE, format)?;
        t.SetUINT64(&MF_MT_FRAME_SIZE, ((SIDE as u64) << 32) | SIDE as u64)?;
        t.SetUINT64(&MF_MT_FRAME_RATE, ((FPS as u64) << 32) | 1)?;
        t.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, (1u64 << 32) | 1)?;
        t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
        Ok(t)
    }
}
fn audio_type(compressed: bool) -> Result<IMFMediaType> {
    // SAFETY: PCM is mono, signed little-endian 16-bit, 48 kHz. The
    // encoder's AAC output uses raw payloads in an MP4 container.
    unsafe {
        let t = MFCreateMediaType()?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
        t.SetGUID(
            &MF_MT_SUBTYPE,
            if compressed {
                &MFAudioFormat_AAC
            } else {
                &MFAudioFormat_PCM
            },
        )?;
        t.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, 48_000)?;
        t.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 1)?;
        t.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
        if compressed {
            t.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, 12_000)?;
            t.SetUINT32(&MF_MT_AAC_PAYLOAD_TYPE, 0)?;
        } else {
            t.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, 96_000)?;
            t.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, 2)?;
        }
        Ok(t)
    }
}
pub(super) fn sample(bytes: &[u8], index: usize) -> Result<IMFSample> {
    let n = u32::try_from(bytes.len())?;
    let ticks = |i: usize| (i as i64 * 10_000_000) / FPS as i64;
    // SAFETY: the buffer is sized for the complete slice. Lock is released
    // before SetCurrentLength and before the writer takes its reference.
    unsafe {
        let data = MFCreateMemoryBuffer(n)?;
        let mut p = std::ptr::null_mut();
        let mut capacity = 0;
        data.Lock(&mut p, Some(&mut capacity), None)?;
        let guard = RawLock(&data);
        ensure!(
            !p.is_null() && capacity >= n,
            "Не удалось выделить буфер записи"
        );
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), p, bytes.len());
        drop(guard);
        data.SetCurrentLength(n)?;
        let s = MFCreateSample()?;
        s.AddBuffer(&data)?;
        s.SetSampleTime(ticks(index))?;
        s.SetSampleDuration(ticks(index + 1) - ticks(index))?;
        Ok(s)
    }
}
impl Writer {
    pub(in crate::video) fn start(sound: bool) -> Result<Self> {
        let runtime = Runtime::start()?;
        // SAFETY: the writer, byte stream and backing IStream all belong
        // to this apartment. No file or network location is supplied.
        unsafe {
            let memory = SHCreateMemStream(None).context("Нет памяти для видеозаписи")?;
            let bytes = MFCreateMFByteStreamOnStream(&memory)?;
            let mut opts = None;
            MFCreateAttributes(&mut opts, 4)?;
            let opts = opts.context("Нет параметров MP4")?;
            opts.SetGUID(&MF_TRANSCODE_CONTAINERTYPE, &MFTranscodeContainerType_MPEG4)?;
            opts.SetUINT32(&MF_SINK_WRITER_DISABLE_THROTTLING, 1)?;
            opts.SetUINT32(&MF_MPEG4SINK_MOOV_BEFORE_MDAT, 0)?;
            let writer = MFCreateSinkWriterFromURL(windows::core::PCWSTR::null(), &bytes, &opts)
                .context("Не удалось создать MP4 в памяти")?;
            let compressed = video_type(&MFVideoFormat_H264)?;
            compressed.SetUINT32(&MF_MT_AVG_BITRATE, 1_200_000)?;
            compressed.SetUINT32(&MF_MT_MPEG2_PROFILE, 66)?;
            let video = writer.AddStream(&compressed)?;
            let audio = if sound {
                Some(writer.AddStream(&audio_type(true)?)?)
            } else {
                None
            };
            let raw = video_type(&MFVideoFormat_NV12)?;
            raw.SetUINT32(&MF_MT_DEFAULT_STRIDE, SIDE as u32)?;
            writer
                .SetInputMediaType(video, &raw, None)
                .context("В Windows недоступна запись H.264")?;
            if let Some(track) = audio {
                writer
                    .SetInputMediaType(track, &audio_type(false)?, None)
                    .context("В Windows недоступна запись AAC")?;
            }
            writer
                .BeginWriting()
                .context("Не удалось начать запись в память")?;
            Ok(Self {
                writer,
                memory,
                video,
                audio,
                frames: 0,
                poster: None,
                nv12: Zeroizing::new(vec![]),
                pcm: Zeroizing::new(Vec::with_capacity(SAMPLES * 2)),
                _runtime: runtime,
            })
        }
    }
    pub(in crate::video) fn push(
        &mut self,
        frame: &ColorImage,
        mirror: bool,
        pcm: &[i16],
    ) -> Result<()> {
        let square = round::circle(frame, mirror)?;
        self.push_square(&square, pcm)
    }
    pub(in crate::video) fn push_square(&mut self, square: &ColorImage, pcm: &[i16]) -> Result<()> {
        ensure!(self.frames < round::FRAMES, "Достигнут предел видеозаписи");
        ensure!(
            pcm.len() == if self.audio.is_some() { SAMPLES } else { 0 },
            "Неверный размер звукового пакета"
        );
        if self.poster.is_none() {
            self.poster = Some(mp4::reduced(square, 0));
        }
        round::nv12(square, &mut self.nv12)?;
        // SAFETY: samples contain independent owned buffers. Their timestamps
        // are shared between streams, with absolute rounding on each frame.
        unsafe {
            self.writer
                .WriteSample(self.video, &sample(&self.nv12, self.frames)?)?;
            if let Some(index) = self.audio {
                self.pcm.clear();
                for s in pcm {
                    self.pcm.extend_from_slice(&s.to_le_bytes());
                }
                self.writer
                    .WriteSample(index, &sample(&self.pcm, self.frames)?)?;
            }
        }
        self.frames += 1;
        Ok(())
    }
    pub(in crate::video) fn finish(self) -> Result<Note> {
        ensure!(
            self.frames >= round::MIN_FRAMES,
            "Запишите хотя бы полсекунды"
        );
        // SAFETY: Finalize completes all writes before the IStream is read.
        // Read is bounded by the verified length of the destination vector.
        let mut data = unsafe {
            self.writer
                .Finalize()
                .context("Не удалось завершить видеозапись")?;
            drop(self.writer);
            let mut len = 0;
            self.memory.Seek(0, STREAM_SEEK_END, Some(&mut len))?;
            ensure!(
                len > 0 && len <= round::MAX_BYTES as u64,
                "Некорректный размер видеосообщения"
            );
            self.memory.Seek(0, STREAM_SEEK_SET, None)?;
            let mut buf = vec![0; len as usize];
            let mut n = 0;
            self.memory
                .Read(buf.as_mut_ptr().cast(), len as u32, Some(&mut n))
                .ok()?;
            ensure!(u64::from(n) == len, "Не удалось прочитать запись");
            buf
        };
        let _ = index::front(&mut data, self.audio.is_some());
        let streaming = mp4::layout(&mut Cursor::new(&data), data.len() as u64)?;
        let note = Note {
            data: AudioData::new(data),
            cover: self.poster.context("Нет обложки")?.into(),
            sound: self.audio.is_some(),
            duration: (self.frames * 1000 / FPS) as u32,
            streaming,
        };
        ensure!(note.valid(), "Некорректное видеосообщение");
        Ok(note)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn synth(sound: bool, len: usize) -> Result<Note> {
        let mut w = Writer::start(sound)?;
        for f in 0..len {
            let src = ColorImage::new(
                [96, 64],
                vec![Color32::from_rgb(210, (f * 5) as u8, 45); 96 * 64],
            );
            let pcm = if sound {
                (0..SAMPLES)
                    .map(|i| {
                        ((std::f32::consts::TAU * 220. * (f * SAMPLES + i) as f32 / 48000.).sin()
                            * 7600.) as i16
                    })
                    .collect()
            } else {
                vec![]
            };
            w.push(&src, false, &pcm)?;
        }
        w.finish()
    }
    #[test]
    fn streaming_reader_aac_and_h264_advance_independently_over_one_buffer() -> Result<()> {
        let note = synth(true, 45)?;
        let (session, _provider) = crate::stream::fixture(note.data.as_ref());
        let audio = session.cursor();
        let handle = std::thread::spawn(move || -> Result<usize> {
            let mut samples = 0;
            crate::sound::codec::decode_stream(audio, 0, |_, rate, ch, data| {
                assert_eq!(rate, 48000);
                samples += data.len() / ch;
                Ok(true)
            })?;
            Ok(samples)
        });
        let mut frames = 0;
        let mut duration = 0;
        super::super::streaming(session.cursor(), 0, &mut |p| {
            match p {
                Packet::Info { audio, .. } => assert!(audio),
                Packet::Frame { .. } => frames += 1,
                Packet::End { duration: d } => duration = d,
                Packet::Error(msg) => bail!("{msg}"),
            }
            Ok(true)
        })?;
        let elapsed = handle.join().unwrap()? as f64 / 48.;
        assert_eq!(frames, 45);
        assert!(
            (elapsed - duration as f64).abs() < 90.,
            "{elapsed} vs {duration}"
        );
        assert_eq!(session.stats().received, note.data.as_ref().len() as u64);
        Ok(())
    }
    #[test]
    fn native_h264_aac_in_memory_timing_poster_and_audio_samples() -> Result<()> {
        let note = synth(true, 24)?;
        assert!(note.valid() && note.sound && note.streaming);
        assert_eq!(note.duration, 800);
        assert_eq!(note.cover[(0, 0)], Color32::BLACK);
        let mut frames = 0;
        let mut duration = 0;
        decode(&note.data, 0, &mut |packet| {
            match packet {
                Packet::Info {
                    audio,
                    duration: len,
                } => {
                    assert!(audio);
                    duration = len;
                }
                Packet::Frame { image, timestamp } => {
                    assert_eq!((image.width(), image.height()), (SIDE, SIDE));
                    assert!(image[(4, 4)].r() < 12);
                    assert!(image[(256, 256)].r() > 160);
                    assert!(timestamp.abs_diff(frames * 1000 / FPS as u32) < 3);
                    frames += 1;
                }
                _ => (),
            }
            Ok(true)
        })?;
        assert_eq!(frames, 24);
        assert!((770..=900).contains(&duration), "{duration}");
        let mut first = None;
        decode(&note.data, 501, &mut |p| {
            if let Packet::Frame { timestamp, .. } = p {
                first = Some(timestamp);
                return Ok(false);
            }
            Ok(true)
        })?;
        assert!(first.is_some_and(|t| (466..=535).contains(&t)));
        let mut samples = 0;
        let mut peak = 0f32;
        crate::sound::codec::decode(note.data, 0, |_, hz, n, data| {
            assert_eq!(hz, 48000);
            samples += data.len() / n;
            peak = data.iter().fold(peak, |p, v| p.max(v.abs()));
            Ok(true)
        })?;
        assert!((35000..=44000).contains(&samples), "{samples}");
        assert!((0.08..0.48).contains(&peak), "{peak}");
        Ok(())
    }
    #[test]
    fn silent_recording_has_no_audio_track_and_short_takes_are_discarded() -> Result<()> {
        let note = synth(false, 15)?;
        assert!(note.valid() && !note.sound && note.streaming);
        decode(&note.data, 0, &mut |p| {
            assert!(matches!(p, Packet::Info { audio: false, .. }));
            Ok(false)
        })?;
        assert!(synth(false, 1).is_err());
        Ok(())
    }
}
