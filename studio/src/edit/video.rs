//! File video on the presentation clock. Keep one frame of lookahead, so
//! seeking into a hold selects the same picture as sequential playback.
mod matroska;
mod planes;
mod software;
use super::{
    Result,
    media::{Info, extension_is},
};
use crate::foundation::{
    decode::Track,
    pixels::{Converter, pixel_bytes},
};
use fast_image_resize::{
    FilterType, MulDiv, PixelType, ResizeAlg, ResizeOptions, Resizer,
    images::{Image, ImageRef},
};
use image::{AnimationDecoder, codecs::gif::GifDecoder};
use std::{
    fs::File,
    io::BufReader,
    path::{Path, PathBuf},
};
use windows::Win32::Media::MediaFoundation::{IMFMediaType, IMFSample};

enum Picture {
    Native(IMFSample, IMFMediaType),
    Rgba(Vec<u8>, [u32; 2]),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Backend {
    Accelerated,
    Windows,
    Rust,
}
enum Input {
    Native(Track),
    Gif(image::Frames<'static>, f64),
    Software(Box<software::Reader>),
}

fn error(e: impl std::fmt::Display) -> String {
    e.to_string()
}
impl Input {
    fn open(path: &Path, backend: Backend) -> Result<Self> {
        match backend {
            Backend::Accelerated => Track::accelerated(path).map(Self::Native).map_err(error),
            Backend::Windows => Track::video(path).map(Self::Native).map_err(error),
            Backend::Rust if extension_is(path, &["gif"]) => {
                let file = BufReader::new(File::open(path).map_err(error)?);
                Ok(Self::Gif(
                    GifDecoder::new(file).map_err(error)?.into_frames(),
                    0.,
                ))
            }
            Backend::Rust => software::Reader::open(path).map(|r| Self::Software(Box::new(r))),
        }
    }
    fn next(&mut self) -> Result<Option<(f64, Picture)>> {
        match self {
            Self::Native(t) => Ok(t
                .read()
                .map_err(error)?
                .map(|(pts, s)| (pts as f64 / 10_000., Picture::Native(s, t.format.clone())))),
            Self::Gif(frames, ms) => {
                let Some(frame) = frames.next().transpose().map_err(error)? else {
                    return Ok(None);
                };
                let pts = *ms;
                let (n, d) = frame.delay().numer_denom_ms();
                *ms += if n == 0 {
                    100.
                } else {
                    n as f64 / d.max(1) as f64
                };
                let image = frame.into_buffer();
                let size = [image.width(), image.height()];
                Ok(Some((pts, Picture::Rgba(image.into_raw(), size))))
            }
            Self::Software(m) => m.next(),
        }
    }
}

struct Playback {
    next: Option<(f64, Picture)>,
    input: Input,
    zero: f64,
}

impl Playback {
    fn open(path: &Path, delay: f64, backend: Backend) -> Result<Self> {
        let mut input = Input::open(path, backend)?;
        let first = input.next()?.ok_or("This video has no decodable frames.")?;
        let zero = first.0 - delay;
        Ok(Self {
            input,
            zero,
            next: Some(first),
        })
    }

    fn seek(&mut self, ms: f64) -> bool {
        let Input::Native(track) = &mut self.input else {
            return false;
        };
        // Request preroll before the target. Some splitters return the first
        // frame after a seek instead of the preceding keyframe. Reopen and
        // scan from the beginning if the returned frame skipped our target.
        self.next = None;
        let from = if ms < 750. {
            0.
        } else {
            (ms + self.zero - 750.).max(0.)
        };
        if track.seek(from).is_err() {
            return false;
        }
        if let Ok(Some(next)) = self.input.next()
            && next.0 - self.zero <= ms + 0.001
        {
            self.next = Some(next);
            true
        } else {
            false
        }
    }
}

pub struct Decoder {
    path: PathBuf,
    size: [u32; 2],
    info: Info,
    player: Option<Playback>,
    backend: Backend,
    converter: Converter,
    resizer: Resizer,
    decoded: Vec<u8>,
    frame: Vec<u8>,
    index: Option<u64>,
}
impl Decoder {
    pub fn new(path: &Path, size: [u32; 2], info: &Info) -> Self {
        Self {
            path: path.to_owned(),
            size,
            info: info.clone(),
            player: None,
            backend: if extension_is(path, &["gif"]) {
                Backend::Rust
            } else {
                Backend::Accelerated
            },
            converter: Default::default(),
            resizer: Resizer::new(),
            decoded: vec![],
            frame: vec![],
            index: None,
        }
    }

    pub fn frame(&mut self, ms: f64) -> Result<&[u8]> {
        let fps = self.info.fps.clamp(1., 120.);
        let target = (ms.max(0.) * fps / 1000. + 1e-6).floor() as u64;
        if !ms.is_finite() || ms > self.info.duration + 1000. / fps {
            return Err("Video ended before this position.".into());
        }
        if self.index == Some(target) {
            return Ok(&self.frame);
        }
        pixel_bytes(self.size)?;
        // A device can accept a track and fail later, even on the first
        // surface transfer. Retry the same instant on an independent reader.
        let mut system_error = None;
        while let Err(reason) = self.decode_at(target, fps) {
            self.index = None;
            self.player = None;
            self.backend = match self.backend {
                Backend::Accelerated => Backend::Windows,
                Backend::Windows => {
                    system_error = Some(reason);
                    Backend::Rust
                }
                Backend::Rust => {
                    return Err(match system_error {
                        Some(e) => format!("Could not decode this video. {reason} {e}"),
                        None => reason,
                    });
                }
            };
        }
        Ok(&self.frame)
    }
    fn decode_at(&mut self, target: u64, fps: f64) -> Result<()> {
        let backwards = self.index.is_some_and(|last| last > target);
        let at = target as f64 * 1000. / fps;
        let far = target.saturating_sub(self.index.unwrap_or(0)) > 60;
        if self.player.is_none() {
            self.player = Some(Playback::open(
                &self.path,
                self.info.video_delay_ms,
                self.backend,
            )?)
        }
        let player = self.player.as_mut().unwrap();
        if backwards || far && matches!(player.input, Input::Native(_)) {
            if !player.seek(at) {
                *player = Playback::open(&self.path, self.info.video_delay_ms, self.backend)?;
            }
            self.index = None;
        }
        let mut selected = None;
        while let Some((pts, _)) = &player.next {
            let index = ((*pts - player.zero).max(0.) * fps / 1000.).round() as u64;
            if index > target && (selected.is_some() || self.index.is_some()) {
                break;
            }
            selected = player.next.take().map(|(_, p)| p);
            player.next = player.input.next()?;
        }
        if let Some(picture) = selected {
            self.render(picture)?;
        } else if self.index.is_none() {
            return Err("No frame at this position.".into());
        }
        self.index = Some(target);
        Ok(())
    }

    fn render(&mut self, picture: Picture) -> Result<()> {
        let angle = self.info.rotation;
        let mut size = match picture {
            Picture::Native(sample, format) => {
                let mut coded = [self.info.width, self.info.height];
                if angle % 180 == 90 {
                    coded.swap(0, 1)
                }
                self.converter
                    .rgba(&format, &sample, Some(coded), &mut self.decoded)?
            }
            Picture::Rgba(pixels, size) => {
                self.decoded = pixels;
                premultiply(size, &mut self.decoded)?;
                size
            }
        };
        if angle != 0 {
            let image =
                image::RgbaImage::from_raw(size[0], size[1], std::mem::take(&mut self.decoded))
                    .ok_or("Invalid rotated video size.")?;
            use image::imageops::*;
            let rotated = match angle {
                90 => rotate90(&image),
                180 => rotate180(&image),
                270 => rotate270(&image),
                _ => image,
            };
            size = [rotated.width(), rotated.height()];
            self.decoded = rotated.into_raw();
        }
        if size == self.size {
            std::mem::swap(&mut self.decoded, &mut self.frame);
        } else {
            self.frame.resize(pixel_bytes(self.size)?, 0);
            let src =
                ImageRef::new(size[0], size[1], &self.decoded, PixelType::U8x4).map_err(error)?;
            let mut dst =
                Image::from_slice_u8(self.size[0], self.size[1], &mut self.frame, PixelType::U8x4)
                    .map_err(error)?;
            let opts = ResizeOptions::new()
                .resize_alg(ResizeAlg::Convolution(FilterType::Bilinear))
                .use_alpha(false);
            self.resizer.resize(&src, &mut dst, &opts).map_err(error)?;
        }
        Ok(())
    }
}

fn premultiply([w, h]: [u32; 2], rgba: &mut [u8]) -> Result<()> {
    // GIF and lossless files can carry straight alpha. Convert exactly once
    // before interpolating or sampling with tiny-skia.
    let mut pixels = Image::from_slice_u8(w, h, rgba, PixelType::U8x4).map_err(error)?;
    MulDiv::default()
        .multiply_alpha_inplace(&mut pixels)
        .map_err(error)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rust_decoders_handle_b_frames_deep_color_and_transparency() {
        for name in [
            "reordered-10bit.mp4",
            "rgb-lossless.mkv",
            "main10.mp4",
            "multi-frame.webm",
            "alpha444.mov",
        ] {
            let path = crate::rehearsal::fixture(name);
            let info = Info::probe(&path).unwrap();
            let mut video = Decoder::new(&path, [96, 54], &info);
            video.backend = Backend::Rust;
            let mut pictures = vec![];
            let expected = if name == "alpha444.mov" { 2 } else { 12 };
            for i in 0..expected {
                let ms = i as f64 * 1000. / expected as f64;
                let pixels = video
                    .frame(ms)
                    .unwrap_or_else(|e| panic!("{name} {ms} {e}"));
                if expected == 2 {
                    let [r, g, b, a] = pixels.as_chunks::<4>().0[0];
                    assert!(
                        (120..=136).contains(&a) && r <= a && r > 110 && g > 20 && b < 20,
                        "{r} {g} {b} {a}"
                    );
                } else {
                    assert!(
                        pixels
                            .as_chunks::<4>()
                            .0
                            .iter()
                            .any(|[r, _, b, a]| r.abs_diff(*b) > 90 && *a == 255),
                        "{name} empty"
                    );
                }
                pictures.push(pixels.to_vec());
            }
            if expected == 12 {
                assert_ne!(pictures.first(), pictures.last(), "{name} froze");
            }
            assert!(
                video.frame(0.).unwrap() == pictures[0],
                "{name} failed after seek"
            );
        }
    }
    #[test]
    fn matroska_holds_first_picture_while_audio_has_already_started() {
        let path = crate::rehearsal::fixture("audio-first.mkv");
        let info = Info::probe(&path).unwrap();
        assert_eq!(info.video_delay_ms, 360.);
        assert_eq!(info.duration, 1360.);
        let mut video = Decoder::new(&path, [96, 54], &info);
        let first = video.frame(0.).unwrap().to_vec();
        assert_eq!(video.frame(360.).unwrap(), first);
        assert!(video.frame(480.).unwrap() != first);
        assert_eq!(video.frame(160.).unwrap(), first);
        let mut audio = crate::edit::sound::Pcm::open(&path, 0, 0.).unwrap();
        let mut data = vec![[0.; 2]; 16000];
        assert_eq!(audio.read(&mut data).unwrap(), data.len());
        assert_eq!(data.iter().position(|[x, _]| x.abs() > 0.1), Some(8600));
    }

    #[test]
    #[ignore = "requires seven-second video and audio fixtures used for marker_matrix"]
    fn video_seek_matrix() {
        let dir = PathBuf::from(std::env::var_os("RBM_AUDIO_MARKERS").unwrap());
        let mut tested = 0;
        let mut failures = vec![];
        for file in std::fs::read_dir(dir).unwrap().flatten() {
            let path = file.path();
            if !extension_is(&path, crate::edit::media::VIDEO) {
                continue;
            }
            let info = Info::probe(&path).unwrap();
            let mut video = Decoder::new(&path, [160, 90], &info);
            let time = |i: usize| i as f64 * 1000. / info.fps;
            let sequential: Vec<Vec<u8>> = (0..165)
                .map(|i| video.frame(time(i)).unwrap().to_vec())
                .collect();
            assert!(sequential[1] != sequential[105]);
            for i in [111, 114, 20, 158, 64, 139, 0, 85, 8, 164] {
                let frame = video.frame(time(i)).unwrap();
                if frame != sequential[i] {
                    let at = sequential.iter().position(|p| p == frame);
                    failures.push((file.file_name(), i, at));
                }
            }
            tested += 1;
        }
        eprintln!("{tested} longer videos checked, mismatches {failures:?}");
        assert!(tested > 0 && failures.is_empty());
    }

    #[test]
    #[ignore = "requires the 1.5 second format compatibility fixtures"]
    fn video_matrix() {
        let dir = PathBuf::from(std::env::var_os("RBM_FORMAT_FIXTURES").unwrap());
        for file in std::fs::read_dir(dir).unwrap().flatten() {
            let path = file.path();
            if !extension_is(&path, crate::edit::media::VIDEO) {
                continue;
            }
            let info = Info::probe(&path).unwrap();
            let mut video = Decoder::new(&path, [160, 90], &info);
            let mut all = vec![];
            for i in 0..36 {
                let ms = i as f64 * 1000. / info.fps;
                let pixels = video
                    .frame(ms)
                    .unwrap_or_else(|e| panic!("{path:?} at {i} {e}"));
                assert_eq!(pixels.len(), 160 * 90 * 4);
                assert!(
                    pixels
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .any(|&[r, _, b, a]| r.abs_diff(b) > 50 && a > 120),
                    "{path:?} empty frame {i}"
                );
                all.push(pixels.to_vec());
            }
            assert!(all[0] != all[30], "{path:?} froze");
            for i in [29, 4, 32, 7, 0, 15] {
                let ms = i as f64 * 1000. / info.fps;
                assert!(video.frame(ms).unwrap() == all[i], "{path:?} seek to {i}");
            }
            if let Some(dir) = std::env::var_os("RBM_REFERENCE_FRAMES")
                && !extension_is(&path, &["gif"])
            {
                let reference = std::fs::read(
                    PathBuf::from(dir).join(format!("{}.rgba", file.file_name().to_string_lossy())),
                )
                .unwrap();
                assert_eq!(reference.len(), 36 * 160 * 90 * 4);
                let worst = all
                    .iter()
                    .zip(reference.as_chunks::<{ 160 * 90 * 4 }>().0)
                    .map(|(p, r)| {
                        p.iter()
                            .zip(r)
                            .map(|(x, y)| usize::from(x.abs_diff(*y)))
                            .sum::<usize>() as f64
                            / p.len() as f64
                    })
                    .fold(0_f64, f64::max);
                eprintln!("{path:?} worst frame mean error {worst:.2}");
                assert!(worst < 7., "{path:?} difference from reference {worst}");
            }
            if !extension_is(&path, &["gif", "avi", "wmv"]) && file.file_name() != "mpeg2.ts" {
                let mut reader = software::Reader::open(&path).unwrap();
                let mut count = 0;
                let mut zero = None;
                while let Some((pts, Picture::Rgba(p, _))) = reader
                    .next()
                    .unwrap_or_else(|e| panic!("{path:?} at {count} error {e}"))
                {
                    let ms = pts - *zero.get_or_insert(pts);
                    // This fMP4 has a 63.070 ms first picture. At 24 fps
                    // the first frame is displayed twice.
                    let held = file.file_name() == "frag.mp4" && count > 0;
                    let expected = count as f64 * 1000. / 24. + if held { 21.403 } else { 0. };
                    assert!(
                        (ms - expected).abs() < 1.5,
                        "{path:?} at {count} timestamp {ms}"
                    );
                    assert_eq!(p.len(), 160 * 90 * 4);
                    let mean = p
                        .iter()
                        .zip(video.frame(ms + info.video_delay_ms + 1000. / 48.).unwrap())
                        .map(|(a, b)| usize::from(a.abs_diff(*b)))
                        .sum::<usize>()
                        / p.len();
                    assert!(mean <= 5, "{path:?} software difference {mean} at {count}");
                    count += 1;
                }
                assert_eq!(count, 36, "{path:?}");
            }
            eprintln!(
                "Video and seeks OK {:?} {:?}",
                file.file_name(),
                video.backend
            );
        }
    }
}
