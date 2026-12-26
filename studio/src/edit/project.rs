//! Project persistence and legacy recording sidecars. Loading does not write
//! anything. Only a user-initiated save replaces a project, in one rename.
use super::{
    Result,
    media::{self, Info, Track, extension_is, local_path},
    model::*,
    timeline::{Clock, Map},
};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};

#[derive(Clone)]
pub struct Source {
    pub video: PathBuf,
    pub info: Info,
    pub tracks: Vec<Track>,
    pub cursor: Arc<Vec<CursorPoint>>,
}
pub struct Document {
    pub file: Option<PathBuf>,
    pub project: Project,
    pub source: Source,
    pub warnings: Vec<String>,
}

pub use recordbyme::storage::{read_json, save_bytes};

fn legacy_fields(v: &mut Value) -> Result<()> {
    let supported = match v["version"].as_u64() {
        Some(1 | 2) => true,
        Some(3) => v["editor"]["videoLayers"]
            .as_array()
            .is_some_and(|layers| !layers.is_empty()),
        _ => false,
    };
    if !supported
        || v["videoPath"].as_str().is_none_or(|p| p.trim().is_empty())
        || !v["editor"].is_object()
    {
        return Err("Choose a supported RES Producer project with a video path. Layered projects need a video layer list.".into());
    }
    // Early desktop projects identified narration and detached microphones
    // by the generated file name. Respect explicit roles in newer projects.
    if let Some(rows) = v["editor"]
        .get_mut("audioRegions")
        .and_then(Value::as_array_mut)
    {
        for a in rows {
            let Some(path) = a["audioPath"].as_str() else {
                continue;
            };
            let file = path
                .rsplit(['/', '\\'])
                .next()
                .unwrap_or("")
                .to_ascii_lowercase();
            let Some((stem, ext)) = file.rsplit_once('.') else {
                continue;
            };
            let named = |prefix| {
                stem.strip_prefix(prefix).is_some_and(|id| {
                    !id.is_empty() && id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')
                })
            };
            if a["isVoiceOver"].is_null() && named("narration-") && matches!(ext, "wav" | "webm") {
                a["isVoiceOver"] = json!(true);
            }
            if a["isMicrophone"].is_null()
                && (stem.ends_with(".mic") || (named("microphone-") && ext == "wav"))
            {
                a["isMicrophone"] = json!(true);
            }
        }
    }
    upgrade_controls(&mut v["editor"]);
    Ok(())
}

pub(super) fn upgrade_controls(e: &mut Value) {
    // Older backend names select encoders from the previous desktop client.
    // Use the native probe and keep its software fallback enabled.
    if matches!(
        e["exportBackendPreference"].as_str(),
        Some("webcodecs" | "breeze")
    ) {
        e["exportBackendPreference"] = json!("auto");
    }
    if let Some(v) = e.get_mut("zoomMotionBlurTuning") {
        if let Some(tuning) = v.as_object_mut() {
            for key in [
                "panVelocityThreshold",
                "zoomVelocityThreshold",
                "maxDirectionalBlurPx",
                "maxRadialBlurStrength",
            ] {
                if tuning.get(key).is_some_and(|v| !v.is_number()) {
                    tuning.remove(key);
                }
            }
        } else {
            *v = json!({});
        }
    }
    if let Some(p) = e["padding"].as_f64() {
        e["padding"] = json!({"linked":true,"top":p,"bottom":p,"left":p,"right":p})
    }
    if e["showBlur"] == true && e["backgroundBlur"].is_null() {
        e["backgroundBlur"] = json!(2)
    }
    if e["cursorStyle"] == "mono" {
        e["cursorStyle"] = json!("tahoe-inverted")
    }
    if e["cursorClickEffect"] == "burst" {
        e["cursorClickEffect"] = json!("echo")
    }
    if let Some(w) = e.get_mut("webcam").and_then(Value::as_object_mut) {
        if let Some(size) = w.get("size").cloned() {
            for k in ["width", "height"] {
                w.entry(k).or_insert_with(|| size.clone());
            }
        }
        if let Some(corner) = w.get("corner").cloned() {
            w.entry("positionPreset").or_insert(corner);
        }
        if let Some(radius) = w.get("cornerRadius").and_then(Value::as_f64) {
            let base = w
                .get("width")
                .and_then(Value::as_f64)
                .unwrap_or(40.)
                .max(1.);
            let height = w.get("height").and_then(Value::as_f64).unwrap_or(base);
            let side = base.min(height).clamp(10., 100.) * 10.8;
            w.entry("roundness")
                .or_insert(json!((radius * 2. / side).clamp(0., 1.).powi(2) * 100.));
        }
    }
}

fn canonicalize_reference(
    name: &mut String,
    base: &Path,
    allowed: &[&str],
    warnings: &mut Vec<String>,
) -> Result<()> {
    let path = local_path(name, base)?;
    if !extension_is(&path, allowed) {
        return Err(format!("Unsupported project media. {}", path.display()));
    }
    if !path.is_file() {
        warnings.push(format!("Missing file. {}", path.display()))
    }
    *name = path.to_string_lossy().into_owned();
    Ok(())
}
fn normalize_media(edit: &mut Edit, dir: &Path, warnings: &mut Vec<String>) -> Result<()> {
    let style = &mut edit.pointer.cursor_style;
    if !style.starts_with("data:") && extension_is(Path::new(style), media::IMAGES) {
        canonicalize_reference(style, dir, media::IMAGES, warnings)?;
    }
    if let Some(path) = &mut edit.webcam.source_path {
        canonicalize_reference(path, dir, media::VIDEO, warnings)?;
    }
    for layer in &mut edit.video_layers {
        canonicalize_reference(&mut layer.video_path, dir, media::VIDEO, warnings)?;
    }
    for a in &mut edit.audio_regions {
        for path in std::iter::once(&mut a.audio_path).chain(a.unfiltered_audio_path.iter_mut()) {
            let p = local_path(path, dir)?;
            if !(extension_is(&p, media::AUDIO) || extension_is(&p, media::VIDEO)) {
                return Err("Unsupported audio reference.".into());
            }
            if !p.is_file() {
                warnings.push(format!("Missing audio. {}", p.display()))
            }
            *path = p.to_string_lossy().into_owned();
        }
        a.track_index = a.track_index.min(4096);
        a.speed = a.speed.clamp(0.25, 4.);
        a.source_offset_ms = a.source_offset_ms.max(0.);
        a.ducking_amount = a.ducking_amount.clamp(0., 1.);
    }
    for a in &mut edit.annotation_regions {
        a.track_index = a.track_index.min(4096);
        if a.kind == "image" && !a.value().starts_with("data:") && !a.value().is_empty() {
            let mut path = a.value().to_owned();
            canonicalize_reference(&mut path, dir, media::IMAGES, warnings)?;
            a.image_content = Some(path);
        }
    }
    normalize_wallpaper(&mut edit.wallpaper, dir, warnings)
}

pub(super) fn normalize_wallpaper(
    wp: &mut String,
    dir: &Path,
    warnings: &mut Vec<String>,
) -> Result<()> {
    if wp.starts_with("wallpapers/") {
        wp.insert(0, '/');
    }
    if !(wp.is_empty()
        || wp.starts_with("/wallpapers/")
        || wp.starts_with('#')
        || wp.starts_with("data:")
        || wp.starts_with("linear-gradient(")
        || wp.starts_with("radial-gradient(")
        || wp.starts_with("rgb(")
        || wp.starts_with("rgba(")
        || wp == "transparent")
    {
        let path = local_path(wp, dir)?;
        if !extension_is(&path, media::IMAGES) && !extension_is(&path, media::VIDEO) {
            return Err("Unsupported background file.".into());
        }
        if !path.is_file() {
            warnings.push(format!("Missing background. {}", path.display()))
        }
        *wp = path.to_string_lossy().into_owned();
    }
    Ok(())
}

impl Edit {
    /// Only redirect companions of a recording explicitly located by the user.
    /// An independent soundtrack with a matching file name stays independent.
    fn relink_recording(&mut self, base: &Path, old: &Path, source: &Source, session: &Value) {
        let companion = |name: &str, found: &Path| {
            local_path(name, base).is_ok_and(|original| {
                original.parent() == old.parent()
                    && original.file_name() == found.file_name()
                    && !original.is_file()
            })
        };
        if let Some(camera) = &mut self.webcam.source_path
            && let Some(new) = camera_sidecar(&source.video, session).and_then(|c| c.source_path)
            && companion(camera, Path::new(&new))
        {
            *camera = new;
        }
        for a in &mut self.audio_regions {
            for name in std::iter::once(&mut a.audio_path).chain(a.unfiltered_audio_path.iter_mut())
            {
                if local_path(name, base).is_ok_and(|p| p == old)
                    && a.stream < source.info.audio_count
                {
                    *name = source.video.to_string_lossy().into_owned();
                } else if a.stream == 0
                    && let Some(track) = source
                        .tracks
                        .iter()
                        .find(|t| t.path != source.video && companion(name, &t.path))
                {
                    *name = track.path.to_string_lossy().into_owned();
                }
            }
        }
    }

    /// Reconnect all cuts of a selected audio file as one undoable edit.
    pub fn relink_audio(&mut self, index: usize, path: &Path, info: &Info) -> Result<()> {
        let original = self
            .audio_regions
            .get(index)
            .ok_or("Select an audio clip.")?
            .audio_path
            .clone();
        for a in self
            .audio_regions
            .iter()
            .filter(|a| a.audio_path == original)
        {
            if a.stream >= info.audio_count {
                return Err("This file is missing a required audio track.".into());
            }
            if a.source_offset_ms >= info.duration {
                return Err("An audio clip starts past the end of this file.".into());
            }
        }
        let name = path.to_string_lossy();
        for a in &mut self.audio_regions {
            if a.audio_path == original {
                a.audio_path = name.to_string();
                a.source_duration_ms = Some(info.duration);
            }
            if a.unfiltered_audio_path.as_ref() == Some(&original) {
                a.unfiltered_audio_path = Some(name.to_string());
            }
        }
        Ok(())
    }

    // A layered edit can contain footage from several independent source
    // clocks. Keep its captions in timeline time. Single-source projects
    // retain the original v2 timestamp convention.
    fn caption_clock(&self) -> Clock {
        if self.video_layers.is_empty() {
            Clock::Source
        } else {
            Clock::Timeline
        }
    }

    pub fn initialize(&mut self, duration: f64) -> Result<()> {
        self.validate_video_layers()?;
        self.crop_region.constrain();
        self.webcam.crop_region.constrain();
        // Some old projects were saved while the capture was still being
        // finalized. Extend only their unedited, explicitly marked full take.
        if let [clip] = self.clip_regions.as_mut_slice()
            && self.speed_regions.is_empty()
            && self
                .extra
                .get("autoFullTrackClipId")
                .and_then(Value::as_str)
                == Some(&clip.span.id)
            && self
                .extra
                .get("autoFullTrackClipEndMs")
                .and_then(Value::as_f64)
                == Some(clip.span.end_ms)
            && clip.span.start_ms == 0.
            && clip.source_start() == 0.
            && clip.speed == 1.
            && duration > clip.span.end_ms
        {
            clip.span.end_ms = duration;
        }
        self.zoom_regions
            .sort_by(|a, b| a.span.start_ms.total_cmp(&b.span.start_ms));
        if self.clip_regions.is_empty() {
            let mut start: f64 = 0.;
            self.trim_regions
                .sort_by(|a, b| a.start_ms.total_cmp(&b.start_ms));
            for gap in self
                .trim_regions
                .iter()
                .chain(std::iter::once(&Span::new("", duration, duration)))
            {
                let end = gap.start_ms.min(duration);
                if end > start {
                    self.clip_regions.push(Clip {
                        span: Span::new(
                            format!("clip-{}", self.clip_regions.len() + 1),
                            start,
                            end,
                        ),
                        ..Default::default()
                    });
                }
                start = start.max(gap.end_ms);
            }
        }
        self.clip_regions
            .sort_by(|a, b| a.span.start_ms.total_cmp(&b.span.start_ms));
        if self.clip_regions.is_empty() {
            return Err("This project cuts out the entire video.".into());
        }
        if !self.speed_regions.is_empty() {
            self.apply_speed_regions()?;
        }
        let mut prior_end = 0.;
        for clip in &mut self.clip_regions {
            if !(0.25..=4.).contains(&clip.speed)
                || clip.span.start_ms + 0.01 < prior_end
                || clip.source_start() < 0.
                || clip.source_start() >= duration
            {
                return Err(format!(
                    "Invalid timing or overlapping video in {}.",
                    clip.span.id
                ));
            }
            let max = clip.span.start_ms + (duration - clip.source_start()) / clip.speed;
            clip.span.end_ms = clip.span.end_ms.min(max);
            prior_end = clip.span.end_ms;
        }
        // Earlier native previews could store collapsed captions in a gap.
        self.auto_captions.retain(|c| c.span.duration() > 0.);
        if self.items().any(|item| {
            self.span(item).is_none_or(|s| {
                s.start_ms < 0. || s.duration() <= 0. || s.end_ms > super::timeline::MAX_MS
            })
        }) {
            return Err(
                "A timeline item has an invalid duration. Check the project before reopening it."
                    .into(),
            );
        }
        let map = Map::new(self);
        let from = self.caption_clock();
        map.map_cues(&mut self.auto_captions, from, Clock::Timeline);
        Ok(())
    }

    // Older projects can store speed changes separately from clips. Split at
    // those boundaries once to give all editing and export paths the same rate.
    fn apply_speed_regions(&mut self) -> Result<()> {
        let mut spans = std::mem::take(&mut self.speed_regions);
        spans.sort_by(|a, b| a.span.start_ms.total_cmp(&b.span.start_ms));
        if spans.len() > 10000 || spans.iter().any(|s| !(0.25..=4.).contains(&s.speed)) {
            return Err("Invalid speed regions.".into());
        }
        let mut shift = 0.;
        let mut output = vec![];
        for c in std::mem::take(&mut self.clip_regions) {
            let mut start = c.source_start();
            let end = c.source_at(c.span.end_ms);
            let mut at = c.span.start_ms + shift;
            let mut n = 0;
            let mut push = |left: f64, right: f64, speed: f64| {
                if right <= left {
                    return;
                }
                let mut clip = c.clone();
                clip.speed = speed;
                clip.source_start_ms = Some(left);
                clip.span.start_ms = at;
                at += (right - left) / speed;
                clip.span.end_ms = at;
                if n > 0 {
                    clip.span.id = format!("{}-rate-{n}", c.span.id);
                    if let Some(g) = self
                        .source_audio_track_settings_by_clip
                        .get(&c.span.id)
                        .cloned()
                    {
                        self.source_audio_track_settings_by_clip
                            .insert(clip.span.id.clone(), g);
                    }
                }
                n += 1;
                output.push(clip);
            };
            for s in &spans {
                if s.span.start_ms >= end {
                    break;
                }
                if s.span.end_ms <= start {
                    continue;
                }
                let left = start.max(s.span.start_ms);
                push(start, left, c.speed);
                start = s.span.end_ms.min(end);
                push(left, start, s.speed);
            }
            push(start, end, c.speed);
            shift = at - c.span.end_ms;
        }
        self.clip_regions = output;
        Ok(())
    }
}

impl Project {
    pub fn decode(mut raw: Value) -> Result<Self> {
        legacy_fields(&mut raw)?;
        serde_json::from_value(raw).map_err(|e| format!("Unsupported project property. {e}"))
    }
    pub fn encode(&self, duration: f64) -> Result<Vec<u8>> {
        let mut project = self.clone();
        let edit = &mut project.editor;
        if edit.clip_regions.is_empty() {
            return Err("The timeline is empty.".into());
        }
        let map = Map::new(edit);
        // Older native editors reject v3 instead of silently exporting
        // only the first recording and misreading multi-source captions.
        project.version = if edit.video_layers.is_empty() { 2 } else { 3 };
        let to = edit.caption_clock();
        map.map_cues(&mut edit.auto_captions, Clock::Timeline, to);
        edit.trim_regions.clear();
        let mut last = 0.;
        for c in &edit.clip_regions {
            if last < c.source_start() {
                edit.trim_regions.push(Span::new(
                    format!("trim-gap-{}", edit.trim_regions.len() + 1),
                    last,
                    c.source_start(),
                ));
            }
            last = c.source_at(c.span.end_ms);
        }
        if last + 0.01 < duration {
            edit.trim_regions
                .push(Span::new("trim-end", last, duration))
        }
        edit.extra.remove("autoFullTrackClipId");
        edit.extra.remove("autoFullTrackClipEndMs");
        serde_json::to_vec_pretty(&project).map_err(|e| e.to_string())
    }
}

pub fn cursor_path(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".cursor.json");
    PathBuf::from(name)
}
fn cursor(video: &Path) -> Vec<CursorPoint> {
    let Ok(mut json) = read_json(&cursor_path(video)) else {
        return vec![];
    };
    let values = if json.is_array() {
        json.take()
    } else {
        json["samples"].take()
    };
    let Some(values) = values.as_array() else {
        return vec![];
    };
    let mut points: Vec<CursorPoint> = values
        .iter()
        .take(360_000)
        .filter_map(|v| serde_json::from_value(v.clone()).ok())
        .collect();
    points.retain(|p| p.time_ms >= 0. && p.cx.is_finite() && p.cy.is_finite());
    points.sort_by(|a, b| a.time_ms.total_cmp(&b.time_ms));
    for p in &mut points {
        p.cx = p.cx.clamp(0., 1.);
        p.cy = p.cy.clamp(0., 1.);
    }
    points
}

pub(crate) fn session_path(video: &Path) -> PathBuf {
    video.with_extension("res-session.json")
}

// One metadata read for both the camera and audio. For older recordings,
// accept only an unambiguous companion belonging to this video.
pub(super) fn read_session(video: &Path) -> Result<Value> {
    fn read(path: &Path) -> Option<Value> {
        let bytes = media::read_small(path, 256 * 1024).ok()?;
        let value: Value =
            serde_json::from_slice(bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(&bytes))
                .ok()?;
        matches!(value.get("version")?.as_u64(), Some(1 | 2)).then_some(value)
    }
    let path = session_path(video);
    if path.try_exists().map_err(|e| e.to_string())? {
        return read(&path).ok_or_else(|| {
            "The recording metadata is unreadable. Check the camera and audio tracks.".into()
        });
    }
    let Some(name) = video.file_name().and_then(|s| s.to_str()) else {
        return Ok(Value::Null);
    };
    let Some(stem) = video.file_stem().and_then(|s| s.to_str()) else {
        return Ok(Value::Null);
    };
    let Some(entries) = video.parent().and_then(|dir| fs::read_dir(dir).ok()) else {
        return Ok(Value::Null);
    };
    let mut found = None;
    for entry in entries.flatten() {
        let file_name = entry.file_name();
        let Some(label) = file_name
            .to_str()
            .and_then(|s| s.strip_prefix(stem))
            .and_then(|s| s.strip_prefix('.'))
            .and_then(|s| s.strip_suffix("-session.json"))
        else {
            continue;
        };
        if label.is_empty()
            || !label.bytes().all(|c| c.is_ascii_alphanumeric())
            || !entry.file_type().is_ok_and(|kind| kind.is_file())
        {
            continue;
        }
        if let Some(data) = read(&entry.path())
            && data.get("videoFileName").and_then(Value::as_str) == Some(name)
        {
            if found.is_some() {
                return Err("Several metadata files match this recording. Check the camera and audio tracks.".into());
            }
            found = Some(data);
        }
    }
    Ok(found.unwrap_or(Value::Null))
}

fn camera_sidecar(video: &Path, v: &Value) -> Option<Webcam> {
    if !matches!(v["version"].as_u64(), Some(1 | 2)) {
        return None;
    }
    let name = v["webcamFileName"].as_str()?;
    if Path::new(name).file_name()?.to_str()? != name {
        return None;
    }
    let p = video.with_file_name(name);
    (extension_is(&p, media::VIDEO) && p.is_file()).then(|| Webcam {
        enabled: true,
        source_path: Some(p.to_string_lossy().into_owned()),
        time_offset_ms: v["timeOffsetMs"].as_f64().unwrap_or(0.),
        ..Default::default()
    })
}

// Only inspect unknown types when explicitly opened. Folder scans stay extension-only.
pub(super) fn project_input(path: &Path) -> bool {
    use std::io::Read;
    if extension_is(path, media::PROJECT) {
        return true;
    }
    if extension_is(path, media::VIDEO) {
        return false;
    }
    let mut prefix = [0u8; 512];
    let Ok(n) = fs::File::open(path).and_then(|mut f| f.read(&mut prefix)) else {
        return false;
    };
    let bytes = &prefix[..n];
    bytes
        .strip_prefix(&[0xef, 0xbb, 0xbf])
        .unwrap_or(bytes)
        .trim_ascii_start()
        .starts_with(b"{")
}

impl Document {
    pub fn open(path: &Path, relink: Option<&Path>) -> Result<Self> {
        let invalid_name = "Rename this file using a valid Unicode name before opening it.";
        let path = local_path(path.to_str().ok_or(invalid_name)?, Path::new(""))?;
        let base = path.parent().ok_or("Choose a local project or video.")?;
        let file = project_input(&path).then(|| path.clone());
        let mut project = if file.is_some() {
            Project::decode(read_json(&path)?)?
        } else {
            Project {
                video_path: path.to_string_lossy().into_owned(),
                ..Default::default()
            }
        };
        let video = if let Some(p) = relink {
            local_path(p.to_str().ok_or(invalid_name)?, base)?
        } else {
            local_path(&project.video_path, base)?
        };
        let info = Info::probe(&video)?;
        if info.width == 0 || info.height == 0 {
            return Err("Select a file containing video.".into());
        }
        let mut warnings = vec![];
        let session = read_session(&video).unwrap_or_else(|warning| {
            warnings.push(warning);
            Value::Null
        });
        if file.is_none()
            && let Some(camera) = camera_sidecar(&video, &session)
        {
            project.editor.webcam = camera
        }
        let tracks = info.tracks(&video, &session);
        let cursor = Arc::new(cursor(&video));
        let source = Source {
            video,
            info,
            tracks,
            cursor,
        };
        if relink.is_some()
            && let Ok(old) = local_path(&project.video_path, base)
        {
            project
                .editor
                .relink_recording(base, &old, &source, &session);
        }
        project.video_path = source.video.to_string_lossy().into_owned();
        normalize_media(&mut project.editor, base, &mut warnings)?;
        project.editor.initialize(source.info.duration)?;
        Ok(Self {
            file,
            project,
            source,
            warnings,
        })
    }
    pub fn save(&mut self, path: &Path) -> Result<()> {
        if !extension_is(path, media::PROJECT) {
            return Err("Save your project with the .resproj extension.".into());
        }
        save_bytes(path, &self.project.encode(self.source.info.duration)?)?;
        self.file = Some(path.into());
        Ok(())
    }
}

impl Source {
    pub fn uses_file(&self, e: &Edit, path: &Path) -> bool {
        let existing = fs::canonicalize(path).ok();
        let same = |p: &Path| {
            p == path
                || existing.as_ref().is_some_and(|dest| {
                    p.is_absolute() && fs::canonicalize(p).is_ok_and(|a| a == *dest)
                })
        };
        same(&self.video)
            || self.tracks.iter().any(|t| same(&t.path))
            || e.video_layers
                .iter()
                .any(|v| same(Path::new(&v.video_path)))
            || e.webcam
                .source_path
                .as_deref()
                .is_some_and(|p| same(Path::new(p)))
            || e.audio_regions.iter().any(|a| {
                same(Path::new(&a.audio_path))
                    || a.unfiltered_audio_path
                        .as_deref()
                        .is_some_and(|p| same(Path::new(p)))
            })
            || same(Path::new(&e.wallpaper))
            || (!e.pointer.cursor_style.starts_with("data:")
                && extension_is(Path::new(&e.pointer.cursor_style), media::IMAGES)
                && same(Path::new(&e.pointer.cursor_style)))
            || e.annotation_regions.iter().any(|a| {
                a.kind == "image" && !a.value().starts_with("data:") && same(Path::new(a.value()))
            })
    }
}
