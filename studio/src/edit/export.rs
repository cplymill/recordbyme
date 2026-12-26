//! Offline export. Media and captions are staged next to the destination. A
//! failed encode or cancellation must never truncate a source or a prior export.
use super::{
    Result,
    job::Progress,
    media::{Info, extension_is},
    mix::Mixer,
    model::Edit,
    project::Source,
    render::Renderer,
    subtitles,
    timeline::Map,
};
use crate::encoder::{Codec, Quality};
use recordbyme::{foundation::encode::Preset, stream::Stream};
use std::{
    fs::File,
    io::{BufWriter, Write},
    path::{Path, PathBuf},
};
use tempfile::TempPath;

fn staging(dir: &Path, suffix: &str) -> Result<TempPath> {
    tempfile::Builder::new()
        .prefix(".record-by-me-")
        .suffix(suffix)
        .tempfile_in(dir)
        .map(|f| f.into_temp_path())
        .map_err(|e| e.to_string())
}

struct Video<'a> {
    source: &'a Source,
    edit: &'a Edit,
    progress: &'a Progress,
    map: Map,
    size: [u32; 2],
    fps: u32,
}
impl Video<'_> {
    fn frame_count(&self) -> u64 {
        (self.map.duration * self.fps as f64 / 1000.).ceil().max(1.) as u64
    }
    fn frames(&self, mut push: impl FnMut(u64, tiny_skia::Pixmap) -> Result<()>) -> Result<()> {
        let count = self.frame_count();
        let mut renderer = Renderer::new(self.source, self.size);
        for n in 0..count {
            self.progress
                .update("Rendering frames", 0.97 * n as f32 / count as f32)?;
            let t = self.map.at_output(n as f64 * 1000. / self.fps as f64);
            push(n, renderer.frame(self.edit, t)?)?;
        }
        Ok(())
    }
    fn quality(&self) -> Quality {
        let [w, h] = self.size;
        let bpp = match self.edit.output.export_encoding_mode.as_str() {
            "fast" => 0.12,
            "quality" => 0.24,
            _ => 0.16,
        };
        let kbps = (w as f64 * h as f64 * self.fps as f64 * bpp / 1000.)
            .round()
            .clamp(500., 240_000.) as u32;
        Quality::new(w, h, self.fps, kbps)
    }
    fn mp4(&self, path: &Path, codec: Codec) -> Result<bool> {
        let q = self.quality();
        let mut mixer = Mixer::new(self.source, self.edit, 0.)?;
        let audio = mixer.has_audio();
        let preset = match self.edit.output.export_encoding_mode.as_str() {
            "fast" => Preset::Fast,
            "quality" => Preset::Quality,
            _ => Preset::Balanced,
        };
        let mut stream = Stream::tuned(codec, q, audio.then_some(192), preset)
            .map_err(|e| format!("Could not open {}. {e}", codec.name()))?;
        #[cfg(test)]
        eprintln!(
            "Export encoder {} at {}x{} {} fps",
            codec.name(),
            q.width,
            q.height,
            q.fps
        );
        let file = File::create(path).map_err(|e| e.to_string())?;
        let mut writer = recordbyme::mp4::Writer::export(file, q, audio, self.frame_count())
            .map_err(|e| e.to_string())?;
        let (mut nv12, mut pcm) = (Vec::new(), Vec::new());
        let mut mixed = 0_u64;
        self.frames(|n, pix| {
            crate::input::convert(q.width, q.height, true, pix.data(), &mut nv12)
                .map_err(|e| e.to_string())?;
            pcm.clear();
            let due = ((n + 1) * 48000).div_ceil(u64::from(q.fps));
            while audio && mixed < due {
                let Some(block) = mixer.block()? else { break };
                mixed += block.len() as u64 / 4;
                pcm.extend_from_slice(&block);
            }
            for tag in stream.frame(&nv12, &pcm).map_err(|e| e.to_string())? {
                writer.push(&tag).map_err(|e| e.to_string())?;
            }
            Ok(())
        })?;
        self.progress.update("Finishing video", 0.98)?;
        for tag in stream.finish().map_err(|e| e.to_string())? {
            writer.push(&tag).map_err(|e| e.to_string())?
        }
        self.progress.check()?;
        writer.finish().map_err(|e| e.to_string())?;
        Ok(audio)
    }
    fn gif(&self, path: &Path) -> Result<()> {
        let file = File::create(path).map_err(|e| e.to_string())?;
        let mut writer = BufWriter::new(file);
        let [w, h] = self.size.map(|v| v as u16);
        {
            let mut enc = gif::Encoder::new(&mut writer, w, h, &[]).map_err(|e| e.to_string())?;
            if self.edit.output.gif_loop {
                enc.set_repeat(gif::Repeat::Infinite)
                    .map_err(|e| e.to_string())?
            }
            let tick = |n: u64| (n * 100 + self.fps as u64 / 2) / self.fps as u64;
            self.frames(|n, mut pix| {
                let mut frame = gif::Frame::from_rgba_speed(w, h, pix.data_mut(), 10);
                // Error diffusion in time avoids 15 and 30 fps GIF drift.
                frame.delay = (tick(n + 1) - tick(n)).max(1) as u16;
                enc.write_frame(&frame).map_err(|e| e.to_string())
            })?;
            enc.into_inner().map_err(|e| e.to_string())?;
        }
        writer
            .flush()
            .and_then(|_| writer.get_ref().sync_all())
            .map_err(|e| e.to_string())
    }
}

pub fn export(source: &Source, e: &Edit, path: &Path, progress: &Progress) -> Result<PathBuf> {
    progress.update("Preparing export", 0.)?;
    let gif = e.output.export_format == "gif";
    let ext = if gif { "gif" } else { "mp4" };
    if !extension_is(path, &[ext]) {
        return Err(format!("Choose a .{ext} filename."));
    }
    if source.uses_file(e, path) {
        return Err("Choose a new filename to keep the original media.".into());
    }
    let dir = path.parent().ok_or("Choose an output folder.")?;
    let fps = e.output.frame_rate();
    let size = e.dimensions(&source.info, None);
    let task = Video {
        source,
        edit: e,
        progress,
        map: Map::new(e),
        size,
        fps,
    };
    let mut staged = vec![];
    for (on, ext) in [(e.output.write_srt, "srt"), (e.output.write_vtt, "vtt")] {
        if !on || e.auto_captions.is_empty() {
            continue;
        }
        let dest = path.with_extension(ext);
        if dest.exists() {
            return Err(format!(
                "{} already exists. Choose another name for the export.",
                dest.display()
            ));
        }
        let cues = task.map.project_cues(&e.auto_captions);
        let file = staging(dir, ".txt")?;
        std::fs::write(&file, subtitles::serialize(&cues, ext == "vtt"))
            .map_err(|e| e.to_string())?;
        staged.push((file, dest));
    }
    let output = staging(dir, &format!(".{ext}"))?;
    if gif {
        task.gif(&output)?
    } else {
        let codec = match e.output.export_backend_preference.as_str() {
            "cpu" => Codec::Cpu,
            "nvenc" => Codec::Nvidia,
            "qsv" => Codec::Intel,
            "amf" => Codec::Amd,
            _ => crate::encoder::detect(task.quality()),
        };
        let audio = match task.mp4(&output, codec) {
            Err(_) if codec != Codec::Cpu && e.output.export_backend_preference == "auto" => {
                progress.update("Retrying with software encoding", 0.)?;
                task.mp4(&output, Codec::Cpu)?
            }
            output => output?,
        };
        let probe = Info::probe(&output)?;
        if probe.width != size[0]
            || probe.height != size[1]
            || (probe.duration - task.map.duration).abs() > 1000. / fps as f64 + 40.
            || audio && probe.audio_count == 0
        {
            return Err("The finished video did not pass verification.".into());
        }
    }
    progress.update("Saving export", 0.99)?;
    output.persist(path).map_err(|e| e.error.to_string())?;
    for (file, dest) in staged {
        file.persist_noclobber(&dest).map_err(|e| {
            format!(
                "Video saved. Could not write {}. {}",
                dest.display(),
                e.error
            )
        })?;
    }
    Ok(path.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::{project::Document, tests::sample, timeline::Item};
    #[test]
    #[ignore = "renders and decodes a synthetic layered 1080p60 project with automatic and Rust CPU encoding"]
    fn layered_full_hd_project_exports_with_audio_and_subtitles() {
        let dir = tempfile::tempdir().unwrap();
        let camera = sample(dir.path());
        let source = dir.path().join("Full HD.mp4");
        super::super::verify::sample(&source, Quality::new(1920, 1080, 60, 8000), 120).unwrap();
        let mut doc = Document::open(&source, None).unwrap();
        let e = &mut doc.project.editor;
        e.split(Item::Video(0), 500.).unwrap();
        e.split(Item::Video(1), 950.).unwrap();
        e.delete(Item::Video(1)).unwrap();
        e.output.mp4_frame_rate = 60;
        e.output.write_srt = true;
        e.output.write_vtt = true;
        e.add_cue(1000., "After the edit".into()).unwrap();
        e.webcam.source_path = Some(camera.to_string_lossy().into_owned());
        e.webcam.enabled = true;
        e.add_zoom(0., false, Default::default()).unwrap();
        e.add_note(30., "figure", String::new()).unwrap();
        // Exercise a new video layer on both encoders after closing a cut.
        e.set_range(Item::Video(1), 500., 1550., true).unwrap();
        let layer = crate::edit::model::VideoLayer::open(&crate::rehearsal::fixture("delayed.mov"))
            .unwrap();
        let item = e.append_video(layer).unwrap();
        e.set_range(item, 1550., 2550., false).unwrap();
        e.add_cue(1700., "Closing clip".into()).unwrap();
        let path = source.with_extension("recordly");
        doc.save(&path).unwrap();
        let mut doc = Document::open(&path, None).unwrap();
        for backend in ["auto", "cpu"] {
            doc.project.editor.output.export_backend_preference = backend.to_owned();
            let edited = dir.path().join(format!("Layered-{backend}.mp4"));
            let start = std::time::Instant::now();
            export(
                &doc.source,
                &doc.project.editor,
                &edited,
                &Progress::default(),
            )
            .unwrap();
            eprintln!("Layered 1080p60 export took {:.2?}", start.elapsed());
            let info = Info::probe(&edited).unwrap();
            assert_eq!([info.width, info.height], [1920, 1080]);
            assert_eq!(info.fps, 60.);
            assert_eq!(info.audio_count, 1);
            assert!((info.duration - 2550.).abs() < 1.);
            for (ext, stamp) in [("srt", "00:00:00,550"), ("vtt", "00:00:00.550")] {
                let text = std::fs::read_to_string(edited.with_extension(ext)).unwrap();
                assert!(
                    text.contains("After the edit")
                        && text.contains(stamp)
                        && text.contains("Closing clip")
                        && text.replace(',', ".").contains("00:00:01.700"),
                    "{text}"
                );
            }
            crate::rehearsal::check_movie(&edited);
        }
    }
    #[test]
    fn renders_mp4_gif_and_subtitles_without_touching_originals() {
        let tmp = tempfile::tempdir().unwrap();
        let video = sample(tmp.path());
        let mut doc = Document::open(&video, None).unwrap();
        let source = &doc.source;
        let e = &mut doc.project.editor;
        e.output.export_backend_preference = "cpu".into();
        e.output.mp4_frame_rate = 24;
        e.output.write_srt = true;
        e.output.write_vtt = true;
        e.wallpaper = "#153659".into();
        e.split(Item::Video(0), 500.).unwrap();
        e.delete(Item::Video(0)).unwrap();
        e.add_cue(750., "A caption".into()).unwrap();
        e.add_note(900., "figure", String::new()).unwrap();
        let out = tmp.path().join("Movie.mp4");
        let progress = Progress::default();
        assert!(export(source, e, &video, &progress).is_err());
        export(source, e, &out, &progress).unwrap();
        let info = Info::probe(&out).unwrap();
        assert_eq!(info.audio_count, 1);
        assert_eq!(info.duration, 1500.);
        assert_eq!(info.fps, 24.);
        assert!(
            std::fs::read_to_string(out.with_extension("srt"))
                .unwrap()
                .contains("00:00:00,250 --> 00:00:01,500")
        );
        assert!(
            std::fs::read_to_string(out.with_extension("vtt"))
                .unwrap()
                .starts_with("WEBVTT")
        );
        e.output.write_srt = false;
        e.output.write_vtt = false;
        e.output.export_format = "gif".into();
        let gif = tmp.path().join("Edited.gif");
        export(source, e, &gif, &progress).unwrap();
        let info = Info::probe(&gif).unwrap();
        assert_eq!(info.audio_count, 0);
        assert!((info.duration - 1500.).abs() < 70.);
        let original = std::fs::read(&gif).unwrap();
        progress.cancel();
        assert!(export(source, e, &gif, &progress).is_err());
        assert_eq!(std::fs::read(gif).unwrap(), original);
        assert_eq!(Info::probe(&video).unwrap().duration, 2000.);
    }
}
