//! A confirmed sign-off belongs to the running media session. The UI can
//! disappear or be minimized without delaying the last frame or disconnect.
use super::{Arc, AtomicBool, Clip, Engine, Hub, Ordering, Pixels, Progress, RATE, Scene};

pub struct Countdown {
    pub seconds: Option<u64>,
    pub stop_recording: bool,
}

pub(super) struct Ending {
    resume: (Scene, bool),
    recording: Option<Arc<Progress>>,
    streams: [Option<Arc<Progress>>; 2],
    stop_recording: bool,
    remaining: Option<u64>,
    hold: u64,
    previous: Option<Arc<Pixels>>,
    elapsed: u64,
}

impl Ending {
    fn countdown(&self) -> Countdown {
        Countdown {
            seconds: self
                .remaining
                .map(|samples| samples.div_ceil(u64::from(RATE))),
            stop_recording: self.stop_recording,
        }
    }

    pub(super) fn fade(&self) -> Option<(Arc<Pixels>, u16)> {
        let previous = self.previous.as_ref()?;
        let t = (self.elapsed as f32 / (RATE as f32 * 0.4)).min(1.);
        let eased = t * t * (3. - 2. * t);
        Some((previous.clone(), (eased * 256.).round() as u16))
    }

    pub(super) fn advance(&mut self, clip: Option<&Clip>, samples: u64) -> bool {
        // Keep the last broadcast frame still while the decoder is opening.
        // Only visible media uses up the fade or the countdown.
        if clip.is_some_and(|c| !c.failed() && c.picture().is_none()) {
            self.remaining = None;
            return false;
        }
        self.elapsed += samples;
        if self.elapsed >= u64::from(RATE) * 2 / 5 {
            self.previous = None;
        }
        self.remaining = match clip {
            Some(c) if !c.failed() && !c.still => c.remaining(),
            _ => {
                self.hold = self.hold.saturating_sub(samples);
                Some(self.hold)
            }
        };
        self.remaining == Some(0)
    }

    pub(super) fn finish(&self, hub: &Hub, ms: u32, stop: &AtomicBool) {
        // Prevent retries before scheduling the cutoff. The last frame may
        // still be inside the hardware encoder or the AAC packetizer.
        for p in self.streams.iter().flatten() {
            p.finish();
        }
        hub.finish_streams_at(ms);
        if let Some(p) = &self.recording {
            if self.stop_recording {
                p.stop();
            }
            if !p.stopping() {
                return;
            }
        }
        stop.store(true, Ordering::Release);
    }
}

// Blend the last frame that was already on air. Never read another camera,
// screen or microphone sample for a transition. Do the pixel work unlocked.
pub(super) fn blend(prev: &Arc<Pixels>, frame: &Arc<Pixels>, amount: u16) -> Arc<Pixels> {
    if amount >= 256
        || (prev.width, prev.height) != (frame.width, frame.height)
        || prev.bgra.len() != frame.bgra.len()
    {
        return frame.clone();
    }
    if amount == 0 {
        return prev.clone();
    }
    let bgra = prev
        .bgra
        .iter()
        .zip(&frame.bgra)
        .map(|(&a, &b)| ((u16::from(a) * (256 - amount) + u16::from(b) * amount + 128) >> 8) as u8)
        .collect();
    Arc::new(Pixels {
        width: frame.width,
        height: frame.height,
        bgra,
    })
}

impl Engine {
    pub fn ending(&self) -> Option<Countdown> {
        self.session
            .as_ref()?
            .state
            .lock()
            .unwrap()
            .ending
            .as_ref()
            .map(Ending::countdown)
    }

    pub fn can_end_with_outro(&self) -> bool {
        self.session.is_some()
            && self.ending().is_none()
            && self.tasks[1..]
                .iter()
                .flatten()
                .any(|t| !t.test && !t.stopping())
    }

    pub fn play_outro(&mut self, stop_recording: bool) {
        if !self.can_end_with_outro() {
            return;
        }
        let p = &self.program;
        let hold = u64::from(p.cards.duration()) * u64::from(RATE);
        let ending = Ending {
            resume: (p.scene, p.active_clip().is_some()),
            recording: self.recording().map(|t| t.progress.clone()),
            streams: std::array::from_fn(|i| {
                self.tasks[i + 1].as_ref().map(|t| t.progress.clone())
            }),
            stop_recording: stop_recording && self.recording().is_some(),
            remaining: p.cards.ending.file.is_none().then_some(hold),
            hold,
            previous: if p.cards.fade_to_ending {
                self.preview()
            } else {
                None
            },
            elapsed: 0,
        };
        self.apply_scene(Scene::Ending, true, Some(ending));
    }

    pub fn cancel_ending(&mut self) {
        let Some(ending) = self
            .session
            .as_ref()
            .and_then(|s| s.state.lock().unwrap().ending.take())
        else {
            return;
        };
        let (scene, custom) = ending.resume;
        if self.program.ready(scene) {
            self.select(scene, custom);
        } else {
            self.safe_break();
            self.notice =
                Some("Source lost. You’re on a silent break. Select a scene to return.".into());
        }
    }

    pub fn end_now(&mut self, stop_recording: bool) {
        let ending = self.ending();
        let stop_recording = ending.as_ref().map_or_else(
            || self.can_end_with_outro() && stop_recording,
            |v| v.stop_recording,
        );
        self.stop_streams();
        if stop_recording {
            self.stop_recording();
        }
        if ending.is_some() {
            // Keep a continuing MP4 on a silent card, never a surprise live mic.
            self.select(Scene::Ending, false);
        }
    }
}

#[cfg(test)]
impl Engine {
    // Same broadcaster, encoder, publisher and RTMP parser, bound only to
    // loopback. The returned receiver owns the media seen by this viewer.
    pub(crate) fn local_stream(
        &mut self,
        platform: crate::destination::Platform,
    ) -> std::thread::JoinHandle<Vec<crate::flv::Tag>> {
        let hub = self
            .session
            .as_ref()
            .map(|s| s.hub.clone())
            .unwrap_or_default();
        let (progress, client, receiver) =
            crate::publish::tests::local_peer(false, self.quality, platform, &hub);
        let slot = &mut self.tasks[platform as usize];
        assert!(slot.is_none());
        *slot = Some(super::Task {
            progress,
            test: false,
            started: None,
            thread: std::thread::spawn(move || client.join().unwrap().map(|()| None)),
        });
        self.ensure_session(hub);
        receiver
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{destination::Platform, edit::media::Info, encoder::Quality, rehearsal};
    use std::{
        thread,
        time::{Duration, Instant},
    };

    fn wait(e: &mut Engine, done: impl Fn(&Engine) -> bool) {
        let start = Instant::now();
        while !done(e) {
            assert!(
                start.elapsed() < Duration::from_secs(12),
                "Timeout: {:?}",
                e.notice
            );
            thread::sleep(Duration::from_millis(10));
            e.sync();
        }
    }

    #[test]
    fn ending_crossfade_preserves_color_alpha_and_endpoints() {
        let px = |color| {
            Arc::new(Pixels {
                width: 1,
                height: 1,
                bgra: vec![color, 240, 30, 255],
            })
        };
        let a = px(255);
        let b = px(1);
        assert!(Arc::ptr_eq(&blend(&a, &b, 0), &a));
        assert_eq!(blend(&a, &b, 128).bgra, [128, 240, 30, 255]);
        assert!(Arc::ptr_eq(&blend(&a, &b, 256), &b));
    }

    #[test]
    fn ending_video_finishes_both_streams_without_ui_and_keeps_a_silent_mp4_running() {
        let dir = tempfile::tempdir().unwrap();
        let mut e = Engine::new(dir.path().to_owned());
        let path = dir.path().join("outro.mp4");
        rehearsal::sample_clip(&path);
        e.quality = Quality::new(320, 180, 60, 900);
        Arc::make_mut(&mut e.program.cards).ending.file = Some(path);
        e.switch(Scene::Starting);
        e.start_recording();
        let receivers = Platform::BOTH.map(|p| e.local_stream(p));
        wait(&mut e, |e| {
            Platform::BOTH
                .iter()
                .all(|&p| e.stream(p).is_some_and(|t| t.started.is_some()))
        });
        for channel in &mut e.program.channels {
            channel.source = Some(Default::default());
        }
        e.play_outro(false);
        assert!(!e.can_start());
        let hot = [255, 127, 255, 127].repeat(1600);
        // No polling the UI during the sign-off, just an active desktop and mic.
        let start = Instant::now();
        while !receivers.iter().all(|r| r.is_finished()) {
            assert!(start.elapsed() < Duration::from_secs(8));
            for ch in &e.program.channels {
                ch.source.as_ref().unwrap().push_clip(&hot);
            }
            thread::sleep(Duration::from_millis(15));
        }
        assert!(start.elapsed() >= Duration::from_millis(710));
        assert!(e.ending().is_none());
        assert!(e.recording().is_some_and(|t| !t.stopping()));
        let results = receivers.map(|r| r.join().unwrap());
        for tags in &results {
            let tail = |video| {
                tags.iter()
                    .rev()
                    .find(|t| t.video == video && t.data[1] == 1)
                    .unwrap()
                    .ms
            };
            assert!(tail(true) >= 730);
            assert!(tail(true).abs_diff(tail(false)) <= 23);
            assert!(tags.windows(2).all(|w| w[0].ms <= w[1].ms));
        }
        assert_eq!(
            results[0].last().unwrap().data,
            results[1].last().unwrap().data
        );
        wait(&mut e, |e| !e.streaming());
        assert_eq!(e.program.scene, Scene::Ending);
        let clip = e.program.active_clip().unwrap();
        assert_eq!(clip.remaining(), Some(0));
        let last = clip.picture().unwrap();
        thread::sleep(Duration::from_millis(320));
        e.sync();
        assert!(Arc::ptr_eq(
            &last,
            &e.program.active_clip().unwrap().picture().unwrap()
        ));
        e.stop_recording();
        wait(&mut e, |e| !e.active());
        assert!(e.notice.is_none(), "{:?}", e.notice);
        let sound = rehearsal::samples(e.last.as_ref().unwrap());
        let peak = |span: &[[i16; 2]]| {
            span.as_flattened()
                .iter()
                .map(|v| v.unsigned_abs())
                .max()
                .unwrap()
        };
        assert!((1200..6000).contains(&peak(&sound)));
        assert!(
            peak(&sound[sound.len() - 9600..]) < 20,
            "No loop or hot device audio on the held frame"
        );
    }

    #[test]
    fn ending_missing_clip_uses_a_timed_silent_fallback_and_saves_the_local_take() {
        let dir = tempfile::tempdir().unwrap();
        let mut e = Engine::new(dir.path().to_owned());
        e.quality = Quality::new(320, 180, 30, 850);
        let cards = Arc::make_mut(&mut e.program.cards);
        cards.ending_seconds = 1;
        cards.ending.file = Some(dir.path().join("unavailable.mp4"));
        e.switch(Scene::Starting);
        e.start_recording();
        let receiver = e.local_stream(Platform::Twitch);
        wait(&mut e, |e| {
            e.stream(Platform::Twitch)
                .is_some_and(|t| t.started.is_some())
        });
        e.play_outro(true);
        assert!(e.ending().unwrap().stop_recording);
        wait(&mut e, |e| !e.active());
        assert!(
            e.notice
                .as_deref()
                .unwrap_or("")
                .contains("silent built-in")
        );
        let file = e.last.as_ref().unwrap();
        assert!(Info::probe(file).unwrap().duration >= 960.);
        assert!(
            rehearsal::samples(file)
                .as_flattened()
                .iter()
                .all(|v| v.unsigned_abs() < 16)
        );
        assert!(receiver.join().unwrap().last().unwrap().ms >= 930);
    }

    #[test]
    fn ending_cancel_missing_source_returns_to_silent_break_then_end_now() {
        let dir = tempfile::tempdir().unwrap();
        let mut e = Engine::new(dir.path().to_owned());
        e.quality = Quality::new(320, 180, 30, 850);
        e.program.screen.set(Pixels {
            width: 320,
            height: 180,
            bgra: vec![255; 320 * 180 * 4],
        });
        let viewer = e.local_stream(Platform::YouTube);
        wait(&mut e, |e| {
            e.stream(Platform::YouTube)
                .is_some_and(|t| t.started.is_some())
        });
        e.play_outro(false);
        e.program.screen = Default::default();
        e.cancel_ending();
        assert_eq!(e.program.scene, Scene::Break);
        assert!(e.program.active_clip().is_none() && e.ending().is_none());
        assert!(e.streaming());
        e.play_outro(false);
        e.end_now(false);
        assert!(e.ending().is_none());
        wait(&mut e, |e| !e.active());
        assert!(!viewer.join().unwrap().is_empty());
        assert!(e.last.is_none());
    }

    #[test]
    fn ending_record_after_preview_restarts_the_video_with_sound() {
        let dir = tempfile::tempdir().unwrap();
        let mut e = Engine::new(dir.path().to_owned());
        e.quality = Quality::new(320, 180, 30, 900);
        let path = dir.path().join("cue.mp4");
        rehearsal::sample_clip(&path);
        Arc::make_mut(&mut e.program.cards).ending.file = Some(path);
        e.switch(Scene::Ending);
        wait(&mut e, |e| {
            e.program.active_clip().and_then(Clip::remaining) == Some(0)
        });
        e.start_recording();
        assert!(e.recording().is_some());
        wait(&mut e, |e| {
            e.program.active_clip().and_then(Clip::remaining) == Some(0)
        });
        assert!(e.ending().is_none());
        e.stop_recording();
        wait(&mut e, |e| !e.active());
        let movie = e.last.as_ref().unwrap();
        assert!(Info::probe(movie).unwrap().duration >= 750.);
        let sound = rehearsal::samples(movie);
        assert!(sound.as_flattened().iter().any(|v| v.unsigned_abs() > 1200));
    }

    #[test]
    fn ending_image_stays_up_for_the_saved_time_and_finishes_without_ui() {
        let dir = tempfile::tempdir().unwrap();
        let mut e = Engine::new(dir.path().to_owned());
        e.quality = Quality::new(320, 180, 30, 850);
        let path = dir.path().join("thanks.png");
        image::RgbaImage::from_pixel(160, 90, image::Rgba([20, 220, 50, 255]))
            .save(&path)
            .unwrap();
        let cards = Arc::make_mut(&mut e.program.cards);
        cards.ending_seconds = 1;
        cards.ending.file = Some(path);
        e.switch(Scene::Starting);
        e.start_recording();
        let viewer = e.local_stream(Platform::YouTube);
        wait(&mut e, |e| {
            e.stream(Platform::YouTube)
                .is_some_and(|t| t.started.is_some())
        });
        e.play_outro(true);
        let start = Instant::now();
        while !viewer.is_finished() {
            assert!(start.elapsed() < Duration::from_secs(10));
            thread::sleep(Duration::from_millis(10));
        }
        let tags = viewer.join().unwrap();
        assert!(tags.last().unwrap().ms >= 930);
        wait(&mut e, |e| !e.active());
        assert!(e.notice.is_none(), "{:?}", e.notice);
        let file = e.last.as_ref().unwrap();
        let info = Info::probe(file).unwrap();
        let mut decoder = crate::edit::media::Decoder::new(file, [320, 180], &info);
        let frame = decoder.frame(info.duration - 120.).unwrap();
        assert!(frame[1] > 180 && frame[0] < 50);
    }

    #[test]
    fn ending_one_frame_video_survives_the_fade_and_does_not_restart() {
        let dir = tempfile::tempdir().unwrap();
        let mut e = Engine::new(dir.path().to_owned());
        e.quality = Quality::new(320, 180, 30, 850);
        let path = dir.path().join("single.mp4");
        rehearsal::render_clip(
            &path,
            e.quality,
            1,
            |_| [0, 0, 255, 255].repeat(320 * 180),
            &[],
        );
        Arc::make_mut(&mut e.program.cards).ending.file = Some(path);
        e.switch(Scene::Starting);
        e.start_recording();
        let receiver = e.local_stream(Platform::Twitch);
        wait(&mut e, |e| {
            e.stream(Platform::Twitch)
                .is_some_and(|t| t.started.is_some())
        });
        e.play_outro(true);
        wait(&mut e, |e| !e.active());
        assert!(e.notice.is_none(), "{:?}", e.notice);
        assert!(!receiver.join().unwrap().is_empty());
        let path = e.last.as_ref().unwrap();
        let info = Info::probe(path).unwrap();
        let mut decoder = crate::edit::media::Decoder::new(path, [320, 180], &info);
        let last = decoder.frame(info.duration - 5.).unwrap();
        assert!(
            last[0] > 200 && last[1] < 40,
            "Missing final image: {:?}",
            &last[..4]
        );
    }
}
