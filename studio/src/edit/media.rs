//! Local media files and their companion audio tracks.
use super::Result;
pub use super::video::Decoder;
use serde_json::Value;
use std::{
    fs,
    io::Read,
    path::{Component, Path, PathBuf, Prefix},
};

pub const VIDEO: &[&str] = &[
    "mp4", "mov", "m4v", "mkv", "webm", "avi", "ts", "mts", "wmv", "gif",
];
pub const AUDIO: &[&str] = &[
    "wav", "mp3", "m4a", "aac", "flac", "ogg", "oga", "opus", "wma", "aiff",
];
pub const IMAGES: &[&str] = &["jpg", "jpeg", "png", "webp", "bmp", "gif"];
pub const PROJECT: &[&str] = &["recordly", "openscreen"];
pub fn extension_is(path: &Path, exts: &[&str]) -> bool {
    path.extension()
        .and_then(|s| s.to_str())
        .is_some_and(|s| exts.iter().any(|e| s.eq_ignore_ascii_case(e)))
}

pub fn local_path(name: &str, base: &Path) -> Result<PathBuf> {
    let name = name.trim();
    let path = if name
        .get(..5)
        .is_some_and(|s| s.eq_ignore_ascii_case("file:"))
    {
        url::Url::parse(name)
            .ok()
            .filter(|u| u.host().is_none())
            .and_then(|u| u.to_file_path().ok())
            .ok_or("Choose a file on a local drive.")?
    } else {
        let p = Path::new(name);
        if name.is_empty() || name.contains('\0') || p.has_root() && !p.is_absolute() {
            return Err("Invalid media location.".into());
        }
        base.join(p)
    };
    if !path.is_absolute()
        || !matches!(path.components().next(),Some(Component::Prefix(p)) if matches!(p.kind(),Prefix::Disk(_) | Prefix::VerbatimDisk(_)))
        || path
            .components()
            .any(|c| matches!(c,Component::Normal(n) if n.to_string_lossy().contains(':')))
    {
        return Err("Only files on local drives are supported.".into());
    }
    Ok(path)
}

pub fn read_small(file: &Path, limit: u64) -> Result<Vec<u8>> {
    let input =
        fs::File::open(file).map_err(|e| format!("Could not open {}. {e}", file.display()))?;
    let mut bytes = Vec::new();
    input
        .take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > limit {
        return Err(format!("{} is too large to load.", file.display()));
    }
    Ok(bytes)
}

/// Timing data saved next to legacy recording audio, in recording-clock
/// milliseconds. Quick Record already writes both channels on the video clock.
fn companion_delay(path: &Path, id: &str, duration: f64, audio_duration: f64) -> f64 {
    let mut timing = path.as_os_str().to_owned();
    timing.push(".json");
    let recorded = read_small(Path::new(&timing), 2 * 1024 * 1024)
        .ok()
        .and_then(|data| {
            serde_json::from_slice::<Value>(data.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(&data))
                .ok()
        })
        .and_then(|v| v["startDelayMs"].as_f64())
        .filter(|v| v.is_finite() && *v >= 0.)
        .map(f64::round);
    // Older browser mics without timestamps occasionally started late.
    // Silence at the end of a system track is never a reason to shift it.
    let short = duration - audio_duration;
    let delay = recorded.unwrap_or_else(|| {
        if id == "mic" && short > 25. && short <= 500. {
            short
        } else {
            0.
        }
    });
    if delay >= duration - 10. || delay > (duration * 0.9).max(5000.) {
        0.
    } else {
        delay
    }
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Track {
    pub id: String,
    pub label: String,
    pub path: PathBuf,
    pub stream: usize,
    pub start_delay_ms: f64,
    pub duration_ms: Option<f64>,
}

#[derive(Clone, Debug, Default)]
pub struct Info {
    pub duration: f64,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub rotation: u32,
    pub video_delay_ms: f64,
    pub audio_offsets_ms: Vec<f64>,
    pub audio_count: usize,
    pub quick_sources: Option<[bool; 2]>,
}
impl Info {
    pub fn tracks(&self, video: &Path) -> Vec<Track> {
        let session =
            super::project::read_json(&video.with_extension("recordly-session.json")).ok();
        let mixed = self.quick_sources.is_some()
            || session
                .as_ref()
                .is_some_and(|m| m["embeddedAudio"] == "mix");
        let expected = self
            .quick_sources
            .map(|channels| channels.into_iter().filter(|&enabled| enabled).count() as u64)
            .or_else(|| session.as_ref()?.get("expectedTracks")?.as_u64());
        let mut tracks = vec![];
        for (i, (id, label)) in [("system", "System sound"), ("mic", "Microphone")]
            .into_iter()
            .enumerate()
        {
            if self.quick_sources.is_some_and(|channels| !channels[i]) {
                continue;
            }
            if let Some((path, info)) = ["wav", "m4a", "webm"]
                .into_iter()
                .map(|ext| video.with_extension(format!("{id}.{ext}")))
                .filter(|p| p.is_file())
                .find_map(|path| {
                    let info = Self::probe(&path).ok()?;
                    (info.audio_count > 0).then_some((path, info))
                })
            {
                tracks.push(Track {
                    id: id.into(),
                    label: label.into(),
                    start_delay_ms: if mixed {
                        0.
                    } else {
                        companion_delay(&path, id, self.duration, info.duration)
                    },
                    duration_ms: Some(info.duration),
                    path,
                    stream: 0,
                });
            }
        }
        if mixed && self.audio_count > 0 && expected.is_some_and(|n| n > tracks.len() as u64) {
            // An interrupted or moved take can be missing one sidecar. Preserve
            // the full mix instead of silently dropping the missing channel.
            tracks.clear();
        }
        if tracks.is_empty() {
            for stream in 0..self.audio_count.min(32) {
                let (id, label) = if self.audio_count == 1 {
                    ("mixed".into(), "Recording".into())
                } else {
                    (format!("audio-{stream}"), format!("Audio {}", stream + 1))
                };
                tracks.push(Track {
                    id,
                    label,
                    path: video.to_owned(),
                    stream,
                    ..Default::default()
                });
            }
        } else if tracks[0].id == "mic" && self.audio_count > 0 && !mixed {
            tracks.insert(
                0,
                Track {
                    id: "system".into(),
                    label: "System sound".into(),
                    path: video.to_owned(),
                    stream: 0,
                    ..Default::default()
                },
            );
        }
        tracks
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn decoded_video_is_premultiplied_once_before_blending() {
        let movie = crate::rehearsal::fixture("transparent.mkv");
        let mut decoder = Decoder::new(&movie, [32, 18], &Info::probe(&movie).unwrap());
        for ms in [0., 0., 500., 0.] {
            let frame = decoder.frame(ms).unwrap();
            for &[r, g, b, a] in frame.as_chunks::<4>().0 {
                assert!(
                    (127..=128).contains(&a),
                    "frame at {ms}ms got {r} {g} {b} {a}"
                );
                assert_eq!(r, a);
                assert_eq!(g, 34);
                assert_eq!(b, 0);
            }
        }
    }
    #[test]
    fn restricts_paths_and_preserves_unicode() {
        let root = Path::new(r"D:\Edits");
        assert_eq!(
            local_path("file:///D:/Clips/my%20film%20%C3%A9.mp4", root).unwrap(),
            Path::new(r"D:\Clips\my film é.mp4")
        );
        for bad in [
            "https://invalid/video.mp4",
            "file://server/name.mp4",
            r"\\server\video.mp4",
            r"\\.\pipe\test",
            r"D:\video.mp4:stream",
            r"\dir\test",
            "",
        ] {
            assert!(local_path(bad, root).is_err(), "{bad}");
        }
    }
}
