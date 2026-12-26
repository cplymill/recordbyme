//! The media clock belongs to the encoder thread. Rendering the controls,
//! minimizing Studio and waiting on an ingest server cannot pause that clock.
use crate::{
    audio,
    capture::Pixels,
    clip::Clip,
    destination::Platform,
    encoder::{Codec, Encoder, Quality},
    flv::Hub,
    input::RATE,
    publish::{Broadcast, Progress},
    recording,
    scene::{Compositor, Program, Scene},
};
use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

mod ending;
use ending::Ending;

const ENCODER_ERROR: &str = "Encoder stopped. Try 720p at 30 fps or switch to software encoding.";

// Rendering happens outside the lock. A frame (or a failed source read)
// only belongs to the selection that started it, even when the user has
// switched away and back to the same type of scene in the meantime.
#[derive(Default)]
struct OnAir {
    program: Program,
    revision: u64,
    preview: Option<Arc<Pixels>>,
    ending: Option<Ending>,
}
impl OnAir {
    fn select(&mut self, program: &Program) {
        self.revision = self.revision.wrapping_add(1);
        self.program.clone_from(program);
        self.preview = None;
    }

    fn publish(&mut self, revision: u64, frame: Option<Arc<Pixels>>) -> Option<Arc<Pixels>> {
        if revision != self.revision {
            return None;
        }
        self.preview.clone_from(&frame);
        if frame.is_none() {
            // No microphone, arbitrary window or custom clip on source loss.
            self.program.scene = Scene::Break;
            self.program.clip = None;
            self.ending = None;
            self.revision = self.revision.wrapping_add(1);
        }
        frame
    }
}

struct Session {
    state: Arc<Mutex<OnAir>>,
    hub: Hub,
    end: Arc<AtomicBool>,
    dropped: Arc<AtomicU64>,
    thread: JoinHandle<Result<(), &'static str>>,
}
impl Session {
    fn start(q: Quality, codec: Codec, program: Program, hub: Hub) -> Self {
        let state = Arc::new(Mutex::new(OnAir {
            program,
            ..Default::default()
        }));
        let end = Arc::new(AtomicBool::new(false));
        let dropped = Arc::new(AtomicU64::new(0));
        let (live, stop, missed, output) =
            (state.clone(), end.clone(), dropped.clone(), hub.clone());
        let thread = thread::spawn(move || {
            let mut encoder =
                Encoder::start(q, codec, output.clone()).map_err(|_| ENCODER_ERROR)?;
            let mut compositor = Compositor::default();
            let mut tick = 0u64;
            let fps = u64::from(q.fps);
            live.lock().unwrap().program.flush_audio();
            let clock = Instant::now();
            while tick == 0 || !stop.load(Ordering::Acquire) {
                let next = clock + Duration::from_secs_f64(tick as f64 / fps as f64);
                if let Some(delay) = next.checked_duration_since(Instant::now()) {
                    thread::sleep(delay);
                }
                let due = (clock.elapsed().as_secs_f64() * fps as f64) as u64;
                let lag = due.saturating_sub(tick);
                if lag > fps * 2 {
                    return Err(ENCODER_ERROR);
                }
                let (p, revision, fade) = {
                    let snapshot = live.lock().unwrap();
                    (
                        snapshot.program.clone(),
                        snapshot.revision,
                        snapshot.ending.as_ref().and_then(Ending::fade),
                    )
                };
                let count = ((lag + 1) * u64::from(RATE) / fps) as usize;
                let clip_audio = p
                    .active_clip()
                    .map(|clip| clip.advance(count, p.clip_gain()));
                let mut rendered = compositor.render(&p, q.width, q.height);
                if let (Some(frame), Some((previous, amount))) = (&rendered, fade)
                    && p.active_clip().and_then(Clip::remaining) != Some(0)
                {
                    rendered = Some(ending::blend(&previous, frame, amount));
                }
                let Some(frame) = live.lock().unwrap().publish(revision, rendered) else {
                    // Retry this tick with the latest scene and audio sources.
                    continue;
                };
                let pcm = if p.scene.is_card() {
                    clip_audio.unwrap_or_else(|| vec![0; count * 4])
                } else {
                    audio::mix(&p.channels, count, false)
                };
                encoder
                    .push(tick * 1000 / fps, &frame, pcm)
                    .map_err(|_| ENCODER_ERROR)?;
                missed.fetch_add(lag, Ordering::Relaxed);
                tick += lag + 1;
                if p.scene == Scene::Ending {
                    let mut state = live.lock().unwrap();
                    if state.revision == revision
                        && let Some(ending) = &mut state.ending
                        && ending.advance(p.active_clip(), count as u64)
                    {
                        ending.finish(&output, (tick * 1000 / fps) as u32, &stop);
                        state.ending = None;
                    }
                }
            }
            encoder.finish().map_err(|_| ENCODER_ERROR)
        });
        Self {
            state,
            hub,
            end,
            dropped,
            thread,
        }
    }
}

pub struct Task {
    progress: Arc<Progress>,
    pub started: Option<Instant>,
    pub test: bool,
    thread: JoinHandle<Result<Option<recording::Saved>, &'static str>>,
}

impl Task {
    pub fn stopping(&self) -> bool {
        self.progress.stopping()
    }
    pub fn reconnecting(&self) -> bool {
        self.progress.retrying.load(Ordering::Acquire)
    }
    pub fn bytes(&self) -> u64 {
        self.progress.sent.load(Ordering::Relaxed)
    }
    pub fn status(&self) -> &'static str {
        if self.stopping() {
            "Stopping"
        } else if self.reconnecting() {
            "Reconnecting"
        } else if self.started.is_none() {
            "Connecting"
        } else if self.test {
            "Testing"
        } else {
            "Sending"
        }
    }
}

pub struct Engine {
    pub dir: PathBuf,
    pub program: Program,
    pub quality: Quality,
    pub microphone: audio::Cleanup,
    pub codec: Codec,
    pub last: Option<PathBuf>,
    pub notice: Option<String>,
    session: Option<Session>,
    tasks: [Option<Task>; 3],
}
impl Engine {
    pub fn new(dir: PathBuf) -> Self {
        Self {
            dir,
            program: Program::default(),
            quality: Quality::PRESETS[0],
            microphone: audio::Cleanup::OFF,
            codec: Codec::Cpu,
            last: None,
            notice: None,
            session: None,
            tasks: [None, None, None],
        }
    }
    pub fn active(&self) -> bool {
        self.session.is_some() || self.tasks.iter().any(Option::is_some)
    }
    /// The presenter is on a live scene with at least one working output.
    pub fn presenting(&self) -> bool {
        !self.program.scene.is_card()
            && self
                .tasks
                .iter()
                .flatten()
                .any(|t| t.started.is_some() && !t.test && !t.reconnecting() && !t.stopping())
    }
    pub fn streaming(&self) -> bool {
        self.tasks[1..].iter().any(Option::is_some)
    }
    pub fn recording(&self) -> Option<&Task> {
        self.tasks[0].as_ref()
    }
    pub fn stream(&self, platform: Platform) -> Option<&Task> {
        self.tasks[platform as usize].as_ref()
    }
    pub fn preview(&self) -> Option<Arc<Pixels>> {
        self.session.as_ref()?.state.lock().unwrap().preview.clone()
    }
    pub fn dropped(&self) -> u64 {
        self.session
            .as_ref()
            .map_or(0, |s| s.dropped.load(Ordering::Relaxed))
    }
    pub fn can_start(&self) -> bool {
        self.ending().is_none()
            && self.program.ready(self.program.scene)
            && self
                .program
                .active_clip()
                .is_none_or(|clip| clip.picture().is_some())
            && !self.tasks.iter().flatten().any(Task::stopping)
            && self
                .session
                .as_ref()
                .is_none_or(|s| !s.end.load(Ordering::Acquire))
    }

    pub fn start_recording(&mut self) {
        if self.tasks[0].is_some() || !self.can_start() {
            return;
        }
        self.notice = None;
        // A preview may already have played part or all of a one-shot video.
        if self.session.is_none()
            && self.program.scene == Scene::Ending
            && self.program.active_clip().is_some_and(|clip| !clip.still)
        {
            self.select(Scene::Ending, true);
        }
        let hub = self
            .session
            .as_ref()
            .map(|s| s.hub.clone())
            .unwrap_or_default();
        let rx = hub.subscribe(0);
        let (q, dir) = (self.quality, self.dir.clone());
        let progress = Arc::new(Progress::default());
        let p = progress.clone();
        let thread = thread::spawn(move || recording::record(q, &dir, rx, &p).map(Some));
        self.tasks[0] = Some(Task {
            progress,
            thread,
            test: false,
            started: None,
        });
        self.ensure_session(hub);
    }

    pub fn start_stream(&mut self, broadcast: Broadcast) {
        let id = broadcast.platform as usize;
        if self.tasks[id].is_some() || !self.can_start() {
            return;
        }
        self.notice = None;
        let hub = self
            .session
            .as_ref()
            .map(|s| s.hub.clone())
            .unwrap_or_default();
        let output = hub.clone();
        let q = self.quality;
        let test = broadcast.test;
        let progress = Arc::new(Progress::default());
        let p = progress.clone();
        let thread = thread::spawn(move || broadcast.run(q, &output, &p).map(|_| None));
        self.tasks[id] = Some(Task {
            progress,
            thread,
            test,
            started: None,
        });
        self.ensure_session(hub);
    }

    fn ensure_session(&mut self, hub: Hub) {
        self.session.get_or_insert_with(|| {
            Session::start(self.quality, self.codec, self.program.clone(), hub)
        });
    }

    fn stop_if_done(&self) {
        if let Some(session) = &self.session
            && self.tasks.iter().flatten().all(Task::stopping)
        {
            session.end.store(true, Ordering::Release);
        }
    }
    pub fn stop_recording(&self) {
        if let Some(task) = self.recording() {
            task.progress.stop();
            if self.tasks[1..].iter().flatten().any(|s| !s.stopping())
                && let Some(session) = &self.session
            {
                session.hub.remove(0);
            }
            self.stop_if_done();
        }
    }
    pub fn stop_streams(&self) {
        if let Some(session) = &self.session {
            session.state.lock().unwrap().ending = None;
        }
        for s in self.tasks[1..].iter().flatten() {
            s.progress.stop();
        }
        self.stop_if_done();
    }
    pub fn stop_all(&self) {
        self.stop_streams();
        self.stop_recording();
    }

    pub fn sync(&mut self) {
        if !self.program.scene.is_card() {
            self.program.clip = None;
        }
        let failed_clip = self.program.active_clip().is_some_and(Clip::failed);
        if failed_clip {
            self.program.clip = None;
            self.notice = Some("The clip stopped. Showing the silent built-in scene. Check the file under Customize.".into());
        }
        if !self.active()
            && let Some(clip) = self.program.active_clip()
        {
            clip.preview(self.program.clip_gain());
        }
        if let Some(session) = &self.session {
            let mut live = session.state.lock().unwrap();
            let lost =
                self.program.scene != live.program.scene || !self.program.ready(self.program.scene);
            if lost {
                self.program.scene = Scene::Break;
                self.program.clip = None;
                self.notice =
                    Some("Source lost. You’re on a silent break. Select a scene to return.".into());
            }
            if lost || failed_clip {
                live.select(&self.program);
            } else {
                live.program.clone_from(&self.program);
            }
        }
        if self
            .session
            .as_ref()
            .is_some_and(|s| s.thread.is_finished())
        {
            let session = self.session.take().unwrap();
            session.hub.close();
            if !matches!(session.thread.join(), Ok(Ok(()))) {
                self.stop_all();
                self.notice = Some(ENCODER_ERROR.into());
            }
        }
        for (id, slot) in self.tasks.iter_mut().enumerate() {
            let Some(task) = slot else {
                continue;
            };
            if task.bytes() > 0 {
                task.started.get_or_insert_with(Instant::now);
            }
            if task.thread.is_finished() {
                let task = slot.take().unwrap();
                if let Some(session) = &self.session {
                    session.hub.remove(id);
                }
                let result = task
                    .thread
                    .join()
                    .unwrap_or(Err("Output unexpectedly closed."));
                let warning = match result {
                    Ok(Some(take)) => {
                        self.last = Some(take.path);
                        take.interrupted
                            .then_some("Recording interrupted. The partial take was saved.")
                    }
                    Ok(None) => None,
                    Err(message) => Some(message),
                };
                if let Some(message) = warning {
                    let label = ["Recording", "YouTube", "Twitch"][id];
                    let error = format!("{label} · {message}");
                    if let Some(existing) = &mut self.notice {
                        existing.push_str("  ");
                        existing.push_str(&error);
                    } else {
                        self.notice = Some(error);
                    }
                }
            }
        }
        self.stop_if_done();
    }

    pub fn switch(&mut self, scene: Scene) {
        self.select(scene, true);
    }
    // Unexpected source loss or replacement must not start any media.
    pub fn safe_break(&mut self) {
        self.select(Scene::Break, false);
    }
    fn select(&mut self, scene: Scene, custom: bool) {
        self.apply_scene(scene, custom, None);
    }
    fn apply_scene(&mut self, scene: Scene, custom: bool, ending: Option<Ending>) {
        if !self.program.ready(scene) {
            return;
        }
        self.program.flush_audio();
        self.program.clip = None;
        if custom
            && scene.is_card()
            && let Some(file) = &self.program.cards.get(scene).file
        {
            match Clip::open(file, scene, self.quality) {
                Ok(clip) => self.program.clip = Some(clip),
                Err(reason) => {
                    self.notice = Some(format!("{reason} Showing the silent built-in scene."))
                }
            }
        }
        self.program.scene = scene;
        if let Some(session) = &self.session {
            let mut live = session.state.lock().unwrap();
            live.ending = ending;
            live.select(&self.program);
        }
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.stop_all();
        if let Some(session) = self.session.take() {
            let _ = session.thread.join();
            session.hub.close();
        }
        for task in self.tasks.iter_mut().filter_map(Option::take) {
            let _ = task.thread.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{capture::Feed, destination::Secret};

    #[test]
    fn prompter_follows_any_working_output_but_not_tests_or_retries() {
        let dir = tempfile::tempdir().unwrap();
        let mut engine = Engine::new(dir.path().to_owned());
        // Simulate output status snapshots between sync calls. No connection
        // is opened and no credentials or capture devices are involved.
        let task = |test| Task {
            progress: Arc::default(),
            started: None,
            test,
            thread: thread::spawn(|| Ok(None)),
        };
        let yt = Platform::YouTube as usize;
        let tw = Platform::Twitch as usize;
        engine.tasks[yt] = Some(task(false));
        assert!(!engine.presenting(), "still connecting");
        engine.tasks[tw] = Some(task(true));
        engine.tasks[tw].as_mut().unwrap().started = Some(Instant::now());
        assert!(!engine.presenting(), "only a test has started");
        engine.tasks[yt].as_mut().unwrap().started = Some(Instant::now());
        assert!(engine.presenting());
        let youtube = engine.tasks[yt].as_ref().unwrap().progress.clone();
        youtube.retrying.store(true, Ordering::Release);
        assert!(!engine.presenting());
        engine.tasks[tw].as_mut().unwrap().test = false;
        assert!(engine.presenting(), "a second destination is live");
        engine.program.scene = Scene::Starting;
        assert!(!engine.presenting());
        engine.program.scene = Scene::Together;
        assert!(engine.presenting());
        engine.tasks[tw].as_ref().unwrap().progress.stop();
        assert!(!engine.presenting());
        youtube.retrying.store(false, Ordering::Release);
        assert!(engine.presenting());
        engine.tasks[0] = Some(task(false));
        engine.tasks[0].as_mut().unwrap().started = Some(Instant::now());
        youtube.stop();
        assert!(engine.stream(Platform::YouTube).unwrap().stopping());
        assert!(engine.presenting(), "a local recording is still running");
        engine.stop_all();
        assert!(!engine.presenting());
    }

    #[test]
    fn a_late_source_failure_or_picture_cannot_replace_a_new_selection() {
        let mut live = OnAir::default();
        let old = live.revision;
        let pixels = Arc::new(Pixels {
            width: 1,
            height: 1,
            bgra: vec![3, 2, 1, 255],
        });
        assert!(live.publish(old, Some(pixels.clone())).is_some());
        let mut selected = Program {
            scene: Scene::Starting,
            ..Default::default()
        };
        live.select(&selected);
        assert!(live.preview.is_none());
        assert!(live.publish(old, None).is_none());
        assert_eq!(live.program.scene, Scene::Starting);
        selected.scene = Scene::Screen;
        live.select(&selected);
        assert!(live.publish(old, Some(pixels.clone())).is_none());
        assert!(live.preview.is_none());
        let current = live.revision;
        assert!(live.publish(current, Some(pixels.clone())).is_some());
        assert!(live.publish(current, None).is_none());
        assert_eq!(live.program.scene, Scene::Break);
        assert!(live.program.clip.is_none() && live.preview.is_none());

        // A user selection may also arrive while the fallback is rendering.
        let fallback = live.revision;
        selected.scene = Scene::Starting;
        live.select(&selected);
        assert!(live.publish(fallback, Some(pixels.clone())).is_none());
        assert!(live.publish(live.revision, Some(pixels)).is_some());
        assert_eq!(live.program.scene, Scene::Starting);
    }

    #[test]
    fn interrupted_recording_keeps_the_finalized_partial_take_for_the_editor() {
        let dir = tempfile::tempdir().unwrap();
        let mut engine = Engine::new(dir.path().to_owned());
        engine.last = Some(dir.path().join("previous.mp4"));
        engine.quality = Quality::new(320, 180, 30, 600);
        engine.switch(Scene::Break);
        engine.start_recording();
        let start = Instant::now();
        while engine
            .recording()
            .unwrap()
            .started
            .is_none_or(|t| t.elapsed() < Duration::from_millis(300))
        {
            thread::sleep(Duration::from_millis(20));
            engine.sync();
            assert!(start.elapsed() < Duration::from_secs(8));
        }
        // Simulate a writer falling behind while its encoder is still up.
        engine.session.as_ref().unwrap().hub.remove(0);
        while engine.active() {
            thread::sleep(Duration::from_millis(20));
            engine.sync();
            assert!(start.elapsed() < Duration::from_secs(15));
        }
        assert!(engine.notice.as_deref().unwrap().contains("interrupted"));
        let saved = engine.last.as_ref().unwrap();
        assert_ne!(saved, &dir.path().join("previous.mp4"));
        crate::rehearsal::check_movie(saved);
    }

    #[test]
    fn invalid_destination_and_lost_source_do_not_end_a_local_recording() {
        let dir = std::env::temp_dir().join(format!("studio-engine-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut engine = Engine::new(dir);
        engine.quality = Quality::new(320, 180, 30, 600);
        engine.start_recording();
        assert!(!engine.active());
        engine.program.screen.set(Pixels {
            width: 320,
            height: 180,
            bgra: vec![78; 320 * 180 * 4],
        });
        engine.start_recording();
        engine.start_stream(Broadcast {
            platform: Platform::Twitch,
            key: Secret::new(String::new()),
            test: false,
        });
        let start = Instant::now();
        while engine.streaming() || engine.recording().unwrap().started.is_none() {
            thread::sleep(Duration::from_millis(20));
            engine.sync();
            assert!(start.elapsed() < Duration::from_secs(8));
        }
        assert!(engine.notice.as_ref().unwrap().contains("Twitch"));
        assert!(
            engine.presenting(),
            "the recording still drives the prompter"
        );
        engine.switch(Scene::Starting);
        assert!(!engine.presenting());
        engine.switch(Scene::Screen);
        assert!(engine.presenting());
        engine.program.screen = Feed::default();
        engine.sync();
        assert_eq!(engine.program.scene, Scene::Break);
        assert!(engine.recording().is_some());
        assert!(!engine.presenting(), "an automatic break holds the script");
        thread::sleep(Duration::from_millis(300));
        engine.stop_all();
        while engine.active() {
            thread::sleep(Duration::from_millis(20));
            engine.sync();
            assert!(start.elapsed() < Duration::from_secs(15));
        }
        let saved = engine.last.as_ref().unwrap();
        assert!(saved.metadata().unwrap().len() > 1000);
        std::fs::remove_file(saved).unwrap();
        std::fs::remove_dir(&engine.dir).unwrap();
    }
}
