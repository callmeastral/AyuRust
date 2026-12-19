//! One asynchronous read at a time. The callback holds no camera, reader,
//! UI object or COM sample. A missing frame never blocks cancellation.
//! https://learn.microsoft.com/windows/win32/medfound/using-the-source-reader-in-asynchronous-mode
use super::*;
use crate::video::round::Device;
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::core::{HRESULT, Ref, implement};

fn attr_string(a: &IMFActivate, id: &GUID) -> Option<Vec<u16>> {
    // SAFETY: GetString is passed the complete allocation, including room
    // for the terminating zero. Length excludes that terminator.
    unsafe {
        let n = a.GetStringLength(id).ok()? as usize;
        if n == 0 || n > 16384 {
            return None;
        }
        let mut text = vec![0; n + 1];
        a.GetString(id, &mut text, None).ok()?;
        text.truncate(n);
        Some(text)
    }
}

struct Devices {
    ptr: *mut Option<IMFActivate>,
    len: u32,
}
impl Drop for Devices {
    fn drop(&mut self) {
        if self.ptr.is_null() {
            return;
        }
        // SAFETY: MFEnumDeviceSources gave us these owned references and
        // a task-allocator array. Release them all, including on early return.
        unsafe {
            for i in 0..self.len as usize {
                self.ptr.add(i).drop_in_place();
            }
            CoTaskMemFree(Some(self.ptr.cast()));
        }
    }
}
fn devices() -> Result<Vec<(Device, IMFActivate)>> {
    // SAFETY: only the active worker owns the enumeration. We keep clones
    // of the activation objects that survive release of the array.
    unsafe {
        let mut query = None;
        MFCreateAttributes(&mut query, 1)?;
        let query = query.context("Нет настроек камеры")?;
        query.SetGUID(
            &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE,
            &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID,
        )?;
        let mut ls = Devices {
            ptr: std::ptr::null_mut(),
            len: 0,
        };
        MFEnumDeviceSources(&query, &mut ls.ptr, &mut ls.len)
            .context("Не удалось получить список камер")?;
        ensure!(!ls.ptr.is_null() && ls.len > 0, "Камера не найдена");
        let mut items = Vec::new();
        for i in 0..ls.len as usize {
            let Some(activation) = &*ls.ptr.add(i) else {
                continue;
            };
            let Some(key) = attr_string(
                activation,
                &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_SYMBOLIC_LINK,
            ) else {
                continue;
            };
            let name = attr_string(activation, &MF_DEVSOURCE_ATTRIBUTE_FRIENDLY_NAME)
                .map(|v| String::from_utf16_lossy(&v))
                .unwrap_or_else(|| format!("Камера {}", i + 1));
            items.push((Device { name, key }, activation.clone()));
        }
        ensure!(!items.is_empty(), "Не найдена подходящая камера");
        Ok(items)
    }
}
pub(in crate::video) fn list() -> Result<Vec<Device>> {
    let _runtime = Runtime::start()?;
    Ok(devices()?.into_iter().map(|(dev, _)| dev).collect())
}

enum Event {
    Tick,
    Format,
    Frame(ColorImage),
}
type Format = Arc<Mutex<Option<Size>>>;
#[implement(IMFSourceReaderCallback)]
struct Sink {
    size: Format,
    tx: mpsc::SyncSender<Result<Event>>,
    flushed: mpsc::SyncSender<()>,
}
impl IMFSourceReaderCallback_Impl for Sink_Impl {
    fn OnReadSample(
        &self,
        status: HRESULT,
        _stream: u32,
        flags: u32,
        _time: i64,
        sample: Ref<IMFSample>,
    ) -> windows::core::Result<()> {
        // No exceptions or raw sample pointers cross this COM boundary.
        let outcome =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> Result<Event> {
                status.ok().context("Камера отключена или занята")?;
                ensure!(
                    flags & (MF_SOURCE_READERF_ERROR.0 | MF_SOURCE_READERF_ENDOFSTREAM.0) as u32
                        == 0,
                    "Поток с камеры прервался"
                );
                if flags & MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0 as u32 != 0 {
                    return Ok(Event::Format);
                }
                let Some(frame) = sample.as_ref() else {
                    return Ok(Event::Tick);
                };
                let size = self
                    .size
                    .lock()
                    .ok()
                    .and_then(|s| *s)
                    .context("Нет формата камеры")?;
                Ok(Event::Frame(unpack(frame, &size)?))
            }))
            .unwrap_or_else(|_| Err(anyhow::anyhow!("Не удалось прочитать кадр")));
        let _ = self.tx.try_send(outcome);
        Ok(())
    }
    fn OnFlush(&self, _stream: u32) -> windows::core::Result<()> {
        let _ = self.flushed.try_send(());
        Ok(())
    }
    fn OnEvent(&self, _stream: u32, _event: Ref<IMFMediaEvent>) -> windows::core::Result<()> {
        Ok(())
    }
}

// Prefer the least expensive format close to a 30 fps 512-square crop.
fn rank(size: u64, rate: u64) -> Option<u64> {
    let (w, h) = (size >> 32, size & 0xffff_ffff);
    let (num, den) = (rate >> 32, rate & 0xffff_ffff);
    if w.min(h) < 120 || w.max(h) > 1920 || den == 0 {
        return None;
    }
    let fps = (num + den / 2) / den;
    if !(8..=120).contains(&fps) {
        return None;
    }
    Some(
        30u64.saturating_sub(fps) * 100_000
            + 512u64.saturating_sub(w.min(h)) * 2000
            + w.min(h).saturating_sub(512) * 10
            + w * h / 500
            + fps.saturating_sub(30) * 800,
    )
}
fn choose_mode(reader: &IMFSourceReader) {
    // SAFETY: select a native configuration advertised by this device before
    // adding any conversion transforms or issuing the first read.
    unsafe {
        let Ok(ex) = reader.cast::<IMFSourceReaderEx>() else {
            return;
        };
        let mut best: Option<(u64, IMFMediaType)> = None;
        for i in 0..512 {
            let Ok(ty) = reader.GetNativeMediaType(VIDEO, i) else {
                break;
            };
            let (Ok(size), Ok(fps)) = (
                ty.GetUINT64(&MF_MT_FRAME_SIZE),
                ty.GetUINT64(&MF_MT_FRAME_RATE),
            ) else {
                continue;
            };
            if let Some(score) = rank(size, fps)
                && best.as_ref().is_none_or(|(old, _)| score < *old)
            {
                best = Some((score, ty));
            }
        }
        if let Some((_, ty)) = best {
            let _ = ex.SetNativeMediaType(VIDEO, &ty);
        }
    }
}

pub(in crate::video) struct Camera {
    reader: IMFSourceReader,
    rx: mpsc::Receiver<Result<Event>>,
    flushed: mpsc::Receiver<()>,
    size: Format,
    _runtime: Runtime,
}
impl Camera {
    pub(in crate::video) fn demo() -> Result<Self> {
        // SAFETY: immutable, built-in sample. No external path or device.
        Self::create(false, |attrs| unsafe {
            let stream = SHCreateMemStream(Some(crate::video::round::DEMO))
                .context("Нет ролика для демо")?;
            let bytes = MFCreateMFByteStreamOnStream(&stream)?;
            Ok(MFCreateSourceReaderFromByteStream(&bytes, attrs)?)
        })
    }
    pub(in crate::video) fn open(selected: Option<&Device>) -> Result<Self> {
        Self::create(true, |attrs| {
            let (_, activation) = devices()?
                .into_iter()
                .find(|(dev, _)| selected.is_none_or(|s| s.key == dev.key))
                .context("Выбранная камера отключена")?;
            // SAFETY: this is the sole activation point, reached only on the
            // recording worker after an explicit start. Ownership of Shutdown
            // passes to the source reader when creation succeeds.
            unsafe {
                let src: IMFMediaSource = activation.ActivateObject().context(
                    "Проверьте доступ к камере в Windows и закройте другие приложения с камерой",
                )?;
                match MFCreateSourceReaderFromMediaSource(&src, attrs) {
                    Ok(reader) => Ok(reader),
                    Err(err) => {
                        let _ = src.Shutdown();
                        Err(err).context("Не удалось открыть камеру")
                    }
                }
            }
        })
    }
    fn create(
        native: bool,
        op: impl FnOnce(&IMFAttributes) -> Result<IMFSourceReader>,
    ) -> Result<Self> {
        let runtime = Runtime::start()?;
        let (tx, rx) = mpsc::sync_channel(1);
        let (ack, flushed) = mpsc::sync_channel(1);
        let size = Arc::new(Mutex::new(None));
        let sink: IMFSourceReaderCallback = Sink {
            size: size.clone(),
            tx,
            flushed: ack,
        }
        .into();
        // SAFETY: both the callback and the source reader retain independent
        // references. No read can run until the initial format is available.
        unsafe {
            let mut attrs = None;
            MFCreateAttributes(&mut attrs, 3)?;
            let attrs = attrs.context("Нет параметров записи")?;
            attrs.SetUnknown(&MF_SOURCE_READER_ASYNC_CALLBACK, &sink)?;
            attrs.SetUINT32(&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, 1)?;
            let reader = op(&attrs)?;
            reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)?;
            reader.SetStreamSelection(VIDEO, true)?;
            if native {
                choose_mode(&reader);
            }
            let rgb = MFCreateMediaType()?;
            rgb.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            rgb.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
            reader
                .SetCurrentMediaType(VIDEO, None, &rgb)
                .context("Формат камеры не поддерживается")?;
            let camera = Self {
                reader,
                rx,
                flushed,
                size,
                _runtime: runtime,
            };
            camera.refresh()?;
            camera.request()?;
            Ok(camera)
        }
    }
    fn refresh(&self) -> Result<()> {
        let size = format(&self.reader)?;
        ensure!(
            size.w.max(size.h) <= 2560 && size.w * size.h <= 3_686_400,
            "Не удалось выбрать разрешение камеры"
        );
        *self
            .size
            .lock()
            .map_err(|_| anyhow::anyhow!("Ошибка видеопотока"))? = Some(size);
        Ok(())
    }
    fn request(&self) -> Result<()> {
        // SAFETY: an async reader requires all four output pointers to be null.
        unsafe {
            self.reader
                .ReadSample(VIDEO, 0, None, None, None, None)
                .context("Камера отключена или занята")
        }
    }
    pub(in crate::video) fn next(&self, wait: Duration) -> Result<Option<ColorImage>> {
        let result = match self.rx.recv_timeout(wait) {
            Ok(v) => v?,
            Err(mpsc::RecvTimeoutError::Timeout) => return Ok(None),
            Err(mpsc::RecvTimeoutError::Disconnected) => bail!("Камера отключена"),
        };
        if matches!(result, Event::Format) {
            self.refresh()?;
        }
        self.request()?;
        Ok(if let Event::Frame(f) = result {
            Some(f)
        } else {
            None
        })
    }
}
impl Drop for Camera {
    fn drop(&mut self) {
        // SAFETY: no other thread requests samples. Cancel the one pending
        // read, release the reader, then shut down this thread's runtime.
        if unsafe { self.reader.Flush(VIDEO) }.is_ok() {
            let _ = self.flushed.recv_timeout(Duration::from_millis(250));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mode_choice_prioritizes_smooth_square_source_over_4k_or_slow_modes() {
        let score = |w, h, f| rank(w << 32 | h, f << 32 | 1u64);
        let good = score(1280u64, 720u64, 30u64).unwrap();
        assert!(score(3840, 2160, 60).is_none());
        assert!(good < score(640, 480, 30).unwrap() && good < score(1920, 1080, 30).unwrap());
        assert!(good < score(720, 720, 15).unwrap());
        assert!(rank(640u64 << 32 | 480, 30u64 << 32).is_none());
    }
    #[test]
    fn asynchronous_camera_pipeline_accepts_a_memory_stream_and_flushes_without_a_device()
    -> Result<()> {
        let camera = Camera::demo()?;
        let mut frames = 0;
        for _ in 0..8 {
            if let Some(image) = camera.next(Duration::from_secs(2))? {
                assert_eq!(image.resolution(), [512, 512]);
                assert!(image[(200, 130)].r() > 110);
                frames += 1;
                if frames == 3 {
                    break;
                }
            }
        }
        drop(camera);
        assert_eq!(frames, 3);
        Ok(())
    }
}
