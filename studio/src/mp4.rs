//! Stream-copy H.264 and AAC without re-encoding. Live MP4s flush closed
//! GOPs as moof/mdat pairs. Editor exports know the frame count in advance
//! and reserve a bounded space for a fast-start sample table.
mod boxes;
use crate::{flv::Tag, foundation::encode::Quality, stream::AUDIO_CONFIG};
use bytes::Bytes;
use std::{
    fs::File,
    io::{self, Result, Seek, SeekFrom, Write},
};

struct Sample {
    offset: u64,
    size: u32,
    key: bool,
}
struct Movie {
    q: Quality,
    label: String,
    audio_kbps: u32,
    avc: Bytes,
    fragmented: bool,
    index: [Vec<Sample>; 2],
    counts: [u64; 2],
    sequence: u32,
    part: [Vec<(bool, Bytes)>; 2],
    fragments: Vec<(u64, u64)>,
}

pub struct Writer {
    file: File,
    movie: Movie,
    header: u64,
    pending: u32,
    position: u64,
}

fn invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "Missing or invalid MP4 video or audio data.",
    )
}

impl Writer {
    pub fn live(file: File, q: Quality, audio: Option<&str>) -> Result<Self> {
        Self::new(file, q, audio, None)
    }
    pub fn export(file: File, q: Quality, audio: bool, frames: u64) -> Result<Self> {
        Self::new(file, q, audio.then_some("RES Producer"), Some(frames))
    }
    fn new(mut file: File, q: Quality, audio: Option<&str>, frames: Option<u64>) -> Result<Self> {
        if !(1..=240).contains(&q.fps)
            || q.width == 0
            || q.width > 16384
            || q.height == 0
            || q.height > 16384
            || audio.is_some_and(|v| v.len() > 128)
        {
            return Err(invalid());
        }
        // The caller owns a fresh recording file or disposable export stage.
        file.rewind()?;
        let mut header = 0;
        let mut position = 0;
        if let Some(n) = frames {
            if n > u32::MAX as u64 {
                return Err(invalid());
            }
            let blocks = if audio.is_some() {
                (n * 48000).div_ceil(1024 * u64::from(q.fps))
            } else {
                0
            };
            header = 4096 + n * 16 + blocks * 12;
            if header > u32::MAX as u64 {
                return Err(invalid());
            }
            position = header + 16;
            file.seek(SeekFrom::Start(position))?;
        }
        let movie = Movie {
            q,
            label: audio.unwrap_or_default().to_owned(),
            audio_kbps: if audio.is_none() {
                0
            } else if frames.is_some() {
                192
            } else {
                128
            },
            avc: Bytes::new(),
            fragmented: frames.is_none(),
            counts: [0, 0],
            index: Default::default(),
            sequence: 1,
            part: Default::default(),
            fragments: vec![],
        };
        Ok(Self {
            file,
            movie,
            header,
            pending: 0,
            position,
        })
    }
    pub fn push(&mut self, t: &Tag) -> Result<()> {
        let offset = if t.video { 5 } else { 2 };
        if t.data.len() <= offset || t.data.len() > 256 * 1024 * 1024 {
            return Err(invalid());
        }
        let data = t.data.slice(offset..);
        if t.data[1] == 0 {
            if t.video {
                if data.len() < 7 || data[0] != 1 || self.movie.counts[0] != 0 {
                    return Err(invalid());
                }
                self.movie.avc = data;
                if self.movie.fragmented {
                    let init = boxes::init(&self.movie);
                    self.file.write_all(&init)?;
                    self.header = init.len() as u64;
                    self.position = self.header;
                }
            } else if data.as_ref() != AUDIO_CONFIG {
                return Err(invalid());
            }
            return Ok(());
        }
        if self.movie.avc.is_empty() || t.data[1] != 1 || !t.video && self.movie.audio_kbps == 0 {
            return Err(invalid());
        }
        let key = !t.video || t.is_keyframe();
        if self.movie.counts[0] == 0 && (!t.video || !key) {
            return Err(invalid());
        }
        let track = usize::from(!t.video);
        let size = data.len() as u32;
        if self.movie.fragmented {
            if t.is_keyframe() && !self.movie.part[0].is_empty() {
                self.flush_part()?
            }
            self.pending = self
                .pending
                .checked_add(size)
                .filter(|&len| len < 512 * 1024 * 1024)
                .ok_or_else(invalid)?;
            if self.movie.part[track].len() > 8192 {
                return Err(invalid());
            }
            self.movie.part[track].push((key, data));
        } else {
            self.file.write_all(&data)?;
            self.movie.index[track].push(Sample {
                offset: self.position,
                size,
                key,
            });
            self.position += u64::from(size);
        }
        self.movie.counts[track] += 1;
        Ok(())
    }
    fn flush_part(&mut self) -> Result<()> {
        let m = &mut self.movie;
        if m.part[0].is_empty() {
            return Err(invalid());
        }
        let base = boxes::fragment(m, 0).len() + 8;
        let bytes = boxes::fragment(m, base as u32);
        let time = (m.counts[0] - m.part[0].len() as u64) * 1000;
        m.fragments.push((time, self.position));
        self.file.write_all(&bytes)?;
        self.file.write_all(&(self.pending + 8).to_be_bytes())?;
        self.file.write_all(b"mdat")?;
        for track in &mut m.part {
            for (_, data) in track.drain(..) {
                self.file.write_all(&data)?
            }
        }
        self.position += u64::from(self.pending) + base as u64;
        self.file.flush()?;
        m.sequence += 1;
        self.pending = 0;
        Ok(())
    }
    pub fn finish(mut self) -> Result<()> {
        if self.movie.counts[0] == 0 || self.movie.audio_kbps > 0 && self.movie.counts[1] == 0 {
            return Err(invalid());
        }
        if self.movie.fragmented {
            self.flush_part()?;
            self.file.write_all(&boxes::random_access(&self.movie))?;
        }
        let init = boxes::init(&self.movie);
        let free = self
            .header
            .checked_sub(init.len() as u64)
            .ok_or_else(invalid)?;
        if self.movie.fragmented && free != 0 || !self.movie.fragmented && free < 8 {
            return Err(invalid());
        }
        self.file.rewind()?;
        self.file.write_all(&init)?;
        if !self.movie.fragmented {
            self.file.write_all(&(free as u32).to_be_bytes())?;
            self.file.write_all(b"free")?;
            self.file.seek(SeekFrom::Start(self.header))?;
            self.file.write_all(&1_u32.to_be_bytes())?;
            self.file.write_all(b"mdat")?;
            self.file
                .write_all(&(self.position - self.header).to_be_bytes())?;
        }
        self.file.sync_all()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        foundation::{Reader, encode::Codec},
        stream::Stream,
    };
    fn write(q: Quality, codec: Codec, live: bool, audio: bool) -> Result<()> {
        let work = tempfile::tempdir()?;
        let dir = std::env::var_os("RBM_MP4_OUT")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| work.path().to_owned());
        let path = dir.join(format!("test-{codec:?}-{live}-{audio}.mp4"));
        let mut encoder = if live {
            Stream::new(codec, q, audio.then_some(128))?
        } else {
            Stream::tuned(
                codec,
                q,
                audio.then_some(192),
                crate::foundation::encode::Preset::Balanced,
            )?
        };
        let file = File::create_new(&path)?;
        let frames = q.fps as u64 * 3;
        let mut movie = if live {
            Writer::live(file, q, audio.then_some("RES Producer (system)"))?
        } else {
            Writer::export(file, q, audio, frames)?
        };
        let n = (q.width * q.height) as usize;
        let mut yuv = vec![128; n * 3 / 2];
        let pcm = vec![0; 192000 / q.fps as usize];
        for i in 0..frames {
            yuv[..n].fill((16 + i % 200) as u8);
            for tag in encoder.frame(&yuv, &pcm)? {
                movie.push(&tag)?
            }
        }
        for tag in encoder.finish()? {
            movie.push(&tag)?
        }
        movie.finish()?;
        let reader = Reader::file(&path).map_err(io::Error::other)?;
        let duration = reader.duration_ms().map_err(io::Error::other)?;
        eprintln!("{codec:?} live {live} audio {audio}: {duration} ms");
        assert!((duration - 3000.).abs() <= 23.);
        Ok(())
    }
    #[test]
    fn windows_opens_fast_start_and_live_recordings() -> Result<()> {
        for live in [false, true] {
            for audio in [true, false] {
                write(Quality::new(160, 90, 30, 400), Codec::Cpu, live, audio)?
            }
        }
        Ok(())
    }
    #[test]
    #[ignore = "encodes moving 1080p60 color bars with each Rust export preset and checks every decoded picture"]
    fn software_color_and_motion() -> Result<()> {
        use crate::foundation::{decode::Track, encode::Preset, pixels::Converter};
        let work = tempfile::tempdir()?;
        let dir = std::env::var_os("RBM_MP4_OUT")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| work.path().to_owned());
        let q = Quality::PRESETS[3];
        let (width, height) = (q.width as usize, q.height as usize);
        let mut frame = vec![128; width * height * 3 / 2];
        let mut converter = Converter::default();
        let mut rgb = vec![];
        for preset in [Preset::Fast, Preset::Balanced, Preset::Quality] {
            let path = dir.join(format!("Motion-{preset:?}.mp4"));
            let mut encoder = Stream::tuned(Codec::Cpu, q, None, preset)?;
            let mut movie = Writer::export(File::create_new(&path)?, q, false, 60)?;
            let start = std::time::Instant::now();
            for i in 0..60 {
                let x = 32 + 30 * i;
                let (luma, chroma) = frame.split_at_mut(width * height);
                // Limited-range BT.709 red bar against a blue field.
                for row in luma.chunks_exact_mut(width) {
                    row.fill(32);
                    row[x..x + 96].fill(63);
                }
                for row in chroma.chunks_exact_mut(width) {
                    row.as_chunks_mut::<2>().0.fill([240, 118]);
                    row[x..x + 96].as_chunks_mut::<2>().0.fill([102, 240]);
                }
                for tag in encoder.frame(&frame, &[])? {
                    movie.push(&tag)?;
                }
            }
            for tag in encoder.finish()? {
                movie.push(&tag)?;
            }
            movie.finish()?;
            eprintln!("{preset:?} 1080p60 encoded in {:?}", start.elapsed());
            let mut video = Track::video(&path).map_err(io::Error::other)?;
            let mut count = 0;
            while let Some((_, sample)) = video.read().map_err(io::Error::other)? {
                converter
                    .rgba(&video.format, &sample, Some([q.width, q.height]), &mut rgb)
                    .map_err(io::Error::other)?;
                let x = 32 + 30 * count;
                let colors = &rgb.as_chunks::<4>().0[width * (height / 2)..];
                let red = |[r, g, b, _]: [u8; 4]| r > 215 && g < 40 && b < 40;
                let blue = |[r, g, b, _]: [u8; 4]| b > 215 && g < 40 && r < 40;
                assert!(
                    blue(colors[x - 10]) && red(colors[x + 48]) && blue(colors[x + 106]),
                    "{preset:?} frame {count}"
                );
                count += 1;
            }
            assert_eq!(count, 60);
        }
        Ok(())
    }
    #[test]
    #[ignore = "requires supported encoding hardware"]
    fn hardware_fast_start_and_live_recordings() -> Result<()> {
        let q = Quality::PRESETS[3];
        let codec = crate::stream::detect(q);
        assert_ne!(codec, Codec::Cpu);
        for live in [false, true] {
            write(q, codec, live, true)?
        }
        Ok(())
    }
}
