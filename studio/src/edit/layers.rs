//! Imported video stays linked to its file. Each append creates a new row,
//! while splitting keeps both resulting pieces on the original row.
use super::{
    Result, assets,
    media::{self, Decoder, Info},
    model::{Edit, Span, VideoLayer},
    motion::Rect,
    session::Session,
    timeline::{Item, MAX_MS, next_id},
};
use std::path::Path;

impl VideoLayer {
    pub(super) fn open(path: &Path) -> Result<Self> {
        let name = path
            .to_str()
            .ok_or("Choose a video with a valid Unicode name.")?;
        let file = media::local_path(name, Path::new(""))?;
        if !media::extension_is(&file, media::VIDEO) || !file.is_file() {
            return Err("Choose a local video file.".into());
        }
        let info = Info::probe(&file)?;
        if info.width == 0 || info.height == 0 || !(1.0..=MAX_MS).contains(&info.duration) {
            return Err("Choose a video with a playable picture and duration.".into());
        }
        // Probe alone can succeed on a file without an available video decoder.
        let size = assets::sample_size(&info, [320, 180]);
        Decoder::new(&file, size, &info).frame(0.)?;
        Ok(Self {
            video_path: file.to_str().ok_or("Invalid video path.")?.into(),
            source_duration_ms: info.duration,
            aspect: info.width as f32 / info.height as f32,
            has_audio: info.audio_count > 0,
            ..Self::default()
        })
    }

    pub(super) fn source_at(&self, t: f64) -> f64 {
        self.source_offset_ms + (t - self.span.start_ms) * self.speed
    }

    pub(super) fn placement(&self, size: [u32; 2]) -> Rect {
        let canvas = Rect::canvas(size);
        let fit = canvas.fit(self.aspect, false);
        let w = fit.w * self.size / 100.;
        let h = fit.h * self.size / 100.;
        Rect::new(
            (canvas.w - w) * self.position.x / 100.,
            (canvas.h - h) * self.position.y / 100.,
            w,
            h,
        )
    }

    fn valid(&self) -> bool {
        !self.span.id.is_empty()
            && self.track_index < usize::MAX - 2
            && (1.0..=MAX_MS).contains(&self.source_duration_ms)
            && self.source_offset_ms >= 0.
            && self.source_at(self.span.end_ms) <= self.source_duration_ms + 0.01
            && (0.25..=4.).contains(&self.speed)
            && (0.00001..=100000.).contains(&self.aspect)
            && (1.0..=100.).contains(&self.size)
            && (0.0..=100.).contains(&self.position.x)
            && (0.0..=100.).contains(&self.position.y)
    }
}

impl Edit {
    pub(super) fn validate_video_layers(&mut self) -> Result<()> {
        self.video_layers.sort_by(|a, b| {
            a.track_index
                .cmp(&b.track_index)
                .then(a.span.start_ms.total_cmp(&b.span.start_ms))
        });
        let mut ids = std::collections::HashSet::new();
        if self
            .video_layers
            .iter()
            .any(|v| !v.valid() || !ids.insert(&v.span.id))
            || self.video_layers.windows(2).any(|pair| {
                pair[0].track_index == pair[1].track_index
                    && pair[0].span.end_ms > pair[1].span.start_ms + 0.001
            })
        {
            return Err(
                "A video layer has invalid timing, placement or overlapping pieces.".into(),
            );
        }
        Ok(())
    }

    pub(super) fn append_video(&mut self, layer: VideoLayer) -> Result<Item> {
        let duration = (layer.source_duration_ms - layer.source_offset_ms) / layer.speed;
        self.add_video_layer(layer, duration)
    }

    pub(super) fn duplicate_video_layer(&mut self, layer: VideoLayer) -> Result<Item> {
        let duration = layer.span.duration();
        self.add_video_layer(layer, duration)
    }

    fn add_video_layer(&mut self, mut layer: VideoLayer, duration: f64) -> Result<Item> {
        let start = self.last_ms();
        let end = start + duration;
        let id = next_id("video", self.video_layers.iter().map(|v| &v.span));
        layer.span = Span::new(id, start, end);
        layer.track_index = self.video_layers.last().map_or(0, |v| v.track_index + 1);
        if !layer.valid() || end > MAX_MS || end - start < 1. {
            return Err("The new layer exceeds the timeline limits.".into());
        }
        let i = self.video_layers.len();
        self.video_layers.push(layer);
        Ok(Item::VideoLayer(i))
    }

    fn relink_video(&mut self, i: usize, replacement: &VideoLayer) -> Result<Item> {
        let path = &self
            .video_layers
            .get(i)
            .ok_or("Select a video layer.")?
            .video_path;
        if self.video_layers.iter().any(|v| {
            v.video_path == *path
                && v.source_at(v.span.end_ms) > replacement.source_duration_ms + 0.01
        }) {
            return Err("This file is too short for the existing video edits.".into());
        }
        let path = path.clone();
        for layer in self
            .video_layers
            .iter_mut()
            .filter(|v| v.video_path == path)
        {
            layer.video_path.clone_from(&replacement.video_path);
            layer.source_duration_ms = replacement.source_duration_ms;
            layer.aspect = replacement.aspect;
            layer.has_audio = replacement.has_audio;
        }
        Ok(Item::VideoLayer(i))
    }

    /// Neighbors on one row cannot overlap. Different rows are independent.
    pub(super) fn video_bounds(&self, item: Item) -> (f64, f64) {
        let (previous, next) = match item {
            Item::Video(i) => (
                i.checked_sub(1).map(|j| &self.clip_regions[j].span),
                self.clip_regions.get(i + 1).map(|v| &v.span),
            ),
            Item::VideoLayer(i) => {
                let same = |v: &&VideoLayer| v.track_index == self.video_layers[i].track_index;
                (
                    i.checked_sub(1)
                        .map(|j| &self.video_layers[j])
                        .filter(same)
                        .map(|v| &v.span),
                    self.video_layers.get(i + 1).filter(same).map(|v| &v.span),
                )
            }
            _ => return (0., self.last_ms()),
        };
        (
            previous.map_or(0., |s| s.end_ms),
            next.map_or(MAX_MS, |s| s.start_ms),
        )
    }

    pub(super) fn retime_layer(&mut self, i: usize, speed: f64) -> Result<()> {
        let layer = &self.video_layers[i];
        let duration = layer.span.duration() * layer.speed / speed;
        let end = layer.span.start_ms + duration;
        if !(0.25..=4.).contains(&speed)
            || duration < 1.
            || end > self.video_bounds(Item::VideoLayer(i)).1 + 0.001
        {
            return Err("This speed would exceed the available space on the video layer.".into());
        }
        self.video_layers[i].speed = speed;
        self.video_layers[i].span.end_ms = end;
        self.retain_captions();
        Ok(())
    }

    pub(super) fn trim_layer(&mut self, index: usize, start: f64, end: f64) -> Result<()> {
        let (min, max) = self.video_bounds(Item::VideoLayer(index));
        if start < min || end > max + 0.001 {
            return Err("Keep pieces on the same video row separate.".into());
        }
        let layer = &mut self.video_layers[index];
        let offset = layer.source_at(start);
        if offset < -0.001 || layer.source_at(end) > layer.source_duration_ms + 0.01 {
            return Err("The selection extends past the video source.".into());
        }
        layer.source_offset_ms = offset.max(0.);
        layer.span.start_ms = start;
        layer.span.end_ms = end;
        self.retain_captions();
        Ok(())
    }
}

impl Session {
    pub(super) fn place_video(&mut self, layer: VideoLayer, relink: Option<usize>) -> Result<()> {
        let item = match relink {
            Some(i) => self.model().relink_video(i, &layer)?,
            None => self.model().append_video(layer)?,
        };
        self.select(item);
        self.seek(self.edit().span(item).unwrap().start_ms);
        self.reveal_layer = true;
        self.scale = 1.;
        self.scroll = 0.;
        self.commit(false);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::{
        export,
        job::Progress,
        mix::Mixer,
        model::{Cue, Project, Word},
        project::Document,
        render::Renderer,
        tests::sample,
        timeline::Map,
    };
    use crate::rehearsal::fixture;
    use std::fs;

    fn synthetic(ms: f64) -> VideoLayer {
        VideoLayer {
            video_path: "sample.mp4".into(),
            source_duration_ms: ms,
            ..Default::default()
        }
    }

    fn pcm(doc: &Document, from: f64) -> Vec<i16> {
        let mut mixer = Mixer::new(&doc.source, &doc.project.editor, from).unwrap();
        let mut out = Vec::new();
        while let Some(bytes) = mixer.block().unwrap() {
            out.extend(
                bytes
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|a| i16::from_le_bytes([a[0], a[1]])),
            );
        }
        out
    }

    #[test]
    fn union_counts_overlapping_video_once_and_only_skips_empty_spans() {
        let mut e = Edit::default();
        e.initialize(4000.).unwrap();
        e.split(Item::Video(0), 1000.).unwrap();
        e.split(Item::Video(1), 3000.).unwrap();
        e.delete(Item::Video(1)).unwrap();
        let a = e.append_video(synthetic(1500.)).unwrap();
        let b = e.append_video(synthetic(1500.)).unwrap();
        let c = e.append_video(synthetic(2000.)).unwrap();
        assert_eq!(Map::new(&e).duration, 7000.);
        e.set_range(a, 2500., 4000., true).unwrap();
        e.set_range(b, 500., 2000., true).unwrap();
        e.set_range(c, 2600., 4600., true).unwrap();
        let map = Map::new(&e);
        assert_eq!(map.duration, 4100.);
        assert_eq!(map.at_output(900.).clip, Some(0));
        assert_eq!(map.at_output(1000.).clip, None);
        assert_eq!(map.at_output(2000.).timeline, 2500.);
        assert_eq!(map.at_output(2500.).clip, Some(1));
        assert_eq!(map.at_output(3600.).timeline, 4100.);
        for t in 0..4100 {
            let x = map.at_output(t as f64);
            assert_eq!(map.at_timeline(x.timeline).output, t as f64);
        }
        e.delete(c).unwrap();
        e.delete(b).unwrap();
        e.delete(a).unwrap();
        assert_eq!(Map::new(&e).duration, 2000.);
    }

    #[test]
    fn moving_a_trimmed_primary_to_zero_keeps_its_source_audio_words_and_edits() {
        let mut doc = Document::open(&fixture("delayed.mov"), None).unwrap();
        let e = &mut doc.project.editor;
        e.split(Item::Video(0), 400.).unwrap();
        e.delete(Item::Video(0)).unwrap();
        e.detach(0, &doc.source.tracks).unwrap();
        e.auto_captions.push(Cue {
            span: Span::new("caption", 670., 930.),
            text: "Cut".into(),
            words: vec![Word {
                start_ms: 670.,
                end_ms: 930.,
                text: "Cut".into(),
                ..Default::default()
            }],
            ..Default::default()
        });
        e.add_note(675., "text", "Cut".into()).unwrap();
        e.markers = vec![675.];
        let before = pcm(&doc, 0.);
        let e = &mut doc.project.editor;
        let end = e.last_ms();
        let offset = e.audio_regions[0].source_offset_ms;
        e.set_range(Item::Video(0), 0., end - 400., true).unwrap();
        assert_eq!(e.clip_regions[0].source_start(), 400.);
        assert_eq!(e.audio_regions[0].span.start_ms, 0.);
        assert_eq!(e.audio_regions[0].source_offset_ms, offset);
        assert_eq!(e.auto_captions[0].words[0].start_ms, 270.);
        assert_eq!(e.annotation_regions[0].span.start_ms, 275.);
        assert_eq!(e.markers, vec![275.]);
        assert!(pcm(&doc, 0.) == before);
        assert_eq!(before.iter().position(|&x| x != 0), Some(300 * 48));
        let e = &mut doc.project.editor;
        e.split(Item::Video(0), 720.).unwrap();
        let prev = e.clone();
        assert!(e.set_range(Item::Video(0), 100., 820., true).is_err());
        assert_eq!(*e, prev);
        let data = doc.project.encode(doc.source.info.duration).unwrap();
        let mut reloaded = Project::decode(serde_json::from_slice(&data).unwrap()).unwrap();
        reloaded
            .editor
            .initialize(doc.source.info.duration)
            .unwrap();
        assert_eq!(reloaded.editor.auto_captions[0].span.start_ms, 270.);
        assert_eq!(Map::new(&reloaded.editor).at_output(0.).source, 400.);
    }

    #[test]
    fn layers_split_trim_retime_relink_and_keep_caption_clocks_on_save() {
        let tmp = tempfile::tempdir().unwrap();
        let mut doc = Document::open(&sample(tmp.path()), None).unwrap();
        let e = &mut doc.project.editor;
        e.set_range(Item::Video(0), 500., 2000., false).unwrap();
        e.set_range(Item::Video(0), 0., 1500., true).unwrap();
        let layer = VideoLayer::open(&fixture("portrait.mp4")).unwrap();
        let item = e.append_video(layer).unwrap();
        e.split(item, 2500.).unwrap();
        assert_eq!(e.video_layers[1].track_index, 0);
        assert_eq!(e.video_layers[1].source_offset_ms, 1000.);
        assert!(e.retime_layer(0, 0.5).is_err());
        e.retime_layer(1, 2.).unwrap();
        e.set_range(Item::VideoLayer(1), 2600., 3900., false)
            .unwrap();
        assert_eq!(e.video_layers[1].source_offset_ms, 1200.);
        assert_eq!(e.video_layers[1].source_at(2800.), 1600.);
        let before = e.clone();
        assert!(
            e.set_range(Item::VideoLayer(1), 1900., 3200., true)
                .is_err()
        );
        assert!(e.relink_video(0, &synthetic(1500.)).is_err());
        assert_eq!(*e, before);
        let copy = tmp.path().join("Moved movie.mp4");
        fs::copy(fixture("portrait.mp4"), &copy).unwrap();
        e.relink_video(1, &VideoLayer::open(&copy).unwrap())
            .unwrap();
        assert!(
            e.video_layers
                .iter()
                .all(|v| Path::new(&v.video_path) == copy)
        );
        for (i, t) in [200., 2700.].into_iter().enumerate() {
            e.auto_captions.push(Cue {
                span: Span::new(i.to_string(), t, t + 200.),
                text: "Hello".into(),
                ..Default::default()
            });
        }
        let project = tmp.path().join("two.recordly");
        doc.save(&project).unwrap();
        let mut restored = Document::open(&project, None).unwrap();
        assert_eq!(restored.project.version, 3);
        let e = &mut restored.project.editor;
        assert_eq!(e.video_layers, doc.project.editor.video_layers);
        assert_eq!(e.auto_captions, doc.project.editor.auto_captions);
        assert_eq!(
            Map::new(e).project_cues(&e.auto_captions)[1].span.start_ms,
            2600.
        );
        e.delete(Item::VideoLayer(1)).unwrap();
        e.delete(Item::VideoLayer(0)).unwrap();
        assert_eq!(e.auto_captions.len(), 1);
        restored.save(&project).unwrap();
        let single = Document::open(&project, None).unwrap();
        assert_eq!(single.project.version, 2);
        assert_eq!(single.project.editor.auto_captions[0].span.start_ms, 200.);
    }

    #[test]
    fn appended_audio_and_video_follow_the_last_retained_frame_through_export() {
        let tmp = tempfile::tempdir().unwrap();
        let mut doc = Document::open(&sample(tmp.path()), None).unwrap();
        let second = tmp.path().join("Closing clip.mov");
        fs::copy(fixture("delayed.mov"), &second).unwrap();
        let e = &mut doc.project.editor;
        e.output.export_backend_preference = "cpu".into();
        e.output.mp4_frame_rate = 30;
        e.wallpaper = "#123456".into();
        e.split(Item::Video(0), 500.).unwrap();
        e.delete(Item::Video(0)).unwrap();
        let layer = VideoLayer::open(&second).unwrap();
        assert!(layer.has_audio);
        let item = e.append_video(layer).unwrap();
        assert_eq!(e.span(item).unwrap().start_ms, 2000.);
        assert!(doc.source.uses_file(e, &second));
        let map = Map::new(e);
        assert_eq!(map.duration, 3500.);
        assert_eq!(map.at_output(1499.).clip, Some(0));
        assert_eq!(map.at_output(1500.).timeline, 2000.);
        let mut renderer = Renderer::new(&doc.source, [320, 180]);
        let left = renderer.frame(e, map.at_output(1400.)).unwrap();
        let right = renderer.frame(e, map.at_output(1600.)).unwrap();
        assert_ne!(left.data(), right.data());
        assert_eq!(
            renderer.frame(e, map.at_output(1400.)).unwrap().data(),
            left.data()
        );
        let raw = pcm(&doc, 0.);
        assert_eq!(raw.len(), 3500 * 48);
        assert_eq!(raw.iter().position(|&x| x != 0), Some(2200 * 48));
        assert!(pcm(&doc, 2010.) == raw[2010 * 48..]);
        doc.project.editor.video_layers[0].muted = true;
        assert!(pcm(&doc, 0.).iter().all(|&s| s == 0));
        doc.project.editor.video_layers[0].muted = false;
        let project = tmp.path().join("both.recordly");
        doc.save(&project).unwrap();
        let reopened = Document::open(&project, None).unwrap();
        let original = fs::read(&second).unwrap();
        let output = tmp.path().join("both.mp4");
        export::export(
            &reopened.source,
            &reopened.project.editor,
            &output,
            &Progress::default(),
        )
        .unwrap();
        let result = Document::open(&output, None).unwrap();
        assert!((result.source.info.duration - 3500.).abs() < 45.);
        let mut decoder = Decoder::new(&output, [320, 180], &result.source.info);
        let decoded = decoder.frame(1600.).unwrap();
        let error: u64 = decoded
            .iter()
            .zip(right.data())
            .map(|(a, b)| u64::from(a.abs_diff(*b)))
            .sum();
        assert!(
            error < decoded.len() as u64 * 16,
            "Appended frame changed, total error {error}"
        );
        let sound = pcm(&result, 0.);
        let marker = sound
            .iter()
            .position(|x| x.unsigned_abs() > 300)
            .expect("exported sound");
        assert!(
            marker.abs_diff(2200 * 48) < 48 * 45,
            "marker at {} ms",
            marker / 48
        );
        assert!(fs::read(&second).unwrap() == original);
    }

    #[test]
    fn drag_a_trimmed_ending_keeps_its_own_audio_and_leaves_shared_captions_in_place() {
        let tmp = tempfile::tempdir().unwrap();
        let mut doc = Document::open(&sample(tmp.path()), None).unwrap();
        let e = &mut doc.project.editor;
        let item = e
            .append_video(VideoLayer::open(&fixture("delayed.mov")).unwrap())
            .unwrap();
        e.split(item, 2500.).unwrap();
        e.delete(item).unwrap();
        e.add_cue(2600., "Ending".into()).unwrap();
        e.markers = vec![2680.];
        e.set_range(item, 2000., 3500., true).unwrap();
        assert_eq!(e.video_layers[0].source_offset_ms, 500.);
        assert_eq!(e.auto_captions[0].span.start_ms, 2100.);
        assert_eq!(e.markers, vec![2180.]);
        let audio = pcm(&doc, 0.);
        assert_eq!(audio.iter().position(|&v| v != 0), Some(2200 * 48));
        let e = &mut doc.project.editor;
        e.set_range(item, 0., 1500., true).unwrap();
        assert_eq!(e.auto_captions[0].span.start_ms, 100.);
        assert_eq!(Map::new(e).duration, 2000.);
        let audio = pcm(&doc, 0.);
        assert_eq!(audio.iter().position(|&v| v != 0), Some(200 * 48));
        let e = &mut doc.project.editor;
        e.set_range(item, 2000., 3500., true).unwrap();
        assert_eq!(e.auto_captions[0].span.start_ms, 100.);
        assert_eq!(e.markers, vec![180.]);
    }
}
