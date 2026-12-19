//! Media Foundation decoding from incoming bytes or a locally selected MP4.
//! SourceReader and all of its COM objects stay on the video worker.
use super::*;
use windows::Win32::{
    Media::MediaFoundation::*,
    System::Com::{
        COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize, StructuredStorage::PROPVARIANT,
    },
    UI::Shell::SHCreateMemStream,
};
use windows::core::{GUID, Interface};

pub(in crate::video) mod camera;
mod input;
pub(in crate::video) mod realtime;
pub(in crate::video) mod writer;

const VIDEO: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;

struct Runtime;
impl Runtime {
    fn start() -> Result<Self> {
        // SAFETY: this worker owns the MTA initialization and uses no COM
        // reference after Runtime drops. A failed startup is balanced here.
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
            if let Err(error) = MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET) {
                CoUninitialize();
                return Err(error.into());
            }
        }
        Ok(Self)
    }
}
impl Drop for Runtime {
    fn drop(&mut self) {
        // SAFETY: paired with successful initialization on this thread.
        unsafe {
            let _ = MFShutdown();
            CoUninitialize();
        }
    }
}
#[derive(Clone, Copy)]
struct Size {
    w: usize,
    h: usize,
    stride: i32,
}
fn format(reader: &IMFSourceReader) -> Result<Size> {
    // SAFETY: the stream has already negotiated RGB32. Attribute values are
    // read into owned scalars; validate dimensions before allocating anything.
    unsafe {
        let ty = reader.GetCurrentMediaType(VIDEO)?;
        ensure!(
            ty.GetGUID(&MF_MT_SUBTYPE)? == MFVideoFormat_RGB32,
            "Видеоформат изменился"
        );
        let packed = ty.GetUINT64(&MF_MT_FRAME_SIZE)?;
        let w = (packed >> 32) as usize;
        let h = packed as u32 as usize;
        ensure!(
            w > 0 && h > 0 && w <= 8192 && h <= 8192 && w * h <= 16_777_216,
            "Слишком большое видео"
        );
        let stride = ty
            .GetUINT32(&MF_MT_DEFAULT_STRIDE)
            .map(|v| v as i32)
            .unwrap_or(-(w as i32 * 4));
        Ok(Size { w, h, stride })
    }
}

struct RawLock<'a>(&'a IMFMediaBuffer);
impl Drop for RawLock<'_> {
    fn drop(&mut self) {
        unsafe {
            let _ = self.0.Unlock();
        }
    }
}
struct TwoDLock<'a>(&'a IMF2DBuffer2);
impl Drop for TwoDLock<'_> {
    fn drop(&mut self) {
        unsafe {
            let _ = self.0.Unlock2D();
        }
    }
}

fn unpack(sample: &IMFSample, size: &Size) -> Result<ColorImage> {
    scaled(sample, size, 1920)
}
fn scaled(sample: &IMFSample, size: &Size, edge: usize) -> Result<ColorImage> {
    // SAFETY: on each path a matching guard unlocks even if validation fails.
    // The address, stride and total size come from the same locked buffer.
    unsafe {
        let buf = sample.ConvertToContiguousBuffer()?;
        let mut start = std::ptr::null_mut();
        let mut length = 0;
        if let Ok(view) = buf.cast::<IMF2DBuffer2>() {
            let mut row = std::ptr::null_mut();
            let mut pitch = 0;
            view.Lock2DSize(
                MF2DBuffer_LockFlags_Read,
                &mut row,
                &mut pitch,
                &mut start,
                &mut length,
            )?;
            let _guard = TwoDLock(&view);
            let origin = (row as usize)
                .checked_sub(start as usize)
                .context("Ошибка смещения видеокадра")?;
            read_pixels(start, length as usize, origin, pitch, size, edge)
        } else {
            buf.Lock(&mut start, None, Some(&mut length))?;
            let _guard = RawLock(&buf);
            let origin = if size.stride < 0 {
                size.stride.unsigned_abs() as usize * (size.h - 1)
            } else {
                0
            };
            read_pixels(start, length as usize, origin, size.stride, size, edge)
        }
    }
}

/// The caller holds the corresponding MF lock until this function returns.
unsafe fn read_pixels(
    ptr: *const u8,
    len: usize,
    origin: usize,
    stride: i32,
    size: &Size,
    edge: usize,
) -> Result<ColorImage> {
    ensure!(
        !ptr.is_null() && origin < len && stride.unsigned_abs() as usize >= size.w * 4,
        "Неверный размер буфера видео"
    );
    let scale = (size.w.max(size.h) as f64 / edge as f64).max(1.);
    let w = ((size.w as f64 / scale).round() as usize).max(1);
    let h = ((size.h as f64 / scale).round() as usize).max(1);
    let mut pixels = Vec::with_capacity(w * h);
    for y in 0..h {
        let line = y * size.h / h;
        let off = origin as i64 + stride as i64 * line as i64;
        ensure!(
            off >= 0 && off as usize + 4 * size.w <= len,
            "Видеокадр обрезан"
        );
        // SAFETY: only the pixel region of this row is read. The range was
        // just checked against the lock length. No pointer survives unlock.
        let row = unsafe { std::slice::from_raw_parts(ptr.add(off as usize), size.w * 4) };
        if w == size.w {
            pixels.extend(
                row.as_chunks::<4>()
                    .0
                    .iter()
                    .map(|v| Color32::from_rgb(v[2], v[1], v[0])),
            );
        } else {
            for x in 0..w {
                let k = (x * size.w / w) * 4;
                pixels.push(Color32::from_rgb(row[k + 2], row[k + 1], row[k]));
            }
        }
    }
    Ok(ColorImage::new([w, h], pixels))
}

#[derive(Clone, Copy, PartialEq)]
enum Purpose {
    Movie,
    Poster,
    Inline,
}
pub(super) fn decode(
    data: &AudioData,
    offset: u32,
    send: &mut impl FnMut(Packet) -> Result<bool>,
) -> Result<()> {
    decode_for(data, offset, Purpose::Movie, send)
}
pub(super) fn inline(
    data: &AudioData,
    send: &mut impl FnMut(Packet) -> Result<bool>,
) -> Result<()> {
    decode_for(data, 0, Purpose::Inline, send)
}
fn decode_for(
    data: &AudioData,
    offset: u32,
    purpose: Purpose,
    send: &mut impl FnMut(Packet) -> Result<bool>,
) -> Result<()> {
    let _runtime = Runtime::start()?;
    // SAFETY: the input is bounded to a fraction of the u32 limit. COM
    // pointers are managed by windows-rs. No file name or external URL is
    // supplied to the reader and Media Foundation sockets are disabled.
    unsafe {
        let stream =
            SHCreateMemStream(Some(data.as_ref())).context("Не удалось открыть видео в памяти")?;
        let bytes = MFCreateMFByteStreamOnStream(&stream)?;
        let reader = source(&bytes)?;
        read_video(&reader, offset, purpose, send)
    }
}

pub(super) fn streaming(
    cursor: crate::stream::Cursor,
    offset: u32,
    send: &mut impl FnMut(Packet) -> Result<bool>,
) -> Result<()> {
    let _runtime = Runtime::start()?;
    let stream = input::open(cursor.prepare()?);
    // SAFETY: this thread owns the Media Foundation runtime, COM stream
    // and reader. All remain alive while the source reader needs them.
    let bytes = unsafe { MFCreateMFByteStreamOnStream(&stream)? };
    let reader = source(&bytes)?;
    read_video(&reader, offset, Purpose::Movie, send)
}
fn source(bytes: &IMFByteStream) -> Result<IMFSourceReader> {
    // SAFETY: the calling worker owns the runtime and the input byte stream.
    unsafe {
        let mut attrs = None;
        MFCreateAttributes(&mut attrs, 3)?;
        let attrs = attrs.context("Нет настроек декодера")?;
        attrs.SetUINT32(&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, 1)?;
        attrs.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1)?;
        MFCreateSourceReaderFromByteStream(bytes, &attrs)
            .context("Windows не удалось распознать файл")
    }
}

fn duration_ms(reader: &IMFSourceReader) -> u32 {
    // SAFETY: only copied primitive attributes escape this scope.
    unsafe {
        reader
            .GetPresentationAttribute(MF_SOURCE_READER_MEDIASOURCE.0 as u32, &MF_PD_DURATION)
            .ok()
            .and_then(|v| u64::try_from(&v).ok())
            .map_or(0, |v| (v / 10_000).min(u32::MAX as u64) as u32)
    }
}

pub(super) fn local_movie(
    path: &std::path::Path,
    streamable: bool,
) -> Result<(mp4::Details, Option<ColorImage>)> {
    let _runtime = Runtime::start()?;
    let path = windows::core::HSTRING::from(path.as_os_str());
    // SAFETY: the caller opened and validated a local MP4, holding it open
    // without write sharing. No URL resolver or network scheme is used.
    unsafe {
        let stream = MFCreateFile(
            MF_ACCESSMODE_READ,
            MF_OPENMODE_FAIL_IF_NOT_EXIST,
            MF_FILEFLAGS_NONE,
            &path,
        )?;
        let reader = source(&stream)?;
        let native = reader.GetNativeMediaType(VIDEO, 0)?;
        let subtype = native.GetGUID(&MF_MT_SUBTYPE)?;
        let codec = if subtype == MFVideoFormat_H264 {
            "h264"
        } else if subtype == MFVideoFormat_HEVC {
            "h265"
        } else if subtype == MFVideoFormat_AV1 {
            "av1"
        } else {
            bail!("Видеокодек не поддерживается")
        };
        let packed = native.GetUINT64(&MF_MT_FRAME_SIZE)?;
        let (w, h) = ((packed >> 32) as u32, packed as u32);
        let rotation = native.GetUINT32(&MF_MT_VIDEO_ROTATION).unwrap_or(0);
        let turned = matches!(rotation, 90 | 270);
        let size = if turned { [h, w] } else { [w, h] };
        let audio = reader
            .GetNativeMediaType(MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32, 0)
            .is_ok();
        let duration_ms = duration_ms(&reader);
        ensure!(
            w > 0 && h > 0 && w <= 8192 && h <= 8192 && duration_ms > 0,
            "Некорректная длительность или размеры видео"
        );
        let info = mp4::Details {
            size,
            duration_ms,
            codec,
            audio,
            streamable,
        };
        let mut poster = None;
        // Some systems can demux HEVC but have no decoder installed. This
        // need not prevent uploading a video with valid native metadata.
        if u64::from(w) * u64::from(h) <= 16_777_216 {
            let _ = read_video(&reader, 0, Purpose::Poster, &mut |packet| {
                if let Packet::Frame { image, .. } = packet {
                    let rotation = if turned && w != h && image.width() == h as usize {
                        0
                    } else {
                        rotation
                    };
                    poster = Some(mp4::reduced(&image, rotation));
                    return Ok(false);
                }
                Ok(true)
            });
        }
        Ok((info, poster))
    }
}
fn read_video(
    reader: &IMFSourceReader,
    offset: u32,
    purpose: Purpose,
    send: &mut impl FnMut(Packet) -> Result<bool>,
) -> Result<()> {
    // SAFETY: the COM objects stay on one initialized worker thread. Returned
    // samples are converted to owned pixels while the buffer lock is held.
    unsafe {
        let audio = reader
            .GetNativeMediaType(MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32, 0)
            .is_ok();
        reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)?;
        reader.SetStreamSelection(VIDEO, true)?;
        let ty = MFCreateMediaType()?;
        ty.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        ty.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
        reader
            .SetCurrentMediaType(VIDEO, None, &ty)
            .context("Windows не поддерживает этот видеокодек")?;
        let mut size = format(reader)?;
        let duration = duration_ms(reader);
        let inline = purpose == Purpose::Inline;
        if inline {
            ensure!(duration <= AUTO_MS + 250, "Слишком длинный ролик для ленты");
        }
        let mut due = 0;
        let mut seen = 0;
        if !send(Packet::Info {
            duration,
            audio: audio && !inline,
        })? {
            return Ok(());
        }
        if offset > 0 {
            let time = PROPVARIANT::from(i64::from(offset) * 10_000);
            reader
                .SetCurrentPosition(&GUID::zeroed(), &time)
                .context("Не удалось перемотать видео")?;
        }
        let mut next = 0;
        let mut count = 0;
        let mut empty = 0;
        loop {
            empty += 1;
            ensure!(
                empty <= if purpose == Purpose::Poster { 16 } else { 1024 },
                "Видеокадр недоступен"
            );
            let mut sample = None;
            let mut flags = 0;
            let mut ts = 0;
            reader.ReadSample(
                VIDEO,
                0,
                None,
                Some(&mut flags),
                Some(&mut ts),
                Some(&mut sample),
            )?;
            ensure!(
                flags & MF_SOURCE_READERF_ERROR.0 as u32 == 0,
                "Windows вернула ошибку видеопотока"
            );
            if flags & MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0 as u32 != 0 {
                size = format(reader)?;
            }
            if let Some(s) = sample {
                empty = 0;
                let timestamp = (ts.max(0) / 10_000).min(u32::MAX as i64) as u32;
                let delta =
                    (s.GetSampleDuration().unwrap_or(333_333) / 10_000).clamp(1, 60_000) as u32;
                next = timestamp.saturating_add(delta);
                if inline {
                    seen += 1;
                    ensure!(
                        size.w.max(size.h) <= 1920
                            && size.w * size.h <= 2_304_000
                            && next <= AUTO_MS + 250
                            && seen <= 3700,
                        "Нужен полноразмерный плеер"
                    );
                }
                if next > offset && (!inline || timestamp >= due) {
                    due = timestamp.saturating_add(30);
                    let frame = if inline {
                        scaled(&s, &size, AUTO_EDGE)?
                    } else {
                        unpack(&s, &size)?
                    };
                    count += 1;
                    if !send(Packet::Frame {
                        timestamp,
                        image: frame,
                    })? {
                        return Ok(());
                    }
                }
            }
            if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                break;
            }
        }
        ensure!(count > 0, "Нет доступных кадров");
        send(Packet::End {
            duration: duration.max(next),
        })?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::core::HSTRING;

    struct TestFile(std::path::PathBuf);
    impl Drop for TestFile {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }
    /// Produce a deterministic, muted ten-frame NV12 test chart entirely
    /// on this computer. The upper band is brighter and a vertical bar moves.
    fn movie() -> Result<AudioData> {
        const W: usize = 160;
        const H: usize = 96;
        let _runtime = Runtime::start()?;
        let file = TestFile(std::env::temp_dir().join(format!(
            "ayurust-mf-{}-{}.mp4",
            std::process::id(),
            rand::random::<u64>()
        )));
        let url = HSTRING::from(file.0.as_os_str());
        // SAFETY: all parameters have static GUIDs and are released on this
        // MTA thread. Each buffer is allocated to exactly the supplied length.
        unsafe {
            let sink = MFCreateSinkWriterFromURL(&url, None, None)?;
            let media_type = |format: &GUID| -> Result<IMFMediaType> {
                let t = MFCreateMediaType()?;
                t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
                t.SetGUID(&MF_MT_SUBTYPE, format)?;
                t.SetUINT64(&MF_MT_FRAME_SIZE, ((W as u64) << 32) | H as u64)?;
                t.SetUINT64(&MF_MT_FRAME_RATE, (10u64 << 32) | 1)?;
                t.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, (1u64 << 32) | 1)?;
                t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
                Ok(t)
            };
            let compressed = media_type(&MFVideoFormat_H264)?;
            compressed.SetUINT32(&MF_MT_AVG_BITRATE, 400_000)?;
            let index = sink.AddStream(&compressed)?;
            let raw = media_type(&MFVideoFormat_NV12)?;
            raw.SetUINT32(&MF_MT_DEFAULT_STRIDE, W as u32)?;
            sink.SetInputMediaType(index, &raw, None)?;
            sink.BeginWriting()?;
            for t in 0..10usize {
                let mut data = vec![128u8; W * H * 3 / 2];
                for y in 0..H {
                    for x in 0..W {
                        data[y * W + x] = if (x / 16) == t {
                            126
                        } else if y < H / 2 {
                            218
                        } else {
                            30
                        };
                    }
                }
                let b = MFCreateMemoryBuffer(data.len() as u32)?;
                let mut ptr = std::ptr::null_mut();
                b.Lock(&mut ptr, None, None)?;
                let guard = RawLock(&b);
                ensure!(!ptr.is_null(), "Empty output buffer");
                std::ptr::copy_nonoverlapping(data.as_ptr(), ptr, data.len());
                drop(guard);
                b.SetCurrentLength(data.len() as u32)?;
                let sample = MFCreateSample()?;
                sample.AddBuffer(&b)?;
                sample.SetSampleTime(t as i64 * 1_000_000)?;
                sample.SetSampleDuration(1_000_000)?;
                sink.WriteSample(index, &sample)?;
            }
            sink.Finalize()?;
            drop(sink);
        }
        Ok(AudioData::new(std::fs::read(&file.0)?))
    }

    #[test]
    fn local_mp4_upload_reads_real_metadata_and_preview_without_moving_upload_cursor() -> Result<()>
    {
        use std::io::{Read, Seek};
        let bytes = movie()?;
        let file = TestFile(std::env::temp_dir().join(format!(
            "ayurust локальное видео-{}.mp4",
            rand::random::<u64>()
        )));
        std::fs::write(&file.0, bytes.as_ref())?;
        let mut input = mp4::open(&file.0)?;
        assert_eq!(input.length, bytes.as_ref().len() as u64);
        assert_eq!(input.file.stream_position()?, 0);
        let mut first = [0u8; 16];
        input.file.read_exact(&mut first)?;
        assert_eq!(&first, &bytes.as_ref()[..16]);
        assert_eq!(input.details.codec, "h264");
        assert_eq!(input.details.size, [160, 96]);
        assert!(!input.details.audio);
        assert!((950..=1050).contains(&input.details.duration_ms));
        let poster = input.poster.unwrap();
        assert_eq!((poster.width(), poster.height()), (160, 96));
        assert!(poster[(150, 8)].r().saturating_sub(poster[(150, 87)].r()) > 100);
        assert!(
            std::fs::OpenOptions::new()
                .write(true)
                .open(&file.0)
                .is_err()
        );
        drop(input.file);
        std::fs::write(&file.0, b"not an mp4")?;
        assert!(mp4::open(&file.0).is_err());
        Ok(())
    }

    #[test]
    fn streaming_sparse_playback_seeks_without_reading_the_whole_file() -> Result<()> {
        let stream = crate::telegram::stream_sample::play()?;
        let mut targets = vec![];
        for t in [0, 2200, 600] {
            println!("target {t} at {} bytes", stream.stats().received);
            stream.restart();
            streaming(stream.cursor(), t, &mut |packet| match packet {
                Packet::Frame { timestamp, .. } => {
                    targets.push(timestamp);
                    Ok(false)
                }
                Packet::Error(e) => bail!("{e}"),
                _ => Ok(true),
            })?;
        }
        let stats = stream.stats();
        println!(
            "targets={targets:?} received={} length={} in_cache={}",
            stats.received, stats.total, stats.bytes
        );
        assert_eq!(targets.len(), 3);
        assert!(targets[0] < 80 && targets[1].abs_diff(2200) < 80 && targets[2].abs_diff(600) < 80);
        assert!(stats.received < stats.total / 16);
        let mut ms = 0.;
        crate::sound::codec::decode_stream(stream.cursor(), 0, |_, rate, ch, data| {
            ms += 1000. * (data.len() / ch) as f64 / rate as f64;
            Ok(true)
        })?;
        assert!((2900.0..=3210.0).contains(&ms), "{ms} ms");
        assert_eq!(stream.stats().received, stats.received);
        assert!(stats.bytes <= 16 * 1024 * 1024);
        Ok(())
    }

    #[test]
    fn streaming_reader_real_mp4_and_seek_keep_frame_times() -> Result<()> {
        let bytes = movie()?;
        let (session, _feeder) = crate::stream::fixture(bytes.as_ref());
        let mut times = Vec::new();
        streaming(session.cursor(), 0, &mut |packet| {
            if let Packet::Frame { timestamp, image } = packet {
                assert_eq!([image.width(), image.height()], [160, 96]);
                times.push(timestamp);
            }
            Ok(true)
        })?;
        assert_eq!(times.len(), 10);
        session.restart();
        let mut first = None;
        streaming(session.cursor(), 550, &mut |packet| {
            if let Packet::Frame { timestamp, .. } = packet {
                first = Some(timestamp)
            }
            Ok(first.is_none())
        })?;
        assert!(matches!(first, Some(490..=610)));
        Ok(())
    }

    #[test]
    fn windows_h264_orientation_timestamps_seek_and_cancellation() -> Result<()> {
        let bytes = movie()?;
        let mut times = Vec::new();
        let mut duration = 0;
        decode(&bytes, 0, &mut |p| {
            match p {
                Packet::Info { audio, .. } => assert!(!audio),
                Packet::Frame { timestamp, image } => {
                    assert_eq!([image.width(), image.height()], [160, 96]);
                    assert!(
                        image[(150, 8)].r().saturating_sub(image[(150, 87)].r()) > 100
                            || times.len() == 9
                    );
                    times.push(timestamp);
                }
                Packet::End { duration: d } => duration = d,
                Packet::Error(e) => bail!("{e}"),
            }
            Ok(true)
        })?;
        assert_eq!(times.len(), 10);
        assert!(times.windows(2).all(|pair| pair[1] > pair[0]));
        assert!((950..=1050).contains(&duration));
        times.clear();
        decode(&bytes, 550, &mut |p| {
            if let Packet::Frame { timestamp, .. } = p {
                times.push(timestamp);
            }
            Ok(times.is_empty())
        })?;
        assert_eq!(times.len(), 1);
        assert!((490..=610).contains(&times[0]));
        Ok(())
    }
}

#[cfg(test)]
#[test]
fn streaming_dense_replay_supports_late_video_and_audio_positions_without_full_download()
-> Result<()> {
    use crate::telegram::stream_sample::long;
    let video = long::play()?;
    for target in [398_000, 0, 890_000, 122_222, 799_000] {
        video.restart();
        let before = video.stats().received;
        let mut first = None;
        let mut audio = false;
        let mut duration = 0;
        streaming(video.cursor(), target, &mut |packet| {
            match packet {
                Packet::Info {
                    duration: d,
                    audio: on,
                } => {
                    audio = on;
                    duration = d;
                }
                Packet::Frame { timestamp, .. } => first = Some(timestamp),
                Packet::Error(msg) => bail!("{msg}"),
                _ => {}
            }
            Ok(first.is_none())
        })?;
        assert!(duration.abs_diff(long::MILLIS) < 100, "{duration}");
        assert!(audio);
        assert!(first.unwrap().abs_diff(target) < 70);
        let mut origin = None;
        let mut ms = 0.;
        crate::sound::codec::decode_stream(video.cursor(), target, |at, rate, ch, pcm| {
            origin.get_or_insert(at);
            ms += 1000. * (pcm.len() / ch) as f64 / rate as f64;
            Ok(ms < 400.)
        })?;
        assert!((origin.unwrap() + ms - target as f64).abs() < 520.);
        let stats = video.stats();
        println!(
            "dense target={target} video={first:?} sound={origin:?} received={} cache={} total={}",
            stats.received - before,
            stats.bytes,
            stats.total
        );
        assert!(stats.received - before < 10 * 1024 * 1024);
        assert!(stats.bytes <= 16 * 1024 * 1024);
    }
    assert!(video.stats().received < video.stats().total / 3);
    Ok(())
}
