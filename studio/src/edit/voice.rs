//! A take only becomes a permanent recording after the user chooses Keep.
use super::{
    Result,
    model::{Audio, Edit, Span},
    timeline::{Item, Map},
};
use crate::{
    audio::{self, Channel, Feed},
    wave,
};
use std::path::{Path, PathBuf};
use tempfile::NamedTempFile;

#[derive(Debug)]
pub struct Take {
    file: NamedTempFile,
    pub start: f64,
    pub duration: f64,
}
impl Take {
    pub fn preview(&self, edit: &mut Edit) {
        place(edit, self.file.path(), self.start, self.duration);
    }
    pub fn keep(self, edit: &mut Edit) -> std::result::Result<Item, (Self, String)> {
        let name = crate::recording::file_name()
            .replace("Studio-", "Voice-")
            .replace(".mp4", ".wav");
        let path = self.file.path().with_file_name(name);
        let before = edit.audio_regions.len();
        let Some(item) = place(edit, &path, self.start, self.duration) else {
            return Err((self, "No video at the selected time.".into()));
        };
        if let Err(err) = self.file.persist_noclobber(&path) {
            edit.audio_regions.truncate(before);
            let message = format!("Could not keep the take. {}", err.error);
            return Err((
                Self {
                    file: err.file,
                    ..self
                },
                message,
            ));
        }
        Ok(item)
    }
}

fn place(edit: &mut Edit, path: &Path, start: f64, duration: f64) -> Option<Item> {
    let map = Map::new(edit);
    let mut parts = vec![];
    for clip in &edit.clip_regions {
        let a = map.at_timeline(clip.span.start_ms).output;
        let b = a + clip.span.duration();
        let first = start.max(a);
        let last = (start + duration).min(b);
        if first >= last {
            continue;
        }
        let left = clip.span.start_ms + first - a;
        parts.push(Audio {
            span: Span::new("", left, left + (last - first)),
            audio_path: path.to_string_lossy().into_owned(),
            source_offset_ms: first - start,
            source_duration_ms: Some(duration),
            is_voice_over: true,
            ..Default::default()
        });
    }
    let mut selected = None;
    for a in parts {
        let item = edit.add_audio(a);
        selected.get_or_insert(item);
    }
    selected
}

pub struct Recording {
    _stream: cpal::Stream,
    feed: Feed,
    pub reference: Option<audio::Reference>,
    writer: wave::Writer,
    pub start: f64,
    end: f64,
}
impl Recording {
    pub fn begin(
        dir: &Path,
        device: &cpal::Device,
        edit: &Edit,
        start: f64,
        cleanup: audio::Cleanup,
    ) -> Result<Self> {
        let map = Map::new(edit);
        let mut end = map.duration;
        for a in edit.audio_regions.iter().filter(|a| a.is_voice_over) {
            let left = map.at_timeline(a.span.start_ms).output;
            let right = map.at_timeline(a.span.end_ms).output;
            if left <= start && start < right {
                return Err("Move to a gap in the narration track first.".into());
            }
            if left > start {
                end = end.min(left)
            }
        }
        if end - start < 100. {
            return Err("Leave room for a voice-over before the next clip.".into());
        }
        let writer = wave::Writer::new(dir).map_err(|e| e.to_string())?;
        let reference = cleanup.echo_cancellation.then(audio::Reference::default);
        let (stream, feed) = audio::open(device, audio::Input::Mic(cleanup), reference.clone())?;
        Ok(Self {
            _stream: stream,
            reference,
            feed,
            writer,
            start,
            end,
        })
    }
    pub fn level(&self) -> f32 {
        self.feed.level()
    }
    pub fn update(&mut self, position: f64) -> Result<bool> {
        if self.feed.lost() {
            return Err("The microphone disconnected.".into());
        }
        let target = ((position.min(self.end) - self.start) * 48.).round() as u64;
        while self.writer.frames() < target {
            let n = (target - self.writer.frames()).min(9600) as usize;
            let channels = [Channel {
                source: Some(self.feed.clone()),
                gain: 1.,
                muted: false,
            }];
            self.writer
                .append(&audio::mix(&channels, n, false))
                .map_err(|e| e.to_string())?;
        }
        Ok(position >= self.end)
    }
    pub fn finish(self) -> Result<Take> {
        let duration = self.writer.frames() as f64 / 48.;
        if duration < 50. {
            return Err("The take was too short.".into());
        }
        let file = self.writer.finish().map_err(|e| e.to_string())?;
        Ok(Take {
            file,
            start: self.start,
            duration,
        })
    }
}

pub fn cleanup() -> audio::Cleanup {
    use crate::library;
    library::load::<Option<audio::Cleanup>>("narration.json")
        .or_else(|| {
            super::project::read_json(&library::legacy()?.join("app-settings.json"))
                .ok()
                .and_then(|mut v| {
                    serde_json::from_value(v.get_mut("recordly.narration.micCleanup")?.take()).ok()
                })
        })
        .unwrap_or_default()
}
pub fn microphones() -> Vec<(String, cpal::Device)> {
    if cfg!(any(test, feature = "screenshots")) {
        return vec![];
    }
    let selected: Option<String> = crate::library::load("narration-input.json");
    let mut devices = audio::DeviceList::enumerate()
        .microphones
        .into_iter()
        .map(|d| (audio::device_name(&d), d))
        .collect::<Vec<_>>();
    devices.sort_by_key(|(name, _)| Some(name) != selected.as_ref());
    devices
}

pub fn dialog_dir(dir: &Path) -> PathBuf {
    dir.join("Voice-overs")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::media::Info;
    #[test]
    fn discarding_and_keeping_voice_across_a_cut() {
        let tmp = tempfile::tempdir().unwrap();
        let take = || {
            let mut writer = wave::Writer::new(tmp.path()).unwrap();
            writer.append(&vec![0; 192_000]).unwrap();
            Take {
                file: writer.finish().unwrap(),
                start: 400.,
                duration: 1000.,
            }
        };
        let a = take();
        let discarded = a.file.path().to_owned();
        drop(a);
        assert!(!discarded.exists());
        let mut edit = Edit::default();
        edit.trim_regions.push(Span::new("cut", 800., 1300.));
        edit.initialize(2500.).unwrap();
        take().keep(&mut edit).unwrap();
        assert_eq!(edit.audio_regions.len(), 2);
        assert_eq!(edit.audio_regions[1].span.start_ms, 1300.);
        assert_eq!(edit.audio_regions[1].source_offset_ms, 400.);
        let path = Path::new(&edit.audio_regions[0].audio_path);
        let info = Info::probe(path).unwrap();
        assert_eq!(info.duration, 1000.);
    }
}
