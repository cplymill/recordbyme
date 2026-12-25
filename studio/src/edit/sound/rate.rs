//! Stereo conversion on an integer clock. The common recording rate has a
//! direct path. Other rates use a windowed low-pass sinc with retained history.
use super::source::Chunk;
use std::f64::consts::PI;

const TAPS: usize = 48;
const HALF: usize = TAPS / 2;
const PHASES: usize = 256;
const OUT: u64 = 48000;

pub(super) struct Rate {
    pub hz: u32,
    samples: Vec<[f32; 2]>,
    phase: u64,
    filters: Vec<[f32; TAPS]>,
}

impl Rate {
    pub fn new(hz: u32) -> Self {
        let filters = if hz == 48000 {
            vec![]
        } else {
            let cutoff = (48000. / hz as f64).min(1.) * 0.955;
            (0..=PHASES)
                .map(|p| {
                    let mut coeff = std::array::from_fn(|i| {
                        let offset = (i + 1) as f64 - HALF as f64 - p as f64 / PHASES as f64;
                        let z = offset * PI * cutoff;
                        let x = PI * offset / HALF as f64;
                        let window = 0.42 + 0.5 * x.cos() + 0.08 * (2. * x).cos();
                        (window * if z == 0. { 1. } else { z.sin() / z }) as f32
                    });
                    let sum = coeff.iter().sum::<f32>();
                    for v in &mut coeff {
                        *v /= sum;
                    }
                    coeff
                })
                .collect()
        };
        Self {
            hz,
            samples: vec![[0., 0.]; HALF - 1],
            phase: 0,
            filters,
        }
    }

    pub fn append(&mut self, chunk: &Chunk, out: &mut Vec<[f32; 2]>) {
        let frames = chunk.samples.chunks_exact(chunk.channels).map(stereo);
        if self.hz == 48000 {
            out.extend(frames);
            return;
        }
        self.samples.extend(frames);
        self.convert(out);
    }

    pub fn finish(&mut self, out: &mut Vec<[f32; 2]>) {
        if self.hz == 48000 {
            return;
        }
        self.samples.extend_from_slice(&[[0.; 2]; HALF]);
        self.convert(out);
    }

    fn convert(&mut self, out: &mut Vec<[f32; 2]>) {
        while (self.phase / OUT) as usize + TAPS <= self.samples.len() {
            let first = (self.phase / OUT) as usize;
            let phase = ((self.phase % OUT * PHASES as u64 + OUT / 2) / OUT) as usize;
            let weights = &self.filters[phase];
            let (mut l, mut r) = (0., 0.);
            for (v, &[a, b]) in weights.iter().zip(&self.samples[first..first + TAPS]) {
                l += v * a;
                r += v * b;
            }
            out.push([l, r]);
            self.phase += self.hz as u64;
        }
        let used = (self.phase / OUT) as usize;
        self.samples.drain(..used);
        self.phase -= used as u64 * OUT;
    }
}

fn stereo(frame: &[f32]) -> [f32; 2] {
    use std::f32::consts::FRAC_1_SQRT_2 as G;
    let mono = |v: f32| [v * G; 2];
    let mixed = match *frame {
        [] => [0.; 2],
        [v] => mono(v),
        [l, r] => [l, r],
        [l, r, c] => [l + G * c, r + G * c],
        [l, r, bl, br] => [l + G * bl, r + G * br],
        [l, r, c, bl, br] => [l + G * (c + bl), r + G * (c + br)],
        // Canonical speaker order, with no low-frequency effects feed in
        // the stereo mix. Keep front-center dialogue on both sides.
        [l, r, c, _, bc, sl, sr] => [l + G * (c + sl) + 0.5 * bc, r + G * (c + sr) + 0.5 * bc],
        [l, r, c, _, bl, br, ref more @ ..] => {
            let mut pair = [l + G * (c + bl), r + G * (c + br)];
            for (i, &v) in more.iter().enumerate() {
                pair[i % 2] += G * v
            }
            pair
        }
    };
    mixed.map(|v| if v.is_finite() { v } else { 0. })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn packet_boundaries_do_not_change_sample_positions() {
        for hz in [8000u32, 16000, 22050, 44100, 48000, 96000, 192000] {
            let input: Vec<_> = (0..hz).map(|i| if i == hz / 2 { 1. } else { 0. }).collect();
            let render = |n| {
                let mut out = vec![];
                let mut rate = Rate::new(hz);
                for s in input.chunks(n) {
                    rate.append(
                        &Chunk {
                            at: 0.,
                            samples: s.to_vec(),
                            rate: hz,
                            channels: 1,
                        },
                        &mut out,
                    )
                }
                rate.finish(&mut out);
                out
            };
            let out = render(997);
            assert_eq!(out.len(), 48000, "{hz}");
            assert!(out == render(8192));
            let marker = out
                .iter()
                .enumerate()
                .max_by(|a, b| a.1[0].total_cmp(&b.1[0]))
                .unwrap()
                .0;
            assert_eq!(marker, 24000);
        }
    }
}
