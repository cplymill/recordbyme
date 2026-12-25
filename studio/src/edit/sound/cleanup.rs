//! Speech cleanup for recorded tracks. A square-root Hann overlap on each
//! side of the FFT reconstructs the input without changing its length.
use super::{Pcm, Result};
use rustfft::{Fft, FftPlanner, num_complex::Complex32};
use std::{f32::consts::PI, sync::Arc};

const N: usize = 1024;
const HOP: usize = N / 2;

pub(super) struct Cleanup {
    forward: Arc<dyn Fft<f32>>,
    inverse: Arc<dyn Fft<f32>>,
    window: Vec<f32>,
    spectrum: Vec<Complex32>,
    scratch: Vec<Complex32>,
    floor: Vec<[f32; 2]>,
    gain: Vec<[f32; 2]>,
    input: Vec<[f32; 2]>,
    overlap: Vec<[f32; 2]>,
    output: Vec<[f32; 2]>,
    previous: usize,
    pos: usize,
    ready: usize,
    initialized: bool,
}

impl Cleanup {
    pub fn new() -> Self {
        let mut planner = FftPlanner::new();
        let forward = planner.plan_fft_forward(N);
        let inverse = planner.plan_fft_inverse(N);
        let scratch = forward
            .get_inplace_scratch_len()
            .max(inverse.get_inplace_scratch_len());
        Self {
            forward,
            inverse,
            window: (0..N)
                .map(|i| (PI * (i as f32 + 0.5) / N as f32).sin())
                .collect(),
            spectrum: vec![Complex32::default(); N],
            scratch: vec![Complex32::default(); scratch],
            floor: vec![[0.; 2]; HOP + 1],
            gain: vec![[1.; 2]; HOP + 1],
            input: vec![[0.; 2]; N],
            overlap: vec![[0.; 2]; HOP],
            output: vec![[0.; 2]; HOP],
            previous: 0,
            pos: 0,
            ready: 0,
            initialized: false,
        }
    }
    fn step(&mut self, source: &mut Pcm) -> Result<()> {
        self.input.copy_within(HOP.., 0);
        let next = source.read(&mut self.input[HOP..])?;
        self.input[HOP + next..].fill([0.; 2]);
        self.ready = self.previous;
        self.previous = next;
        self.pos = 0;
        for side in 0..2 {
            for ((dst, x), &w) in self.spectrum.iter_mut().zip(&self.input).zip(&self.window) {
                *dst = Complex32::new(x[side] * w, 0.);
            }
            self.forward
                .process_with_scratch(&mut self.spectrum, &mut self.scratch);
            for k in 0..=HOP {
                let p = self.spectrum[k].norm_sqr();
                let floor = &mut self.floor[k][side];
                // Limit the starting noise estimate so speech beginning in
                // the first block never becomes the steady noise profile.
                let quiet = (N as f32 / 2.) * 10f32.powf(-3.8);
                if !self.initialized {
                    *floor = p.min(quiet)
                }
                let update = if p < *floor {
                    0.18
                } else if p < quiet {
                    0.04
                } else {
                    0.001
                };
                *floor += update * (p.min(quiet) - *floor);
                let gain = (1. - 1.6 * *floor / (p + 1e-12)).clamp(0.025, 1.).sqrt();
                let old = &mut self.gain[k][side];
                *old += (gain - *old) * if gain > *old { 0.85 } else { 0.35 };
            }
            for (i, bin) in self.spectrum.iter_mut().enumerate() {
                let k = i.min(N - i);
                let hz = k as f32 * 48000. / N as f32;
                let high_pass = (hz.powi(4) / (hz.powi(4) + 90f32.powi(4))).sqrt();
                let range = k.saturating_sub(2)..(k + 3).min(HOP + 1);
                let smooth = self.gain[range.clone()]
                    .iter()
                    .map(|g| g[side])
                    .sum::<f32>()
                    / range.len() as f32;
                *bin *= smooth * high_pass / N as f32;
            }
            self.inverse
                .process_with_scratch(&mut self.spectrum, &mut self.scratch);
            for i in 0..HOP {
                self.output[i][side] = self.overlap[i][side] + self.window[i] * self.spectrum[i].re;
                self.overlap[i][side] = self.window[i + HOP] * self.spectrum[i + HOP].re;
            }
        }
        self.initialized = true;
        Ok(())
    }
    pub fn read(&mut self, source: &mut Pcm, dst: &mut [[f32; 2]]) -> Result<usize> {
        if !self.initialized {
            self.step(source)?
        }
        let mut written = 0;
        while written < dst.len() {
            if self.pos == self.ready {
                if self.previous == 0 {
                    break;
                }
                self.step(source)?;
            }
            let n = (self.ready - self.pos).min(dst.len() - written);
            dst[written..written + n].copy_from_slice(&self.output[self.pos..self.pos + n]);
            self.pos += n;
            written += n;
        }
        Ok(written)
    }
}
