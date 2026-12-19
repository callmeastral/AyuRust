//! Convert a short decoded part to a 48 kHz mono playout queue. AAC frame
//! boundaries need not coincide with one-second network boundaries.
use crate::sound::{
    AudioData,
    codec::{self, MonoConverter},
};
use anyhow::{Context, Result, ensure};
use std::collections::VecDeque;
use zeroize::Zeroizing;

pub(super) const SECOND: usize = 48_000;
pub(super) const BLOCK: usize = 480;
const MAX_SAMPLES: usize = SECOND + SECOND / 4;
pub(super) type Samples = Zeroizing<Vec<f32>>;

pub(super) fn decode(bytes: Vec<u8>) -> Result<Samples> {
    ensure!(
        (1..=super::parts::LIMIT).contains(&bytes.len()),
        "Повреждён звук трансляции"
    );
    let mut samples = Zeroizing::new(Vec::with_capacity(MAX_SAMPLES));
    let mut converter: Option<(u32, MonoConverter)> = None;
    let mut mono = [0f32; 512];
    codec::decode(AudioData::new(bytes), 0, |_, rate, channels, raw| {
        ensure!(
            (1..=8).contains(&channels) && raw.len().is_multiple_of(channels),
            "Неверный формат каналов эфира"
        );
        if converter.is_none_or(|(old, _)| rate != old) {
            converter = Some((rate, MonoConverter::new(rate)?));
        }
        let (_, output) = converter.as_mut().context("Не удалось настроить звук")?;
        for input in raw.chunks(mono.len() * channels) {
            let used = input.len() / channels;
            for (m, frame) in mono.iter_mut().zip(input.chunks_exact(channels)) {
                *m = frame.iter().sum::<f32>() / channels as f32;
            }
            output.process(&mono[..used], |v| {
                ensure!(
                    samples.len() < MAX_SAMPLES,
                    "Звуковой фрагмент слишком длинный"
                );
                samples.push(v);
                Ok(())
            })?;
            mono[..used].fill(0.);
        }
        Ok(true)
    })?;
    ensure!(!samples.is_empty(), "Нет звука в сегменте");
    Ok(samples)
}

#[derive(Default)]
pub(super) struct Playout {
    carry: VecDeque<f32>,
}
impl Playout {
    pub(super) fn second(&mut self, part: &[f32]) -> Samples {
        // Keep audio packets that straddle the next second. In case of
        // persistent excess, drop the oldest surplus to bound A/V drift.
        if part.is_empty() {
            self.clear();
        }
        self.carry.extend(part);
        let over = self.carry.len().saturating_sub(SECOND + 2400);
        self.carry.drain(..over);
        let n = self.carry.len().min(SECOND);
        let mut result = Zeroizing::new(vec![0.; SECOND]);
        for (slot, value) in result.iter_mut().zip(self.carry.drain(..n)) {
            *slot = value;
        }
        result
    }
    pub(super) fn clear(&mut self) {
        self.carry.make_contiguous().fill(0.);
        self.carry.clear();
    }
}
impl Drop for Playout {
    fn drop(&mut self) {
        self.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn broadcast_packet_boundaries_keep_residual_samples_without_unbounded_delay() {
        let mut out = Playout::default();
        let first = out.second(&vec![0.5; 48128]);
        assert_eq!(first.len(), SECOND);
        let next = out.second(&vec![0.8; 47872]);
        assert!(next[..128].iter().all(|&v| v == 0.5));
        assert!(next[128..].iter().all(|&v| v == 0.8));
        for _ in 0..40 {
            out.second(&vec![0.1; 48128]);
            assert!(out.carry.len() <= 2400);
        }
        assert!(out.second(&[]).iter().all(|&v| v == 0.));
        assert!(out.carry.is_empty());
        assert_eq!(SECOND, 100 * BLOCK);
        assert!(decode(vec![1, 2]).is_err());
    }
}
