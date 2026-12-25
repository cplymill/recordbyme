//! Pull-based stereo audio shared by Studio, waveforms and the editor.
//! The file, decoder and resampler stay on the requesting worker.
mod cleanup;
mod process;
mod rate;
mod source;
use super::{Result, media};
pub(super) use process::Audio;
use rate::Rate;
use source::{Chunk, Source};
use std::path::Path;

fn error(e: impl std::fmt::Display) -> String {
    e.to_string()
}

pub struct Pcm {
    source: Source,
    chunk: Chunk,
    rate: Option<Rate>,
    buffer: Vec<[f32; 2]>,
    // All positions except the unrounded packet clock are stereo frames.
    at: i64,
    want: i64,
    expected: f64,
    eof: bool,
}
impl Pcm {
    pub fn open(path: &Path, stream: usize, start: f64) -> Result<Self> {
        let path = media::local_path(&path.to_string_lossy(), Path::new(""))?;
        if !(media::extension_is(&path, media::VIDEO) || media::extension_is(&path, media::AUDIO))
            || !path.is_file()
            || !start.is_finite()
            || stream >= 256
        {
            return Err("Invalid audio source.".into());
        }
        let source = Source::open(&path, stream, start)?;
        let mut pcm = Self {
            source,
            chunk: Chunk::default(),
            rate: None,
            buffer: vec![],
            at: 0,
            want: (start.max(0.) * 48.).round() as i64,
            expected: 0.,
            eof: false,
        };
        if let Err(e) = pcm.fill() {
            // Decoders can reject a particular profile only after seeing its
            // first packet. Retry via the Windows codec on the same track.
            if !matches!(pcm.source, Source::File(_)) {
                return Err(e);
            }
            let offset = media::Info::probe(&path)?
                .audio_offsets_ms
                .get(stream)
                .copied()
                .unwrap_or(0.);
            pcm.source =
                Source::system(&path, stream, start, offset).map_err(|why| format!("{e} {why}"))?;
            pcm.fill()?;
        }
        Ok(pcm)
    }
    fn fill(&mut self) -> Result<()> {
        self.at += self.buffer.len() as i64;
        self.buffer.clear();
        while self.buffer.is_empty() && !self.eof {
            if !self.source.next(&mut self.chunk)? {
                self.eof = true;
                if let Some(rate) = &mut self.rate {
                    rate.finish(&mut self.buffer)
                }
                break;
            }
            let c = &self.chunk;
            if !(1000..=768000).contains(&c.rate)
                || !(1..=64).contains(&c.channels)
                || !c.samples.len().is_multiple_of(c.channels)
                || !(-604800000.0..=604800000.0).contains(&c.at)
            {
                return Err("Invalid audio packet.".into());
            }
            // Matroska and ASF clocks are often rounded to milliseconds.
            // Ignore jitter but retain real gaps and overlaps.
            if self.rate.as_ref().is_none_or(|r| r.hz != c.rate)
                || (self.expected - c.at).abs() > 3.
            {
                self.at = (c.at * 48.).round() as i64;
                self.expected = c.at;
                self.rate = Some(Rate::new(c.rate));
            }
            self.expected += (c.samples.len() / c.channels) as f64 * 1000. / c.rate as f64;
            self.rate.as_mut().unwrap().append(c, &mut self.buffer);
        }
        Ok(())
    }

    /// Returns the number of stereo frames written. A short read means EOF.
    pub fn read(&mut self, dst: &mut [[f32; 2]]) -> Result<usize> {
        let mut written = 0;
        while written < dst.len() {
            let to = self.at + self.buffer.len() as i64;
            if self.want >= to {
                if self.eof {
                    break;
                }
                self.fill()?;
                continue;
            }
            let remaining = dst.len() - written;
            let count = if self.want < self.at {
                let n = ((self.at - self.want) as usize).min(remaining);
                dst[written..written + n].fill([0.; 2]);
                n
            } else {
                let from = (self.want - self.at) as usize;
                let n = (self.buffer.len() - from).min(remaining);
                dst[written..written + n].copy_from_slice(&self.buffer[from..from + n]);
                n
            };
            self.want += count as i64;
            written += count;
        }
        Ok(written)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ogg_opus_applies_encoder_delay_once_after_seek() {
        // Both files have the same markers. The surround file uses only
        // the center channel, so a channel-order error would lose one side.
        for file in ["preskip.opus", "surround.opus"] {
            let path = crate::rehearsal::fixture(file);
            let info = media::Info::probe(&path).unwrap();
            assert!((info.duration - 2000.).abs() < 1., "{info:?}");
            for (start, at) in [(0., 8600), (1150., 59000 - 1150 * 48)] {
                let mut pcm = Pcm::open(&path, 0, start).unwrap();
                let mut data = vec![[0.; 2]; 96000];
                let n = pcm.read(&mut data).unwrap();
                let marker = data[..n]
                    .iter()
                    .position(|[l, r]| l.abs() > 0.10 && r.abs() > 0.10)
                    .unwrap_or_else(|| panic!("Missing {file} marker"));
                assert!(marker.abs_diff(at) < 12, "expected {at} got {marker}");
                assert_eq!(n, 96000 - (start * 48.) as usize);
            }
        }
    }
    #[test]
    #[ignore = "requires 7 second marker files and matching reference PCM"]
    fn marker_matrix() {
        let root = std::path::PathBuf::from(std::env::var_os("RBM_AUDIO_MARKERS").unwrap());
        let mut failures = Vec::new();
        for file in std::fs::read_dir(&root).unwrap().flatten() {
            let path = file.path();
            if !(media::extension_is(&path, media::VIDEO)
                || media::extension_is(&path, media::AUDIO))
            {
                continue;
            }
            let name = file.file_name().to_str().unwrap().to_owned();
            let truth = std::fs::read(root.join(format!("{name}.pcm"))).unwrap();
            let mut positions = Vec::new();
            for ms in [0, 2100, 6200] {
                let want = truth.as_chunks::<4>().0[ms * 48..]
                    .iter()
                    .position(|&[a, b, _, _]| i16::from_le_bytes([a, b]).unsigned_abs() > 3200)
                    .unwrap_or_else(|| panic!("{name} missing reference marker at {ms}"));
                let mut pcm =
                    Pcm::open(&path, 0, ms as f64).unwrap_or_else(|e| panic!("{name} {ms} {e}"));
                let mut samples = vec![[0.; 2]; 48000];
                let n = pcm.read(&mut samples).unwrap();
                let actual = samples[..n]
                    .iter()
                    .position(|[v, _]| v.abs() > 3200. / 32768.);
                if actual.is_none_or(|x| x.abs_diff(want) > 96) {
                    failures.push((name.clone(), ms))
                }
                positions.push((want, actual.map(|x| x as i64 - want as i64)));
            }
            eprintln!("{name} {positions:?}");
        }
        assert!(failures.is_empty(), "{failures:?}");
    }
    #[test]
    #[ignore = "requires the 1.5 second format compatibility fixtures"]
    fn audio_matrix() {
        let root = std::path::PathBuf::from(std::env::var_os("RBM_FORMAT_FIXTURES").unwrap());
        let mut failures = vec![];
        for entry in std::fs::read_dir(&root).unwrap().flatten() {
            let file = entry.path();
            let name = file.file_name().unwrap().to_str().unwrap();
            if matches!(name, "motion.gif" | "alpha.mkv") {
                continue;
            }
            for start in [0., 1150.] {
                let result = (|| -> Result<usize> {
                    let mut pcm = Pcm::open(&file, 0, start)?;
                    let mut block = [[0.; 2]; 960];
                    let mut frames = 0;
                    while frames < 150000 {
                        let got = pcm.read(&mut block)?;
                        if block[..got]
                            .iter()
                            .flatten()
                            .any(|x| !x.is_finite() || x.abs() > 0.001)
                        {
                            return Err("Unexpected signal in silence fixture.".into());
                        }
                        frames += got;
                        if got < block.len() {
                            break;
                        }
                    }
                    Ok(frames)
                })();
                let wanted = ((1500. - start) * 48.) as usize;
                eprintln!("{name} at {start} ms {result:?} expected {wanted}");
                if !matches!(result,Ok(n) if n.abs_diff(wanted)<4400) {
                    failures.push((name.to_owned(), start, result))
                }
            }
        }
        assert!(failures.is_empty(), "{failures:?}")
    }
}
