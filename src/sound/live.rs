//! Audio I/O for calls. The CPAL threads never allocate, wait, or run a codec.
//! All resampling, Opus and timing work runs on the call worker.
use super::codec::MonoConverter;
use super::*;
use opus_pure::{
    Application, MAX_PACKET_BYTES, MAX_PACKET_SAMPLES, OpusDecoder, OpusEncoder, packet,
};
use rtrb::{Consumer, Producer, RingBuffer};
use std::time::Instant;

const HZ: u32 = 48_000;
const FRAME: usize = 960;
const WARMUP_MS: usize = 35;
const PLAY_CAP_MS: usize = 160;
const RECORD_CAP_MS: usize = 100;

fn samples(ms: usize, rate: u32) -> usize {
    rate as usize * ms / 1000
}
fn clean(s: f32) -> f32 {
    if s.is_finite() { s.clamp(-1., 1.) } else { 0. }
}

struct Mixer {
    input: Consumer<f32>,
    rate: u32,
    started: bool,
    enabled: Arc<AtomicBool>,
}
impl Mixer {
    fn render<T: SizedSample + FromSample<f32>>(&mut self, out: &mut [T], channels: usize) {
        out.fill(T::from_sample(0.));
        let buffered = self.input.slots();
        if !self.enabled.load(Ordering::Relaxed) {
            for _ in 0..buffered {
                let _ = self.input.pop();
            }
            self.started = false;
            return;
        }
        if !self.started && buffered < samples(WARMUP_MS, self.rate) {
            return;
        }
        self.started = true;
        // Bound the delay after a stalled output callback.
        if buffered > samples(135, self.rate) {
            for _ in 0..buffered.saturating_sub(samples(60, self.rate)) {
                let _ = self.input.pop();
            }
        }
        for frame in out.chunks_exact_mut(channels) {
            let Ok(s) = self.input.pop() else {
                self.started = false;
                break;
            };
            let sample = T::from_sample(clean(s));
            frame[0] = sample;
            if channels > 1 {
                frame[1] = sample;
            }
        }
    }
}
fn speaker_stream<T: SizedSample + FromSample<f32> + 'static>(
    device: &cpal::Device,
    cfg: cpal::StreamConfig,
    mut mixer: Mixer,
    failed: Arc<AtomicBool>,
) -> Result<cpal::Stream> {
    let channels = cfg.channels as usize;
    Ok(device.build_output_stream(
        cfg,
        move |out: &mut [T], _| mixer.render(out, channels),
        move |e| failed_stream(e, &failed),
        None,
    )?)
}
fn mic_stream<T: SizedSample + 'static>(
    device: &cpal::Device,
    cfg: cpal::StreamConfig,
    mut out: Producer<f32>,
    failed: Arc<AtomicBool>,
) -> Result<cpal::Stream>
where
    f32: FromSample<T>,
{
    let channels = cfg.channels as usize;
    Ok(device.build_input_stream(
        cfg,
        move |raw: &[T], _| {
            for f in raw.chunks_exact(channels) {
                let mix = f.iter().map(|s| s.to_sample::<f32>()).sum::<f32>() / channels as f32;
                if out.push(clean(mix)).is_err() {
                    break;
                }
            }
        },
        move |e| failed_stream(e, &failed),
        None,
    )?)
}

struct Playout {
    converter: MonoConverter,
    sink: Producer<f32>,
    decoder: OpusDecoder,
    next: Option<u64>,
    pcm: Zeroizing<Vec<f32>>,
}
impl Playout {
    fn new(rate: u32, sink: Producer<f32>) -> Result<Self> {
        Ok(Self {
            converter: MonoConverter::between(HZ, rate)?,
            sink,
            decoder: OpusDecoder::new(48000, 1)?,
            next: None,
            pcm: Zeroizing::new(vec![0.; MAX_PACKET_SAMPLES]),
        })
    }
    fn block(&mut self, data: &[u8], n: usize) -> Result<()> {
        let len = self.decoder.decode(data, n, &mut self.pcm)?;
        self.converter.process(&self.pcm[..len], |sample| {
            let _ = self.sink.push(sample);
            Ok(())
        })
    }
    fn frame(&mut self, timestamp: u64, data: &[u8]) -> Result<()> {
        if data.is_empty() || data.len() > 1275 {
            return Ok(());
        }
        let n = packet::samples_48k(data)?;
        if n == 0 || n > MAX_PACKET_SAMPLES {
            return Ok(());
        }
        if let Some(expected) = self.next {
            if timestamp < expected {
                return Ok(());
            }
            let gap = timestamp - expected;
            // Conceal short losses only. Long pauses/mutes must not create a backlog.
            if (120..=2880).contains(&gap) && gap.is_multiple_of(120) {
                self.block(&[], gap as usize)?;
            }
        }
        self.block(data, n)?;
        self.next = Some(timestamp.saturating_add(n as u64));
        Ok(())
    }
}

struct MicrophoneInput {
    _stream: cpal::Stream,
    failed: Arc<AtomicBool>,
    src: Consumer<f32>,
    converter: MonoConverter,
    encoder: OpusEncoder,
    pcm: Zeroizing<Vec<f32>>,
    last: Instant,
}
impl MicrophoneInput {
    fn open() -> Result<Self> {
        let device = cpal::default_host()
            .default_input_device()
            .context("Нет микрофона")?;
        let config = device.default_input_config()?;
        let converter = MonoConverter::new(config.sample_rate())?;
        ensure!(
            (1..=32).contains(&config.channels()),
            "Неподдерживаемый микрофон"
        );
        let (producer, src) = RingBuffer::new(samples(RECORD_CAP_MS, config.sample_rate()));
        let failed = Arc::new(AtomicBool::new(false));
        let state = failed.clone();
        let stream = match config.sample_format() {
            SampleFormat::F32 => mic_stream::<f32>(&device, config.into(), producer, state),
            SampleFormat::I16 => mic_stream::<i16>(&device, config.into(), producer, state),
            SampleFormat::I32 => mic_stream::<i32>(&device, config.into(), producer, state),
            SampleFormat::U16 => mic_stream::<u16>(&device, config.into(), producer, state),
            _ => bail!("Неподдерживаемый микрофон"),
        }?;
        let mut encoder = OpusEncoder::new(48000, 1, Application::Voip)?;
        encoder.bitrate_bps = 32_000;
        stream.play()?;
        Ok(Self {
            _stream: stream,
            failed,
            src,
            converter,
            encoder,
            pcm: Zeroizing::new(Vec::with_capacity(FRAME)),
            last: Instant::now(),
        })
    }
    fn drain(&mut self, mut send: impl FnMut(Vec<u8>, f32) -> Result<()>) -> Result<f32> {
        let n = self.src.slots();
        if n > 0 {
            self.last = Instant::now();
        }
        ensure!(
            !self.failed.load(Ordering::Acquire) && self.last.elapsed() < Duration::from_secs(4),
            "Пропал сигнал микрофона"
        );
        let mut peak = 0f32;
        let mut samples = Zeroizing::new([0f32; 512]);
        let mut remaining = n;
        while remaining > 0 {
            let count = remaining.min(samples.len());
            for s in &mut samples[..count] {
                *s = self.src.pop().unwrap_or_default();
                peak = peak.max(s.abs());
            }
            let (pcm, enc) = (&mut self.pcm, &mut self.encoder);
            self.converter.process(&samples[..count], |v| {
                pcm.push(v);
                if pcm.len() >= FRAME {
                    let mut wire = vec![0; MAX_PACKET_BYTES];
                    let len = enc.encode(pcm, FRAME, &mut wire)?;
                    let level = (pcm.iter().map(|v| v * v).sum::<f32>() / FRAME as f32).sqrt();
                    pcm.fill(0.);
                    pcm.clear();
                    wire.truncate(len);
                    send(wire, level)?;
                }
                Ok(())
            })?;
            remaining -= count;
        }
        Ok(peak)
    }
}

mod group;
pub(crate) use group::GroupMix;

pub(crate) struct Live {
    rate: u32,
    _speaker: cpal::Stream,
    failed: Arc<AtomicBool>,
    enabled: Arc<AtomicBool>,
    playback: Playout,
    mic: Option<MicrophoneInput>,
}
impl Live {
    pub fn open(speaker: bool) -> Result<Self> {
        let device = cpal::default_host()
            .default_output_device()
            .context("Нет устройства вывода")?;
        let cfg = device.default_output_config()?;
        let rate = cfg.sample_rate();
        ensure!(
            (8000..=384000).contains(&rate) && (1..=32).contains(&cfg.channels()),
            "Не поддерживается формат динамиков"
        );
        let (sink, input) = RingBuffer::new(samples(PLAY_CAP_MS, rate));
        let failed = Arc::new(AtomicBool::new(false));
        let enabled = Arc::new(AtomicBool::new(speaker));
        let mixer = Mixer {
            input,
            rate,
            started: false,
            enabled: enabled.clone(),
        };
        let state = failed.clone();
        let stream = match cfg.sample_format() {
            SampleFormat::F32 => speaker_stream::<f32>(&device, cfg.into(), mixer, state),
            SampleFormat::I16 => speaker_stream::<i16>(&device, cfg.into(), mixer, state),
            SampleFormat::I32 => speaker_stream::<i32>(&device, cfg.into(), mixer, state),
            SampleFormat::U16 => speaker_stream::<u16>(&device, cfg.into(), mixer, state),
            _ => bail!("Неподдерживаемый формат звука"),
        }?;
        stream.play()?;
        Ok(Self {
            rate,
            _speaker: stream,
            enabled,
            failed,
            playback: Playout::new(rate, sink)?,
            mic: None,
        })
    }
    pub fn set_speaker(&self, enabled: bool) -> Result<()> {
        ensure!(!self.failed.load(Ordering::Acquire), "Недоступен звук");
        self.enabled.store(enabled, Ordering::Relaxed);
        Ok(())
    }
    /// Called by the broadcast worker in 10 ms steps. Capturing audio is
    /// independent of this output-only operation.
    pub(crate) fn play_pcm(&mut self, block: &[f32], enabled: bool) -> Result<()> {
        self.set_speaker(enabled)?;
        if enabled && self.playback.sink.slots() >= samples(11, self.rate) {
            let out = &mut self.playback;
            out.converter.process(block, |sample| {
                let _ = out.sink.push(sample);
                Ok(())
            })?;
        }
        Ok(())
    }
    pub fn play(&mut self, timestamp: u64, packet: &[u8]) {
        if self.enabled.load(Ordering::Relaxed) {
            let _ = self.playback.frame(timestamp, packet);
        }
    }
    pub fn capture(
        &mut self,
        enabled: bool,
        send: impl FnMut(Vec<u8>, f32) -> Result<()>,
    ) -> Result<f32> {
        if !enabled {
            self.mic = None;
            return Ok(0.);
        }
        if self.mic.is_none() {
            self.mic = Some(MicrophoneInput::open()?);
        }
        self.mic.as_mut().unwrap().drain(send)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sequence(rate: u32) -> Result<()> {
        let (tx, rx) = RingBuffer::new(samples(PLAY_CAP_MS, rate));
        let mut out = Playout::new(rate, tx)?;
        let mut enc = OpusEncoder::new(48000, 1, Application::Voip)?;
        let mut tone = [0f32; FRAME];
        for (i, item) in tone.iter_mut().enumerate() {
            *item = (std::f32::consts::TAU * i as f32 / 60.).sin() * 0.45;
        }
        let mut encoded = [0; MAX_PACKET_BYTES];
        let mut mixer = Mixer {
            rate,
            input: rx,
            started: false,
            enabled: Arc::new(AtomicBool::new(true)),
        };
        let mut scratch = vec![0f32; samples(10, rate) * 2];
        for t in [0, 960, 2880, 2880, 3840] {
            let n = enc.encode(&tone, FRAME, &mut encoded)?;
            out.frame(t, &encoded[..n])?;
            if t == 0 {
                mixer.render(&mut scratch, 2);
                assert!(scratch.iter().all(|&s| s == 0.));
                assert_eq!(mixer.input.slots(), samples(20, rate));
            }
        }
        // One missing packet was concealed and one duplicate was discarded.
        assert_eq!(mixer.input.slots(), samples(100, rate));
        let mut energy = 0.;
        for _ in 0..10 {
            mixer.render(&mut scratch, 2);
            for frame in scratch.as_chunks::<2>().0 {
                assert_eq!(frame[0], frame[1]);
                assert!(frame[0].is_finite() && frame[0].abs() <= 1.);
                energy += frame[0] * frame[0];
            }
        }
        assert!(energy > 5.);
        assert_eq!(mixer.input.slots(), 0);
        mixer.render(&mut scratch, 2);
        assert!(scratch.iter().all(|&s| s == 0.));
        let n = enc.encode(&tone, FRAME, &mut encoded)?;
        out.frame(48000, &encoded[..n])?;
        assert_eq!(mixer.input.slots(), samples(20, rate));
        for i in 1..50 {
            out.frame(48000 + 960 * i, &encoded[..n])?;
        }
        assert_eq!(mixer.input.slots(), samples(PLAY_CAP_MS, rate));
        mixer.render(&mut scratch, 2);
        assert_eq!(mixer.input.slots(), samples(50, rate));
        mixer.enabled.store(false, Ordering::Release);
        mixer.render(&mut scratch, 2);
        assert_eq!(mixer.input.slots(), 0);
        assert!(scratch.iter().all(|&s| s == 0.));
        Ok(())
    }
    #[test]
    fn packet_loss_pause_mute_and_latency_cap_at_supported_rates() {
        std::thread::Builder::new()
            .stack_size(8 * 1024 * 1024)
            .spawn(|| {
                for rate in [44100, 48000, 96000] {
                    sequence(rate).unwrap()
                }
            })
            .unwrap()
            .join()
            .unwrap();
    }
}
