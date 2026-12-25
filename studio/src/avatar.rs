//! Only the animated transparent layer reaches the compositor. Live face is
//! opt-in and may add isolated camera samples to that layer.
use crate::{
    art::Design,
    audio::Channel,
    capture::{Feed, Pixels},
    live_face::{Features, Layout},
    tracking::{Detection, Pose, Tracker},
};
use std::{
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};
use tiny_skia::Pixmap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Starting,
    Following,
    LiveFace,
    Multiple,
    Searching,
    VoiceOnly,
    Unavailable,
}

impl Status {
    pub fn label(self) -> &'static str {
        match self {
            Self::Starting => "Starting camera",
            Self::Following => "Tracking face",
            Self::LiveFace => "Live face",
            Self::Multiple => "Multiple faces",
            Self::Searching => "Looking for face",
            Self::VoiceOnly => "Voice only",
            Self::Unavailable => "Tracking unavailable",
        }
    }
}

const LIVE_TIMEOUT: Duration = Duration::from_millis(160);

#[derive(Default)]
struct LiveInput {
    last: Option<(Detection, Instant)>,
    samples: Option<(Features, Instant)>,
}
impl LiveInput {
    // Wait for two consecutive, consistent face measurements. Any rejection
    // discards all three crops together. This is not identity recognition.
    fn observe(
        &mut self,
        frame: &Pixels,
        detected: Option<Detection>,
        captured: Instant,
    ) -> Status {
        self.samples = None;
        let previous = self.last.take();
        let Some(face) = detected else {
            return Status::Searching;
        };
        if face.multiple {
            return Status::Multiple;
        }
        let deadline = captured + LIVE_TIMEOUT;
        if Instant::now() >= deadline {
            return Status::Searching;
        }
        let Some(pixels) = Features::extract(frame, face) else {
            return Status::Searching;
        };
        self.last = Some((face, captured));
        if previous.is_some_and(|(p, at)| {
            captured > at && captured - at < LIVE_TIMEOUT && p.same_person_area(&face)
        }) {
            self.samples = Some((pixels, deadline));
            Status::LiveFace
        } else {
            Status::Searching
        }
    }
}

struct Control {
    status: Status,
    mic: Channel,
}

pub struct Avatar {
    pub name: String,
    pub live: bool,
    control: Arc<Mutex<Control>>,
}

impl Avatar {
    pub fn start(
        design: Design,
        camera: Option<Feed>,
        output: Feed,
        layout: Option<Layout>,
    ) -> Self {
        let name = design.name().to_owned();
        let control = Arc::new(Mutex::new(Control {
            status: if camera.is_some() {
                Status::Starting
            } else {
                Status::VoiceOnly
            },
            mic: Channel::default(),
        }));
        let owner = Arc::downgrade(&control);
        thread::spawn(move || {
            let start = Instant::now();
            let mut last_frame = None;
            let mut next_check = start;
            let mut current = Pose::default();
            let mut target = Pose::default();
            let mut voice = 0_f32;
            let mut input = LiveInput::default();
            let fallback =
                layout.map(|_| Arc::new(into_pixels(design.render(Pose::default(), 0., 0.))));
            let mut tracker = camera.as_ref().and_then(|_| Tracker::new().ok());
            while let Some(state) = owner.upgrade() {
                let now = Instant::now();
                if let Some(raw) = &camera {
                    let fresh = raw.timed().filter(|(_, at)| {
                        at.elapsed()
                            < if layout.is_some() {
                                LIVE_TIMEOUT
                            } else {
                                Duration::from_secs(1)
                            }
                    });
                    if tracker.is_none() {
                        target = Pose::default();
                        input = LiveInput::default();
                        state.lock().unwrap().status = Status::Unavailable;
                    } else if let Some((frame, at)) = fresh {
                        if now >= next_check && last_frame != Some(at) {
                            next_check =
                                now + Duration::from_millis(if layout.is_some() { 25 } else { 60 });
                            last_frame = Some(at);
                            match tracker.as_mut().unwrap().detect(&frame) {
                                Ok(detection) => {
                                    let status = if layout.is_some() {
                                        input.observe(&frame, detection, at)
                                    } else if detection.is_some() {
                                        Status::Following
                                    } else {
                                        Status::Searching
                                    };
                                    target =
                                        if matches!(status, Status::Following | Status::LiveFace) {
                                            detection.map_or_else(Pose::default, |face| face.pose)
                                        } else {
                                            Pose::default()
                                        };
                                    state.lock().unwrap().status = status;
                                }
                                Err(_) => {
                                    tracker = None;
                                    input = LiveInput::default();
                                    target = Pose::default();
                                    state.lock().unwrap().status = Status::Unavailable;
                                }
                            }
                        }
                    } else {
                        target = Pose::default();
                        input = LiveInput::default();
                        state.lock().unwrap().status = Status::Searching;
                    }
                }
                current.ease(target, 0.32);
                let mic = state.lock().unwrap().mic.clone();
                let peak = mic
                    .source
                    .as_ref()
                    .filter(|_| mic.audible())
                    .map_or(0., |feed| feed.level() * mic.gain);
                let level = ((peak - 0.015) * 5.).clamp(0., 1.);
                if design.smooth() {
                    voice += (level - voice) * if level > voice { 0.54 } else { 0.36 };
                    if voice < 0.005 {
                        voice = 0.;
                    }
                } else {
                    voice = level.max(voice * 0.74);
                }
                let t = start.elapsed().as_secs_f32();
                if let (Some((features, until)), Some(layout), Some(fallback)) =
                    (&input.samples, layout, &fallback)
                    && Instant::now() < *until
                {
                    let image = design.render_live(current, t, layout, features);
                    output.show_until(into_pixels(image), *until, fallback.clone());
                } else {
                    output.set(into_pixels(design.render(current, t, voice)));
                }
                drop(state);
                thread::sleep(Duration::from_millis(33).saturating_sub(now.elapsed()));
            }
        });
        Self {
            name,
            control,
            live: layout.is_some(),
        }
    }

    pub fn update_mic(&self, channel: &Channel) {
        self.control.lock().unwrap().mic = channel.clone();
    }

    pub fn status(&self) -> Status {
        self.control.lock().unwrap().status
    }
}

pub(crate) fn into_pixels(image: Pixmap) -> Pixels {
    let (width, height) = (image.width(), image.height());
    let mut bgra = image.take();
    for px in bgra.as_chunks_mut::<4>().0 {
        px.swap(0, 2);
    }
    Pixels {
        width,
        height,
        bgra,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_input_requires_fresh_consecutive_frames_and_reacquires_after_rejection() {
        let mut input = LiveInput::default();
        let frame = Pixels {
            width: 1280,
            height: 720,
            bgra: vec![25; 1280 * 720 * 4],
        };
        let face = Detection {
            pose: Pose::default(),
            points: [520., 280., 680., 280., 600., 368., 540., 440., 660., 440.],
            confidence: 0.91,
            multiple: false,
        };
        let mut shifted = face;
        for p in shifted.points.as_chunks_mut::<2>().0 {
            p[0] += 280.;
        }
        let stale = Instant::now() - LIVE_TIMEOUT;
        assert_eq!(input.observe(&frame, Some(face), stale), Status::Searching);
        let now = Instant::now();
        assert_eq!(input.observe(&frame, Some(face), now), Status::Searching);
        assert_eq!(input.observe(&frame, Some(face), now), Status::Searching);
        assert!(input.samples.is_none());
        assert_eq!(
            input.observe(&frame, Some(face), Instant::now()),
            Status::LiveFace
        );
        assert!(input.samples.is_some());
        assert_eq!(
            input.observe(&frame, Some(shifted), Instant::now()),
            Status::Searching
        );
        assert!(input.samples.is_none());
        assert_eq!(
            input.observe(&frame, Some(shifted), Instant::now()),
            Status::LiveFace
        );
        assert_eq!(
            input.observe(
                &frame,
                Some(Detection {
                    multiple: true,
                    ..shifted
                }),
                Instant::now()
            ),
            Status::Multiple
        );
        assert!(input.samples.is_none());
        assert_eq!(
            input.observe(&frame, Some(shifted), Instant::now()),
            Status::Searching
        );
        assert_eq!(
            input.observe(&frame, None, Instant::now()),
            Status::Searching
        );
        assert!(input.last.is_none() && input.samples.is_none());
        assert_eq!(
            input.observe(&frame, Some(face), Instant::now()),
            Status::Searching
        );
        assert_eq!(
            input.observe(&frame, Some(face), Instant::now()),
            Status::LiveFace
        );
        assert_eq!(input.observe(&frame, Some(face), stale), Status::Searching);
        assert!(input.last.is_none() && input.samples.is_none());
    }

    #[test]
    fn expired_pixels_are_replaced_on_read_even_if_tracking_stalls() {
        let output = Feed::default();
        let pixel = |color| Pixels {
            width: 1,
            height: 1,
            bgra: vec![color, 0, 0, 255],
        };
        let safe = Arc::new(pixel(95));
        output.show_until(
            pixel(66),
            Instant::now() + Duration::from_secs(60),
            safe.clone(),
        );
        assert_eq!(output.get().unwrap().bgra[0], 66);
        output.show_until(pixel(51), Instant::now(), safe.clone());
        for _ in 0..2 {
            assert!(Arc::ptr_eq(&output.get().unwrap(), &safe));
        }
        output.set(pixel(72));
        assert_eq!(output.get().unwrap().bgra[0], 72);
    }

    #[test]
    #[ignore = "set STUDIO_TEST_PORTRAIT to a consenting adult's local still, results stay in memory"]
    fn live_face_pipeline_reacts_to_an_input_and_a_stalled_camera() {
        let path = std::env::var_os("STUDIO_TEST_PORTRAIT").unwrap();
        let portrait = image::open(path)
            .unwrap()
            .resize(1280, 720, image::imageops::FilterType::Triangle)
            .to_rgba8();
        let mut canvas = image::RgbaImage::new(1280, 720);
        image::imageops::replace(
            &mut canvas,
            &portrait,
            i64::from((1280 - portrait.width()) / 2),
            i64::from((720 - portrait.height()) / 2),
        );
        let mut bgra = canvas.into_raw();
        for px in bgra.as_chunks_mut::<4>().0 {
            px.swap(0, 2);
        }
        let frame = Arc::new(Pixels {
            width: 1280,
            height: 720,
            bgra,
        });
        let face = Tracker::new()
            .unwrap()
            .detect(&frame)
            .unwrap()
            .expect("find one face");
        assert!(!face.multiple, "single input was flagged as several people");
        assert!(
            Features::extract(&frame, face).is_some(),
            "verify crop geometry"
        );
        let (source, layer) = (Feed::default(), Feed::default());
        let avatar = Avatar::start(
            Design::default(),
            Some(source.clone()),
            layer.clone(),
            Some(Layout::STANDARD),
        );
        let start = Instant::now();
        let mut good = 0;
        while start.elapsed() < Duration::from_secs(6) && good < 8 {
            source.show(frame.clone());
            thread::sleep(Duration::from_millis(34));
            if avatar.status() == Status::LiveFace
                && let Some(pic) = layer.get()
            {
                assert_eq!((pic.width, pic.height), (512, 512));
                assert_eq!(&pic.bgra[..4], &[0; 4]);
                good += 1;
            }
        }
        assert_eq!(good, 8, "tracker did not stay live");
        let start = Instant::now();
        while avatar.status() != Status::Searching && start.elapsed() < Duration::from_secs(3) {
            thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(avatar.status(), Status::Searching);
        assert_eq!(layer.get().unwrap().width, 512);
    }

    #[test]
    fn characters_respond_to_pose_and_voice_and_keep_transparent_edges() {
        let pose = Pose {
            x: 0.92,
            y: 0.3,
            yaw: -0.8,
            pitch: 0.6,
            roll: -0.22,
            zoom: 0.12,
        };
        let mut names = std::collections::HashSet::new();
        for item in &crate::art::LIBRARY {
            assert!(names.insert(item.name));
            let character = Design::Character(item);
            let rest = character.render(Pose::default(), 0., 0.);
            let blink = character.render(Pose::default(), 3.75, 0.);
            assert_ne!(
                rest.data()
                    .iter()
                    .zip(blink.data())
                    .filter(|(a, b)| a != b)
                    .count(),
                0,
                "blink: {}",
                item.name
            );
            let moved = character.render(pose, 0., 0.);
            let speaking = character.render(pose, 0., 0.85);
            assert_ne!(
                rest.data()
                    .iter()
                    .zip(moved.data())
                    .filter(|(a, b)| a != b)
                    .count(),
                0
            );
            assert!(
                moved
                    .data()
                    .iter()
                    .zip(speaking.data())
                    .filter(|(a, b)| a != b)
                    .count()
                    > 100
            );
            assert_eq!(&moved.data()[..4], &[0; 4]);
            let bgra = into_pixels(rest);
            assert_eq!(bgra.bgra[(256 * 512 + 256) * 4 + 3], 255, "{}", item.name);
        }
        assert_eq!(names.len(), 20);
    }

    #[test]
    fn avatar_sheet_to_camera_feed() {
        let art = crate::avatar_sheet::Picture::template(&crate::art::LIBRARY[0]);
        let design = Design::Picture(Arc::new(art));
        for voice in [0., 0.8] {
            let p = into_pixels(design.render(Pose::default(), 0., voice));
            assert_eq!(p.bgra[3], 0);
            assert_eq!(p.bgra[(256 * 512 + 256) * 4 + 3], 255);
        }
    }

    #[test]
    fn transparent_image_import_and_speaking_variant() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("test.png");
        let image = |px| {
            image::RgbaImage::from_pixel(12, 12, image::Rgba(px))
                .save(&path)
                .unwrap()
        };
        image([255, 100, 10, 128]);
        let mut art = crate::avatar_sheet::Picture::load(&path).unwrap();
        assert_eq!(&art.pose(0).unwrap().data()[..4], &[128, 50, 5, 128]);
        image([255, 100, 10, 64]);
        art.set_pose(1, Some(crate::avatar_sheet::read_pose(&path).unwrap()));
        let design = Design::Picture(Arc::new(art));
        let center = (256 * 512 + 256) * 4;
        let rest = into_pixels(design.render(Pose::default(), 0., 0.));
        assert_eq!(&rest.bgra[center..center + 4], &[5, 50, 128, 128]);
        let speaking = design.render(Pose::default(), 0., 0.6);
        assert_eq!(speaking.data()[center + 3], 64);
    }

    #[test]
    fn missing_face_never_substitutes_the_webcam_and_worker_stops_with_owner() {
        let private = Feed::default();
        private.set(Pixels {
            width: 1280,
            height: 720,
            bgra: [11, 111, 22, 255].repeat(1280 * 720),
        });
        let layer = Feed::default();
        let avatar = Avatar::start(
            Design::default(),
            Some(private.clone()),
            layer.clone(),
            None,
        );
        let weak = Arc::downgrade(&avatar.control);
        let start = Instant::now();
        while (layer.get().is_none() || avatar.status() == Status::Starting)
            && start.elapsed() < Duration::from_secs(5)
        {
            thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(avatar.status(), Status::Searching);
        let output = layer.get().unwrap();
        assert_eq!((output.width, output.height), (512, 512));
        assert_eq!(&output.bgra[..4], &[0; 4]);
        drop(avatar);
        let start = Instant::now();
        while weak.strong_count() > 0 && start.elapsed() < Duration::from_secs(3) {
            thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(weak.strong_count(), 0);
    }
}
