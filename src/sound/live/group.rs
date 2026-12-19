//! Mix speech on the call worker. Each RTP source has its own decoder,
//! timestamp clock and bounded delay. The device callback consumes one ring.
use super::*;
use std::collections::{HashMap, VecDeque};

const BLOCK: usize = 480;
const LIMIT: usize = 16;
const MAX_DELAY: usize = 48 * 240;
const TARGET_MS: usize = 50;
struct Talker {
    decoder: OpusDecoder,
    expected: u64,
    audio: VecDeque<f32>,
    last: Instant,
    gain: f32,
}
impl Talker {
    fn open(now: Instant, ts: u64) -> Result<Self> {
        Ok(Self {
            decoder: OpusDecoder::new(HZ as i32, 1)?,
            expected: ts,
            audio: VecDeque::with_capacity(MAX_DELAY),
            last: now,
            gain: 1.,
        })
    }
    fn push(&mut self, bytes: &[u8], n: usize, buf: &mut [f32]) -> Result<()> {
        let len = self.decoder.decode(bytes, n, buf)?;
        ensure!(len <= MAX_PACKET_SAMPLES, "Неверная длина Opus");
        if self.audio.len() + len > MAX_DELAY {
            // Skip accumulated latency after a stall instead of playing stale speech.
            let excess = (self.audio.len() + len)
                .saturating_sub(48 * 140)
                .min(self.audio.len());
            self.audio.drain(..excess);
        }
        self.audio.extend(buf[..len].iter().copied().map(clean));
        Ok(())
    }
    fn frame(
        &mut self,
        now: Instant,
        ts: u64,
        bytes: &[u8],
        n: usize,
        buf: &mut [f32],
    ) -> Result<()> {
        let Some(gap) = ts.checked_sub(self.expected) else {
            return Ok(());
        };
        if (120..=2880).contains(&gap) && gap.is_multiple_of(120) {
            self.push(&[], gap as usize, buf)?;
        } else if gap > 48 * 250 {
            self.audio.clear();
        }
        self.push(bytes, n, buf)?;
        self.expected = ts.saturating_add(n as u64);
        self.last = now;
        Ok(())
    }
}
impl Drop for Talker {
    fn drop(&mut self) {
        self.audio.make_contiguous().fill(0.);
    }
}
pub(crate) struct GroupMix {
    talkers: HashMap<i32, Talker>,
    scratch: Zeroizing<Vec<f32>>,
    gain: f32,
}
impl Default for GroupMix {
    fn default() -> Self {
        Self {
            talkers: HashMap::new(),
            scratch: Zeroizing::new(vec![0.; MAX_PACKET_SAMPLES]),
            gain: 1.,
        }
    }
}
impl GroupMix {
    pub fn remove(&mut self, id: i32) {
        self.talkers.remove(&id);
    }
    pub fn clear(&mut self) {
        self.talkers.clear();
        self.scratch.fill(0.);
        self.gain = 1.;
    }
    pub fn receive(&mut self, now: Instant, id: i32, ts: u64, packet: &[u8], gain: f32) {
        if id == 0 || packet.len() > 1275 || packet.is_empty() {
            return;
        }
        let Ok(n) = packet::samples_48k(packet) else {
            return;
        };
        if n == 0 || n > MAX_PACKET_SAMPLES {
            return;
        }
        if self.talkers.len() >= LIMIT && !self.talkers.contains_key(&id) {
            if let Some((&old, _)) = self
                .talkers
                .iter()
                .filter(|(_, v)| v.audio.is_empty())
                .min_by_key(|(_, v)| v.last)
            {
                self.remove(old);
            } else {
                return;
            }
        }
        let state = match self.talkers.entry(id) {
            std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
            std::collections::hash_map::Entry::Vacant(e) => {
                let Ok(track) = Talker::open(now, ts) else {
                    return;
                };
                e.insert(track)
            }
        };
        state.gain = if gain.is_finite() {
            gain.clamp(0., 2.)
        } else {
            1.
        };
        if state.frame(now, ts, packet, n, &mut self.scratch).is_err() {
            self.remove(id)
        }
    }
    fn render(&mut self, now: Instant, signal: &mut [f32; BLOCK]) {
        signal.fill(0.);
        self.talkers
            .retain(|_, v| now.saturating_duration_since(v.last) < Duration::from_secs(5));
        for v in self.talkers.values_mut() {
            let count = BLOCK.min(v.audio.len());
            for (dst, s) in signal.iter_mut().zip(v.audio.drain(..count)) {
                *dst += s * v.gain;
            }
        }
        // Fast attack, gradual return to unity. Suppress clicks when joining
        // or dropping a loud participant without attenuating quiet voices.
        let peak = signal.iter().fold(0f32, |p, x| p.max(x.abs()));
        let target = 0.97 / peak.max(0.97);
        self.gain = (self.gain + 0.055).min(target);
        for x in signal {
            *x = clean(*x * self.gain);
        }
    }
}
impl Live {
    pub fn play_group(&mut self, mix: &mut GroupMix, now: Instant) -> Result<()> {
        if !self.enabled.load(Ordering::Relaxed) {
            mix.clear();
            return Ok(());
        }
        let mut signal = [0.; BLOCK];
        let out = &mut self.playback;
        // Follow the physical output clock. Feed at most 60 ms per wakeup.
        for _ in 0..6 {
            if out.sink.slots() <= samples(PLAY_CAP_MS - TARGET_MS, self.rate) {
                break;
            }
            mix.render(now, &mut signal);
            out.converter.process(&signal, |sample| {
                let _ = out.sink.push(sample);
                Ok(())
            })?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample(freq: f32) -> Result<Vec<u8>> {
        let mut enc = OpusEncoder::new(HZ as i32, 1, Application::Voip)?;
        let pcm = (0..960)
            .map(|i| (std::f32::consts::TAU * freq * i as f32 / 48000.).sin() * 0.84)
            .collect::<Vec<f32>>();
        let mut buf = vec![0; MAX_PACKET_BYTES];
        let len = enc.encode(&pcm, 960, &mut buf)?;
        buf.truncate(len);
        Ok(buf)
    }
    #[test]
    fn simultaneous_speakers_independent_clocks_duplicates_loss_and_bounded_mix() -> Result<()> {
        let now = Instant::now();
        let mut mix = GroupMix::default();
        let packets = [sample(400.)?, sample(680.)?, sample(1200.)?];
        for (i, bytes) in packets.iter().enumerate() {
            let id = i as i32 + 1;
            let start = id as u64 * 29561;
            for n in [0, 1, 1, 3, 4] {
                mix.receive(now, id, start + n * 960, bytes, 1.);
            }
            assert_eq!(mix.talkers[&id].audio.len(), 5 * 960);
        }
        let mut signal = [0.; BLOCK];
        let mut power = 0.;
        for _ in 0..10 {
            mix.render(now, &mut signal);
            assert!(signal.iter().all(|s| s.is_finite() && s.abs() <= 0.971));
            power += signal.iter().map(|s| s * s).sum::<f32>();
        }
        assert!(power > 60.);
        mix.render(now, &mut signal);
        assert!(signal.iter().all(|x| *x == 0.));
        for n in 0..28 {
            mix.receive(now, 4, 960 * n, &packets[0], 2.);
            assert!(mix.talkers[&4].audio.len() <= MAX_DELAY);
        }
        mix.remove(4);
        mix.render(now, &mut signal);
        assert!(signal.iter().all(|x| *x == 0.));
        mix.render(now + Duration::from_secs(6), &mut signal);
        assert!(mix.talkers.is_empty());
        Ok(())
    }
    #[test]
    fn limit_and_local_mute_do_not_allow_backlogged_speech() -> Result<()> {
        let packet = sample(520.)?;
        let mut mix = GroupMix::default();
        let now = Instant::now();
        for id in 0..120 {
            mix.receive(now, id, 0, &packet, 1.);
        }
        assert_eq!(mix.talkers.len(), LIMIT);
        mix.clear();
        let mut block = [1.; BLOCK];
        mix.render(now, &mut block);
        assert!(block.iter().all(|x| *x == 0.));
        Ok(())
    }
}
