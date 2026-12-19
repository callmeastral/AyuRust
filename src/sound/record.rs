use super::*;

#[derive(Default)]
struct Capture {
    cancel: AtomicBool,
    finish: AtomicBool,
    failed: AtomicBool,
    length: AtomicU32,
    meter: AtomicU32,
}
pub struct Recorder {
    signal: Arc<Capture>,
    done: mpsc::Receiver<Result<VoiceNote>>,
}
impl Recorder {
    pub fn start(ctx: &eframe::egui::Context) -> Result<Self> {
        let signal = Arc::new(Capture::default());
        let audio = signal.clone();
        let done = launch("ayu-microphone", ctx.clone(), move || capture(audio))?;
        Ok(Self { signal, done })
    }
    pub fn length(&self) -> u32 {
        self.signal.length.load(Ordering::Relaxed)
    }
    pub fn meter(&self) -> f32 {
        self.signal.meter.load(Ordering::Relaxed) as f32 / 1000.
    }
    pub fn finish(&self) {
        self.signal.finish.store(true, Ordering::Release);
    }
    pub fn finishing(&self) -> bool {
        self.signal.finish.load(Ordering::Acquire)
    }
    pub fn poll(&self) -> Option<Result<VoiceNote>> {
        self.done.try_recv().ok()
    }
}
impl Drop for Recorder {
    fn drop(&mut self) {
        self.signal.cancel.store(true, Ordering::Release);
    }
}

fn capture(signal: Arc<Capture>) -> Result<VoiceNote> {
    let Microphone {
        rate, rx, stream, ..
    } = Microphone::open(signal.clone())?;
    let mut encoder = codec::VoiceEncoder::new(rate)?;
    let mut last = std::time::Instant::now();
    while !signal.finish.load(Ordering::Acquire) && encoder.length() < 20 * 60 * 1000 {
        ensure!(!signal.cancel.load(Ordering::Acquire), "Запись отменена");
        ensure!(
            !signal.failed.load(Ordering::Acquire) && last.elapsed() < Duration::from_secs(4),
            "Запись с микрофона прервалась"
        );
        match rx.recv_timeout(Duration::from_millis(32)) {
            Ok(samples) => {
                last = std::time::Instant::now();
                encoder.push(&samples)?;
                signal.length.store(encoder.length(), Ordering::Relaxed);
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => bail!("Микрофон отключён"),
            Err(mpsc::RecvTimeoutError::Timeout) => (),
        }
    }
    drop(stream);
    for samples in rx.try_iter() {
        encoder.push(&samples)?;
    }
    encoder.finish()
}

pub(crate) struct Microphone {
    rate: u32,
    stream: cpal::Stream,
    rx: mpsc::Receiver<Zeroizing<Vec<f32>>>,
    signal: Arc<Capture>,
}
impl Microphone {
    fn open(signal: Arc<Capture>) -> Result<Self> {
        let device = cpal::default_host()
            .default_input_device()
            .context("Микрофон не найден")?;
        let cfg = device
            .default_input_config()
            .context("Микрофон недоступен. Проверьте разрешения Windows")?;
        let channels = cfg.channels() as usize;
        ensure!(
            (1..=32).contains(&channels),
            "Количество каналов микрофона не поддерживается"
        );
        let rate = cfg.sample_rate();
        ensure!(
            (8000..=384_000).contains(&rate),
            "Частота микрофона не поддерживается"
        );
        let (tx, rx) = mpsc::sync_channel(64);
        let start = signal.clone();
        let stream = match cfg.sample_format() {
            SampleFormat::F32 => input::<f32>(&device, cfg.into(), tx, start),
            SampleFormat::I16 => input::<i16>(&device, cfg.into(), tx, start),
            SampleFormat::I32 => input::<i32>(&device, cfg.into(), tx, start),
            SampleFormat::U16 => input::<u16>(&device, cfg.into(), tx, start),
            _ => bail!("Формат микрофона не поддерживается"),
        }
        .context("Не удалось открыть микрофон")?;
        ensure!(!signal.cancel.load(Ordering::Acquire), "Запись отменена");
        stream.play()?;
        Ok(Self {
            rate,
            stream,
            rx,
            signal,
        })
    }
    pub(crate) fn video() -> Result<(Self, codec::MonoConverter)> {
        let mic = Self::open(Arc::new(Capture::default()))?;
        let converter = codec::MonoConverter::new(mic.rate)?;
        Ok((mic, converter))
    }
    pub(crate) fn drain(&self, mut accept: impl FnMut(&[f32]) -> Result<()>) -> Result<u32> {
        ensure!(
            !self.signal.failed.load(Ordering::Acquire),
            "Запись с микрофона прервалась"
        );
        loop {
            match self.rx.try_recv() {
                Ok(samples) => accept(&samples)?,
                Err(mpsc::TryRecvError::Disconnected) => bail!("Микрофон отключён"),
                Err(mpsc::TryRecvError::Empty) => break,
            }
        }
        Ok(self.signal.meter.load(Ordering::Relaxed))
    }
}
fn input<T>(
    device: &cpal::Device,
    cfg: cpal::StreamConfig,
    tx: mpsc::SyncSender<Zeroizing<Vec<f32>>>,
    state: Arc<Capture>,
) -> Result<cpal::Stream>
where
    T: SizedSample,
    f32: FromSample<T>,
{
    let n = cfg.channels as usize;
    let failure = state.clone();
    Ok(device.build_input_stream(
        cfg,
        move |raw: &[T], _: &cpal::InputCallbackInfo| {
            if state.cancel.load(Ordering::Acquire) || state.finish.load(Ordering::Acquire) {
                return;
            }
            let mut samples = Zeroizing::new(Vec::with_capacity(raw.len() / n));
            let mut level = 0_f32;
            for frame in raw.chunks_exact(n) {
                let sample = frame.iter().map(|s| s.to_sample::<f32>()).sum::<f32>() / n as f32;
                level = level.max(sample.abs());
                samples.push(sample);
            }
            state
                .meter
                .store((level.min(1.).sqrt() * 1000.) as u32, Ordering::Relaxed);
            if tx.try_send(samples).is_err() {
                state.failed.store(true, Ordering::Release);
            }
        },
        move |e| failed_stream(e, &failure.failed),
        None,
    )?)
}
