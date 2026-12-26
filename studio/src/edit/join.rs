//! Joining is one undoable edit. Keep a source-backed clip whenever the two
//! pieces are contiguous in the same recording. Otherwise stage fresh WAVs.
use super::{
    Progress, Result,
    job::Job,
    mix,
    model::{Audio, Edit, Gain},
    project::Source,
    timeline::{Item, Map},
    workspace::{Finished, Workspace},
};
use std::path::Path;
use tempfile::NamedTempFile;

const EPSILON: f64 = 0.001;
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pair {
    Video(usize),
    VideoLayer(usize),
    Audio(usize, usize),
}

impl Edit {
    pub fn join_pair(&self, item: Item, next: bool) -> Option<Pair> {
        match item {
            Item::Video(i) => {
                let left = if next { i } else { i.checked_sub(1)? };
                let a = self.clip_regions.get(left)?;
                let b = self.clip_regions.get(left + 1)?;
                if (a.span.end_ms - b.span.start_ms).abs() > EPSILON
                    || (a.source_at(a.span.end_ms) - b.source_start()).abs() > EPSILON
                    || a.muted != b.muted
                    || a.speed != b.speed
                    || a.show_source_audio != b.show_source_audio
                {
                    return None;
                }
                let settings = &self.source_audio_track_settings_by_clip;
                let first = settings.get(&a.span.id);
                let second = settings.get(&b.span.id);
                for key in first.into_iter().chain(second).flat_map(|v| v.keys()) {
                    let fallback = self
                        .default_source_audio_track_settings
                        .get(key)
                        .cloned()
                        .unwrap_or_default();
                    let a = first.and_then(|s| s.get(key)).unwrap_or(&fallback);
                    let b = second.and_then(|s| s.get(key)).unwrap_or(&fallback);
                    if a != b {
                        return None;
                    }
                }
                Some(Pair::Video(left))
            }
            Item::VideoLayer(i) => {
                let left = if next { i } else { i.checked_sub(1)? };
                let a = self.video_layers.get(left)?;
                let b = self.video_layers.get(left + 1)?;
                if (a.span.end_ms - b.span.start_ms).abs() > EPSILON
                    || (a.source_at(a.span.end_ms) - b.source_offset_ms).abs() > EPSILON
                {
                    return None;
                }
                // A single clip cannot retain two different placements, audio
                // settings or effects. Compare everything except the cut.
                let mut tail = b.clone();
                tail.span.clone_from(&a.span);
                tail.source_offset_ms = a.source_offset_ms;
                (a == &tail).then_some(Pair::VideoLayer(left))
            }
            Item::Audio(i) => {
                let selected = self.audio_regions.get(i)?;
                let t = selected.span.start_ms;
                // Track order can differ from insertion order after dragging.
                let (j, other) = self
                    .audio_regions
                    .iter()
                    .enumerate()
                    .filter(|(j, v)| {
                        *j != i
                            && v.track_index == selected.track_index
                            && (v.span.start_ms == t || (v.span.start_ms > t) == next)
                    })
                    .min_by(|(_, a), (_, b)| {
                        (a.span.start_ms - t)
                            .abs()
                            .total_cmp(&(b.span.start_ms - t).abs())
                    })?;
                let (left, right) = if next { (i, j) } else { (j, i) };
                if other.span.start_ms == t
                    || self.audio_regions[left].span.end_ms
                        > self.audio_regions[right].span.start_ms + EPSILON
                    || selected.ducking_amount != other.ducking_amount
                {
                    return None;
                }
                Some(Pair::Audio(left, right))
            }
            _ => None,
        }
    }
    fn join_video(&mut self, i: usize) -> Item {
        let right = self.clip_regions.remove(i + 1);
        let left = &mut self.clip_regions[i];
        left.span.end_ms = right.span.end_ms;
        self.source_audio_track_settings_by_clip
            .remove(&right.span.id);
        for sound in &mut self.audio_regions {
            if sound.parent() == Some(right.span.id.as_str()) {
                sound.link(&left.span.id);
            }
        }
        Item::Video(i)
    }
}

pub struct Joined {
    revision: u64,
    left: usize,
    right: usize,
    audio: Audio,
    files: Vec<NamedTempFile>,
}
impl Joined {
    fn prepare(
        &mut self,
        source: &Source,
        directory: &Path,
        right: Audio,
        map: &Map,
        progress: &Progress,
    ) -> Result<()> {
        progress.check()?;
        let left = &mut self.audio;
        let start = left.span.start_ms;
        // Close a normal lane gap. Keep the clock across deleted
        // video, otherwise moving the tail into a cut would mute it.
        let (a, b) = (left.span.end_ms, right.span.end_ms);
        let close_gap =
            (map.at_timeline(b).output - map.at_timeline(a).output - (b - a)).abs() <= EPSILON;
        let gap = if close_gap {
            0.
        } else {
            (right.span.start_ms - left.span.end_ms).max(0.)
        };
        let offset = left.span.duration() + gap;
        let duration = offset + right.span.duration();
        let same_level = left.gain == right.gain;
        let consecutive = gap == 0.
            && same_level
            && left.audio_path == right.audio_path
            && left.stream == right.stream
            && left.speed == right.speed
            && left.unfiltered_audio_path == right.unfiltered_audio_path
            && left.denoise() == right.denoise()
            && (left.source_offset_ms + offset * left.speed - right.source_offset_ms).abs()
                <= EPSILON;
        let mut parts = [left.clone(), right.clone()];
        if left.parent() != right.parent()
            || (left.span.end_ms - right.span.start_ms).abs() > EPSILON
        {
            left.unlink();
        }
        left.span.end_ms = start + duration;
        let speech = left.voice() && right.voice();
        left.is_voice_over &= right.is_voice_over;
        left.is_microphone = speech && !left.is_voice_over;
        if consecutive {
            if let (Some(a), Some(b)) = (left.source_duration_ms, right.source_duration_ms) {
                left.source_duration_ms =
                    Some(a.max(b).max(left.source_offset_ms + duration * left.speed));
            } else {
                left.source_duration_ms = None;
            }
            return Ok(());
        }
        if !(1.0..=604_800_000.).contains(&duration) {
            return Err("Joined audio exceeds the supported file duration.".into());
        }
        parts[0].span.start_ms = 0.;
        parts[0].span.end_ms -= start;
        parts[1].span.start_ms = offset;
        parts[1].span.end_ms = duration;
        for p in &mut parts {
            if !(0.25..=4.).contains(&p.speed) || p.source_offset_ms < 0. {
                return Err("Invalid audio clip timing.".into());
            }
            if same_level {
                p.gain = Gain::default();
            }
        }
        // A common live filter stays reversible. With mixed or previously
        // filtered speech, retain a second, original-sound version as well.
        let clean = left.voice()
            && parts
                .iter()
                .all(|p| p.denoise() && p.unfiltered_audio_path.is_none());
        let backup = left.voice() && !clean && parts.iter().any(Audio::denoise);
        if clean {
            for p in &mut parts {
                p.set_denoise(false);
            }
        }
        left.unfiltered_audio_path = None;
        let start_phase = if backup {
            let mut original = parts.clone();
            for p in &mut original {
                p.set_denoise(false);
            }
            let file = mix::join_audio(source, directory, original, progress, 0.0..0.5)?;
            left.unfiltered_audio_path = Some(file.path().to_string_lossy().into_owned());
            self.files.push(file);
            0.5
        } else {
            0.
        };
        let file = mix::join_audio(source, directory, parts, progress, start_phase..1.)?;
        left.audio_path = file.path().to_string_lossy().into_owned();
        self.files.push(file);
        if !same_level {
            left.gain = Gain::default();
        }
        if left.speed != 1. || right.speed != 1. {
            left.unlink();
        }
        left.speed = 1.;
        left.stream = 0;
        left.source_offset_ms = 0.;
        left.source_duration_ms = Some(duration);
        left.extra.insert("reduceNoise".into(), clean.into());
        progress.check()
    }
    pub fn apply(self, edit: &mut Edit, revision: u64) -> Result<Item> {
        if self.revision != revision
            || edit.join_pair(Item::Audio(self.left), true)
                != Some(Pair::Audio(self.left, self.right))
        {
            return Err("The audio clips changed. Select them again.".into());
        }
        for file in self.files {
            file.keep().map_err(|e| e.error.to_string())?;
        }
        edit.audio_regions[self.left] = self.audio;
        edit.audio_regions.remove(self.right);
        Ok(Item::Audio(self.left - usize::from(self.right < self.left)))
    }
}

impl Workspace {
    pub(super) fn join(&mut self, item: Item, next: bool) -> Result<()> {
        let s = self.session.as_mut().ok_or("Open a project first.")?;
        match s
            .edit()
            .join_pair(item, next)
            .ok_or("Select compatible neighboring clips.")?
        {
            Pair::Video(i) => {
                let item = s.model().join_video(i);
                s.select(item);
                s.commit(false);
            }
            Pair::VideoLayer(i) => {
                let layers = &mut s.model().video_layers;
                let end = layers.remove(i + 1).span.end_ms;
                layers[i].span.end_ms = end;
                s.select(Item::VideoLayer(i));
                s.commit(false);
            }
            Pair::Audio(left, right) => {
                let source = s.doc.source.clone();
                let directory = self.dir.clone();
                let mut joined = Joined {
                    revision: s.history.revision,
                    left,
                    right,
                    audio: s.edit().audio_regions[left].clone(),
                    files: vec![],
                };
                let tail = s.edit().audio_regions[right].clone();
                let map = s.map.clone();
                self.busy = Some(Job::start("Joining audio", move |progress| {
                    joined.prepare(&source, &directory, tail, &map, progress)?;
                    Ok(Finished::Joined(Box::new(joined)))
                }));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::{mix::Mixer, model::Span, project::Document, tests::sample};
    use super::*;
    use std::fs;

    fn timeline() -> Edit {
        let mut e = Edit::default();
        e.initialize(2000.).unwrap();
        e
    }

    #[test]
    fn joining_a_video_split_preserves_speeds_gains_and_detached_audio() {
        let mut e = timeline();
        e.clip_regions[0].muted = true;
        let mut audio = Audio {
            span: Span::new("a", 0., 2000.),
            ..Default::default()
        };
        audio.link(&e.clip_regions[0].span.id);
        e.audio_regions.push(audio);
        e.retime(0, 2.).unwrap();
        e.split(Item::Video(0), 350.).unwrap();
        let left = e.clip_regions[0].span.id.clone();
        let right = e.clip_regions[1].span.id.clone();
        assert_eq!(e.audio_regions[1].parent(), Some(right.as_str()));
        assert_eq!(e.join_pair(Item::Video(1), false), Some(Pair::Video(0)));
        e.clip_regions[1].source_start_ms = Some(701.);
        assert!(e.join_pair(Item::Video(0), true).is_none());
        e.clip_regions[1].source_start_ms = Some(700.);
        e.clip_regions[0].show_source_audio = false;
        assert!(e.join_pair(Item::Video(0), true).is_none());
        e.clip_regions[0].show_source_audio = true;
        let gain = Gain {
            volume: 0.4,
            normalize: true,
        };
        e.source_audio_track_settings_by_clip
            .entry(right.clone())
            .or_default()
            .insert("mic".into(), gain.clone());
        assert!(e.join_pair(Item::Video(0), true).is_none());
        e.default_source_audio_track_settings
            .insert("mic".into(), gain);
        assert!(e.join_pair(Item::Video(0), true).is_some());
        assert_eq!(e.join_video(0), Item::Video(0));
        assert_eq!(e.clip_regions.len(), 1);
        assert_eq!(e.clip_regions[0].source_at(750.), 1500.);
        assert!(!e.source_audio_track_settings_by_clip.contains_key(&right));
        assert!(
            e.audio_regions
                .iter()
                .all(|a| a.parent() == Some(left.as_str()))
        );
        e.retime(0, 1.).unwrap();
        assert_eq!(e.audio_regions[1].span.start_ms, 700.);
        assert_eq!(e.audio_regions[1].span.end_ms, 2000.);
    }

    fn sound(root: &Path, first: i16, second: i16) -> String {
        let mut writer = crate::wave::Writer::new(root).unwrap();
        for level in [first, second] {
            let block = level.to_le_bytes().repeat(48_000);
            writer.append(&block).unwrap();
        }
        let (_, path) = writer.finish().unwrap().keep().unwrap();
        path.to_string_lossy().into_owned()
    }

    fn fixture(root: &Path) -> Document {
        let mut doc = Document::open(&sample(root), None).unwrap();
        let e = &mut doc.project.editor;
        e.clip_regions[0].muted = true;
        // Insertion order is deliberately the reverse of playback order.
        e.audio_regions = vec![
            Audio {
                span: Span::new("tail", 900., 1300.),
                audio_path: sound(root, 0, -8000),
                source_offset_ms: 500.,
                gain: Gain {
                    volume: 0.25,
                    normalize: false,
                },
                ..Default::default()
            },
            Audio {
                span: Span::new("first", 100., 500.),
                audio_path: sound(root, 6000, 0),
                gain: Gain {
                    volume: 0.5,
                    normalize: false,
                },
                ..Default::default()
            },
        ];
        doc
    }
    fn staged(e: &Edit) -> Joined {
        Joined {
            revision: 4,
            left: 1,
            right: 0,
            audio: e.audio_regions[1].clone(),
            files: vec![],
        }
    }
    fn samples(doc: &Document) -> Vec<i16> {
        let mut m = Mixer::new(&doc.source, &doc.project.editor, 0.).unwrap();
        let mut data = vec![];
        while let Some(pcm) = m.block().unwrap() {
            data.extend(
                pcm.as_chunks::<4>()
                    .0
                    .iter()
                    .map(|p| i16::from_le_bytes([p[0], p[1]])),
            );
        }
        data
    }

    #[test]
    fn joining_different_files_closes_an_ordinary_gap_preserving_levels_and_offsets() {
        let dir = tempfile::tempdir().unwrap();
        let mut doc = fixture(dir.path());
        let e = &mut doc.project.editor;
        let original = e.audio_regions.clone();
        let input = fs::read(&original[1].audio_path).unwrap();
        assert_eq!(e.join_pair(Item::Audio(0), false), Some(Pair::Audio(1, 0)));
        e.audio_regions[1].ducking_amount = 0.7;
        assert!(e.join_pair(Item::Audio(0), false).is_none());
        e.audio_regions[1].ducking_amount = 0.;
        let mut joined = staged(e);
        joined
            .prepare(
                &doc.source,
                dir.path(),
                original[0].clone(),
                &Map::new(e),
                &Progress::default(),
            )
            .unwrap();
        assert_eq!(joined.apply(e, 4).unwrap(), Item::Audio(0));
        let merged = &e.audio_regions[0];
        assert_eq!(merged.span, Span::new("first", 100., 900.));
        assert_eq!(merged.gain, Gain::default());
        assert_eq!(merged.source_duration_ms, Some(800.));
        assert_eq!(merged.source_offset_ms, 0.);
        let data = fs::read(&merged.audio_path).unwrap();
        assert_eq!(data.len(), 80 + 38_400 * 6);
        assert_eq!(fs::read(&original[1].audio_path).unwrap(), input);
        let path = dir.path().join("joined.recordly");
        doc.save(&path).unwrap();
        let reopened = Document::open(&path, None).unwrap();
        let pcm = samples(&reopened);
        assert_eq!(pcm.len(), 96_000);
        for (ms, level) in [
            (99, 0),
            (100, 3000),
            (499, 3000),
            (500, -2000),
            (899, -2000),
            (900, 0),
        ] {
            assert!(
                pcm[ms * 48].abs_diff(level) <= 1,
                "at {ms} ms got {}",
                pcm[ms * 48]
            );
        }
    }

    #[test]
    fn gap_over_a_deleted_section_does_not_swallow_the_second_sound() {
        let dir = tempfile::tempdir().unwrap();
        let mut doc = fixture(dir.path());
        let e = &mut doc.project.editor;
        e.split(Item::Video(0), 500.).unwrap();
        e.split(Item::Video(1), 900.).unwrap();
        e.delete(Item::Video(1)).unwrap();
        assert!(e.join_pair(Item::Video(0), true).is_none());
        let before = samples(&doc);
        let e = &mut doc.project.editor;
        let mut joined = staged(e);
        joined
            .prepare(
                &doc.source,
                dir.path(),
                e.audio_regions[0].clone(),
                &Map::new(e),
                &Progress::default(),
            )
            .unwrap();
        joined.apply(e, 4).unwrap();
        assert_eq!(e.audio_regions[0].span.end_ms, 1300.);
        let after = samples(&doc);
        assert_eq!(after.len(), 76_800);
        assert!(after[550 * 48] < -1998);
        assert!(before == after);
    }
    #[test]
    fn rejoining_same_file_keeps_the_source_and_rejects_a_changed_timeline() {
        let dir = tempfile::tempdir().unwrap();
        let mut doc = fixture(dir.path());
        let e = &mut doc.project.editor;
        let mut other = e.audio_regions[1].clone();
        other.span = Span::new("b", 500., 900.);
        other.source_offset_ms = 400.;
        e.audio_regions[0] = other.clone();
        let mut joined = staged(e);
        joined
            .prepare(
                &doc.source,
                dir.path(),
                other,
                &Map::new(e),
                &Progress::default(),
            )
            .unwrap();
        assert!(joined.files.is_empty());
        assert_eq!(joined.audio.audio_path, e.audio_regions[1].audio_path);
        assert_eq!(joined.audio.span.end_ms, 900.);
        assert!(joined.apply(e, 5).is_err());
        assert_eq!(e.audio_regions.len(), 2);
    }
    #[test]
    fn mixed_cleanup_keeps_a_reversible_copy_and_cancellation_leaves_no_output() {
        let dir = tempfile::tempdir().unwrap();
        let mut doc = fixture(dir.path());
        let e = &mut doc.project.editor;
        for a in &mut e.audio_regions {
            a.is_voice_over = true;
        }
        e.audio_regions[0].set_denoise(true);
        let original = e.audio_regions.clone();
        let mut joined = staged(e);
        let task = Progress::default();
        task.cancel();
        assert!(
            joined
                .prepare(
                    &doc.source,
                    dir.path(),
                    original[0].clone(),
                    &Map::new(e),
                    &task
                )
                .is_err()
        );
        assert!(joined.files.is_empty());
        assert_eq!(e.audio_regions, original);
        joined
            .prepare(
                &doc.source,
                dir.path(),
                original[0].clone(),
                &Map::new(e),
                &Progress::default(),
            )
            .unwrap();
        assert_eq!(joined.files.len(), 2);
        let paths: Vec<_> = joined.files.iter().map(|f| f.path().to_owned()).collect();
        assert!(joined.apply(e, 5).is_err());
        assert!(paths.iter().all(|p| !p.exists()));
        let mut joined = staged(e);
        joined
            .prepare(
                &doc.source,
                dir.path(),
                original[0].clone(),
                &Map::new(e),
                &Progress::default(),
            )
            .unwrap();
        joined.apply(e, 4).unwrap();
        let a = &mut e.audio_regions[0];
        assert!(a.denoise());
        let processed = a.audio_path.clone();
        a.set_denoise(false);
        assert_ne!(a.audio_path, processed);
        assert!(Path::new(&processed).exists());
        assert!(samples(&doc)[600 * 48] < -1998);
    }
}
