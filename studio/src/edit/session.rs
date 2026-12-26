//! The editor's document, transport, non-destructive commands and undo history.
use super::{
    Result,
    media::Info,
    model::{Audio, Edit, Focus, Position, Span},
    motion,
    player::{Playback, Preview},
    project::Document,
    timeline::{Item, Map},
    voice,
};
use eframe::egui::{Context, Pos2};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Frame,
    Pointer,
    Camera,
    Captions,
    Clip,
    Zoom,
    Note,
    Audio,
}
#[derive(Clone)]
pub enum Move {
    Layer(Item, Span, Edge, Arc<Edit>, f64),
    VideoLayer(usize, Position),
    Scrub,
    Note(usize, Position),
    Camera(f32, f32),
}
#[derive(Clone, Copy, PartialEq)]
pub enum Edge {
    Start,
    End,
    Both,
}
pub struct Drag {
    pub begin: Pos2,
    pub what: Move,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Play,
    Undo,
    Redo,
    Split,
    Delete,
    Detach,
    Mark,
    Zoom,
    Suggest,
    Caption,
    Text,
    Arrow,
    Blur,
    Image,
    Sound,
    RelinkAudio,
    Subtitles,
    Record,
    Keep,
    Discard,
    RedoTake,
    Previous,
    Next,
    TrimStart,
    TrimEnd,
    Duplicate,
}
pub struct History {
    past: Vec<Arc<Edit>>,
    future: Vec<Arc<Edit>>,
    pub current: Arc<Edit>,
    saved: Option<Arc<Edit>>,
    grouped: Option<Instant>,
    dragging: bool,
    pub revision: u64,
}
impl History {
    fn new(edit: &Edit) -> Self {
        let current = Arc::new(edit.clone());
        Self {
            past: vec![],
            future: vec![],
            saved: Some(current.clone()),
            current,
            grouped: None,
            dragging: false,
            revision: 0,
        }
    }
    pub fn can_undo(&self) -> bool {
        !self.past.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.future.is_empty()
    }
    pub fn dirty(&self) -> bool {
        self.saved.as_ref() != Some(&self.current)
    }
    pub fn mark_unsaved(&mut self) {
        self.saved = None;
    }
    pub fn mark_saved(&mut self) {
        self.saved = Some(self.current.clone());
        self.grouped = None
    }
    fn commit(&mut self, edit: &Edit, group: bool) -> bool {
        if edit == self.current.as_ref() {
            return false;
        }
        // A pointer gesture stays one edit through pauses and the final
        // mouse-up. Separate gestures should never merge into each other.
        let continued = self
            .grouped
            .is_some_and(|t| self.dragging || group && t.elapsed() <= Duration::from_millis(500));
        if !continued {
            self.past.push(self.current.clone());
            let limit = if edit
                .annotation_regions
                .iter()
                .any(|a| a.value().len() > 1_048_576)
            {
                8
            } else {
                80
            };
            if self.past.len() > limit {
                self.past.drain(..self.past.len() - limit);
            }
        }
        self.future.clear();
        self.current = Arc::new(edit.clone());
        self.grouped = (self.dragging || group).then(Instant::now);
        self.revision += 1;
        true
    }
    fn step(&mut self, redo: bool) -> Option<Edit> {
        let (from, to) = if redo {
            (&mut self.future, &mut self.past)
        } else {
            (&mut self.past, &mut self.future)
        };
        let next = from.pop()?;
        to.push(std::mem::replace(&mut self.current, next));
        self.grouped = None;
        self.revision += 1;
        Some((*self.current).clone())
    }
}

pub struct Session {
    pub doc: Document,
    pub history: History,
    pub map: Map,
    pub selected: Option<Item>,
    pub tab: Tab,
    pub preview: Preview,
    pub waves: super::peaks::Waves,
    pub gallery: super::gallery::Gallery,
    pub playing: Option<Playback>,
    pub cursor: f64,
    pub volume: f32,
    pub muted: bool,
    pub looping: bool,
    pub scale: f64,
    pub scroll: f64,
    pub track_scroll: f32,
    pub reveal_layer: bool,
    pub expanded: bool,
    pub snap: bool,
    pub drag: Option<Drag>,
    pub recording: Option<voice::Recording>,
    pub take: Option<voice::Take>,
    pub mics: Vec<(String, cpal::Device)>,
    pub mic: usize,
    pub cleanup: crate::audio::Cleanup,
    pub notice: Option<String>,
    pub directory: PathBuf,
    pub focus: bool,
}
impl Session {
    pub fn new(ctx: &Context, doc: Document, dir: &Path) -> Self {
        let notice = doc.warnings.first().cloned();
        let history = History::new(&doc.project.editor);
        let preview = Preview::new(ctx, &doc.source);
        let waves = super::peaks::Waves::new(ctx);
        let map = Map::new(&doc.project.editor);
        let cursor = map.at_output(0.).timeline;
        Self {
            doc,
            history,
            preview,
            waves,
            gallery: super::gallery::Gallery::new(ctx),
            map,
            cursor,
            selected: Some(Item::Video(0)),
            tab: Tab::Frame,
            playing: None,
            looping: false,
            volume: 1.,
            muted: false,
            scale: 1.,
            scroll: 0.,
            track_scroll: 0.,
            reveal_layer: false,
            expanded: false,
            snap: true,
            drag: None,
            recording: None,
            take: None,
            mics: vec![],
            mic: 0,
            cleanup: voice::cleanup(),
            notice,
            directory: dir.into(),
            focus: false,
        }
    }
    pub fn edit(&self) -> &Edit {
        &self.doc.project.editor
    }
    pub fn model(&mut self) -> &mut Edit {
        &mut self.doc.project.editor
    }
    pub fn occupied(&self) -> bool {
        self.recording.is_some() || self.take.is_some()
    }
    pub fn display_name(&self) -> String {
        if let Some(path) = &self.doc.file
            && !super::media::extension_is(path, super::media::PROJECT)
        {
            return path
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
        }
        self.doc
            .file
            .as_ref()
            .unwrap_or(&self.doc.source.video)
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned()
    }
    pub fn commit(&mut self, group: bool) {
        if self.drag.is_some() && !self.history.dragging {
            self.history.dragging = true;
            self.history.grouped = None;
        }
        if self.history.commit(&self.doc.project.editor, group) {
            self.map = Map::new(self.edit());
            self.cursor = self.cursor.min(self.edit().last_ms());
            if self.selected.is_some_and(|s| self.edit().span(s).is_none()) {
                self.selected = None
            }
        }
        if self.drag.is_none() && self.history.dragging {
            self.history.dragging = false;
            self.history.grouped = None;
        }
    }
    pub fn select(&mut self, item: Item) {
        self.selected = Some(item);
        self.tab = match item {
            Item::Video(_) | Item::VideoLayer(_) => Tab::Clip,
            Item::Zoom(_) => Tab::Zoom,
            Item::Audio(_) => Tab::Audio,
            Item::Note(_) => Tab::Note,
            Item::Caption(_) => Tab::Captions,
        }
    }
    pub fn cycle_annotations(&mut self, backwards: bool) {
        let count = self.edit().annotation_regions.len();
        if count == 0 {
            return;
        }
        let i = match self.selected {
            Some(Item::Note(i)) if backwards => (i + count - 1) % count,
            Some(Item::Note(i)) => (i + 1) % count,
            _ => 0,
        };
        self.seek(self.edit().annotation_regions[i].span.start_ms);
        self.select(Item::Note(i))
    }
    pub fn position(&self) -> f64 {
        self.map.at_timeline(self.cursor).output
    }
    pub fn video_at_cursor(&self) -> Option<Item> {
        let time = self.map.at_timeline(self.cursor);
        let t = self.edit().frame_time(time.timeline);
        self.edit()
            .video_layers
            .iter()
            .rposition(|v| v.span.contains(t))
            .map(Item::VideoLayer)
            .or_else(|| time.clip.map(Item::Video))
    }
    pub fn seek(&mut self, t: f64) {
        if self.recording.is_some() {
            return;
        }
        self.playing = None;
        self.cursor = t.clamp(0., self.edit().last_ms());
    }
    fn play(&mut self, origin: f64, edit: &Arc<Edit>) {
        self.playing = Some(Playback::start(
            &self.doc.source,
            edit,
            origin,
            if self.muted { 0. } else { self.volume },
            !cfg!(any(test, feature = "screenshots")),
            self.recording
                .as_ref()
                .and_then(|rec| rec.reference.clone()),
        ));
    }
    pub fn tick(&mut self) {
        if let Some(play) = self.playing.as_ref() {
            if let Some(e) = play.error() {
                self.notice = Some(e)
            }
            play.volume(if self.muted { 0. } else { self.volume });
            let at = play.position();
            self.cursor = self.map.at_output(at).timeline;
            if let Some(rec) = self.recording.as_mut() {
                match rec.update(at) {
                    Ok(true) => self.run(Command::Record),
                    Err(e) => {
                        self.notice = Some(e);
                        self.playing = None;
                        self.recording = None;
                    }
                    _ => {}
                }
                return;
            }
            let end = self
                .take
                .as_ref()
                .map_or(self.map.duration, |t| t.start + t.duration);
            if at >= end {
                self.playing = None;
                self.cursor = self.map.at_output(end).timeline;
                if self.looping && self.take.is_none() {
                    self.run(Command::Play)
                }
            }
        }
    }
    pub fn run(&mut self, cmd: Command) {
        if let Err(e) = self.execute(cmd) {
            self.notice = Some(e)
        }
        self.commit(false);
    }
    pub fn import_audio(&mut self, path: &Path, info: Info) -> Result<()> {
        if info.audio_count == 0 {
            return Err("No audio stream found.".into());
        }
        let start = self.cursor;
        let end = (start + info.duration).min(self.edit().last_ms());
        if end - start < 1. {
            return Err("Move the playhead inside a video clip.".into());
        }
        let item = self.model().add_audio(Audio {
            span: Span::new("", start, end),
            audio_path: path.to_string_lossy().into_owned(),
            source_duration_ms: Some(info.duration),
            ..Default::default()
        });
        self.select(item);
        Ok(())
    }
    fn execute(&mut self, cmd: Command) -> Result<()> {
        use Command::*;
        if self.recording.is_some() && !matches!(cmd, Record | Play) {
            return Err("Stop recording the voice-over first.".into());
        }
        if self.take.is_some() && !matches!(cmd, Keep | RedoTake | Discard | Play) {
            return Err("Keep or discard the take first.".into());
        }
        let t = self.cursor;
        let selected = self.selected;
        let require = || selected.ok_or_else(|| "Select a timeline item first.".to_string());
        if !matches!(cmd, Play) {
            self.playing = None;
        }
        match cmd {
            Play if self.recording.is_some() => return self.execute(Record),
            Play => {
                if self.playing.take().is_some() {
                    return Ok(());
                }
                self.commit(false);
                let mut snapshot = self.history.current.clone();
                let mut origin = self.position();
                if let Some(take) = &self.take {
                    take.preview(Arc::make_mut(&mut snapshot));
                    origin = take.start;
                } else if origin >= self.map.duration - 0.1 {
                    origin = 0.;
                }
                self.cursor = self.map.at_output(origin).timeline;
                self.play(origin, &snapshot);
            }
            Record | RedoTake => {
                if let Some(rec) = self.recording.take() {
                    let take = rec.finish()?;
                    self.cursor = self.map.at_output(take.start).timeline;
                    self.take = Some(take);
                    return Ok(());
                }
                if self.mics.is_empty() {
                    self.mics = voice::microphones()
                }
                let device = &self
                    .mics
                    .get(self.mic)
                    .ok_or("Connect a microphone to record a voice-over.")?
                    .1;
                let dir = voice::dialog_dir(&self.directory);
                std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
                let start = self.take.as_ref().map_or(self.position(), |a| a.start);
                self.recording = Some(voice::Recording::begin(
                    &dir,
                    device,
                    self.edit(),
                    start,
                    self.cleanup,
                )?);
                self.take = None;
                self.play(start, &self.history.current.clone());
            }
            Keep => {
                let take = self.take.take().ok_or("No take to keep.")?;
                match take.keep(self.model()) {
                    Ok(item) => self.select(item),
                    Err((take, error)) => {
                        self.take = Some(take);
                        return Err(error);
                    }
                }
            }
            Discard => {
                self.take = None;
            }
            Undo | Redo => {
                if let Some(edit) = self.history.step(matches!(cmd, Redo)) {
                    self.map = Map::new(&edit);
                    self.cursor = self.cursor.min(edit.last_ms());
                    self.doc.project.editor = edit;
                    self.selected = None;
                    self.tab = Tab::Frame;
                }
            }
            Split => {
                let item = selected
                    .filter(|&s| {
                        matches!(s, Item::Caption(_))
                            || (matches!(s, Item::Video(_) | Item::VideoLayer(_) | Item::Audio(_))
                                && self.edit().span(s).is_some_and(|v| v.contains(t)))
                    })
                    .or_else(|| self.video_at_cursor())
                    .ok_or("Place the playhead inside a video clip.")?;
                self.model().split(item, t)?;
                self.select(item);
            }
            TrimStart | TrimEnd => {
                let item = require()?;
                let span = self.edit().span(item).ok_or("Select a clip.")?;
                if !span.contains(t) {
                    return Err("Place the playhead inside the selected clip.".into());
                }
                let (a, b) = if matches!(cmd, TrimStart) {
                    (t, span.end_ms)
                } else {
                    (span.start_ms, t)
                };
                self.model().set_range(item, a, b, false)?;
            }
            Delete => {
                let item = require()?;
                self.model().delete(item)?;
                self.selected = None;
                self.tab = Tab::Frame;
            }
            Duplicate => {
                let item = match require()? {
                    Item::Audio(i) => {
                        let mut a = self.edit().audio_regions[i].clone();
                        let end = (t + a.span.duration()).min(self.edit().last_ms());
                        if end <= t {
                            return Err("Move the playhead back to duplicate this clip.".into());
                        }
                        a.span = Span::new("", t, end);
                        a.unlink();
                        self.model().add_audio(a)
                    }
                    Item::VideoLayer(i) => {
                        let layer = self.edit().video_layers[i].clone();
                        let item = self.model().duplicate_video_layer(layer)?;
                        self.seek(self.edit().span(item).unwrap().start_ms);
                        self.reveal_layer = true;
                        item
                    }
                    Item::Note(i) => {
                        let mut a = self.edit().annotation_regions[i].clone();
                        let item = self.model().add_note(t, &a.kind, a.content.clone())?;
                        let Item::Note(next) = item else {
                            unreachable!()
                        };
                        let created = &mut self.model().annotation_regions[next];
                        a.span = created.span.clone();
                        a.track_index = created.track_index;
                        a.z_index = created.z_index;
                        a.position.x = (a.position.x + 3.).min(100.);
                        a.position.y = (a.position.y + 3.).min(100.);
                        *created = a;
                        item
                    }
                    _ => return Err("Select a video layer, annotation or audio layer.".into()),
                };
                self.select(item);
            }
            Detach => {
                let Item::Video(i) = require()? else {
                    return Err("Select a video clip first.".into());
                };
                let item = self.doc.project.editor.detach(i, &self.doc.source.tracks)?;
                self.select(item);
            }
            Mark => {
                let markers = &mut self.model().markers;
                if let Some(i) = markers.iter().position(|&m| (m - t).abs() < 50.) {
                    markers.remove(i);
                } else {
                    markers.push(t);
                    markers.sort_by(f64::total_cmp);
                }
            }
            Previous | Next => {
                let points = &self.edit().markers;
                let new = if matches!(cmd, Previous) {
                    points
                        .iter()
                        .rev()
                        .find(|&&m| m < t - 50.)
                        .copied()
                        .unwrap_or(0.)
                } else {
                    points
                        .iter()
                        .find(|&&m| m > t + 50.)
                        .copied()
                        .unwrap_or(self.edit().last_ms())
                };
                self.seek(new);
            }
            Zoom => {
                let item = self.model().add_zoom(t, false, Focus::default())?;
                self.select(item);
            }
            Suggest => {
                let count = motion::suggest(&mut self.doc.project.editor, &self.doc.source.cursor);
                if count == 0 {
                    return Err("No additional cursor interactions were found. Record with cursor tracking or add a manual zoom.".into());
                }
                self.notice = Some(format!("Added {count} automatic zooms."));
                self.tab = Tab::Pointer;
                self.selected = None;
            }
            Text | Arrow | Blur | Image => {
                let (kind, value) = match cmd {
                    Text => ("text", "Your text".into()),
                    Arrow => ("figure", String::new()),
                    Blur => ("blur", String::new()),
                    _ => {
                        let Some(p) = crate::picker::choose(crate::picker::Media::Image)? else {
                            return Ok(());
                        };
                        ("image", p.to_string_lossy().into_owned())
                    }
                };
                let item = self.model().add_note(t, kind, value)?;
                self.select(item)
            }
            Sound | RelinkAudio => {
                let Some(p) = crate::picker::choose(crate::picker::Media::Audio)? else {
                    return Ok(());
                };
                let info = Info::probe(&p)?;
                if matches!(cmd, RelinkAudio) {
                    let Some(Item::Audio(i)) = selected else {
                        return Err("Select an audio clip.".into());
                    };
                    self.model().relink_audio(i, &p, &info)?;
                    self.notice = None;
                } else {
                    self.import_audio(&p, info)?;
                }
            }
            Caption => {
                let item = self.model().add_cue(t, "Caption".into())?;
                self.select(item)
            }
            Subtitles => {
                let Some(p) = crate::picker::choose(crate::picker::Media::Captions)? else {
                    return Ok(());
                };
                let data = super::media::read_small(&p, 16 * 1024 * 1024)?;
                let cues = super::subtitles::read(&String::from_utf8_lossy(&data))?;
                let aligned = super::subtitles::align(cues, &self.map);
                if aligned.is_empty() {
                    return Err("The captions start after the video ends.".into());
                }
                self.model().auto_captions = aligned;
                self.model().auto_caption_settings.enabled = true;
                self.select(Item::Caption(0));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn undo_coalesces_drag_and_tracks_savepoint() {
        let mut edit = Edit::default();
        edit.initialize(1000.).unwrap();
        let mut h = History::new(&edit);
        assert!(!h.dirty());
        h.mark_unsaved();
        assert!(h.dirty());
        h.mark_saved();
        assert!(!h.dirty());
        for n in 1..20 {
            edit.border_radius = n as f32;
            h.commit(&edit, true);
        }
        assert_eq!(h.past.len(), 1);
        h.mark_saved();
        assert!(!h.dirty());
        h.step(false).unwrap();
        assert!(h.dirty());
        assert!(h.can_redo());
        h.step(true).unwrap();
        assert!(!h.dirty());
        h.step(false).unwrap();
        edit.padding.top = 32.;
        h.commit(&edit, false);
        assert!(!h.can_redo());
    }
    #[test]
    fn relinked_audio_is_a_single_undoable_edit() {
        let mut edit = Edit::default();
        edit.initialize(3000.).unwrap();
        edit.add_audio(Audio {
            span: Span::new("", 0., 2000.),
            audio_path: "old.wav".into(),
            ..Default::default()
        });
        edit.split(Item::Audio(0), 800.).unwrap();
        let initial = edit.clone();
        let mut h = History::new(&edit);
        let info = Info {
            duration: 2000.,
            audio_count: 1,
            ..Default::default()
        };
        edit.relink_audio(1, Path::new("new.wav"), &info).unwrap();
        assert!(h.commit(&edit, false));
        assert_eq!(h.revision, 1);
        assert!(h.dirty());
        assert_eq!(h.step(false).unwrap(), initial);
        assert!(!h.dirty());
        assert_eq!(h.step(true).unwrap(), edit);
        assert!(h.dirty());
    }
}
