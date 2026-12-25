//! Per-clip audio effects. Always clean on the source clock, then stretch
//! stereo together so speed changes preserve voice pitch and channel phase.
use super::{Pcm, Result, cleanup::Cleanup, error};
use std::path::Path;
use wsola::{Error, TimeStretch};

struct Tempo {
    processor: TimeStretch,
    output: Vec<[f32; 2]>,
    pos: usize,
    ready: usize,
    eof: bool,
}

pub struct Audio {
    pcm: Pcm,
    cleanup: Option<Cleanup>,
    tempo: Option<Tempo>,
}

impl Audio {
    pub fn open(path: &Path, track: usize, offset: f64, speed: f64, clean: bool) -> Result<Self> {
        let pcm = Pcm::open(path, track, offset)?;
        let cleanup = clean.then(Cleanup::new);
        let tempo = if (speed - 1.).abs() > 1e-6 {
            let mut processor =
                TimeStretch::new(48000u32.try_into().unwrap(), 2u16.try_into().unwrap())
                    .map_err(error)?;
            processor.set_tempo(speed.clamp(0.25, 4.) as f32);
            let size = processor.min_output_buff_size() / 2;
            Some(Tempo {
                processor,
                output: vec![[0.; 2]; size],
                pos: 0,
                ready: 0,
                eof: false,
            })
        } else {
            None
        };
        Ok(Self {
            pcm,
            cleanup,
            tempo,
        })
    }

    pub fn read(&mut self, out: &mut [[f32; 2]]) -> Result<usize> {
        let mut input = |v: &mut [[f32; 2]]| {
            if let Some(clean) = &mut self.cleanup {
                clean.read(&mut self.pcm, v)
            } else {
                self.pcm.read(v)
            }
        };
        let Some(t) = &mut self.tempo else {
            return input(out);
        };
        let mut written = 0;
        while written < out.len() {
            if t.pos == t.ready {
                match t.processor.pull(t.output.as_flattened_mut()) {
                    Ok(n) => {
                        t.pos = 0;
                        t.ready = n / 2
                    }
                    Err(Error::NotEnoughInput) if t.eof => break,
                    Err(Error::NotEnoughInput) => {
                        let mut block = [[0.; 2]; 960];
                        let n = input(&mut block)?;
                        // Pad a partial window once. The timeline, which knows
                        // the exact output length, trims the final hop.
                        t.processor.push(block.as_flattened());
                        if n < block.len() {
                            t.processor.set_draining();
                            t.eof = true
                        }
                        continue;
                    }
                    Err(e) => return Err(error(e)),
                }
            }
            let n = (t.ready - t.pos).min(out.len() - written);
            out[written..written + n].copy_from_slice(&t.output[t.pos..t.pos + n]);
            written += n;
            t.pos += n;
        }
        Ok(written)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn slow_and_fast_playback_keep_stereo_markers_aligned() {
        let dir = tempfile::tempdir().unwrap();
        let mut writer = crate::wave::Writer::new(dir.path()).unwrap();
        let mut bytes = vec![0; 4 * 96000];
        let mut seed = 19u32;
        for x in bytes[4 * 24000..4 * 72000].as_chunks_mut::<4>().0 {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let v = (seed >> 18) as i16 - 8192;
            x[..2].copy_from_slice(&v.to_le_bytes());
            x[2..].copy_from_slice(&(-v).to_le_bytes());
        }
        writer.append(&bytes).unwrap();
        let file = writer.finish().unwrap();
        for speed in [0.25, 0.5, 0.8, 1., 1.25, 2., 4.] {
            let mut audio = Audio::open(file.path(), 0, 0., speed, false).unwrap();
            let mut out = vec![[0.; 2]; (96000. / speed) as usize];
            let n = audio.read(&mut out).unwrap();
            assert!(n + 1920 >= out.len(), "{speed}x got {n}");
            assert!(out.iter().all(|[l, r]| (l + r).abs() < 0.00001));
            let first = out.iter().position(|[x, _]| x.abs() > 0.01).unwrap();
            let last = out.iter().rposition(|[x, _]| x.abs() > 0.01).unwrap();
            assert!(
                (first as f64 * speed - 24000.).abs() < 3000.,
                "{speed}x starts {first}"
            );
            assert!(
                (last as f64 * speed - 72000.).abs() < 3000.,
                "{speed}x ends {last}"
            );
        }
    }
}
