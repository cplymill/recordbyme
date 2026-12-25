//! File-only inspection. Keep the same track ordering as the audio mixer.
mod iso;
use super::{
    Result,
    media::{AUDIO, Info, VIDEO, extension_is, local_path},
};
use crate::foundation::Reader;
use std::{fs, io::Read, path::Path};
use symphonia::core::{
    formats::{FormatReader, probe::Hint},
    io::MediaSourceStream,
    units::TimeBase,
};
use windows::Win32::Media::MediaFoundation::*;

fn presentation(video: Option<(f64, f64)>, first: f64, fallback: f64) -> f64 {
    video
        .filter(|(_, d)| *d > 0.)
        .map_or(fallback, |(v, d)| d + (v - first).max(0.))
}

impl Info {
    fn validated(mut self) -> Result<Self> {
        // Normalize to the import clock's microsecond precision. A rounding
        // residue above a frame boundary would otherwise add an export frame.
        self.duration = (self.duration * 1000.).round() / 1000.;
        if self.width > 16384
            || self.height > 16384
            || self.width as u64 * self.height as u64 > 67_108_864
        {
            return Err("This video exceeds the supported frame size.".into());
        }
        if self.rotation % 180 == 90 {
            std::mem::swap(&mut self.width, &mut self.height)
        }
        if self.audio_count == 0 && (self.width == 0 || self.height == 0) {
            return Err("No readable audio or video tracks in this file.".into());
        }
        if !(1.0..=604_800_000.).contains(&self.duration) {
            return Err("The file has no usable duration. Finish the recording or repair the source file first.".into());
        }
        Ok(self)
    }
    pub fn probe(path: &Path) -> Result<Self> {
        let path = local_path(&path.to_string_lossy(), Path::new(""))?;
        if !(extension_is(&path, VIDEO) || extension_is(&path, AUDIO)) || !path.is_file() {
            return Err(format!("Missing or unsupported media. {}", path.display()));
        }
        if extension_is(&path, &["gif"]) {
            // Sum the actual per-frame centiseconds.
            let file = fs::File::open(&path).map_err(|e| e.to_string())?;
            let mut options = gif::DecodeOptions::new();
            options.skip_frame_decoding(true);
            let mut decoder = options
                .read_info(std::io::BufReader::new(file))
                .map_err(|e| e.to_string())?;
            let (width, height) = (decoder.width() as u32, decoder.height() as u32);
            if width == 0 || height == 0 || width as u64 * height as u64 > 67_108_864 {
                return Err("Invalid GIF dimensions.".into());
            }
            let (mut duration, mut count) = (0., 0.);
            while let Some(frame) = decoder.read_next_frame().map_err(|e| e.to_string())? {
                duration += if frame.delay == 0 {
                    100.
                } else {
                    f64::from(frame.delay) * 10.
                };
                count += 1.;
            }
            if !(1.0..=604_800_000.).contains(&duration) {
                return Err("Invalid GIF duration.".into());
            }
            return Ok(Self {
                width,
                height,
                duration,
                fps: count * 1000. / duration,
                ..Self::default()
            });
        }

        if extension_is(&path, &["mp4", "m4v", "mov", "m4a"])
            && let Ok(info) = iso::probe(&path)
        {
            return info.validated();
        }
        if extension_is(&path, &["mkv", "webm"])
            && let Some(info) = matroska(&path)
        {
            return info.validated();
        }
        if extension_is(&path, &["wav"])
            && let Some(ms) = rf64(&path)
        {
            return Self {
                duration: ms,
                audio_count: 1,
                ..Default::default()
            }
            .validated();
        }
        if !extension_is(&path, &["wmv", "wma", "avi", "ts", "mts"])
            && let Ok(info) = demux(&path)
            && info.duration > 0.
            && (info.width != 0 || info.audio_count > 0)
        {
            return info.validated();
        }
        system(&path)
            .map_err(|e| format!("Could not read {}. {e}", path.display()))?
            .validated()
    }
}

// The long-recording writer reserves a fixed ds64 chunk before fmt and data.
fn rf64(path: &Path) -> Option<f64> {
    let mut f = fs::File::open(path).ok()?;
    let mut header = [0; 80];
    f.read_exact(&mut header).ok()?;
    if &header[..4] != b"RF64"
        || &header[8..16] != b"WAVEds64"
        || &header[48..52] != b"fmt "
        || &header[72..76] != b"data"
    {
        return None;
    }
    let len = u64::from_le_bytes(header[28..36].try_into().ok()?);
    let rate = u32::from_le_bytes(header[64..68].try_into().ok()?);
    (len <= f.metadata().ok()?.len().saturating_sub(80) && rate > 0)
        .then(|| len as f64 * 1000. / rate as f64)
}

fn tag_duration(tag: &str) -> Option<f64> {
    let (h, rest) = tag.trim_end_matches('\0').split_once(':')?;
    let (m, s) = rest.split_once(':')?;
    let (h, m, s) = (
        h.parse::<u32>().ok()?,
        m.parse::<u8>().ok()?,
        s.parse::<f64>().ok()?,
    );
    (m < 60 && (0.0..60.).contains(&s)).then_some((h as f64 * 3600. + m as f64 * 60. + s) * 1000.)
}

// Read TrackEntry even for codecs the audio demuxer does not recognize,
// including lossless video inside a Video-for-Windows compatibility track.
fn matroska(path: &Path) -> Option<Info> {
    use matroska_demuxer::{Frame, MatroskaFile, TrackType};
    let mut m = MatroskaFile::open(std::io::BufReader::new(fs::File::open(path).ok()?)).ok()?;
    let tick = m.info().timestamp_scale().get() as f64 / 1_000_000.;
    let mut video = None;
    let mut info = Info {
        duration: m.info().duration()? * tick,
        ..Default::default()
    };
    for t in m.tracks() {
        if t.track_type() == TrackType::Audio {
            info.audio_count += 1
        }
        if t.track_type() == TrackType::Video && info.width == 0 {
            // A muxer may give the segment the duration of a trailing audio
            // stream. A per-track duration is a better end for the picture.
            if let Some(ms) = m
                .tags()
                .unwrap_or_default()
                .iter()
                .filter(|tag| {
                    tag.targets().and_then(|t| t.tag_track_uid()) == Some(t.track_uid().get())
                })
                .flat_map(|tag| tag.simple_tags())
                .filter(|tag| tag.name().eq_ignore_ascii_case("duration"))
                .find_map(|tag| tag_duration(tag.string()?))
                .filter(|ms| *ms >= 1. && *ms <= info.duration + 1.)
            {
                info.duration = ms;
            }
            let v = t.video()?;
            video = Some(t.track_number().get());
            info.width = v.pixel_width().get().try_into().ok()?;
            info.height = v.pixel_height().get().try_into().ok()?;
            info.fps = standard_rate(1e9 / t.default_duration()?.get() as f64, 0.00001);
        }
    }
    // Audio packet times are relative to the segment, even when pictures
    // begin later. Hold the first picture until its presentation time.
    if let Some(track) = video {
        let mut packet = Frame::default();
        for _ in 0..2048 {
            if !m.next_frame(&mut packet).unwrap_or(false) {
                break;
            }
            if packet.track == track && !packet.is_invisible {
                let pts = packet.timestamp as f64 * tick;
                if pts < info.duration {
                    info.video_delay_ms = pts;
                }
                break;
            }
        }
    }
    (info.duration > 0.).then_some(info)
}

pub(crate) fn open(path: &Path) -> Result<Box<dyn FormatReader>> {
    let file = fs::File::open(path).map_err(|e| e.to_string())?;
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|s| s.to_str()) {
        hint.with_extension(ext);
    }
    let stream = MediaSourceStream::new(Box::new(file), Default::default());
    symphonia::default::get_probe()
        .probe(&hint, stream, Default::default(), Default::default())
        .map_err(|e| e.to_string())
}
fn ms(tb: TimeBase) -> f64 {
    1000. * tb.numer.get() as f64 / tb.denom.get() as f64
}
pub(super) fn opus_delay_ms(path: &Path, t: &symphonia::core::formats::Track) -> f64 {
    use symphonia::core::codecs::audio::well_known::CODEC_ID_OPUS;
    if extension_is(path, &["opus", "oga", "ogg"])
        && t.codec_params
            .as_ref()
            .and_then(|p| p.audio())
            .is_some_and(|a| a.codec == CODEC_ID_OPUS)
    {
        t.delay.unwrap_or(0) as f64 / 48.
    } else {
        0.
    }
}
fn demux(path: &Path) -> Result<Info> {
    let mut f = open(path)?;
    let m = f.media_info();
    let mut info = Info {
        duration: m
            .time_base
            .zip(m.duration)
            .map_or(0., |(t, d)| ms(t) * d.get() as f64),
        ..Default::default()
    };
    let mut video_id = None;
    for t in f.tracks() {
        let Some(p) = &t.codec_params else { continue };
        if p.audio().is_some() {
            info.audio_count += 1;
        } else if let Some(v) = p.video()
            && video_id.is_none()
        {
            info.width = v.width.unwrap_or_default() as u32;
            info.height = v.height.unwrap_or_default() as u32;
            video_id = Some(t.id);
        } else {
            continue;
        }
        if let Some((t, d)) = t.time_base.zip(t.duration) {
            info.duration = info.duration.max(ms(t) * d.get() as f64);
        }
    }
    // Matroska timestamps are usually rounded to milliseconds. Estimate cadence
    // over a span of frames in presentation order, never from a single delta.
    let unknown = info.duration == 0. || extension_is(path, &["aac"]);
    if unknown {
        info.duration = 0.;
    }
    if unknown || video_id.is_some() {
        let mut samples = vec![];
        let mut packets = 0;
        while let Some(p) = f.next_packet().map_err(|e| e.to_string())? {
            packets += 1;
            if let Some(t) = f
                .tracks()
                .iter()
                .find(|t| t.id == p.track_id)
                .and_then(|t| t.time_base)
            {
                if unknown {
                    info.duration = info
                        .duration
                        .max((p.pts.get() as f64 + p.dur.get() as f64) * ms(t));
                }
                if Some(p.track_id) == video_id && samples.len() < 120 {
                    samples.push(p.pts.get() as f64 * ms(t));
                }
            }
            if !unknown && (samples.len() >= 120 || packets >= 2048) {
                break;
            }
        }
        if video_id.is_some() {
            samples.sort_by(f64::total_cmp);
            info.fps = cadence(&samples);
            if let Some(&pts) = samples.first()
                && (0.0..info.duration).contains(&pts)
            {
                info.video_delay_ms = pts;
            }
        }
    }
    if let [track] = f.tracks() {
        info.duration -= opus_delay_ms(path, track);
    }
    Ok(info)
}

fn cadence(pts: &[f64]) -> f64 {
    if pts.len() < 2 {
        return 30.;
    }
    let span = pts[pts.len() - 1] - pts[0];
    if span <= 0. {
        return 30.;
    }
    let frames = (pts.len() - 1) as f64;
    let mut fps = 1000. * frames / span;
    // A held frame should not lower the export cadence of a VFR clip.
    let mut deltas: Vec<_> = pts
        .windows(2)
        .map(|p| p[1] - p[0])
        .filter(|d| *d > 0.)
        .collect();
    deltas.sort_by(f64::total_cmp);
    if let Some(&step) = deltas.get(deltas.len() / 2)
        && span / frames > step + 1.
    {
        fps = 1000. / step;
    }
    standard_rate(fps, 0.002)
}
fn standard_rate(fps: f64, tolerance: f64) -> f64 {
    let common = [
        15.,
        24000. / 1001.,
        24.,
        25.,
        30000. / 1001.,
        30.,
        48.,
        50.,
        60000. / 1001.,
        60.,
        90.,
        120.,
    ];
    common
        .into_iter()
        .min_by(|a, b| (fps - a).abs().total_cmp(&(fps - b).abs()))
        .filter(|r| (fps - r).abs() / r < tolerance)
        .unwrap_or(fps)
}

// The transport stream splitter can apply the vertical HEVC conformance
// window to the width. Read the visible rectangle from the sequence header.
fn hevc_size(bytes: &[u8]) -> Option<(u32, u32)> {
    use filmcraft_bitstream::{annexb_nals, unescape_rbsp};
    annexb_nals(bytes).into_iter().find_map(|nal| {
        if nal.len() < 3 || (nal[0] >> 1) & 63 != 33 {
            return None;
        }
        let sps = filmcraft_hevc::params::Sps::parse(&unescape_rbsp(&nal[2..])).ok()?;
        if sps.width == 0 || sps.height == 0 {
            return None;
        }
        let (_, _, w, h) = sps.crop_rect();
        Some((w, h))
    })
}
fn system(path: &Path) -> windows::core::Result<Info> {
    let r = Reader::file(path)?;
    let mut info = Info {
        duration: r.duration_ms()?,
        ..Default::default()
    };
    let mut video = None;
    // SAFETY: all attributes are scalar values on native media types of this reader.
    unsafe {
        for index in 0..256 {
            let Ok(ty) = r.source.GetNativeMediaType(index, 0) else {
                break;
            };
            let major = ty.GetGUID(&MF_MT_MAJOR_TYPE)?;
            if major == MFMediaType_Audio {
                info.audio_count += 1
            }
            if major == MFMediaType_Video && info.width == 0 {
                video = Some(index);
                let size = ty.GetUINT64(&MF_MT_FRAME_SIZE)?;
                info.width = (size >> 32) as u32;
                info.height = size as u32;
                info.rotation = ty.GetUINT32(&MF_MT_VIDEO_ROTATION).unwrap_or(0);
                let rate = ty.GetUINT64(&MF_MT_FRAME_RATE).unwrap_or(0);
                info.fps = if rate as u32 > 0 && rate >> 32 > 0 {
                    (rate >> 32) as f64 / rate as u32 as f64
                } else {
                    30.
                };
            }
        }
        if let Some(index) = video
            && extension_is(path, &["wmv", "avi", "ts", "mts"])
        {
            // The ASF file source sometimes synthesizes 30 fps. Inspect the
            // original timestamps before requesting an uncompressed type.
            r.source
                .SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)?;
            r.source.SetStreamSelection(index, true)?;
            let mut inspect_hevc = r
                .source
                .GetNativeMediaType(index, 0)?
                .GetGUID(&MF_MT_SUBTYPE)
                .is_ok_and(|t| t == MFVideoFormat_HEVC_ES || t == MFVideoFormat_HEVC);
            let mut times = vec![];
            for _ in 0..128 {
                let (mut flags, mut time, mut sample) = (0, 0, None);
                if r.source
                    .ReadSample(
                        index,
                        0,
                        None,
                        Some(&mut flags),
                        Some(&mut time),
                        Some(&mut sample),
                    )
                    .is_err()
                {
                    break;
                }
                if let Some(s) = sample {
                    if inspect_hevc
                        && s.GetTotalLength().is_ok_and(|n| n < 32 * 1024 * 1024)
                        && let Ok(bytes) = crate::foundation::bytes(&s)
                        && let Some((w, h)) = hevc_size(&bytes)
                    {
                        info.width = w;
                        info.height = h;
                        inspect_hevc = false;
                    }
                    times.push(time as f64 / 10_000.)
                }
                if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                    break;
                }
            }
            if times.len() >= 4 {
                times.sort_by(f64::total_cmp);
                let origin = if extension_is(path, &["ts", "mts"]) {
                    crate::foundation::decode::Track::transport_origin_ms(path).unwrap_or(times[0])
                } else {
                    0.
                };
                info.video_delay_ms = (times[0] - origin).max(0.);
                let observed = cadence(&times);
                if (observed - info.fps).abs() > 0.1 && (1.0..=240.).contains(&observed) {
                    info.fps = observed;
                }
                let span = times[times.len() - 1] - times[0] + 1000. / info.fps;
                info.duration = info.duration.max(span + info.video_delay_ms);
            }
        }
    }
    Ok(info)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires the 1.5 second format compatibility fixtures"]
    fn import_matrix() {
        let root = std::path::PathBuf::from(
            std::env::var_os("RBM_FORMAT_FIXTURES").expect("fixture folder"),
        );
        let mut failures = vec![];
        let files = fs::read_dir(&root)
            .unwrap()
            .map(|p| p.unwrap().path())
            .collect::<Vec<_>>();
        for ext in VIDEO.iter().chain(AUDIO) {
            assert!(
                files.iter().any(|p| extension_is(p, &[ext])),
                "missing {ext}"
            );
        }
        for file in files {
            let name = file.file_name().unwrap().to_str().unwrap();
            let v = extension_is(&file, VIDEO);
            let a = !matches!(name, "motion.gif" | "alpha.mkv");
            let info = Info::probe(&file);
            eprintln!("{name} {info:?}");
            if !info.is_ok_and(|m| {
                (m.duration - 1500.).abs() < 110.
                    && m.audio_count == usize::from(a)
                    && (!v || ([m.width, m.height] == [160, 90] && (m.fps - 24.).abs() < 0.2))
            }) {
                failures.push(name.to_owned());
            }
        }
        assert!(failures.is_empty(), "{failures:?}");
    }
    #[test]
    fn rotates_exactly_once_and_rejects_oversize_frames() {
        let info = Info {
            duration: 3250.,
            width: 1920,
            height: 1080,
            rotation: 270,
            audio_count: 1,
            ..Default::default()
        }
        .validated()
        .unwrap();
        assert_eq!([info.width, info.height], [1080, 1920]);
        assert_eq!(info.audio_count, 1);
        assert!(
            Info {
                width: 12000,
                height: 12000,
                ..info
            }
            .validated()
            .is_err()
        );
    }
    #[test]
    fn detects_fractional_timebase_with_reordered_frames() {
        let pts: Vec<_> = (0..120).map(|i| (i as f64 * 1001. / 30.).round()).collect();
        assert_eq!(cadence(&pts), 30000. / 1001.);
    }
}
