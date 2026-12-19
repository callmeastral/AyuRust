use super::*;
const NO_SEEK: u32 = u32::MAX;
// Six packets cover scheduling jitter without buffering a long speed change.
const QUEUE: usize = 6;
mod tempo;
const FRAMES: usize = 2048;
struct Control {
    worker: std::sync::OnceLock<std::thread::Thread>,
    played: AtomicBool,
    repeat: AtomicBool,
    stop: AtomicBool,
    paused: AtomicBool,
    failed: AtomicBool,
    finished: AtomicBool,
    position: AtomicU32,
    duration: AtomicU32,
    seek: AtomicU32,
    speed: AtomicU32,
    volume: AtomicU32,
}
impl Control {
    fn new(ms: u32, volume: u32, speed: u32) -> Arc<Self> {
        Arc::new(Control {
            worker: Default::default(),
            played: false.into(),
            repeat: false.into(),
            stop: false.into(),
            paused: false.into(),
            failed: false.into(),
            finished: false.into(),
            position: 0.into(),
            duration: ms.into(),
            seek: NO_SEEK.into(),
            speed: speed.clamp(50, 220).into(),
            volume: volume.min(100).into(),
        })
    }
    fn wake(&self) {
        if let Some(t) = self.worker.get() {
            t.unpark();
        }
    }
    fn wait(&self, ms: u64) {
        std::thread::park_timeout(Duration::from_millis(
            if self.paused.load(Ordering::Acquire) {
                500
            } else {
                ms
            },
        ));
    }
}
enum Input {
    Local(AudioData),
    Stream(crate::stream::Cursor),
}
impl Input {
    fn decode(
        &self,
        offset: u32,
        sink: impl FnMut(f64, u32, usize, &[f32]) -> Result<bool>,
    ) -> Result<()> {
        match self {
            Self::Local(bytes) => codec::decode(bytes.clone(), offset, sink),
            Self::Stream(data) => codec::decode_stream(data.clone(), offset, sink),
        }
    }
}
pub struct Player {
    state: Arc<Control>,
    done: mpsc::Receiver<Result<()>>,
}

impl Player {
    pub fn play(
        ctx: &eframe::egui::Context,
        data: AudioData,
        ms: u32,
        volume: u32,
        speed: u32,
    ) -> Result<Self> {
        Self::play_at(ctx, data, ms, volume, speed, 0)
    }
    pub(crate) fn play_at(
        ctx: &eframe::egui::Context,
        data: AudioData,
        ms: u32,
        volume: u32,
        speed: u32,
        offset: u32,
    ) -> Result<Self> {
        Self::start(ctx, Input::Local(data), ms, volume, speed, offset)
    }
    pub(crate) fn streaming(
        ctx: &eframe::egui::Context,
        data: crate::stream::Cursor,
        ms: u32,
        volume: u32,
        speed: u32,
        offset: u32,
    ) -> Result<Self> {
        Self::start(ctx, Input::Stream(data), ms, volume, speed, offset)
    }
    fn start(
        ctx: &eframe::egui::Context,
        data: Input,
        ms: u32,
        volume: u32,
        speed: u32,
        offset: u32,
    ) -> Result<Self> {
        let state = Control::new(ms, volume, speed);
        state.position.store(offset, Ordering::Relaxed);
        let audio = state.clone();
        let done = launch("ayu-playback", ctx.clone(), move || {
            play(data, audio, offset)
        })?;
        Ok(Self { state, done })
    }
    pub fn repeat(&self, enabled: bool) {
        self.state.repeat.store(enabled, Ordering::Release);
    }
    pub fn paused(&self) -> bool {
        self.state.paused.load(Ordering::Acquire)
    }
    pub fn toggle(&self) {
        self.state.paused.fetch_xor(true, Ordering::AcqRel);
        self.state.wake();
    }
    pub fn played(&self) -> bool {
        self.state.played.load(Ordering::Acquire)
    }
    pub fn elapsed(&self) -> u32 {
        match self.state.seek.load(Ordering::Acquire) {
            NO_SEEK => self.state.position.load(Ordering::Relaxed),
            ms => ms,
        }
    }
    pub fn duration(&self) -> u32 {
        self.state.duration.load(Ordering::Relaxed)
    }
    pub fn seek(&self, ms: u32) {
        self.state
            .seek
            .store(ms.min(self.duration().saturating_sub(1)), Ordering::Release);
        self.state.wake();
    }
    pub fn speed(&self, percent: u32) {
        self.state
            .speed
            .store(percent.clamp(50, 220), Ordering::Relaxed);
    }
    pub fn volume(&self, percent: u32) {
        self.state.volume.store(percent.min(100), Ordering::Relaxed);
    }
    pub fn poll(&self) -> Option<Result<()>> {
        self.done.try_recv().ok()
    }
}
impl Drop for Player {
    fn drop(&mut self) {
        self.state.stop.store(true, Ordering::Release);
        self.state.wake();
    }
}

type Pcm = Zeroizing<Vec<f32>>;
// Only the decoder borrows these buffers. A second bounded channel lets the
// output callback return used allocations without waiting on the decoder.
struct Buffers {
    returned: mpsc::Receiver<Pcm>,
    spare: std::cell::Cell<Option<Pcm>>,
}
impl Buffers {
    fn pair() -> (mpsc::SyncSender<Pcm>, Self) {
        let (tx, returned) = mpsc::sync_channel(QUEUE + 2);
        (
            tx,
            Self {
                returned,
                spare: std::cell::Cell::new(None),
            },
        )
    }
    fn get(&self, capacity: usize) -> Pcm {
        let mut data = self
            .spare
            .take()
            .or_else(|| self.returned.try_recv().ok())
            .unwrap_or_default();
        if !data.is_empty() {
            use zeroize::Zeroize;
            data.zeroize();
        }
        data.reserve(capacity);
        data
    }
}
struct Block {
    samples: Pcm,
    start_ms: f64,
    ms_per_frame: f64,
}
impl Block {
    fn empty() -> Self {
        Self {
            samples: Zeroizing::new(Vec::new()),
            start_ms: 0.,
            ms_per_frame: 0.,
        }
    }
}
struct Resample {
    time: f64,
    next: f64,
    previous: [f32; 2],
    primed: bool,
}
#[inline]
fn bounded(sample: f32) -> f32 {
    if sample.is_finite() {
        sample.clamp(-1., 1.)
    } else {
        0.
    }
}
impl Resample {
    fn from_ms(ms: u32) -> Self {
        Self {
            time: 0.,
            next: ms as f64,
            previous: [0., 0.],
            primed: false,
        }
    }
    fn convert(
        &mut self,
        rate: u32,
        ch: usize,
        samples: &[f32],
        step: f64,
        buffers: &Buffers,
        mut submit: impl FnMut(Block) -> Result<bool>,
    ) -> Result<bool> {
        ensure!(
            (8000..=384000).contains(&rate) && (1..=32).contains(&ch),
            "Неподдерживаемый аудиопоток"
        );
        let dt = 1000. / rate as f64;
        let length = dt * (samples.len() / ch) as f64;
        if self.time + length < self.next {
            self.time += length;
            return Ok(true);
        }
        // Matching device rate is the usual case for voice notes. Preserve
        // every sample, including the exact first sample following a seek.
        let skip = (self.next - self.time) / dt;
        if dt == step && (skip - skip.round()).abs() < 1e-5 && ch <= 2 {
            let start = skip.round() as usize;
            let aligned = &samples[..samples.len() / ch * ch];
            if let Some(last) = aligned.last_chunk::<2>().filter(|_| ch == 2) {
                self.previous = *last;
                self.primed = true;
            } else if let Some(last) = aligned.last() {
                self.previous = [*last; 2];
                self.primed = true;
            }
            self.time += length;
            for input in aligned[(start * ch).min(aligned.len())..].chunks(FRAMES * ch) {
                let mut data = buffers.get(2 * input.len() / ch);
                if ch == 2 {
                    data.extend(input.iter().copied().map(bounded));
                } else {
                    for &v in input {
                        data.extend_from_slice(&[bounded(v); 2]);
                    }
                }
                let block = Block {
                    samples: data,
                    start_ms: self.next,
                    ms_per_frame: step,
                };
                self.next += step * (input.len() / ch) as f64;
                if !submit(block)? {
                    return Ok(false);
                }
            }
            return Ok(true);
        }
        let mut block = Block {
            samples: buffers.get(FRAMES * 2),
            start_ms: self.next,
            ms_per_frame: step,
        };
        for frame in samples.chunks_exact(ch) {
            let current = [frame[0], frame[usize::from(ch > 1)]];
            if !self.primed {
                self.previous = current;
                self.primed = true;
            }
            let end = self.time + dt;
            while self.next < end {
                let ratio = ((self.next - self.time) / dt).clamp(0., 1.) as f32;
                for (&a, &b) in self.previous.iter().zip(&current) {
                    let sample = a + (b - a) * ratio;
                    block.samples.push(bounded(sample));
                }
                self.next += step;
                if block.samples.len() >= FRAMES * 2 {
                    if !submit(block)? {
                        return Ok(false);
                    }
                    block = Block {
                        samples: buffers.get(FRAMES * 2),
                        start_ms: self.next,
                        ms_per_frame: step,
                    };
                }
            }
            self.previous = current;
            self.time = end;
        }
        if !block.samples.is_empty() {
            submit(block)
        } else {
            Ok(true)
        }
    }
}

fn mixer<T: SizedSample + FromSample<f32>>(
    channels: usize,
    rx: mpsc::Receiver<Block>,
    recycle: mpsc::SyncSender<Pcm>,
    s: Arc<Control>,
) -> impl FnMut(&mut [T]) {
    let mut current = Block::empty();
    let mut pos = 0;

    move |out: &mut [T]| {
        out.fill(T::from_sample(0.));
        if s.stop.load(Ordering::Acquire)
            || s.paused.load(Ordering::Acquire)
            || s.seek.load(Ordering::Acquire) != NO_SEEK
        {
            return;
        }
        let gain = s.volume.load(Ordering::Relaxed) as f32 * 0.01;
        for dst in out.chunks_exact_mut(channels) {
            if pos >= current.samples.len() {
                match rx.try_recv() {
                    Ok(block) => {
                        let old = std::mem::replace(&mut current, block);
                        if !old.samples.is_empty() {
                            let _ = recycle.try_send(old.samples);
                        }
                        pos = 0;
                    }
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        s.finished.store(true, Ordering::Release);
                        break;
                    }
                }
            }
            let l = current.samples[pos] * gain;
            let r = current.samples[pos + 1] * gain;
            if channels == 1 {
                dst[0] = T::from_sample((l + r) * 0.5);
            } else {
                dst[0] = T::from_sample(l);
                dst[1] = T::from_sample(r);
            }
            pos += 2;
        }
        if pos > 0 {
            if !s.played.load(Ordering::Relaxed) {
                s.played.store(true, Ordering::Release);
            }
            s.position.store(
                (current.start_ms + (pos / 2) as f64 * current.ms_per_frame) as u32,
                Ordering::Relaxed,
            );
        }
    }
}

fn output<T: SizedSample + FromSample<f32> + 'static>(
    device: &cpal::Device,
    cfg: cpal::StreamConfig,
    rx: mpsc::Receiver<Block>,
    recycle: mpsc::SyncSender<Pcm>,
    s: Arc<Control>,
) -> Result<cpal::Stream> {
    let channels = cfg.channels as usize;
    let error = s.clone();

    let mut mix = mixer(channels, rx, recycle, s);
    Ok(device.build_output_stream(
        cfg,
        move |out: &mut [T], _: &cpal::OutputCallbackInfo| mix(out),
        move |e| failed_stream(e, &error.failed),
        None,
    )?)
}

fn waiting(s: &Control) -> Result<bool> {
    ensure!(
        !s.failed.load(Ordering::Acquire),
        "Звуковое устройство отключено"
    );
    Ok(!s.stop.load(Ordering::Acquire) && s.seek.load(Ordering::Acquire) == NO_SEEK)
}
fn play(data: Input, state: Arc<Control>, mut offset: u32) -> Result<()> {
    let _ = state.worker.set(std::thread::current());
    let device = cpal::default_host()
        .default_output_device()
        .context("Выход звука недоступен")?;
    let config = device
        .default_output_config()
        .context("Не получилось настроить звук")?;
    ensure!(
        (8000..=384000).contains(&config.sample_rate()) && config.channels() > 0,
        "Неизвестная конфигурация звука"
    );
    let ms = 1000. / config.sample_rate() as f64;
    loop {
        if state.stop.load(Ordering::Acquire) {
            return Ok(());
        }
        let (tx, rx) = mpsc::sync_channel(QUEUE);
        let (recycle, buffers) = Buffers::pair();
        state.finished.store(false, Ordering::Release);
        state.position.store(offset, Ordering::Release);
        let ctl = state.clone();
        let cfg = config.into();
        let stream = match config.sample_format() {
            SampleFormat::F32 => output::<f32>(&device, cfg, rx, recycle, ctl),
            SampleFormat::I16 => output::<i16>(&device, cfg, rx, recycle, ctl),
            SampleFormat::I32 => output::<i32>(&device, cfg, rx, recycle, ctl),
            SampleFormat::U16 => output::<u16>(&device, cfg, rx, recycle, ctl),
            _ => bail!("Формат устройства вывода не поддерживается"),
        }?;
        let mut converter = Resample::from_ms(offset);
        let mut started = false;
        let mut tempo = tempo::Tempo::default();
        {
            let mut submit = |mut block: Block| -> Result<bool> {
                while waiting(&state)? {
                    match tx.try_send(block) {
                        Ok(()) => {
                            if !started {
                                stream.play()?;
                                started = true;
                            }
                            return Ok(true);
                        }
                        Err(mpsc::TrySendError::Full(b)) => {
                            block = b;
                            state.wait(4);
                        }
                        Err(mpsc::TrySendError::Disconnected(_)) => bail!("Поток звука остановлен"),
                    }
                }
                Ok(false)
            };
            data.decode(offset, |origin, rate, ch, pcm| {
                if !waiting(&state)? {
                    return Ok(false);
                }
                if pcm.is_empty() {
                    return Ok(true);
                }
                if converter.time == 0. {
                    converter.time = origin;
                }
                converter.convert(rate, ch, pcm, ms, &buffers, |block| {
                    tempo.push(
                        block,
                        state.speed.load(Ordering::Relaxed),
                        &buffers,
                        &mut submit,
                    )
                })
            })?;
            if waiting(&state)? {
                tempo.finish(state.speed.load(Ordering::Relaxed), &buffers, &mut submit)?;
            }
        }
        drop(tx);
        if waiting(&state)? {
            ensure!(converter.time > 0., "В файле нет аудиоданных");
            state
                .duration
                .store(converter.time.round() as u32, Ordering::Relaxed);
            while started && !state.finished.load(Ordering::Acquire) && waiting(&state)? {
                state.wait(16);
            }
            if started && state.finished.load(Ordering::Acquire) {
                std::thread::park_timeout(Duration::from_millis(70));
            }
        }
        drop(stream);
        let seek = state.seek.swap(NO_SEEK, Ordering::AcqRel);
        if seek != NO_SEEK {
            offset = seek;
        } else if started
            && state.repeat.load(Ordering::Acquire)
            && state.finished.load(Ordering::Acquire)
        {
            // Repeat the same immutable buffer without another network read.
            offset = 0;
        } else {
            return Ok(());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pause_seek_and_underrun_do_not_count_as_playback() {
        let s = Control::new(30000, 50, 100);
        let (_done, done) = mpsc::channel();
        let player = Player {
            state: s.clone(),
            done,
        };
        let (recycle, buffers) = Buffers::pair();
        let (tx, rx) = mpsc::sync_channel(2);
        let mut mix = mixer(2, rx, recycle, s.clone());
        let mut out = [1.0_f32; 4];
        mix(&mut out);
        assert!(!player.played());
        assert_eq!(out, [0.; 4]);
        player.toggle();
        player.seek(10000);
        assert_eq!(player.elapsed(), 10000);
        tx.try_send(Block {
            start_ms: 10000.,
            ms_per_frame: 1.,
            samples: Zeroizing::new(vec![0.2, -0.2, 0.4, -0.4]),
        })
        .unwrap();
        mix(&mut out);
        assert!(!player.played());
        s.seek.store(NO_SEEK, Ordering::Release);
        s.position.store(10000, Ordering::Release);
        mix(&mut out);
        assert_eq!(out, [0.; 4]);
        assert!(!player.played());
        player.toggle();
        mix(&mut out);
        assert_eq!(out, [0.1, -0.1, 0.2, -0.2]);
        assert_eq!(player.elapsed(), 10002);
        assert!(player.played());
        tx.try_send(Block {
            start_ms: 10002.,
            ms_per_frame: 1.,
            samples: Zeroizing::new(vec![0.6, -0.6]),
        })
        .unwrap();
        drop(tx);
        mix(&mut out);
        assert!(s.finished.load(Ordering::Acquire));
        assert_eq!(out, [0.3, -0.3, 0., 0.]);
        assert!(buffers.returned.try_recv().is_ok());
    }
    #[test]
    fn native_rate_at_seek_is_sample_exact_and_sanitized() -> Result<()> {
        for channels in [1, 2] {
            let mut r = Resample::from_ms(1);
            let (_, buffers) = Buffers::pair();
            let input: Vec<_> = (0..(2 * FRAMES + 80) * channels)
                .map(|i| match i {
                    91 => f32::NAN,
                    127 => -1.5,
                    192 => f32::INFINITY,
                    _ => i as f32 / 10000.,
                })
                .collect();
            let mut actual = Vec::new();
            for p in input.chunks(2067 * channels) {
                r.convert(48000, channels, p, 1000. / 48000., &buffers, |b| {
                    if actual.is_empty() {
                        assert_eq!(b.start_ms, 1.);
                    }
                    actual.extend_from_slice(&b.samples);
                    Ok(true)
                })?;
            }
            let expected: Vec<_> = input[48 * channels..]
                .chunks_exact(channels)
                .flat_map(|s| [bounded(s[0]), bounded(s[channels - 1])])
                .collect();
            assert_eq!(actual, expected);
        }
        Ok(())
    }
    #[test]
    fn rate_conversion_and_seek_are_continuous_across_packets() -> Result<()> {
        let mut r = Resample::from_ms(500);
        let (recycle, buffers) = Buffers::pair();
        let mut pointer = None;
        let mut n = 0;
        for _ in 0..100 {
            let frames = [0.3; 441];
            r.convert(44100, 1, &frames, 1000. / 48000., &buffers, |b| {
                assert!(b.samples.len() <= FRAMES * 2);
                assert!(b.samples.iter().all(|s| (*s - 0.3).abs() < 1e-5));
                n += b.samples.len() / 2;
                assert_eq!(
                    *pointer.get_or_insert(b.samples.as_ptr()),
                    b.samples.as_ptr()
                );
                recycle.try_send(b.samples).unwrap();
                Ok(true)
            })?;
        }
        assert!(n.abs_diff(24000) <= 1);
        Ok(())
    }
}
