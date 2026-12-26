//! Quick Record keeps the screen, webcam and editable sound sources on
//! one pause-aware clock. Only completed files appear in the library.
use super::{
    pointer::Pointer,
    take::{self, Take},
};
use crate::{
    audio,
    capture::Source,
    edit::project::cursor_path,
    encoder::{Codec, Encoder, Quality},
    input::RATE,
    recording,
    scene::{Compositor, Program},
    wave,
};
use std::{
    io::{self, Seek, Write},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use tempfile::NamedTempFile;

type Result<T> = std::result::Result<T, String>;
pub struct Request {
    pub dir: PathBuf,
    pub program: Program,
    pub pointer: Option<Source>,
    pub camera: bool,
    pub fps: u32,
    pub height: u32,
    pub hardware: bool,
}
pub struct Saved {
    pub path: PathBuf,
    pub warning: Option<String>,
}
enum Message {
    Pause(bool),
    Stop { discard: bool },
}
pub struct Recorder {
    sender: Sender<Message>,
    worker: Option<JoinHandle<Result<Option<Saved>>>>,
    elapsed: Arc<AtomicU64>,
    pub paused: bool,
    pub finishing: bool,
}
impl Recorder {
    pub fn start(request: Request) -> Self {
        let (sender, rx) = mpsc::channel();
        let elapsed = Arc::new(AtomicU64::new(0));
        let counter = elapsed.clone();
        let worker = thread::spawn(move || record(request, &rx, &counter));
        Self {
            sender,
            worker: Some(worker),
            elapsed,
            paused: false,
            finishing: false,
        }
    }
    pub fn milliseconds(&self) -> u64 {
        self.elapsed.load(Ordering::Acquire)
    }
    pub fn presenting(&self) -> bool {
        !self.finishing && !self.paused && self.milliseconds() > 0
    }
    pub fn pause(&mut self) {
        if !self.finishing {
            self.paused = !self.paused;
            let _ = self.sender.send(Message::Pause(self.paused));
        }
    }
    pub fn stop(&mut self, discard: bool) {
        if !self.finishing {
            self.finishing = true;
            let _ = self.sender.send(Message::Stop { discard });
        }
    }
    pub fn finished(&self) -> bool {
        self.worker.as_ref().is_none_or(JoinHandle::is_finished)
    }
    pub fn join(mut self) -> Result<Option<Saved>> {
        self.stop(false);
        self.worker
            .take()
            .unwrap()
            .join()
            .map_err(|_| "The recorder stopped unexpectedly.")?
    }
}
impl Drop for Recorder {
    fn drop(&mut self) {
        self.stop(false);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn quality(width: u32, height: u32, limit: u32, fps: u32) -> Result<Quality> {
    if width < 2 || height < 2 || !matches!(fps, 30 | 60) {
        return Err("Choose a larger capture area and 30 or 60 fps.".into());
    }
    let max_side = if limit == 0 {
        4096.
    } else {
        limit as f64 * 16. / 9.
    };
    let min_side = if limit == 0 { 2304. } else { limit as f64 };
    let ratio = 1f64
        .min(max_side / f64::from(width.max(height)))
        .min(min_side / f64::from(width.min(height)));
    let even = |value: u32| ((f64::from(value) * ratio).round() as u32 & !1).max(2);
    let (w, h) = (even(width), even(height));
    let rate = (u64::from(w) * u64::from(h) * u64::from(fps) / 6800).clamp(1200, 56000);
    Ok(Quality::new(w, h, fps, rate as u32))
}

struct Picture {
    encoder: Encoder,
    file: NamedTempFile,
    quality: Quality,
}
impl Picture {
    fn create(
        take: &Take,
        name: &str,
        q: Quality,
        codec: Codec,
        sources: [bool; 2],
    ) -> Result<Self> {
        let file = take
            .file(name)
            .map_err(|e| format!("Cannot write to the recordings folder. {e}"))?;
        let encoder = Encoder::record(q, codec, &file, sources)
            .map_err(|e| format!("Could not start video encoding. {e}"))?;
        Ok(Self {
            encoder,
            file,
            quality: q,
        })
    }
    fn finish(self) -> Result<NamedTempFile> {
        let status = self
            .encoder
            .finish()
            .and_then(|_| self.file.as_file().sync_all());
        if self.file.as_file().metadata().is_ok_and(|m| m.len() > 0) {
            let Err(error) = status else {
                return Ok(self.file);
            };
            if let Ok((_, path)) = self.file.keep() {
                return Err(format!(
                    "The encoder stopped early. {error} Check the partial recording at {}.",
                    path.display()
                ));
            }
        }
        Err("No video was saved. Check the source, free space and encoder settings.".into())
    }
}
fn publish(file: NamedTempFile, dest: &Path) -> Result<()> {
    match file.persist_noclobber(dest) {
        Ok(_) => Ok(()),
        Err(e) => {
            let why = e.error;
            if let Ok((_, path)) = e.file.keep() {
                Err(format!(
                    "Could not save {}. {why} The temporary copy is at {}.",
                    dest.display(),
                    path.display()
                ))
            } else {
                Err(why.to_string())
            }
        }
    }
}
fn json_file(path: &Path, value: &impl serde::Serialize) -> Result<()> {
    let mut temp = NamedTempFile::new_in(path.parent().ok_or("Invalid output path.")?)
        .map_err(|e| e.to_string())?;
    serde_json::to_writer(&mut temp, value).map_err(|e| e.to_string())?;
    temp.flush()
        .and_then(|_| temp.as_file().sync_all())
        .map_err(|e| e.to_string())?;
    publish(temp, path)
}

struct Sound([Option<wave::Writer>; 2]);
impl Sound {
    fn new(take: &Take) -> io::Result<Self> {
        let channel = |i: usize| {
            take.audio[i]
                .then(|| wave::Writer::start(take.file(take::SOUND[i])?))
                .transpose()
        };
        Ok(Self([channel(0)?, channel(1)?]))
    }
    fn mix(&mut self, p: &Program, count: usize) -> io::Result<Vec<u8>> {
        let mut mix = vec![0u8; count * 4];
        for (slot, ch) in self.0.iter_mut().zip(&p.channels) {
            if let Some(w) = slot {
                let pcm = audio::mix(std::slice::from_ref(ch), count, false);
                w.append(&pcm)?;
                if mix.len() != pcm.len() {
                    return Err(io::Error::other("Unexpected audio frame length."));
                }
                for (dst, &src) in mix
                    .as_chunks_mut::<2>()
                    .0
                    .iter_mut()
                    .zip(pcm.as_chunks::<2>().0)
                {
                    *dst = i16::from_le_bytes(*dst)
                        .saturating_add(i16::from_le_bytes(src))
                        .to_le_bytes();
                }
            }
        }
        Ok(mix)
    }
}

fn record(req: Request, rx: &Receiver<Message>, elapsed: &AtomicU64) -> Result<Option<Saved>> {
    let p = &req.program;
    let screen = p.screen.get().ok_or("No screen frames available.")?;
    let q = quality(screen.width, screen.height, req.height, req.fps)?;
    drop(screen);
    let codec = if req.hardware {
        crate::encoder::detect(q)
    } else {
        Codec::Cpu
    };
    let take = Take::begin(
        &req.dir,
        [0, 1].map(|i| p.channels[i].source.is_some()),
        req.camera,
    )
    .map_err(|e| format!("Cannot start a new recording. {e}"))?;
    let mut sound = Sound::new(&take).map_err(|e| format!("Cannot create audio tracks. {e}"))?;
    let mut movie = Picture::create(&take, take::SCREEN, q, codec, take.audio)?;
    let mut camera = if req.camera {
        let pixels = p.camera.get().ok_or("No camera frames available.")?;
        let q = quality(pixels.width, pixels.height, 720, 30)?;
        Some(Picture::create(
            &take,
            take::CAMERA,
            q,
            Codec::Cpu,
            [false; 2],
        )?)
    } else {
        None
    };
    let path = req
        .dir
        .join(recording::file_name().replacen("Studio-", "Quick-", 1));
    let mut pointer = Pointer::default();
    let mut journal = req.pointer.and_then(|_| take.file(take::CURSOR).ok());
    let mut screen = Compositor::default();
    let fps = u64::from(q.fps);
    let mut tick = 0u64;
    let mut camera_tick = 0;
    let mut warning = None;
    p.flush_audio();
    let mut clock = Instant::now();
    let mut paused = false;
    loop {
        let due = clock + Duration::from_secs_f64(tick as f64 / fps as f64);
        let delay = if paused {
            Duration::from_secs(1)
        } else {
            due.saturating_duration_since(Instant::now())
        };
        match rx.recv_timeout(delay) {
            Ok(Message::Stop { discard: true }) => return Ok(None),
            Ok(Message::Stop { discard: false }) | Err(RecvTimeoutError::Disconnected) => break,
            Ok(Message::Pause(stop)) => {
                p.flush_audio();
                paused = stop;
                clock = Instant::now() - Duration::from_secs_f64(tick as f64 / fps as f64);
                continue;
            }
            Err(RecvTimeoutError::Timeout) if paused => continue,
            Err(RecvTimeoutError::Timeout) => {}
        }
        let behind = ((clock.elapsed().as_secs_f64() * fps as f64) as u64).saturating_sub(tick);
        if behind > fps * 2 {
            warning = Some("Encoding fell behind. Try 30 fps or a smaller frame size.".into());
            break;
        }
        let Some(frame) = screen.render(p, q.width, q.height) else {
            warning = Some("The selected window closed.".into());
            break;
        };
        let count = ((behind + 1) * u64::from(RATE) / fps) as usize;
        let pcm = match sound.mix(p, count) {
            Ok(pcm) => pcm,
            Err(e) => {
                warning = Some(format!("The audio file could not be written. {e}"));
                break;
            }
        };
        let ms = tick * 1000 / fps;
        if let Some(source) = req.pointer {
            let at = (tick + behind) * 1000 / fps;
            pointer.sample(source, at, [q.width, q.height]);
            if let Some(file) = &mut journal
                && let Some(point) = pointer.samples.last().filter(|v| v.time_ms == at as f64)
                && (file.stream_position().unwrap_or(u64::MAX) >= 64 * 1024 * 1024
                    || serde_json::to_writer(&mut *file, point).is_err()
                    || file.write_all(b"\n").is_err())
            {
                journal = None;
            }
        }
        if movie.encoder.push(ms, &frame, pcm).is_err() {
            warning = Some("Video encoding stopped early. Try software encoding.".into());
            break;
        }
        if let Some(cam) = &mut camera
            && (tick + behind) * 30 / fps >= camera_tick
        {
            let current = (tick + behind) * 30 / fps;
            let Some(frame) = p.camera.get() else {
                warning = Some("The camera disconnected.".into());
                break;
            };
            let same_size = frame.width == cam.quality.width && frame.height == cam.quality.height;
            if !same_size
                || cam
                    .encoder
                    .push(current * 1000 / 30, &frame, vec![0; RATE as usize * 4 / 30])
                    .is_err()
            {
                warning = Some("The camera stopped sending video.".into());
                break;
            }
            camera_tick = current + 1;
        }
        tick += behind + 1;
        elapsed.store(tick * 1000 / fps, Ordering::Release);
    }
    if tick == 0 {
        return Err(warning.unwrap_or_else(|| "Stopped before the first frame arrived.".into()));
    }
    let mut warnings = warning.into_iter().collect::<Vec<_>>();
    if p.channels
        .iter()
        .any(|c| c.source.as_ref().is_some_and(audio::Feed::lost))
    {
        warnings.push("An audio device disconnected while recording.".into())
    }
    Ready {
        main: movie.finish()?,
        camera: camera.map(Picture::finish),
        sound: sound
            .0
            .map(|w| w.map(|w| w.finish().map_err(|e| e.to_string()))),
        cursor: pointer.samples,
        warnings,
    }
    .save(path)
    .map(Some)
}

pub(super) struct Ready {
    pub main: NamedTempFile,
    pub camera: Option<Result<NamedTempFile>>,
    pub sound: [Option<Result<NamedTempFile>>; 2],
    pub cursor: Vec<crate::edit::CursorPoint>,
    pub warnings: Vec<String>,
}
impl Ready {
    pub fn save(self, path: PathBuf) -> Result<Saved> {
        let Self {
            main,
            camera,
            sound,
            cursor,
            mut warnings,
        } = self;
        publish(main, &path)?;
        let mut meta = serde_json::json!({
            "version":2,"videoFileName":path.file_name().and_then(|s|s.to_str()),
            "embeddedAudio":"mix","timeOffsetMs":0,"expectedTracks":sound.iter().flatten().count()
        });
        if let Some(cam) = camera {
            let file = path.with_file_name(format!(
                "{}-webcam.mp4",
                path.file_stem().unwrap_or_default().to_string_lossy()
            ));
            match cam.and_then(|f| publish(f, &file)) {
                Ok(()) => {
                    meta["webcamFileName"] =
                        serde_json::json!(file.file_name().and_then(|s| s.to_str()))
                }
                Err(e) => warnings.push(e),
            }
        }
        if let Err(e) = json_file(&path.with_extension("recordly-session.json"), &meta) {
            warnings.push(e)
        }
        for (ch, suffix) in sound.into_iter().zip(take::SOUND) {
            if let Some(w) = ch
                && let Err(e) = w.and_then(|f| publish(f, &path.with_extension(suffix)))
            {
                warnings.push(format!("Could not save a separate audio track. {e}"))
            }
        }
        if !cursor.is_empty() {
            #[derive(serde::Serialize)]
            struct Track<'a> {
                version: u32,
                samples: &'a [crate::edit::CursorPoint],
            }
            if let Err(e) = json_file(
                &cursor_path(&path),
                &Track {
                    version: 1,
                    samples: &cursor,
                },
            ) {
                warnings.push(e)
            }
        }
        Ok(Saved {
            path,
            warning: (!warnings.is_empty()).then(|| warnings.join(" ")),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        audio::Feed,
        capture::Pixels,
        edit::{media::Info, project::Document},
    };

    fn request(dir: &Path, channels: [bool; 2], camera: bool) -> Request {
        let program = Program::default();
        let pixels = |w: u32, h: u32| Pixels {
            width: w,
            height: h,
            bgra: [30, 80, 180, 255].repeat((w * h) as usize),
        };
        program.screen.set(pixels(320, 180));
        if camera {
            program.camera.set(pixels(160, 90));
        }
        let mut program = program;
        for (ch, enabled) in program.channels.iter_mut().zip(channels) {
            ch.source = enabled.then(Feed::default)
        }
        Request {
            dir: dir.into(),
            program,
            pointer: None,
            camera,
            fps: 30,
            height: 0,
            hardware: false,
        }
    }
    fn wait(rec: &Recorder, target: u64) {
        let start = Instant::now();
        while rec.milliseconds() < target {
            assert!(
                !rec.finished() && start.elapsed() < Duration::from_secs(8),
                "stopped at {} ms",
                rec.milliseconds()
            );
            thread::sleep(Duration::from_millis(12))
        }
    }
    #[test]
    fn live_fragments_recover_to_a_separate_editable_take_without_touching_originals() {
        use crate::edit::Progress;
        use std::fs;
        let root = tempfile::tempdir().unwrap();
        let mut rec = Recorder::start(request(root.path(), [true; 2], true));
        wait(&rec, 3500);
        rec.pause();
        assert!(Take::discover(root.path()).is_empty());
        let active = fs::read_dir(root.path())
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .find(|p| p.join(take::SCREEN).is_file())
            .unwrap();
        // Snapshot actual in-flight bytes, without letting either encoder write
        // its trailer or allowing the WAV writers to repair their headers.
        let take = Take::begin(root.path(), [true; 2], true).unwrap();
        let dir = take.dir.clone();
        for name in [take::SCREEN, take::CAMERA, take::SOUND[0], take::SOUND[1]] {
            fs::copy(active.join(name), dir.join(name)).unwrap();
        }
        rec.stop(true);
        assert!(rec.join().unwrap().is_none());
        let journal = b"{\"timeMs\":50,\"cx\":0.2,\"cy\":0.75}\n{\"timeMs\":110";
        fs::write(dir.join(take::CURSOR), journal).unwrap();
        let original = fs::read(dir.join(take::SCREEN)).unwrap();
        assert!(original.windows(4).any(|s| s == b"moof"));
        let wav = fs::read(dir.join(take::SOUND[0])).unwrap();
        assert_eq!(&wav[76..80], &[0; 4]);
        drop(take);
        assert_eq!(Take::discover(root.path()), vec![dir.clone()]);
        let cancel = Progress::default();
        cancel.cancel();
        assert!(crate::quick::recover(root.path(), &dir, &cancel).is_err());
        assert!(crate::library::Recent::list(root.path()).is_empty());
        let saved = crate::quick::recover(root.path(), &dir, &Progress::default()).unwrap();
        assert!(saved.warning.is_none(), "{:?}", saved.warning);
        let doc = Document::open(&saved.path, None).unwrap();
        assert!(doc.source.info.duration > 1500.);
        assert_eq!(doc.source.info.quick_sources, Some([true, true]));
        assert!(doc.project.editor.webcam.enabled);
        assert_eq!(doc.source.tracks.len(), 2);
        assert_eq!(doc.source.cursor.len(), 1);
        assert_eq!(doc.source.cursor[0].time_ms, 50.);
        assert!(Take::discover(root.path()).is_empty());
        assert_eq!(fs::read(dir.join(take::SCREEN)).unwrap(), original);
        assert_eq!(fs::read(dir.join(take::SOUND[0])).unwrap(), wav);
        assert_eq!(fs::read(dir.join(take::CURSOR)).unwrap(), journal);
        assert_eq!(
            crate::library::Recent::list(root.path()),
            vec![saved.path.clone()]
        );
        fs::remove_file(saved.path.with_extension("mic.wav")).unwrap();
        let doc = Document::open(&saved.path, None).unwrap();
        assert_eq!(doc.source.tracks.len(), 1);
        assert_eq!(doc.source.tracks[0].id, "mixed");
    }
    #[test]
    #[ignore = "interactive Windows desktop, records only an owned blank test window to temporary files"]
    fn blank_window_through_quick_record_pause_project_edit_and_export() {
        let root = tempfile::tempdir().unwrap();
        let mut req = request(root.path(), [false, false], false);
        let (file, elapsed) = crate::capture::tests::with_test_window(true, |feed| {
            req.program.screen = feed;
            let mut rec = Recorder::start(req);
            wait(&rec, 420);
            rec.pause();
            thread::sleep(Duration::from_millis(100));
            let paused = rec.milliseconds();
            thread::sleep(Duration::from_millis(200));
            assert_eq!(rec.milliseconds(), paused);
            rec.pause();
            wait(&rec, paused + 650);
            rec.stop(false);
            let elapsed = rec.milliseconds() as f64;
            let saved = rec.join().unwrap().unwrap();
            assert!(saved.warning.is_none(), "{:?}", saved.warning);
            (saved.path, elapsed)
        });

        let info = Info::probe(&file).unwrap();
        assert_eq!(info.audio_count, 0);
        assert!((info.duration - elapsed).abs() < 100.);
        let mut decoder = crate::edit::media::Decoder::new(&file, [160, 90], &info);
        for t in [0., info.duration - 100.] {
            let pixels = decoder.frame(t).unwrap();
            let bright = pixels
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|p| p[0] > 210 && p[1] > 210 && p[2] > 210)
                .count();
            assert!(bright > 160 * 90 * 8 / 10);
        }
        drop(decoder);
        crate::edit::verify::edit_take(&root, &file, info.duration, 0).unwrap();
    }
    #[test]
    fn pausing_excludes_time_and_opens_recording_with_editable_companions() {
        let root = tempfile::tempdir().unwrap();
        let req = request(root.path(), [true, true], true);
        let mut rec = Recorder::start(req);
        wait(&rec, 360);
        assert!(rec.presenting());
        rec.pause();
        assert!(!rec.presenting());
        thread::sleep(Duration::from_millis(80));
        let paused = rec.milliseconds();
        thread::sleep(Duration::from_millis(320));
        assert_eq!(rec.milliseconds(), paused);
        rec.pause();
        wait(&rec, paused + 430);
        assert!(rec.presenting());
        rec.stop(false);
        assert!(!rec.presenting());
        let elapsed = rec.elapsed.clone();
        let saved = rec.join().unwrap().unwrap();
        let elapsed = elapsed.load(Ordering::Acquire) as f64;
        assert!(saved.warning.is_none(), "{:?}", saved.warning);
        let doc = Document::open(&saved.path, None).unwrap();
        let info = doc.source.info;
        assert_eq!((info.width, info.height, info.audio_count), (320, 180, 1));
        assert_eq!(info.quick_sources, Some([true, true]));
        // Copying only part of a take must retain both sources in the embedded mix.
        let moved = tempfile::tempdir().unwrap();
        let video = moved.path().join("Renamed.mp4");
        std::fs::copy(&saved.path, &video).unwrap();
        for (i, suffix) in take::SOUND.iter().enumerate() {
            std::fs::copy(
                saved.path.with_extension(suffix),
                video.with_extension(suffix),
            )
            .unwrap();
            let reopened = Document::open(&video, None).unwrap();
            let tracks = &reopened.source.tracks;
            if i == 0 {
                assert_eq!(tracks.len(), 1);
                assert_eq!(tracks[0].id, "mixed");
                assert_eq!(tracks[0].path, video);
            } else {
                assert_eq!(tracks.len(), 2);
                assert_eq!(tracks[0].id, "system");
                assert_eq!(tracks[1].id, "mic");
            }
        }
        assert!(
            (info.duration - elapsed).abs() < 130.,
            "{} vs {elapsed}",
            info.duration
        );
        let cam = &doc.project.editor.webcam;
        assert!(cam.enabled);
        let info = Info::probe(Path::new(cam.source_path.as_ref().unwrap())).unwrap();
        assert_eq!((info.width, info.height, info.audio_count), (160, 90, 0));
        assert!((info.duration - elapsed).abs() < 120.);
        assert_eq!(doc.source.tracks.len(), 2);
        for (ch, id) in doc.source.tracks.iter().zip(["system", "mic"]) {
            assert_eq!(ch.id, id);
            let info = Info::probe(&ch.path).unwrap();
            assert!((info.duration - elapsed).abs() < 100.);
        }
        assert_eq!(crate::library::Recent::list(root.path()), vec![saved.path]);
    }

    #[test]
    fn microphone_alone_does_not_duplicate_embedded_audio() {
        let root = tempfile::tempdir().unwrap();
        let mut req = request(root.path(), [false, true], false);
        req.fps = 60;
        let rec = Recorder::start(req);
        wait(&rec, 350);
        let saved = rec.join().unwrap().unwrap();
        let doc = Document::open(&saved.path, None).unwrap();
        assert_eq!(doc.source.tracks.len(), 1);
        assert_eq!(doc.source.tracks[0].id, "mic");
        assert_eq!(doc.source.info.audio_count, 1);
        assert_eq!(doc.source.info.quick_sources, Some([false, true]));
        let moved = tempfile::tempdir().unwrap();
        let video = moved.path().join("Narration.mp4");
        std::fs::copy(&saved.path, &video).unwrap();
        let mic = saved.path.with_extension("mic.wav");
        std::fs::copy(&mic, video.with_extension("mic.wav")).unwrap();
        let reopened = Document::open(&video, None).unwrap();
        assert_eq!(reopened.source.tracks.len(), 1);
        assert_eq!(reopened.source.tracks[0].id, "mic");
        // An unrelated same-name system file must not be mixed into a mic-only take.
        std::fs::copy(mic, video.with_extension("system.wav")).unwrap();
        let reopened = Document::open(&video, None).unwrap();
        assert_eq!(reopened.source.tracks.len(), 1);
        assert_eq!(reopened.source.tracks[0].id, "mic");
        assert!(
            !doc.project.editor.webcam.enabled || doc.project.editor.webcam.source_path.is_none()
        );
    }

    #[test]
    fn discard_is_confined_to_the_current_take() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("existing.mp4");
        std::fs::write(&path, b"preserve").unwrap();
        let mut rec = Recorder::start(request(root.path(), [false, true], true));
        wait(&rec, 250);
        rec.pause();
        rec.stop(true);
        assert!(rec.join().unwrap().is_none());
        assert_eq!(std::fs::read_dir(root.path()).unwrap().count(), 1);
        assert_eq!(std::fs::read(path).unwrap(), b"preserve");
    }

    #[test]
    fn silent_screen_is_a_shareable_video_without_an_audio_stream() {
        let root = tempfile::tempdir().unwrap();
        let rec = Recorder::start(request(root.path(), [false, false], false));
        wait(&rec, 370);
        let saved = rec.join().unwrap().unwrap();
        let doc = Document::open(&saved.path, None).unwrap();
        assert_eq!(doc.source.info.audio_count, 0);
        assert!(doc.source.tracks.is_empty());
    }

    #[test]
    fn resolution_is_even_and_fits_landscape_portrait_and_wide_displays() {
        for (w, h, max, expected) in [
            (1921, 1081, 0, [1920, 1080]),
            (1080, 1920, 720, [720, 1280]),
            (7680, 2160, 0, [4096, 1152]),
        ] {
            let q = quality(w, h, max, 30).unwrap();
            assert_eq!([q.width, q.height], expected);
        }
        assert!(quality(0, 0, 0, 60).is_err());
    }
}
