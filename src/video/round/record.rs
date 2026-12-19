//! The capture worker owns all devices. Sampling, compositing and encoding
//! stay off the GUI thread. At most one circular preview waits for the UI.
use super::*;
use crate::{
    sound::{
        Microphone,
        codec::{self, MonoConverter},
    },
    video::mf::{camera::Camera, writer::Writer},
};
use std::{
    sync::{
        Mutex,
        atomic::{AtomicU8, AtomicU32, Ordering},
    },
    time::{Duration, Instant},
};
use zeroize::{Zeroize, Zeroizing};

pub enum Source {
    Camera(Option<Device>),
    Demo,
}

const LIVE: u8 = 0;
const STOP: u8 = 1;
const CANCEL: u8 = 2;
const POLL: Duration = Duration::from_millis(12);

struct Signal {
    command: AtomicU8,
    ms: AtomicU32,
    meter: AtomicU32,
    preview: Mutex<Option<Arc<ColorImage>>>,
    heartbeat: Mutex<Instant>,
}
impl Signal {
    fn checking(&self) -> Result<bool> {
        ensure!(
            self.command.load(Ordering::Acquire) != CANCEL,
            "Запись отменена"
        );
        ensure!(
            self.heartbeat
                .lock()
                .is_ok_and(|v| v.elapsed() < Duration::from_secs(4)),
            "Запись остановлена из-за отсутствия отклика окна"
        );
        Ok(self.command.load(Ordering::Acquire) == LIVE)
    }
    fn show(&self, ctx: &Context, image: Arc<ColorImage>) {
        if let Ok(mut v) = self.preview.lock() {
            *v = Some(image);
        }
        ctx.request_repaint();
    }
}
pub struct Recorder {
    signal: Arc<Signal>,
    wake: mpsc::SyncSender<()>,
    result: mpsc::Receiver<Result<Note>>,
}
impl Recorder {
    pub fn start(ctx: &Context, source: Source, sound: bool, mirror: bool) -> Result<Self> {
        let signal = Arc::new(Signal {
            command: AtomicU8::new(LIVE),
            ms: AtomicU32::new(0),
            meter: AtomicU32::new(0),
            preview: Mutex::new(None),
            heartbeat: Mutex::new(Instant::now()),
        });
        let control = signal.clone();
        let (reply, result) = mpsc::sync_channel(1);
        let (wake, stop) = mpsc::sync_channel(1);
        let ctx = ctx.clone();
        std::thread::Builder::new()
            .name("ayu-video-message".into())
            .stack_size(8 * 1024 * 1024)
            .spawn(move || {
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    capture(&ctx, &control, source, sound, mirror, &stop)
                }))
                .unwrap_or_else(|_| Err(anyhow::anyhow!("Не удалось записать видео")));
                let _ = reply.send(result);
                ctx.request_repaint();
            })?;
        Ok(Self {
            signal,
            wake,
            result,
        })
    }
    pub fn poll(&self) -> Option<Result<Note>> {
        if let Ok(mut t) = self.signal.heartbeat.lock() {
            *t = Instant::now();
        }
        match self.result.try_recv() {
            Ok(v) => Some(v),
            Err(mpsc::TryRecvError::Disconnected) => {
                Some(Err(anyhow::anyhow!("Запись прервалась")))
            }
            Err(mpsc::TryRecvError::Empty) => None,
        }
    }
    pub fn take_frame(&self) -> Option<Arc<ColorImage>> {
        self.signal.preview.try_lock().ok()?.take()
    }
    pub fn length(&self) -> u32 {
        self.signal.ms.load(Ordering::Relaxed)
    }
    pub fn meter(&self) -> f32 {
        self.signal.meter.load(Ordering::Relaxed) as f32 / 1000.
    }
    pub fn finishing(&self) -> bool {
        self.signal.command.load(Ordering::Acquire) != LIVE
    }
    pub fn finish(&self) {
        let _ =
            self.signal
                .command
                .compare_exchange(LIVE, STOP, Ordering::AcqRel, Ordering::Acquire);
        let _ = self.wake.try_send(());
    }
}
impl Drop for Recorder {
    fn drop(&mut self) {
        self.signal.command.store(CANCEL, Ordering::Release);
        let _ = self.wake.try_send(());
    }
}

struct Pcm {
    converter: MonoConverter,
    samples: Zeroizing<Vec<i16>>,
    last: Instant,
    started: bool,
}
impl Pcm {
    fn new(converter: MonoConverter) -> Self {
        Self {
            converter,
            samples: Zeroizing::new(Vec::with_capacity(4 * SAMPLES)),
            last: Instant::now(),
            started: false,
        }
    }
    fn push(&mut self, mono: &[f32]) -> Result<()> {
        self.converter.process(mono, |s| {
            ensure!(
                self.samples.len() < 4 * 48000,
                "Слишком большая задержка аудиозаписи"
            );
            self.samples.push((s * i16::MAX as f32).round() as i16);
            self.started = true;
            Ok(())
        })?;
        self.last = Instant::now();
        Ok(())
    }
    fn read(&mut self, output: &mut [i16], backlog: usize) -> Result<()> {
        ensure!(
            self.last.elapsed() < Duration::from_secs(2),
            "Нет данных с микрофона"
        );
        // Allow normal variation in WASAPI buffer sizes. Retire obsolete
        // samples on a clock discontinuity instead of growing latency.
        let len = self.samples.len();
        let skip = len.saturating_sub(backlog + 3 * SAMPLES);
        let n = output.len().min(len - skip);
        output[..n].copy_from_slice(&self.samples[skip..skip + n]);
        output[n..].fill(0);
        self.samples.copy_within(skip + n.., 0);
        let keep = len - skip - n;
        self.samples[keep..].zeroize();
        self.samples.truncate(keep);
        Ok(())
    }
}

enum Track {
    Silent,
    Live(Box<Microphone>, Pcm),
    Example(Zeroizing<Vec<i16>>),
}
impl Track {
    fn start(sound: bool, demo: bool) -> Result<Self> {
        if !sound {
            return Ok(Self::Silent);
        }
        if demo {
            let mut pcm = Zeroizing::new(Vec::new());
            codec::decode(AudioData::new(DEMO.to_vec()), 0, |_, hz, n, data| {
                ensure!(n == 1 && hz == 48000, "Неизвестный звук в демо");
                pcm.extend(data.iter().map(|v| (*v * i16::MAX as f32) as i16));
                Ok(true)
            })?;
            pcm.resize(3 * FPS * SAMPLES, 0);
            return Ok(Self::Example(pcm));
        }
        let (mic, converter) = Microphone::video()?;
        Ok(Self::Live(Box::new(mic), Pcm::new(converter)))
    }
    fn take(
        &mut self,
        frame: usize,
        backlog: usize,
        out: &mut [i16],
        signal: &Signal,
    ) -> Result<()> {
        let level = match self {
            Self::Silent => 0,
            Self::Live(mic, pcm) => {
                let level = mic.drain(|data| pcm.push(data))?;
                pcm.read(out, backlog * SAMPLES)?;
                level
            }
            Self::Example(pcm) => {
                out.copy_from_slice(&pcm[frame * SAMPLES..(frame + 1) * SAMPLES]);
                let peak = out.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0);
                (1000. * (f32::from(peak) / 32768.).sqrt()) as u32
            }
        };
        signal.meter.store(level, Ordering::Relaxed);
        Ok(())
    }
}
fn captured(elapsed: Duration) -> usize {
    ((elapsed.as_nanos() * FPS as u128 / 1_000_000_000).min(FRAMES as u128)) as usize
}

fn capture(
    ctx: &Context,
    signal: &Signal,
    source: Source,
    sound: bool,
    mirror: bool,
    stop: &mpsc::Receiver<()>,
) -> Result<Note> {
    ensure!(signal.checking()?, "Запись отменена");
    let mut writer = Writer::start(sound)?;
    ensure!(signal.checking()?, "Запись отменена");
    let demo = matches!(source, Source::Demo);
    let camera = match source {
        Source::Camera(device) => Camera::open(device.as_ref())?,
        Source::Demo => Camera::demo()?,
    };
    let opening = Instant::now();
    let mut frame = loop {
        ensure!(signal.checking()?, "Запись отменена");
        ensure!(
            opening.elapsed() < Duration::from_secs(8),
            "Нет изображения с камеры"
        );
        if let Some(image) = camera.next(POLL)? {
            break Arc::new(circle(&image, mirror)?);
        }
    };
    ensure!(signal.checking()?, "Запись отменена");
    let mut track = Track::start(sound, demo)?;
    let mut pcm = Zeroizing::new(vec![0i16; if sound { SAMPLES } else { 0 }]);
    let limit = if demo { 3 * FPS } else { FRAMES };
    let start = Instant::now();
    let mut last = start;
    let mut done = 0;
    signal.show(ctx, frame.clone());
    while done < limit && signal.checking()? {
        let elapsed = start.elapsed();
        let due = captured(elapsed).min(limit);
        ensure!(
            due.saturating_sub(done) < FPS,
            "Не хватает ресурсов для записи видео"
        );
        if due > done {
            track.take(done, due - done - 1, &mut pcm, signal)?;
            writer.push_square(&frame, &pcm)?;
            done += 1;
            signal
                .ms
                .store((done * 1000 / FPS) as u32, Ordering::Relaxed);
            signal.show(ctx, frame.clone());
            if done == limit {
                break;
            }
            if demo {
                // File readers can be much faster than the camera. Advance
                // exactly one frame for each tick in the local demonstration.
                loop {
                    if !signal.checking()? {
                        break;
                    }
                    ensure!(
                        last.elapsed() < Duration::from_secs(3),
                        "Не удаётся прочитать ролик"
                    );
                    if let Some(next) = camera.next(POLL)? {
                        frame = Arc::new(circle(&next, mirror)?);
                        last = Instant::now();
                        break;
                    }
                }
            }
            continue;
        }
        let wait = Duration::from_secs_f64((done + 1) as f64 / FPS as f64)
            .saturating_sub(elapsed)
            .min(POLL);
        if demo {
            let _ = stop.recv_timeout(wait);
        } else {
            ensure!(
                last.elapsed() < Duration::from_secs(2),
                "Камера перестала передавать видео"
            );
            if let Some(next) = camera.next(wait)? {
                frame = Arc::new(circle(&next, mirror)?);
                last = Instant::now();
            }
        }
    }
    let heard = !matches!(&track,Track::Live(_,p) if !p.started);
    drop(track);
    drop(camera);
    signal.checking()?;
    let _ = signal
        .command
        .compare_exchange(LIVE, STOP, Ordering::AcqRel, Ordering::Acquire);
    ctx.request_repaint();
    ensure!(
        heard,
        "Нет звука с микрофона. Проверьте устройство или отключите запись звука"
    );
    writer.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn capture_clock_uses_absolute_time_and_never_exceeds_the_limit() {
        assert_eq!(captured(Duration::from_micros(33333)), 0);
        assert_eq!(captured(Duration::from_micros(33334)), 1);
        assert_eq!(captured(Duration::from_millis(1500)), 45);
        assert_eq!(captured(Duration::from_secs(75)), FRAMES);
        const { assert!(FRAMES * 1000 / FPS < 60000) };
    }
    #[test]
    fn audio_stays_in_sync_for_uneven_callback_sizes_and_real_device_rates() -> Result<()> {
        for rate in [8000, 16000, 44100, 48000, 96000, 192000, 384000] {
            let mut p = Pcm::new(MonoConverter::new(rate)?);
            for data in vec![0.3; rate as usize].chunks(257) {
                p.push(data)?;
            }
            assert_eq!(p.samples.len(), 48000);
            let mut output = [0i16; SAMPLES];
            for i in (0..FPS).rev() {
                p.read(&mut output, i * SAMPLES)?;
                assert!(output.iter().all(|&x| x == 9830));
            }
            assert!(p.samples.is_empty());
            p.push(&[f32::NAN, f32::INFINITY])?;
            p.read(&mut output, 0)?;
            assert_eq!(output[SAMPLES - 1], 0);
        }
        Ok(())
    }
    #[test]
    fn demo_recorder_has_a_preview_and_finishes_only_on_stop_without_accessing_devices()
    -> Result<()> {
        let ctx = Context::default();
        let rec = Recorder::start(&ctx, Source::Demo, true, false)?;
        let begin = Instant::now();
        let mut preview = false;
        let note = loop {
            if let Some(f) = rec.take_frame() {
                preview = true;
                assert_eq!(f.resolution(), [SIDE, SIDE]);
                assert_eq!(f[(0, 0)], Color32::BLACK);
            }
            if rec.length() >= 600 {
                rec.finish();
            }
            if let Some(result) = rec.poll() {
                break result?;
            }
            ensure!(
                begin.elapsed() < Duration::from_secs(10),
                "Зависание тестовой записи"
            );
            std::thread::park_timeout(Duration::from_millis(10));
        };
        assert!(preview && rec.finishing() && note.valid() && note.sound);
        assert!((600..=3000).contains(&note.duration));
        Ok(())
    }
    #[test]
    fn cancellation_dominates_late_stop_and_cannot_produce_a_note() -> Result<()> {
        let rec = Recorder::start(&Context::default(), Source::Demo, false, true)?;
        let state = rec.signal.clone();
        rec.finish();
        drop(rec);
        assert!(state.checking().is_err());
        Ok(())
    }
}
