//! Streaming stereo 48 kHz to mono 16 kHz conversion and log-mel features.
//! Keep the history across mixer blocks. Never stretch time at block edges.
use candle_core::{Device, Result, Tensor};
use rayon::prelude::*;
use rustfft::{FftPlanner, num_complex::Complex32};
use std::f32::consts::PI;

pub(super) const WINDOW: usize = 30 * 16_000;
const RADIUS: usize = 48;

pub(super) struct Downsample {
    lowpass: [f32; 2 * RADIUS + 1],
    tail: Vec<f32>,
}
impl Downsample {
    pub fn new() -> Self {
        // Blackman-windowed sinc, 7.25 kHz cutoff before 3:1 decimation.
        let mut lowpass = std::array::from_fn(|i| {
            let n = i as f32 - RADIUS as f32;
            let phase = PI * n / RADIUS as f32;
            let cutoff = 14_500. / 48_000.;
            let sinc = if n == 0. {
                cutoff
            } else {
                (PI * cutoff * n).sin() / (PI * n)
            };
            sinc * (0.42 + 0.5 * phase.cos() + 0.08 * (2. * phase).cos())
        });
        let norm = lowpass.iter().sum::<f32>();
        for x in &mut lowpass {
            *x /= norm
        }
        Self {
            lowpass,
            tail: vec![0.; RADIUS],
        }
    }
    pub fn push(&mut self, block: Option<&[u8]>, output: &mut Vec<f32>) {
        if let Some(bytes) = block {
            self.tail
                .extend(bytes.as_chunks::<4>().0.iter().map(|&[a, b, c, d]| {
                    (i16::from_le_bytes([a, b]) as f32 + i16::from_le_bytes([c, d]) as f32) / 65536.
                }));
        } else {
            self.tail.extend([0.; RADIUS]);
        }
        let mut offset = 0;
        while offset + self.lowpass.len() <= self.tail.len() {
            let input = &self.tail[offset..offset + self.lowpass.len()];
            let mut sums = [0.; 8];
            for (a, b) in input
                .as_chunks::<8>()
                .0
                .iter()
                .zip(self.lowpass.as_chunks::<8>().0)
            {
                for i in 0..8 {
                    sums[i] += a[i] * b[i]
                }
            }
            output.push(sums.iter().sum::<f32>() + input[RADIUS * 2] * self.lowpass[RADIUS * 2]);
            offset += 3;
        }
        self.tail.drain(..offset);
    }
}

const FRAMES: usize = 3000;
const FFT: usize = 400;
const BANDS: usize = FFT / 2 + 1;

pub fn features(samples: &[f32], filters: &[f32]) -> Result<Tensor> {
    let fft = FftPlanner::<f32>::new().plan_fft_forward(FFT);
    let hann: [f32; FFT] =
        std::array::from_fn(|i| 0.5 - 0.5 * (2. * PI * i as f32 / FFT as f32).cos());
    let bins = filters.len() / BANDS;
    let active = filters
        .as_chunks::<BANDS>()
        .0
        .iter()
        .map(|weights| {
            weights
                .iter()
                .copied()
                .enumerate()
                .filter(|&(_, c)| c != 0.)
                .collect::<Vec<_>>()
        })
        .collect::<Vec<_>>();
    let mut mel = vec![-10f32; bins * FRAMES];
    mel.par_chunks_exact_mut(bins).enumerate().for_each_init(
        || vec![Complex32::default(); fft.get_inplace_scratch_len()],
        |scratch, (frame, row)| {
            if frame * 160 >= samples.len() + FFT / 2 {
                return;
            }
            let mut buf = [Complex32::default(); FFT];
            for (i, point) in buf.iter_mut().enumerate() {
                let pos = (frame * 160 + i).abs_diff(FFT / 2);
                point.re = samples.get(pos).copied().unwrap_or_default() * hann[i];
            }
            fft.process_with_scratch(&mut buf, scratch);
            let power: [f32; BANDS] = std::array::from_fn(|i| buf[i].norm_sqr());
            for (bin, values) in row.iter_mut().zip(&active) {
                let value = values.iter().map(|&(k, gain)| power[k] * gain).sum::<f32>();
                *bin = value.max(1e-10).log10();
            }
        },
    );
    let floor = mel.iter().copied().fold(-10f32, f32::max) - 8.;
    for v in &mut mel {
        *v = ((*v).max(floor) + 4.) * 0.25
    }
    Tensor::from_vec(mel, (1, FRAMES, bins), &Device::Cpu)?
        .transpose(1, 2)?
        .contiguous()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn decimation_is_aligned_and_independent_of_block_sizes() {
        let mut input = vec![0u8; 48_002 * 4];
        input[12_000 * 4 + 1] = 64;
        let mut expected = None;
        for n in [48002, 77, 1280] {
            let mut d = Downsample::new();
            let mut output = vec![];
            for block in input.chunks(n * 4) {
                d.push(Some(block), &mut output);
                assert!(d.tail.len() <= RADIUS * 2);
            }
            d.push(None, &mut output);
            assert_eq!(output.len(), 16001);
            assert_eq!(
                output
                    .iter()
                    .enumerate()
                    .max_by(|a, b| a.1.total_cmp(b.1))
                    .unwrap()
                    .0,
                4000
            );
            if let Some(prev) = expected {
                assert_eq!(output, prev)
            }
            expected = Some(output);
        }
    }
}
