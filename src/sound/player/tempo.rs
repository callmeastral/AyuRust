//! Streaming waveform-similarity overlap-add (WSOLA).
//! Timing follows the nominal input position. The correlation search only
//! shifts the samples within a window, so pitch matching cannot accumulate
//! timing drift. Both channels always use the same shift.
use super::*;
use zeroize::Zeroize;

#[derive(Default)]
pub(super) struct Tempo(Option<Stretch>);

impl Tempo {
    pub(super) fn push(
        &mut self,
        block: Block,
        speed: u32,
        buffers: &Buffers,
        sink: &mut impl FnMut(Block) -> Result<bool>,
    ) -> Result<bool> {
        if self.0.is_none() && speed == 100 {
            return sink(block);
        }
        let stretch = self
            .0
            .get_or_insert_with(|| Stretch::new(block.start_ms, block.ms_per_frame));
        stretch.samples.extend_from_slice(&block.samples);
        buffers.spare.set(Some(block.samples));
        stretch.render(speed, false, buffers, sink)
    }
    pub(super) fn finish(
        &mut self,
        speed: u32,
        buffers: &Buffers,
        sink: &mut impl FnMut(Block) -> Result<bool>,
    ) -> Result<bool> {
        if let Some(mut s) = self.0.take() {
            s.render(speed, true, buffers, sink)
        } else {
            Ok(true)
        }
    }
}

struct Stretch {
    samples: Zeroizing<Vec<f32>>,
    tail: Zeroizing<Vec<f32>>,
    base: usize,
    cursor: f64,
    start_ms: f64,
    period: f64,
    hop: usize,
    fade: usize,
    radius: usize,
    stride: usize,
}

impl Stretch {
    fn new(start_ms: f64, period: f64) -> Self {
        let frames = |ms: f64| (ms / period).round().max(1.) as usize;
        let hop = frames(20.);
        let fade = frames(10.);
        let radius = frames(9.);
        Self {
            samples: Zeroizing::new(Vec::with_capacity(2 * (4 * hop + FRAMES))),
            tail: Zeroizing::new(Vec::with_capacity(2 * fade)),
            base: 0,
            cursor: 0.,
            start_ms,
            period,
            hop,
            fade,
            radius,
            stride: frames(1. / 12.),
        }
    }

    fn align(&self, center: usize, limit: usize) -> usize {
        let center = center.min(limit);
        if self.tail.is_empty() || limit == 0 {
            return center;
        }
        let lo = center.saturating_sub(self.radius);
        let hi = (center + self.radius).min(limit);
        let frames = (self.tail.len() / 2).min(self.samples.len() / 2 - hi);
        if frames < 4 {
            return center;
        }
        let tail = &self.tail[..2 * frames];
        let power = tail.iter().map(|x| x * x).sum::<f32>();
        if power < frames as f32 * 1e-9 {
            return center;
        }
        // Coarse and fine passes use different decimation factors. The small
        // position penalty prefers short shifts when several periods line up.
        let search = |first: usize, last: usize, step: usize, decimate: usize, initial: usize| {
            let mut best = initial;
            let mut score = f32::NEG_INFINITY;
            let energy = if decimate == 1 {
                power
            } else {
                tail.as_chunks::<2>()
                    .0
                    .iter()
                    .step_by(decimate)
                    .map(|s| s[0] * s[0] + s[1] * s[1])
                    .sum()
            };
            for at in std::iter::once(initial).chain((first..=last).step_by(step)) {
                let src = &self.samples[at * 2..(at + frames) * 2];
                let mut dot = 0.;
                let mut norm = 0.;
                let mut i = 0;
                while i < 2 * frames {
                    dot += src[i] * tail[i] + src[i + 1] * tail[i + 1];
                    norm += src[i] * src[i] + src[i + 1] * src[i + 1];
                    i += 2 * decimate;
                }
                let distance = at.abs_diff(center) as f32 / self.radius as f32;
                let quality = dot / ((energy * norm).sqrt() + 1e-10) - 0.02 * distance * distance;
                if quality > score {
                    score = quality;
                    best = at;
                }
            }
            best
        };
        let coarse = search(lo, hi, self.stride, self.stride, center);
        if self.stride == 1 {
            return coarse;
        }
        search(
            lo.max(coarse.saturating_sub(self.stride)),
            hi.min(coarse + self.stride),
            1,
            1,
            coarse,
        )
    }
    fn compact(&mut self) {
        let keep = (self.cursor.floor() as usize).saturating_sub(self.hop + self.radius);
        let skip = keep.saturating_sub(self.base).min(self.samples.len() / 2);
        if skip == 0 {
            return;
        }
        let len = self.samples.len() - skip * 2;
        self.samples.copy_within(skip * 2.., 0);
        self.samples[len..].zeroize();
        self.samples.truncate(len);
        self.base += skip;
    }
    fn render(
        &mut self,
        speed: u32,
        end: bool,
        buffers: &Buffers,
        sink: &mut impl FnMut(Block) -> Result<bool>,
    ) -> Result<bool> {
        let ratio = speed.clamp(50, 220) as f64 / 100.;
        let frames = self.samples.len() / 2;
        let received = (self.base + frames) as f64;
        while self.cursor < received {
            let remaining = received - self.cursor;
            let needed = (self.hop + self.fade + self.radius) as f64;
            if !end && remaining < needed.max(self.hop as f64 * ratio) + 1. {
                break;
            }
            let count = if end {
                self.hop.min((remaining / ratio).round() as usize)
            } else {
                self.hop
            };
            if count == 0 {
                break;
            }
            let final_block = end && remaining <= (count as f64 + 0.5) * ratio;
            let center = (self.cursor.round() as usize).saturating_sub(self.base);
            let margin = if final_block { 0 } else { self.fade };
            let limit = frames.saturating_sub(count + margin);
            let start = self.align(center, limit);
            let overlap = (self.tail.len() / 2).min(count);
            let mut pcm = buffers.get(count * 2);
            for j in 0..count {
                let src = 2 * (start + j).min(frames - 1);
                if j < overlap {
                    let f = (j + 1) as f32 / (overlap + 1) as f32;
                    let w = f * f * (3. - 2. * f);
                    for ch in 0..2 {
                        let previous = self.tail[2 * j + ch];
                        pcm.push((self.samples[src + ch] - previous) * w + previous);
                    }
                } else {
                    pcm.push(self.samples[src]);
                    pcm.push(self.samples[src + 1]);
                }
            }
            self.tail.zeroize();
            self.tail.clear();
            let next = (start + count).min(frames);
            if !final_block {
                self.tail
                    .extend_from_slice(&self.samples[2 * next..2 * (next + self.fade).min(frames)]);
            }
            let consumed = if final_block {
                remaining
            } else {
                count as f64 * ratio
            };
            let block = Block {
                samples: pcm,
                start_ms: self.start_ms + self.cursor * self.period,
                ms_per_frame: self.period * consumed / count as f64,
            };
            if !sink(block)? {
                return Ok(false);
            }
            self.cursor += consumed;
            if final_block {
                break;
            }
        }
        self.compact();
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const OFFSET: f64 = 375.;
    fn wave(n: usize, hz: f64, rate: usize) -> Vec<f32> {
        (0..n)
            .flat_map(|i| {
                let left = (std::f64::consts::TAU * hz * i as f64 / rate as f64).sin() as f32;
                [left, -0.5 * left]
            })
            .collect()
    }
    fn run(
        input: &[f32],
        rate: usize,
        speed: impl Fn(usize) -> u32,
        packet: usize,
    ) -> Result<Vec<f32>> {
        let mut tempo = Tempo::default();
        let (_, buffers) = Buffers::pair();
        let period = 1000. / rate as f64;
        let mut out = Vec::new();
        let mut expected = OFFSET;
        let mut handler = |block: Block| {
            assert!(!block.samples.is_empty());
            assert!((block.start_ms - expected).abs() < 1e-6);
            expected += block.ms_per_frame * (block.samples.len() / 2) as f64;
            assert!(
                block
                    .samples
                    .iter()
                    .all(|s| s.is_finite() && s.abs() <= 1.00001)
            );
            out.extend_from_slice(&block.samples);
            Ok(true)
        };
        let mut n = 0;
        let mut current = 100;
        for chunk in input.chunks(packet * 2) {
            current = speed(n);
            let block = Block {
                samples: Zeroizing::new(chunk.to_vec()),
                start_ms: OFFSET + period * n as f64,
                ms_per_frame: period,
            };
            assert!(tempo.push(block, current, &buffers, &mut handler)?);
            assert!(
                tempo
                    .0
                    .as_ref()
                    .is_none_or(|s| s.samples.len() <= rate * 2 / 10)
            );
            n += chunk.len() / 2;
        }
        assert!(tempo.finish(current, &buffers, &mut handler)?);
        assert!((expected - OFFSET - n as f64 * period).abs() < 2. * period);
        Ok(out)
    }
    #[test]
    fn tempo_preserves_tone_duration_and_stereo_phase() -> Result<()> {
        let now = std::time::Instant::now();
        for (rate, hz) in [(44100, 220.), (48000, 440.)] {
            let input = wave(rate * 2, hz, rate);
            for speed in [50, 75, 100, 125, 150, 175, 200, 220] {
                let out = run(&input, rate, |_| speed, 719)?;
                let expected = (input.len() as f64 * 50. / speed as f64).round() as usize;
                assert!((out.len() / 2).abs_diff(expected) <= 1);
                assert!(
                    out.as_chunks::<2>()
                        .0
                        .iter()
                        .all(|s| (s[1] + 0.5 * s[0]).abs() < 1e-6)
                );
                let edge = rate / 50 * 2;
                let left: Vec<_> = out[edge..out.len() - edge]
                    .iter()
                    .step_by(2)
                    .copied()
                    .collect();
                let crossings = left.windows(2).filter(|p| p[0] <= 0. && p[1] > 0.).count();
                let observed = crossings as f64 * rate as f64 / left.len() as f64;
                assert!(
                    (observed - hz).abs() < 3.,
                    "{speed}%: expected {hz}, got {observed}"
                );
                assert!(left.windows(2).all(|p| (p[0] - p[1]).abs() < 0.1));
                if speed == 100 {
                    assert_eq!(out, input);
                }
            }
        }
        eprintln!("Tempo checks for 32 s of input took {:?}", now.elapsed());
        Ok(())
    }
    #[test]
    fn arbitrary_packet_edges_silence_and_short_clips() -> Result<()> {
        let rate = 48000;
        for n in [0, 1, 3, 8, 479, 480, 960, 1400, 1920, 1932, 4097, 16000] {
            let mut data = vec![0.; 2 * n];
            let a = run(&data, rate, |_| 50, 513)?;
            assert_eq!(a, vec![0.; 4 * n]);
            if n > 0 {
                data[n] = 1.;
            }
            let b = run(&data, rate, |_| 175, 151)?;
            let c = run(&data, rate, |_| 175, 2048)?;
            assert_eq!(b, c);
        }
        Ok(())
    }
    #[test]
    fn live_change_and_cancel() -> Result<()> {
        let rate = 48000;
        let input = wave(rate * 4, 350., rate);
        let out = run(&input, rate, |n| [100, 200, 75, 100][n / rate], 960)?;
        assert!(
            (out.len() / 2).abs_diff((rate as f64 * (2. + 0.5 + 4. / 3.)) as usize) < rate / 10
        );
        let mut tempo = Tempo::default();
        let (_, buffers) = Buffers::pair();
        let block = Block {
            samples: Zeroizing::new(input[..2 * FRAMES].to_vec()),
            start_ms: 0.,
            ms_per_frame: 1000. / rate as f64,
        };
        assert!(!tempo.push(block, 150, &buffers, &mut |_| Ok(false))?);
        Ok(())
    }
}
