//! Fixed 20 ms stereo blocks. The exact same mixer drives preview, transcription
//! and export. Each active source is decoded once and read incrementally.
use super::sound;
use super::{
    Result, media,
    model::{Audio, Edit},
    project::Source,
    timeline::Map,
};
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
};

const BLOCK: usize = 960;
const AHEAD: usize = 5;
const RATE: f64 = 48.;
#[derive(Clone, Debug)]
struct Piece {
    path: PathBuf,
    stream: usize,
    start: u64,
    end: u64,
    offset: f64,
    speed: f64,
    gain: f32,
    duck: f32,
    voice: bool,
    clean: bool,
}

fn samples(ms: f64) -> u64 {
    (ms * RATE).round() as u64
}

impl Audio {
    pub fn denoise(&self) -> bool {
        self.unfiltered_audio_path.is_some()
            || self.extra.get("reduceNoise").is_some_and(|v| v == true)
    }
    pub fn set_denoise(&mut self, enabled: bool) {
        // Existing older projects can already have a processed file on disk.
        if !enabled && let Some(path) = self.unfiltered_audio_path.take() {
            self.audio_path = path
        }
        self.extra.insert("reduceNoise".into(), enabled.into());
    }
}

fn plan(source: &Source, e: &Edit, map: &Map) -> Result<Vec<Piece>> {
    let mut pieces = vec![];
    // Each layer contributes its soundtrack once, even where it spans
    // several cuts on the primary video row. A silent layer stays silent.
    for layer in &e.video_layers {
        let gain = layer.gain.level();
        if layer.muted || !layer.has_audio || gain <= 0. {
            continue;
        }
        let path = media::local_path(&layer.video_path, Path::new(""))?;
        if !path.is_file() || !media::extension_is(&path, media::VIDEO) {
            return Err(format!("Missing video layer. {}", path.display()));
        }
        let start = map.at_timeline(layer.span.start_ms).output;
        pieces.push(Piece {
            path,
            stream: 0,
            start: samples(start),
            end: samples(start + layer.span.duration()),
            offset: layer.source_offset_ms,
            speed: layer.speed,
            gain,
            duck: 0.,
            voice: false,
            clean: false,
        });
    }
    for span in &map.segments {
        let out = |t: f64| samples(span.output + (t - span.start));
        if let Some(i) = span.clip
            && !e.clip_regions[i].muted
        {
            let clip = &e.clip_regions[i];
            for tr in &source.tracks {
                let Some(part) = tr.portion(clip) else {
                    continue;
                };
                let gain = e.track(clip, tr).level();
                if gain <= 0. {
                    continue;
                }
                pieces.push(Piece {
                    path: tr.path.clone(),
                    stream: tr.stream,
                    start: out(part.start),
                    end: out(part.end),
                    offset: part.offset,
                    speed: clip.speed,
                    gain,
                    duck: 0.,
                    voice: false,
                    clean: false,
                });
            }
        }
        for a in &e.audio_regions {
            let start = a.span.start_ms.max(span.start);
            let end = a.span.end_ms.min(span.end);
            let gain = a.gain.level();
            if start >= end || gain <= 0. {
                continue;
            }
            let path = media::local_path(&a.audio_path, Path::new(""))?;
            if !path.is_file()
                || !(media::extension_is(&path, media::VIDEO)
                    || media::extension_is(&path, media::AUDIO))
            {
                return Err(format!("Missing audio file. {}", path.display()));
            }
            pieces.push(Piece {
                path,
                stream: a.stream,
                start: out(start),
                end: out(end),
                offset: a.source_offset_ms + (start - a.span.start_ms) * a.speed,
                speed: a.speed,
                gain,
                duck: if a.voice() {
                    0.
                } else {
                    a.ducking_amount.clamp(0., 1.)
                },
                voice: a.voice(),
                clean: a.denoise() && a.unfiltered_audio_path.is_none(),
            });
        }
        if pieces.len() > 100_000 {
            return Err("The timeline has too many simultaneous edits.".into());
        }
    }
    pieces.sort_by_key(|p| p.start);
    Ok(pieces)
}

struct Reader {
    piece: Piece,
    audio: sound::Audio,
}
impl Reader {
    fn new(piece: Piece, frame: u64) -> Result<Self> {
        let offset = piece.offset + frame.saturating_sub(piece.start) as f64 / RATE * piece.speed;
        let audio =
            sound::Audio::open(&piece.path, piece.stream, offset, piece.speed, piece.clean)?;
        Ok(Self { piece, audio })
    }
    fn add(&mut self, start: u64, block: &mut Block) -> Result<()> {
        let p = &self.piece;
        let begin = p.start.saturating_sub(start) as usize;
        let end = (p.end - start).min(block.len() as u64) as usize;
        if begin >= end {
            return Ok(());
        }
        let mut frames = [[0.; 2]; BLOCK];
        let n = self.audio.read(&mut frames[..end - begin])?;
        let mut energy = [0f32; 2];
        for (i, &x) in frames[..n].as_flattened().iter().enumerate() {
            if !x.is_finite() {
                continue;
            }
            let pos = begin * 2 + i;
            block.sum[pos] += x * p.gain;
            block.duck[pos] += x * p.gain * p.duck;
            if p.voice {
                energy[i % 2] += x * x
            }
        }
        block.speech |= energy
            .into_iter()
            .any(|e| e >= (end - begin) as f32 * 0.0001);
        Ok(())
    }
}

struct Block {
    sum: Vec<f32>,
    duck: Vec<f32>,
    speech: bool,
}
impl Block {
    fn new(n: usize) -> Self {
        Self {
            sum: vec![0.; n * 2],
            duck: vec![0.; n * 2],
            speech: false,
        }
    }
    fn len(&self) -> usize {
        self.sum.len() / 2
    }
    fn pcm(self, from: f32, to: f32) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(self.len() * 4);
        let size = self.len().max(1) as f32;
        for (i, (&sample, &depth)) in self.sum.iter().zip(&self.duck).enumerate() {
            let d = from + (to - from) * (i / 2) as f32 / size;
            let x = (sample - depth * d).clamp(-1., 1.);
            bytes.extend_from_slice(&((x * 32767.).round() as i16).to_le_bytes());
        }
        bytes
    }
}

pub struct Mixer {
    pieces: VecDeque<Piece>,
    active: Vec<Reader>,
    ahead: VecDeque<Block>,
    next: u64,
    length: u64,
    spoken_ago: f32,
    depth: f32,
}
impl Mixer {
    pub fn new(source: &Source, e: &Edit, start_ms: f64) -> Result<Self> {
        let map = Map::new(e);
        let length = samples(map.duration);
        let next = samples(start_ms).min(length);
        let pieces = plan(source, e, &map)?
            .into_iter()
            .filter(|p| p.end > next)
            .collect();
        Ok(Self {
            pieces,
            active: vec![],
            ahead: VecDeque::new(),
            next,
            length,
            spoken_ago: 1000.,
            depth: 0.,
        })
    }
    pub fn has_audio(&self) -> bool {
        !self.pieces.is_empty() || !self.active.is_empty()
    }
    fn read_block(&mut self) -> Result<Block> {
        let n = (self.length - self.next).min(BLOCK as u64);
        self.active.retain(|r| r.piece.end > self.next);
        while self.pieces.front().is_some_and(|p| p.start < self.next + n) {
            if self.active.len() >= 32 {
                return Err("Reduce the number of overlapping audio clips.".into());
            }
            let p = self.pieces.pop_front().unwrap();
            self.active.push(Reader::new(p, self.next)?);
        }
        let mut block = Block::new(n as usize);
        for track in &mut self.active {
            track.add(self.next, &mut block)?
        }
        self.next += n;
        Ok(block)
    }
    pub fn block(&mut self) -> Result<Option<Vec<u8>>> {
        while self.ahead.len() <= AHEAD && self.next < self.length {
            let block = self.read_block()?;
            self.ahead.push_back(block);
        }
        let Some(current) = self.ahead.pop_front() else {
            return Ok(None);
        };
        self.spoken_ago = if current.speech {
            0.
        } else {
            self.spoken_ago + 20.
        };
        let release = (1. - (self.spoken_ago - 450.).max(0.) / 260.).max(0.);
        let attack = self
            .ahead
            .iter()
            .position(|b| b.speech)
            .map_or(0., |i| (1. - i as f32 * 20. / 90.).max(0.));
        let target = release.max(attack);
        let pcm = current.pcm(self.depth, target);
        self.depth = target;
        Ok(Some(pcm))
    }
}

/// Write a single audio lane with the same source offsets, stream selection,
/// speed and optional speech cleanup as playback. Ducking stays editable.
pub(super) fn join_audio(
    source: &Source,
    directory: &Path,
    parts: [Audio; 2],
    progress: &super::Progress,
    phase: std::ops::Range<f32>,
) -> Result<tempfile::NamedTempFile> {
    use super::model::{Clip, Span};
    let end = parts[1].span.end_ms;
    // A muted video span keeps the mixer on the new file's local clock.
    let track = Edit {
        clip_regions: vec![Clip {
            span: Span::new("join", 0., end),
            muted: true,
            ..Default::default()
        }],
        audio_regions: parts.into(),
        ..Default::default()
    };
    let mut mix = Mixer::new(source, &track, 0.)?;
    let mut writer = crate::wave::Writer::joined(directory).map_err(|e| e.to_string())?;
    let mut pcm = Vec::with_capacity(BLOCK * 6);
    while mix.next < mix.length {
        let fraction = (mix.next as f64 / mix.length as f64) as f32;
        progress.update(
            "Joining audio",
            phase.start + (phase.end - phase.start) * fraction,
        )?;
        pcm.clear();
        for value in mix.read_block()?.sum {
            let sample = (value * 8_388_608.).round().clamp(-8_388_608., 8_388_607.) as i32;
            pcm.extend_from_slice(&sample.to_le_bytes()[..3]);
        }
        writer.append(&pcm).map_err(|e| e.to_string())?;
    }
    progress.check()?;
    writer.finish().map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::super::{project::Document, tests::sample, timeline::Item};
    use super::*;
    #[test]
    fn reversible_microphone_cleanup_preserves_marker_and_export_sync() {
        use crate::edit::{export::export, job::Progress};
        let tmp = tempfile::tempdir().unwrap();

        let video = sample(tmp.path());
        let original = video.with_extension("mic.wav");
        let mut writer = crate::wave::Writer::new(tmp.path()).unwrap();
        // One second of broadband noise, one of low-frequency rumble with
        // a single calibration marker. The same input exercises both paths.
        // No capture device or speaker participates in this test.
        let mut state = 17u32;
        let mut low = 0i32;
        let mut pcm = Vec::with_capacity(96_000 * 4);
        for i in 0..96_000 {
            state = state.wrapping_mul(1664525).wrapping_add(1013904223);
            let x: i16 = if i == 72_000 {
                24576
            } else if i < 48_000 {
                (state >> 22) as i16 - 512
            } else {
                low += ((state as i32 >> 16) - low) / 256;
                (low / 2) as i16
            };
            pcm.extend_from_slice(&x.to_le_bytes());
            pcm.extend_from_slice(&x.to_le_bytes());
        }
        writer.append(&pcm).unwrap();
        writer.finish().unwrap().persist(&original).unwrap();
        std::fs::write(
            video.with_extension("recordly-session.json"),
            r#"{"version":2,"embeddedAudio":"mix","expectedTracks":1}"#,
        )
        .unwrap();
        let mut doc = Document::open(&video, None).unwrap();
        let e = &mut doc.project.editor;
        e.detach(0, &doc.source.tracks).unwrap();
        assert!(e.audio_regions[0].is_microphone);
        e.split(Item::Video(0), 250.).unwrap();
        e.delete(Item::Video(0)).unwrap();
        e.output.export_backend_preference = "cpu".into();
        // 1.75 s is exactly 105 frames at this output rate.
        e.output.mp4_frame_rate = 60;
        let collect = |d: &Document| {
            let mut reader = Mixer::new(&d.source, &d.project.editor, 0.).unwrap();
            let mut band = vec![];
            while let Some(p) = reader.block().unwrap() {
                band.extend(
                    p.as_chunks::<4>()
                        .0
                        .iter()
                        .map(|a| i16::from_le_bytes([a[0], a[1]])),
                );
            }
            band
        };
        let raw = collect(&doc);
        let peak = |v: &[i16]| {
            v.iter()
                .enumerate()
                .max_by_key(|(_, x)| x.unsigned_abs())
                .unwrap()
                .0
        };
        let power = |v: &[i16]| v.iter().map(|&x| f64::from(x).powi(2)).sum::<f64>();
        assert_eq!(raw.len(), 84_000);
        assert_eq!(peak(&raw), 60_000);
        doc.project.editor.audio_regions[0].set_denoise(true);
        let path = video.with_extension("recordly");
        doc.save(&path).unwrap();
        let mut reopened = Document::open(&path, None).unwrap();
        let cleaned = collect(&reopened);
        let dest = tmp.path().join("Cleaned.mp4");
        export(
            &reopened.source,
            &reopened.project.editor,
            &dest,
            &Progress::default(),
        )
        .unwrap();
        let exported = collect(&Document::open(&dest, None).unwrap());
        for (name, signal) in [("preview", cleaned), ("export", exported)] {
            let peak = peak(&signal);
            assert_eq!(signal.len(), 84_000);
            let reduction = |r: std::ops::Range<usize>| {
                10. * (power(&raw[r.clone()]) / power(&signal[r])).log10()
            };
            let broadband = reduction(15_000..33_000);
            let rumble = reduction(42_000..58_000);
            eprintln!(
                "Microphone {name} reduction in dB, broadband {broadband:.2}, rumble {rumble:.2}, marker at {peak}"
            );
            assert!(peak.abs_diff(60_000) <= 48, "{name} marker at {peak}");
            assert!(
                broadband.is_finite() && broadband > 0.,
                "{name} broadband {broadband}"
            );
            assert!(rumble.is_finite() && rumble > 3., "{name} rumble {rumble}");
        }
        reopened.project.editor.audio_regions[0].set_denoise(false);
        assert!(collect(&reopened) == raw);
        assert!(std::fs::read(original).unwrap().ends_with(&pcm));
    }
    #[test]
    fn exact_audio_length_across_split_trim_and_seek() {
        let tmp = tempfile::tempdir().unwrap();

        let mut doc = Document::open(&sample(tmp.path()), None).unwrap();
        let e = &mut doc.project.editor;
        e.split(Item::Video(0), 603.).unwrap();
        e.split(Item::Video(1), 944.).unwrap();
        e.delete(Item::Video(1)).unwrap();
        e.detach(1, &doc.source.tracks).unwrap();
        e.retime(1, 2.).unwrap();
        assert_eq!(e.audio_regions[0].speed, 2.);
        e.audio_regions[0].set_denoise(true);
        let mut mix = Mixer::new(&doc.source, e, 300.).unwrap();
        assert!(mix.has_audio());
        let mut n = 0;
        while let Some(bytes) = mix.block().unwrap() {
            n += bytes.len();
            assert!(bytes.iter().all(|&v| v == 0));
        }
        assert_eq!(n, (603 - 300 + (2000 - 944) / 2) * 48 * 4);
    }
    #[test]
    fn ducking_only_scales_the_background_and_clips_the_final_mix() {
        let block = Block {
            sum: vec![1.5, -1.5, 0.6, -0.6],
            duck: vec![0., 0., 0.5, -0.5],
            speech: true,
        };
        let pcm = block.pcm(1., 1.);
        let decoded: Vec<_> = pcm
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&b| i16::from_le_bytes(b))
            .collect();
        assert_eq!(decoded, [32767, -32767, 3277, -3277]);
    }
}
