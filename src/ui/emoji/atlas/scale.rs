//! Separable triangle resize for the square 72 px premultiplied sprites.
//! All faces of a given display size share a small table. Process only one
//! horizontal line of intermediate pixels, keeping the working set in L1.
use super::{BYTES, EDGE};
use eframe::egui::{Color32, ColorImage};
use std::sync::OnceLock;

pub(super) const MAX: usize = EDGE * 2;
const BITS: u32 = 12;
const ONE: u32 = 1 << BITS;
const HALF: u32 = (ONE * ONE) / 2;
// A byte multiplied twice by weights whose sum is 2^12 fits in u32,
// including the final round-to-nearest.
const _: () = assert!(255_u64 * (ONE as u64) * (ONE as u64) + (HALF as u64) <= u32::MAX as u64);

struct Span {
    start: usize,
    weights: Box<[u32]>,
}
fn taps(n: usize) -> &'static [Span] {
    static TABLES: [OnceLock<Vec<Span>>; MAX + 1] = [const { OnceLock::new() }; MAX + 1];
    TABLES[n].get_or_init(|| {
        let step = EDGE as f64 / n as f64;
        let radius = step.max(1.);
        (0..n)
            .map(|i| {
                let mid = (i as f64 + 0.5) * step - 0.5;
                let start = (mid - radius + 1.).floor().max(0.) as usize;
                let stop = ((mid + radius).ceil() as usize).min(EDGE);
                let weight = |x: usize| (radius - (x as f64 - mid).abs()).max(0.);
                let sum: f64 = (start..stop).map(weight).sum();
                // Quantize the cumulative distribution so every row preserves
                // full opacity, including kernels truncated at the boundary.
                let (mut total, mut prev) = (0., 0);
                let weights = (start..stop)
                    .map(|x| {
                        total += weight(x);
                        let next = (total * f64::from(ONE) / sum).round() as u32;
                        let w = next - prev;
                        prev = next;
                        w
                    })
                    .collect();
                debug_assert_eq!(prev, ONE);
                Span { start, weights }
            })
            .collect()
    })
}

pub(super) fn render(src: &[u8; BYTES], n: usize) -> ColorImage {
    if n == EDGE {
        return ColorImage::from_rgba_premultiplied([EDGE, EDGE], src);
    }
    let spans = taps(n);
    let mut pixels = Vec::with_capacity(n * n);
    for y in spans {
        let mut row = [0u32; EDGE * 4];
        for (j, &w) in y.weights.iter().enumerate() {
            let offset = (y.start + j) * EDGE * 4;
            let bytes = &src[offset..offset + EDGE * 4];
            for (value, &byte) in row.iter_mut().zip(bytes) {
                *value += w * u32::from(byte);
            }
        }
        let data = row.as_chunks::<4>().0;
        for x in spans {
            let mut pixel = [HALF; 4];
            for (&w, val) in x.weights.iter().zip(&data[x.start..]) {
                for c in 0..4 {
                    pixel[c] += w * val[c];
                }
            }
            let [r, g, b, a] = pixel.map(|v| (v >> (2 * BITS)) as u8);
            pixels.push(Color32::from_rgba_premultiplied(r, g, b, a));
        }
    }
    ColorImage::new([n, n], pixels)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{RgbaImage, imageops};

    #[test]
    fn every_supported_scale_preserves_alpha_and_normalizes_its_edges() {
        for n in 2..=MAX {
            assert_eq!(taps(n).len(), n);
            for span in taps(n) {
                assert!(!span.weights.is_empty());
                assert!(span.start + span.weights.len() <= EDGE);
                assert_eq!(span.weights.iter().sum::<u32>(), ONE);
            }
        }
        for n in [2, 19, 28, 63, 72, 86, 144] {
            for level in [0, 91, 255] {
                let img = render(&[level; BYTES], n);
                assert_eq!(img.resolution(), [n, n]);
                assert!(img.pixels().iter().all(|p| p.to_array() == [level; 4]));
            }
        }
    }
    #[test]
    fn triangle_matches_reference_on_transparent_detail_and_checkerboard() {
        let mut buf = [0; BYTES];
        for (k, p) in buf.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let (x, y) = (k % EDGE, k / EDGE);
            let a = if x < EDGE / 2 {
                (k * 19) as u8
            } else if (x ^ y) & 1 == 0 {
                255
            } else {
                0
            };
            *p = [a, a.min((k * 11) as u8), a / 3, a];
        }
        let original = RgbaImage::from_raw(EDGE as u32, EDGE as u32, buf.to_vec()).unwrap();
        for n in [
            2, 5, 13, 17, 19, 24, 28, 30, 32, 39, 44, 55, 62, 71, 72, 73, 88, 110, 144,
        ] {
            let expected = imageops::resize(
                &original,
                n as u32,
                n as u32,
                imageops::FilterType::Triangle,
            );
            let actual = render(&buf, n);
            assert_eq!(actual.resolution(), [n, n]);
            for (i, (got, want)) in actual.pixels().iter().zip(expected.pixels()).enumerate() {
                let pixel = got.to_array();
                assert!(pixel[..3].iter().all(|c| *c <= pixel[3]));
                assert!(
                    pixel
                        .into_iter()
                        .zip(want.0)
                        .all(|(a, b)| a.abs_diff(b) <= 1),
                    "{n} {i} {got:?} {want:?}"
                );
            }
        }
    }
}
