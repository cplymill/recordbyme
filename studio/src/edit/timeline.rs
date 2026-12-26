//! Translation between retained video, editor positions (with gaps), and the
//! continuous output clock used by playback, audio mixing and both exporters.
use super::{Result, media::Track, model::*};

pub(super) const MAX_MS: f64 = 2_419_200_000.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Item {
    Video(usize),
    VideoLayer(usize),
    Audio(usize),
    Zoom(usize),
    Note(usize),
    Caption(usize),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Time {
    pub output: f64,
    pub timeline: f64,
    pub source: f64,
    pub clip: Option<usize>,
}

#[derive(Clone, Debug)]
pub(super) struct Segment {
    pub output: f64,
    pub start: f64,
    pub end: f64,
    source: f64,
    speed: f64,
    pub clip: Option<usize>,
}
#[derive(Clone, Copy, Eq, PartialEq)]
pub enum Clock {
    Source,
    Timeline,
    Output,
}

impl Segment {
    fn origin(&self, clock: Clock) -> f64 {
        match clock {
            Clock::Timeline => self.start,
            Clock::Output => self.output,
            Clock::Source => self.source,
        }
    }
    fn scale(&self, clock: Clock) -> f64 {
        if clock == Clock::Source {
            self.speed
        } else {
            1.
        }
    }
    fn limit(&self, clock: Clock) -> f64 {
        if clock == Clock::Timeline {
            return self.end;
        }
        self.origin(clock) + (self.end - self.start) * self.scale(clock)
    }
    fn convert(&self, t: f64, from: Clock, to: Clock) -> f64 {
        let bounded = t.clamp(self.origin(from), self.limit(from));
        if from == to {
            return bounded;
        }
        let offset = (bounded - self.origin(from)) / self.scale(from);
        self.origin(to) + offset * self.scale(to)
    }
    fn at(&self, t: f64) -> Time {
        let timeline = t.clamp(self.start, self.end);
        let offset = timeline - self.start;
        Time {
            output: self.output + offset,
            timeline,
            source: self.source + offset * self.speed,
            clip: self.clip,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Map {
    pub(super) segments: Vec<Segment>,
    pub duration: f64,
    ordered_sources: bool,
}

impl Map {
    pub fn new(edit: &Edit) -> Self {
        assert!(!edit.clip_regions.is_empty(), "A timeline requires video");
        let mut segments: Vec<_> = edit
            .clip_regions
            .iter()
            .enumerate()
            .map(|(i, c)| Segment {
                start: c.span.start_ms,
                end: c.span.end_ms,
                source: c.source_start(),
                speed: c.speed,
                clip: Some(i),
                output: 0.,
            })
            .collect();
        // Playback keeps the union of visible video intervals. Fill only holes
        // between primary clips, so overlaps neither repeat nor extend time.
        if !edit.video_layers.is_empty() {
            let mut layers: Vec<_> = edit.video_layers.iter().map(|v| &v.span).collect();
            layers.sort_by(|a, b| a.start_ms.total_cmp(&b.start_ms));
            let mut until: f64 = 0.;
            let mut primary = 0;
            for span in layers {
                let mut start = span.start_ms.max(until);
                until = until.max(span.end_ms);
                while start < span.end_ms {
                    let mut end = span.end_ms;
                    if let Some(c) = edit.clip_regions.get(primary) {
                        if c.span.end_ms <= start {
                            primary += 1;
                            continue;
                        }
                        if c.span.start_ms <= start {
                            start = c.span.end_ms;
                            continue;
                        }
                        end = end.min(c.span.start_ms);
                    }
                    segments.push(Segment {
                        start,
                        end,
                        output: 0.,
                        source: start,
                        speed: 1.,
                        clip: None,
                    });
                    start = end;
                }
            }
            segments.sort_by(|a, b| a.start.total_cmp(&b.start));
        }
        let mut duration = 0.;
        for s in &mut segments {
            s.output = duration;
            duration += s.end - s.start;
        }
        let ordered_sources = segments
            .windows(2)
            .all(|w| w[0].limit(Clock::Source) <= w[1].source);
        Self {
            segments,
            duration,
            ordered_sources,
        }
    }
    pub fn at_output(&self, t: f64) -> Time {
        let i = self
            .segments
            .partition_point(|s| s.output <= t)
            .saturating_sub(1);
        let s = &self.segments[i];
        s.at(s.start + (t - s.output))
    }
    pub fn at_timeline(&self, t: f64) -> Time {
        let i = self
            .segments
            .partition_point(|s| s.end <= t)
            .min(self.segments.len() - 1);
        self.segments[i].at(t)
    }
    pub fn timeline_for_source(&self, t: f64, end: bool) -> f64 {
        for s in self.segments.iter().filter(|s| s.clip.is_some()) {
            let local = (t - s.source) / s.speed;
            if local >= 0. && (local < s.end - s.start || end && local <= s.end - s.start) {
                return s.start + local;
            }
        }
        t
    }
    fn retained(&self, start: f64, end: f64, from: Clock, to: Clock) -> Option<(f64, f64)> {
        if !start.is_finite() || !end.is_finite() || end <= start {
            return None;
        }
        let segments = &self.segments;
        let (first, last) = if from == Clock::Source && !self.ordered_sources {
            // Older projects may reference overlapping pieces of source footage.
            let overlaps = |s: &&Segment| s.limit(from) > start && s.origin(from) < end;
            (
                segments.iter().find(overlaps)?,
                segments.iter().rfind(overlaps)?,
            )
        } else {
            let left = segments.partition_point(|s| s.limit(from) <= start);
            let right = segments.partition_point(|s| s.origin(from) < end);
            if right <= left {
                return None;
            }
            (&segments[left], &segments[right - 1])
        };
        let left = first.convert(start, from, to);
        let right = last.convert(end, from, to);
        (right - left > 1e-6).then_some((left, right))
    }

    // Trim against retained footage before crossing clocks. A cue wholly
    // inside a deleted interval must never serialize with zero duration.
    pub fn map_cues(&self, cues: &mut Vec<Cue>, from: Clock, to: Clock) {
        cues.retain_mut(|cue| {
            let Some((start, end)) = self.retained(cue.span.start_ms, cue.span.end_ms, from, to)
            else {
                return false;
            };
            let before = cue.words.len();
            cue.words.retain_mut(|word| {
                let left = word.start_ms.max(cue.span.start_ms);
                let right = word.end_ms.min(cue.span.end_ms);
                let Some((a, b)) = self.retained(left, right, from, to) else {
                    return false;
                };
                word.start_ms = a;
                word.end_ms = b;
                true
            });
            if cue.words.len() != before {
                if cue.words.is_empty() {
                    return false;
                }
                cue.words_to_text();
            }
            cue.span.start_ms = start;
            cue.span.end_ms = end;
            true
        });
    }
    pub fn project_cues(&self, cues: &[Cue]) -> Vec<Cue> {
        let mut out = cues.to_vec();
        self.map_cues(&mut out, Clock::Timeline, Clock::Output);
        out.retain(|c| c.span.end_ms.round() > c.span.start_ms.round());
        out.sort_by(|a, b| a.span.start_ms.total_cmp(&b.span.start_ms));
        out
    }
}

pub(super) fn next_id<'a>(prefix: &str, spans: impl Iterator<Item = &'a Span>) -> String {
    let max = spans
        .filter_map(|s| {
            s.id.strip_prefix(prefix)?
                .strip_prefix('-')?
                .parse::<u64>()
                .ok()
        })
        .max()
        .unwrap_or(0);
    format!("{prefix}-{}", max as u128 + 1)
}

/// The retained part of a recording channel. Both the mixer and Detach
/// use these bounds so a sidecar start delay is only applied once.
pub struct TrackSlice {
    pub start: f64,
    pub end: f64,
    pub offset: f64,
}
impl Track {
    pub fn portion(&self, clip: &Clip) -> Option<TrackSlice> {
        let origin = clip.source_start() - self.start_delay_ms;
        let span = &clip.span;
        let start = span.start_ms + (-origin / clip.speed).max(0.);
        let end = self.duration_ms.map_or(span.end_ms, |ms| {
            (span.start_ms + (ms - origin) / clip.speed).min(span.end_ms)
        });
        (start < end).then_some(TrackSlice {
            start,
            end,
            offset: origin.max(0.),
        })
    }
}

const PARENT: &str = "recordingClipId";

impl Audio {
    pub(super) fn parent(&self) -> Option<&str> {
        self.extra.get(PARENT).and_then(|v| v.as_str())
    }
    pub(super) fn link(&mut self, id: &str) {
        self.extra.insert(PARENT.into(), id.into());
    }
    pub fn unlink(&mut self) {
        self.extra.remove(PARENT);
    }
    fn split_at(&mut self, at: f64, new_id: String) -> Self {
        let mut right = self.clone();
        right.span.id = new_id;
        right.source_offset_ms += (at - self.span.start_ms) * self.speed;
        right.span.start_ms = at;
        self.span.end_ms = at;
        right
    }
}
impl Edit {
    pub fn span(&self, item: Item) -> Option<&Span> {
        Some(match item {
            Item::Video(i) => &self.clip_regions.get(i)?.span,
            Item::VideoLayer(i) => &self.video_layers.get(i)?.span,
            Item::Audio(i) => &self.audio_regions.get(i)?.span,
            Item::Zoom(i) => &self.zoom_regions.get(i)?.span,
            Item::Note(i) => &self.annotation_regions.get(i)?.span,
            Item::Caption(i) => &self.auto_captions.get(i)?.span,
        })
    }
    pub fn items(&self) -> impl Iterator<Item = Item> + '_ {
        (0..self.clip_regions.len())
            .map(Item::Video)
            .chain((0..self.video_layers.len()).map(Item::VideoLayer))
            .chain((0..self.zoom_regions.len()).map(Item::Zoom))
            .chain((0..self.annotation_regions.len()).map(Item::Note))
            .chain((0..self.audio_regions.len()).map(Item::Audio))
            .chain((0..self.auto_captions.len()).map(Item::Caption))
    }
    pub fn last_ms(&self) -> f64 {
        self.video_layers.iter().map(|v| v.span.end_ms).fold(
            self.clip_regions.last().map_or(0., |c| c.span.end_ms),
            f64::max,
        )
    }
    /// The End key places the playhead just past the last visible frame.
    pub(super) fn frame_time(&self, t: f64) -> f64 {
        t.min((self.last_ms() - 0.001).max(0.))
    }
    pub fn track(&self, clip: &Clip, track: &Track) -> Gain {
        self.source_audio_track_settings_by_clip
            .get(&clip.span.id)
            .and_then(|s| s.get(&track.id))
            .or_else(|| self.default_source_audio_track_settings.get(&track.id))
            .cloned()
            .unwrap_or_default()
    }
    pub(super) fn retain_captions(&mut self) {
        if !self.auto_captions.is_empty() {
            Map::new(self).map_cues(&mut self.auto_captions, Clock::Timeline, Clock::Timeline);
        }
    }
    pub fn delete(&mut self, item: Item) -> Result<()> {
        self.span(item).ok_or("Select a timeline item.")?;
        match item {
            Item::Video(i) => {
                if self.clip_regions.len() == 1 {
                    return Err("Keep at least one piece of video.".into());
                }
                let clip = self.clip_regions.remove(i);
                self.audio_regions
                    .retain(|a| a.parent() != Some(clip.span.id.as_str()));
                self.source_audio_track_settings_by_clip
                    .remove(&clip.span.id);
                self.retain_captions();
            }
            Item::VideoLayer(i) => {
                self.video_layers.remove(i);
                self.retain_captions();
            }
            Item::Audio(i) => {
                self.audio_regions.remove(i);
            }
            Item::Note(i) => {
                self.annotation_regions.remove(i);
            }
            Item::Zoom(i) => {
                self.zoom_regions.remove(i);
            }
            Item::Caption(i) => {
                self.auto_captions.remove(i);
            }
        }
        Ok(())
    }

    pub fn split(&mut self, item: Item, t: f64) -> Result<()> {
        if let Item::Caption(i) = item {
            return self.split_caption(i, t);
        }
        let span = self.span(item).ok_or("Select a clip.")?;
        if !t.is_finite() || t - span.start_ms < 1. || span.end_ms - t < 1. {
            return Err("Place the playhead inside the clip.".into());
        }
        match item {
            Item::Video(i) => {
                let mut right = self.clip_regions[i].clone();
                let id = next_id("clip", self.clip_regions.iter().map(|c| &c.span));
                if let Some(settings) = self
                    .source_audio_track_settings_by_clip
                    .get(&right.span.id)
                    .cloned()
                {
                    self.source_audio_track_settings_by_clip
                        .insert(id.clone(), settings);
                }
                // Keep each detached microphone and desktop piece aligned
                // with the new video that owns it. Process back to front
                // because an audio split inserts an item after its left half.
                for j in (0..self.audio_regions.len()).rev() {
                    let a = &self.audio_regions[j];
                    if a.parent() != Some(right.span.id.as_str()) || a.span.end_ms <= t {
                        continue;
                    }
                    if a.span.start_ms < t {
                        let new_id = self.audio_id();
                        let mut tail = self.audio_regions[j].split_at(t, new_id);
                        tail.link(&id);
                        self.audio_regions.insert(j + 1, tail);
                    } else {
                        self.audio_regions[j].link(&id);
                    }
                }
                let source = right.source_at(t);
                right.source_start_ms = ((source - t).abs() > 0.001).then_some(source);
                right.span.id = id;
                right.span.start_ms = t;
                self.clip_regions[i].span.end_ms = t;
                self.clip_regions.insert(i + 1, right);
            }
            Item::VideoLayer(i) => {
                let mut tail = self.video_layers[i].clone();
                tail.span.id = next_id("video", self.video_layers.iter().map(|v| &v.span));
                tail.source_offset_ms = tail.source_at(t);
                tail.span.start_ms = t;
                self.video_layers[i].span.end_ms = t;
                self.video_layers.insert(i + 1, tail);
            }
            Item::Audio(i) => {
                let new_id = self.audio_id();
                let right = self.audio_regions[i].split_at(t, new_id);
                self.audio_regions.insert(i + 1, right);
            }
            _ => return Err("Select video, audio or a caption to split.".into()),
        }
        Ok(())
    }

    pub fn retime(&mut self, i: usize, speed: f64) -> Result<()> {
        if !(0.25..=4.).contains(&speed) {
            return Err("Choose a speed between 0.25× and 4×.".into());
        }
        let clip = self.clip_regions.get(i).ok_or("Select a video clip.")?;
        let scale = clip.speed / speed;
        let range = &clip.span;
        let new_end = range.start_ms + range.duration() * scale;
        if new_end > MAX_MS {
            return Err("The slower clip would exceed the timeline limit.".into());
        }
        if new_end - range.start_ms < 1. {
            return Err("A clip must last at least one millisecond.".into());
        }
        if self
            .clip_regions
            .get(i + 1)
            .is_some_and(|c| c.span.start_ms + 1e-6 < new_end)
        {
            return Err("The slower clip would overlap the next clip. Trim it first.".into());
        }
        let warp = |t: f64| {
            if t >= range.start_ms && t <= range.end_ms {
                range.start_ms + (t - range.start_ms) * scale
            } else {
                t
            }
        };
        let mut zooms = self.zoom_regions.clone();
        for z in &mut zooms {
            z.span.start_ms = warp(z.span.start_ms);
            z.span.end_ms = warp(z.span.end_ms);
        }
        if zooms.iter().any(|z| z.span.duration() < 1.)
            || zooms
                .windows(2)
                .any(|w| w[0].span.end_ms > w[1].span.start_ms)
        {
            return Err("The speed change would overlap two zooms.".into());
        }
        self.zoom_regions = zooms;
        // Detached source audio follows a rate change. Independently placed
        // narration and imported tracks keep their own wall-clock durations.
        for audio in &mut self.audio_regions {
            if audio.parent() == Some(clip.span.id.as_str())
                && audio.span.start_ms >= range.start_ms
                && audio.span.end_ms <= range.end_ms
            {
                audio.span.start_ms = warp(audio.span.start_ms);
                audio.span.end_ms = warp(audio.span.end_ms);
                audio.speed = speed;
            }
        }
        for cue in &mut self.auto_captions {
            cue.span.start_ms = warp(cue.span.start_ms);
            cue.span.end_ms = warp(cue.span.end_ms);
            for word in &mut cue.words {
                word.start_ms = warp(word.start_ms);
                word.end_ms = warp(word.end_ms);
            }
        }
        self.clip_regions[i].speed = speed;
        self.clip_regions[i].span.end_ms = new_end;
        self.retain_captions();
        Ok(())
    }

    fn move_video(&mut self, item: Item, start: f64, end: f64) -> Result<()> {
        let (min, max) = self.video_bounds(item);
        if start < min || end > max + 0.001 {
            return Err("Move the clip into a gap on its video row.".into());
        }
        let old = self.span(item).ok_or("Select a video clip.")?.clone();
        let delta = start - old.start_ms;
        if delta.abs() < 0.000001 {
            return Ok(());
        }
        let shift = |s: &mut Span| {
            s.start_ms += delta;
            s.end_ms += delta;
        };
        // The primary recording owns its detached source tracks and zooms.
        if let Item::Video(_) = item {
            for a in &mut self.audio_regions {
                if a.parent() == Some(old.id.as_str()) {
                    shift(&mut a.span)
                }
            }
            for z in &mut self.zoom_regions {
                if z.span.start_ms >= old.start_ms && z.span.end_ms <= old.end_ms {
                    shift(&mut z.span)
                }
            }
            self.zoom_regions
                .sort_by(|a, b| a.span.start_ms.total_cmp(&b.span.start_ms));
        }
        // Captions and notes on a stand-alone ending follow that footage.
        // Moving an overlay must leave the underlying recording's edits alone.
        let underneath: Vec<_> = if let Item::VideoLayer(i) = item {
            self.clip_regions
                .iter()
                .map(|c| &c.span)
                .chain(
                    self.video_layers
                        .iter()
                        .enumerate()
                        .filter(|(j, _)| *j != i)
                        .map(|(_, v)| &v.span),
                )
                .filter(|s| s.start_ms < old.end_ms && old.start_ms < s.end_ms)
                .collect()
        } else {
            vec![]
        };
        let follows = |s: &Span| {
            s.start_ms >= old.start_ms
                && s.end_ms <= old.end_ms
                && !underneath
                    .iter()
                    .any(|b| b.start_ms < s.end_ms && s.start_ms < b.end_ms)
        };
        for a in &mut self.annotation_regions {
            if follows(&a.span) {
                shift(&mut a.span)
            }
        }
        for cue in &mut self.auto_captions {
            if follows(&cue.span) {
                shift(&mut cue.span);
                for w in &mut cue.words {
                    w.start_ms += delta;
                    w.end_ms += delta;
                }
            }
        }
        for m in &mut self.markers {
            if old.contains(*m) && !underneath.iter().any(|s| s.contains(*m)) {
                *m += delta;
            }
        }
        self.markers.sort_by(f64::total_cmp);
        let span = match item {
            Item::Video(i) => {
                let clip = &mut self.clip_regions[i];
                // Pin the source timestamp before changing the timeline start.
                // Otherwise dragging to zero would restore the deleted opening.
                clip.source_start_ms = Some(clip.source_start());
                &mut clip.span
            }
            Item::VideoLayer(i) => &mut self.video_layers[i].span,
            _ => unreachable!(),
        };
        span.start_ms = start;
        span.end_ms = end;
        self.retain_captions();
        Ok(())
    }

    pub fn set_range(&mut self, item: Item, start: f64, end: f64, moving: bool) -> Result<()> {
        let span = self.span(item).ok_or("Select a timeline item.")?;
        if !start.is_finite()
            || !end.is_finite()
            || start < 0.
            || end > MAX_MS
            || (!matches!(item, Item::VideoLayer(_))
                && !(moving && matches!(item, Item::Video(_)))
                && end > self.last_ms().max(span.end_ms) + 0.01)
            || end - start < 1.
        {
            return Err("Keep the selection inside the timeline.".into());
        }
        let delta = start - span.start_ms;
        if moving
            && matches!(item, Item::Video(_) | Item::VideoLayer(_))
            && ((end - start) - span.duration()).abs() > 0.001
        {
            return Err("Moving a video must preserve its duration.".into());
        }
        let target = match item {
            Item::Video(_) | Item::VideoLayer(_) if moving => {
                return self.move_video(item, start, end);
            }
            Item::VideoLayer(i) => return self.trim_layer(i, start, end),
            Item::Video(i) => {
                if start < span.start_ms || end > span.end_ms {
                    return Err("Trim the clip from either end.".into());
                }
                let c = &mut self.clip_regions[i];
                let src = c.source_at(start);
                self.audio_regions.retain_mut(|a| {
                    if a.parent() != Some(c.span.id.as_str()) {
                        return true;
                    }
                    let left = a.span.start_ms.max(start);
                    let right = a.span.end_ms.min(end);
                    if left >= right {
                        return false;
                    }
                    a.source_offset_ms += (left - a.span.start_ms) * a.speed;
                    a.span.start_ms = left;
                    a.span.end_ms = right;
                    true
                });
                c.source_start_ms = ((src - start).abs() > 0.001).then_some(src);
                &mut c.span
            }
            Item::Audio(i) => {
                let a = &mut self.audio_regions[i];
                if !moving {
                    let offset = a.source_offset_ms + delta * a.speed;
                    if offset < 0.
                        || a.source_duration_ms
                            .is_some_and(|ms| offset + (end - start) * a.speed > ms + 1.)
                    {
                        return Err("The selection extends past the audio source.".into());
                    }
                    a.source_offset_ms = offset;
                }
                // Moving a sound away from its video, or extending it beyond
                // that video, makes its placement independent of future cuts.
                if moving && delta != 0.
                    || a.parent().is_some_and(|id| {
                        !self.clip_regions.iter().any(|c| {
                            c.span.id == id && start >= c.span.start_ms && end <= c.span.end_ms
                        })
                    })
                {
                    a.unlink();
                }
                &mut a.span
            }
            Item::Note(i) => &mut self.annotation_regions[i].span,
            Item::Zoom(i) => {
                if (i > 0 && self.zoom_regions[i - 1].span.end_ms > start)
                    || self
                        .zoom_regions
                        .get(i + 1)
                        .is_some_and(|n| n.span.start_ms < end)
                {
                    return Err("Zooms cannot overlap.".into());
                }
                &mut self.zoom_regions[i].span
            }
            Item::Caption(i) => {
                let min_ms = self.auto_captions[i].words.len().max(1) as f64;
                let end = end.max(start + min_ms).min(self.last_ms());
                let map = Map::new(self);
                let (start, end) = map
                    .retained(start, end, Clock::Timeline, Clock::Timeline)
                    .filter(|(a, b)| b - a >= 1.)
                    .ok_or("Place the caption over retained video.")?;
                self.auto_captions[i].resize(start, end);
                return Ok(());
            }
        };
        target.start_ms = start;
        target.end_ms = end;
        if matches!(item, Item::Video(_)) {
            self.retain_captions();
        }
        Ok(())
    }

    pub fn audio_id(&self) -> String {
        next_id("audio", self.audio_regions.iter().map(|c| &c.span))
    }
    pub fn caption_id(&self) -> String {
        next_id("caption", self.auto_captions.iter().map(|c| &c.span))
    }
    pub fn add_audio(&mut self, mut a: Audio) -> Item {
        a.span.id = self.audio_id();
        let free = |track: usize| {
            !self.audio_regions.iter().any(|v| {
                v.track_index == track
                    && v.span.end_ms > a.span.start_ms
                    && v.span.start_ms < a.span.end_ms
            })
        };
        a.track_index = (0..=self.audio_regions.len())
            .find(|&n| free(n))
            .unwrap_or(0);
        self.audio_regions.push(a);
        Item::Audio(self.audio_regions.len() - 1)
    }
    pub fn detach(&mut self, i: usize, tracks: &[Track]) -> Result<Item> {
        if tracks.is_empty() {
            return Err("This recording has no audio.".into());
        }
        let c = self
            .clip_regions
            .get(i)
            .ok_or("Select a video clip.")?
            .clone();
        if c.muted {
            return Err("The clip is muted or already detached.".into());
        }
        let selected = Item::Audio(self.audio_regions.len());
        for track in tracks {
            let Some(part) = track.portion(&c) else {
                continue;
            };
            self.add_audio(Audio {
                span: Span::new("", part.start, part.end),
                audio_path: track.path.to_string_lossy().into_owned(),
                stream: track.stream,
                source_offset_ms: part.offset,
                source_duration_ms: track.duration_ms,
                speed: c.speed,
                is_microphone: track.id == "mic",
                gain: self.track(&c, track),
                extra: Extra::from([(PARENT.into(), c.span.id.clone().into())]),
                ..Default::default()
            });
        }
        if self.span(selected).is_none() {
            return Err("There is no recorded audio at this position.".into());
        }
        self.clip_regions[i].muted = true;
        Ok(selected)
    }
    fn new_layer(&self, start: f64, duration: f64, id: String) -> Result<Span> {
        let end = (start + duration).min(self.last_ms());
        if start < 0. || end - start < 1. {
            return Err("Move the playhead inside a clip.".into());
        }
        Ok(Span::new(id, start, end))
    }
    pub fn add_note(&mut self, t: f64, kind: &str, content: String) -> Result<Item> {
        let span = self.new_layer(
            t,
            3000.,
            next_id("note", self.annotation_regions.iter().map(|a| &a.span)),
        )?;
        let z_index = self
            .annotation_regions
            .iter()
            .map(|a| a.z_index)
            .max()
            .unwrap_or(0)
            .saturating_add(1);
        let track_index = (0..=self.annotation_regions.len())
            .find(|&i| {
                !self.annotation_regions.iter().any(|a| {
                    a.track_index == i
                        && a.span.end_ms > span.start_ms
                        && a.span.start_ms < span.end_ms
                })
            })
            .unwrap_or_default();
        self.annotation_regions.push(Annotation {
            span,
            kind: kind.into(),
            content,
            z_index,
            track_index,
            ..Default::default()
        });
        Ok(Item::Note(self.annotation_regions.len() - 1))
    }
    pub fn cue_span(&self, t: f64) -> Result<Span> {
        let mut span = self.new_layer(t, 2000., String::new())?;
        for c in &self.auto_captions {
            if c.span.contains(t) {
                return Err("Edit the caption under the playhead first.".into());
            }
            if c.span.start_ms > t {
                span.end_ms = span.end_ms.min(c.span.start_ms);
            }
        }
        if span.duration() < 1. {
            return Err("There is no room for a caption here.".into());
        }
        Ok(span)
    }
    pub fn add_cue(&mut self, t: f64, text: String) -> Result<Item> {
        let mut span = self.cue_span(Map::new(self).at_timeline(t).timeline)?;
        span.id = self.caption_id();
        self.auto_caption_settings.enabled = true;
        self.auto_captions.push(Cue {
            span,
            text,
            ..Default::default()
        });
        Ok(Item::Caption(self.auto_captions.len() - 1))
    }
    pub fn add_zoom(&mut self, t: f64, auto: bool, focus: Focus) -> Result<Item> {
        let mut span = self.new_layer(
            t,
            2400.,
            next_id("zoom", self.zoom_regions.iter().map(|z| &z.span)),
        )?;
        for z in &self.zoom_regions {
            if z.span.contains(t) {
                return Err("A zoom already covers this moment.".into());
            }
            if z.span.start_ms > t {
                span.end_ms = span.end_ms.min(z.span.start_ms);
            }
        }
        if span.duration() < 1. {
            return Err("There is no room for a zoom here.".into());
        }
        let i = self.zoom_regions.partition_point(|z| z.span.start_ms < t);
        self.zoom_regions.insert(
            i,
            Zoom {
                span,
                depth: if auto { 2 } else { 3 },
                mode: if auto { "auto" } else { "manual" }.into(),
                focus,
                ..Default::default()
            },
        );
        Ok(Item::Zoom(i))
    }
}
