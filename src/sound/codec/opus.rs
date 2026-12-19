//! Ogg Opus output. Family 0 stays on the mono/stereo fast path. Map the
//! standardized family 1 layouts to stereo before resampling, preserving
//! pre-skip and the final granule position in the original channel count.
//! https://datatracker.ietf.org/doc/html/rfc7845#section-5.1.1.5
use super::*;
use opus_pure::{OpusDecoder, OpusMSDecoder};
pub(super) enum Decoder {
    Simple(Box<OpusDecoder>),
    Multi(Box<OpusMSDecoder>, Mix),
}
impl Decoder {
    pub(super) fn open(head: &OpusHead) -> Result<Self> {
        if head.mapping_family == 0 {
            return Ok(Self::Simple(Box::new(head.decoder(48_000)?)));
        }
        let count = head.channel_count as usize;
        ensure!(
            head.mapping_family == 1 && (1..=8).contains(&count),
            "Неподдерживаемый порядок каналов Opus"
        );
        let multi = Box::new(OpusMSDecoder::new(48_000, count, 1)?);
        let layout = multi.layout();
        ensure!(
            layout.nb_streams == head.stream_count as usize
                && layout.nb_coupled_streams == head.coupled_count as usize
                && layout.mapping == head.channel_mapping,
            "Нестандартное распределение звука Opus"
        );
        Ok(Self::Multi(multi, Mix::new(count, head.output_gain_q8)))
    }
    pub(super) fn decode(&mut self, data: &[u8], out: &mut [f32]) -> Result<usize> {
        Ok(match self {
            Self::Simple(d) => d.decode(data, MAX_PACKET_SAMPLES, out)?,
            Self::Multi(d, _) => d.decode(data, MAX_PACKET_SAMPLES, out)?,
        })
    }
    pub(super) fn channels(&self, source: usize) -> usize {
        match self {
            Self::Simple(_) => source,
            Self::Multi(_, _) => source.min(2),
        }
    }
    pub(super) fn fold<'a>(&self, samples: &'a mut [f32]) -> &'a [f32] {
        match self {
            Self::Simple(_) => samples,
            Self::Multi(_, mix) => mix.fold(samples),
        }
    }
}
pub(super) struct Mix {
    channels: usize,
    weights: [[f32; 2]; 8],
}
impl Mix {
    fn new(channels: usize, q8: i16) -> Self {
        use std::f32::consts::FRAC_1_SQRT_2 as C;
        let left = [1., 0.];
        let right = [0., 1.];
        let center = [C, C];
        let side_l = [3f32.sqrt() * 0.5, 0.5];
        let side_r = [0.5, side_l[0]];
        let rear = [(3f32 / 8.).sqrt(); 2];
        let mut weights = [[0., 0.]; 8];
        let layout: &[[f32; 2]] = match channels {
            1 => &[left],
            2 => &[left, right],
            3 => &[left, center, right],
            4 => &[left, right, side_l, side_r],
            5 => &[left, center, right, side_l, side_r],
            6 => &[left, center, right, side_l, side_r, center],
            7 => &[left, center, right, side_l, side_r, rear, center],
            8 => &[left, center, right, side_l, side_r, side_l, side_r, center],
            _ => unreachable!(),
        };
        let target = if channels <= 4 { 1. } else { 2. };
        let gain = 10f32.powf(q8 as f32 / (20. * 256.)) * target
            / layout.iter().map(|w| w[0]).sum::<f32>();
        for (dst, src) in weights.iter_mut().zip(layout) {
            *dst = [src[0] * gain, src[1] * gain]
        }
        Self { channels, weights }
    }
    fn fold<'a>(&self, samples: &'a mut [f32]) -> &'a [f32] {
        let n = self.channels;
        if n == 1 {
            for v in &mut *samples {
                *v *= self.weights[0][0]
            }
            return samples;
        }
        let frames = samples.len() / n;
        for i in 0..frames {
            let mut stereo = [0., 0.];
            for (&v, &[l, r]) in samples[i * n..i * n + n].iter().zip(&self.weights) {
                stereo[0] += v * l;
                stereo[1] += v * r;
            }
            samples[2 * i..2 * i + 2].copy_from_slice(&stereo)
        }
        &samples[..2 * frames]
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn surround_folds_all_channels_in_place_and_keeps_dialogue_in_both_ears() {
        for n in 3..=8 {
            let mix = Mix::new(n, 0);
            let mut pcm = vec![0.; n * n];
            for i in 0..n {
                pcm[i * n + i] = 1.
            }
            let stereo = mix.fold(&mut pcm);
            assert_eq!(stereo.len(), n * 2);
            assert_eq!(stereo[1], 0.);
            let right = if n == 4 { 1 } else { 2 };
            assert_eq!(stereo[2 * right], 0.);
            assert!((stereo[0] - stereo[2 * right + 1]).abs() < 0.00001);
            if n != 4 {
                assert_eq!(stereo[2], stereo[3]);
            }
            for frame in stereo.as_chunks::<2>().0 {
                assert!(frame[0] + frame[1] > 0.)
            }
            let sum = stereo.iter().step_by(2).sum::<f32>();
            assert!((sum - if n <= 4 { 1. } else { 2. }).abs() < 0.0001);
        }
        let mut pcm = [0., 1., 0., 0., 0., 0.];
        let output = Mix::new(6, 0).fold(&mut pcm);
        assert!((output[0] - 0.374107).abs() < 1e-5);
        assert_eq!(output[0], output[1]);
        let mut mono = [1.];
        assert!((Mix::new(1, -6 * 256).fold(&mut mono)[0] - 0.5011872).abs() < 0.0001);
    }
    #[test]
    fn opus_rejects_inconsistent_or_unbounded_multistream_headers() {
        let mut head = OpusHead::new(2, 48000).unwrap();
        head.mapping_family = 1;
        head.channel_mapping = vec![1, 0];
        assert!(Decoder::open(&head).is_err());
        head.channel_mapping = vec![0, 1];
        assert!(Decoder::open(&head).is_ok());
        head.channel_count = 240;
        assert!(Decoder::open(&head).is_err());
    }
}
