//! Camera discovery never activates a source. A device can be opened only
//! by its selected system identity, with a bounded frame queue and watchdog.
mod device;
mod legacy;
use super::{Feed, Pixels};
use crate::foundation::Runtime;
use fast_image_resize::{
    FilterType, PixelType, ResizeAlg, ResizeOptions, Resizer,
    images::{Image, ImageRef},
};
use std::{
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

#[derive(Clone, Debug)]
pub struct CameraDevice {
    pub name: String,
    id: String,
    native: bool,
    legacy: Option<String>,
}

// Friendly names, numbering and available backends can change on rescan.
// Windows device paths identify the input, even for two identical webcams.
impl PartialEq for CameraDevice {
    fn eq(&self, other: &Self) -> bool {
        self.id.eq_ignore_ascii_case(&other.id)
    }
}
impl Eq for CameraDevice {}

impl CameraDevice {
    pub fn enumerate() -> Vec<Self> {
        let Ok(_runtime) = Runtime::start() else {
            return vec![];
        };
        let mut devices = device::list().unwrap_or_default();
        // Legacy and virtual sources can be DirectShow-only. Merge only by
        // symbolic link. Two USB cameras can have identical friendly names.
        if let Ok(older) = legacy::list() {
            for camera in older {
                if let Some(original) = devices
                    .iter_mut()
                    .find(|d| d.id.eq_ignore_ascii_case(&camera.id))
                {
                    original.legacy = camera.legacy;
                } else {
                    devices.push(camera);
                }
            }
        }
        Self::label_duplicates(&mut devices);
        devices
    }

    fn label_duplicates(devices: &mut [Self]) {
        devices.sort_by_cached_key(|d| (d.name.to_ascii_lowercase(), d.id.to_ascii_lowercase()));
        for group in devices.chunk_by_mut(|a, b| a.name.eq_ignore_ascii_case(&b.name)) {
            if group.len() > 1 {
                for (index, cam) in group.iter_mut().enumerate() {
                    cam.name = format!("{} · {}", index + 1, cam.name);
                }
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn test_device(id: &str) -> Self {
        Self::from_id("Studio Cam".into(), id.into(), None).unwrap()
    }

    fn from_id(name: String, id: String, legacy: Option<String>) -> Option<Self> {
        if name.trim().is_empty()
            || id.is_empty()
            || Self::excluded(&name, &id)
            || legacy.as_deref().is_some_and(|s| Self::excluded(&name, s))
        {
            return None;
        }
        Some(Self {
            name,
            id,
            native: legacy.is_none(),
            legacy,
        })
    }

    // Match the registered software filter even when its friendly name is
    // localized. Older versions also expose numbered OBS-Camera inputs.
    fn excluded(name: &str, id: &str) -> bool {
        const FILTER: &str = "{A3FCE0F5-3493-419F-958A-ABA1250EC20B}";
        if id.to_ascii_uppercase().contains(FILTER) {
            return true;
        }
        let label = name
            .split('(')
            .next()
            .unwrap_or_default()
            .chars()
            .filter(|c| !c.is_whitespace() && !matches!(c, '-' | '_'))
            .collect::<String>()
            .to_ascii_lowercase();
        let label = label.strip_prefix("default").unwrap_or(&label);
        matches!(
            label.trim_end_matches(|c: char| c.is_ascii_digit() || c == '#'),
            "obsvirtualcamera"
                | "obsvirtualcam"
                | "obscamera"
                | "obscam"
                | "obsstudiovirtualcamera"
        )
    }

    pub fn start(&self, feed: Feed) -> Result<Camera, &'static str> {
        let camera = self.clone();
        Camera::run(feed, move |sink| {
            let Ok(_runtime) = Runtime::start() else {
                return;
            };
            if camera.native {
                let _ = device::capture(&camera.id, sink);
                // Never silently change devices after a loss of signal.
                if sink.received || sink.stopped() {
                    return;
                }
            }
            if let Some(id) = camera.legacy {
                let _ = legacy::capture(&id, sink);
            }
        })
    }
}

pub struct Camera {
    feed: Feed,
    last: Arc<Mutex<Option<Instant>>>,
    worker: thread::JoinHandle<()>,
}
const TIMEOUT: Duration = Duration::from_secs(8);
const WIDTH: u32 = 1280;
const HEIGHT: u32 = 720;

/// Normalize to the same 16:9 BGRA canvas for recording, avatars and preview.
struct Sink {
    feed: Feed,
    last: Arc<Mutex<Option<Instant>>>,
    resize: Resizer,
    scaled: Vec<u8>,
    spare: Vec<u8>,
    received: bool,
}
impl Sink {
    fn new(feed: Feed) -> Self {
        Self {
            feed,
            last: Arc::new(Mutex::new(Some(Instant::now()))),
            resize: Resizer::new(),
            scaled: vec![],
            spare: vec![],
            received: false,
        }
    }
    fn stopped(&self) -> bool {
        self.last
            .lock()
            .unwrap()
            .is_none_or(|at| at.elapsed() >= TIMEOUT)
    }
    fn show(&mut self, [w, h]: [u32; 2], src: &[u8], rgba: bool) -> Result<(), String> {
        if self.stopped() {
            return Ok(());
        }
        if crate::foundation::pixels::pixel_bytes([w, h])? != src.len() {
            return Err("Incomplete camera frame.".into());
        }
        let (sw, sh) = crate::scene::fit(w, h, WIDTH, HEIGHT);
        let scaled = if (sw, sh) == (w, h) {
            src
        } else {
            self.scaled.resize((sw * sh * 4) as usize, 0);
            let source = ImageRef::new(w, h, src, PixelType::U8x4).map_err(|e| e.to_string())?;
            let mut dest = Image::from_slice_u8(sw, sh, &mut self.scaled, PixelType::U8x4)
                .map_err(|e| e.to_string())?;
            let options = ResizeOptions::new()
                .resize_alg(ResizeAlg::Interpolation(FilterType::Bilinear))
                .use_alpha(false);
            self.resize
                .resize(&source, &mut dest, &options)
                .map_err(|e| e.to_string())?;
            &self.scaled[..]
        };
        let mut bgra = std::mem::take(&mut self.spare);
        bgra.resize((WIDTH * HEIGHT * 4) as usize, 0);
        if (sw, sh) != (WIDTH, HEIGHT) {
            // The previous frame may have used a different aspect ratio.
            bgra.fill(0);
        }
        let start = (((HEIGHT - sh) / 2) * WIDTH + (WIDTH - sw) / 2) as usize * 4;
        for (src, dst) in scaled
            .chunks_exact(sw as usize * 4)
            .zip(bgra[start..].chunks_mut(WIDTH as usize * 4))
        {
            for (d, &[a, b, c, _]) in dst.as_chunks_mut::<4>().0.iter_mut().zip(src.as_chunks().0) {
                *d = if rgba { [c, b, a, 255] } else { [a, b, c, 255] };
            }
        }
        let mut last = self.last.lock().unwrap();
        if last.is_some() {
            let now = Instant::now();
            self.spare = self.feed.exchange(
                Pixels {
                    width: WIDTH,
                    height: HEIGHT,
                    bgra,
                },
                Some(now + TIMEOUT),
            );
            *last = Some(now);
            self.received = true;
        }
        Ok(())
    }
}
impl Camera {
    fn run(
        feed: Feed,
        read: impl FnOnce(&mut Sink) + Send + 'static,
    ) -> Result<Self, &'static str> {
        let mut sink = Sink::new(feed.clone());
        let last = sink.last.clone();
        let worker = thread::Builder::new()
            .name("camera".into())
            .spawn(move || {
                read(&mut sink);
                sink.feed.clear();
            })
            .map_err(|_| "Camera capture could not start.")?;
        Ok(Self { feed, last, worker })
    }
    pub fn feed(&self) -> Feed {
        self.feed.clone()
    }
    pub fn ended(&self) -> bool {
        self.worker.is_finished()
            || self
                .last
                .lock()
                .unwrap()
                .is_none_or(|t| t.elapsed() >= TIMEOUT)
    }
}
impl Drop for Camera {
    fn drop(&mut self) {
        *self.last.lock().unwrap() = None;
        self.feed.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn duplicate_names_are_distinct_and_the_excluded_device_stays_hidden() {
        let from = |name: &str, id: &str| CameraDevice::from_id(name.into(), id.into(), None);
        let first = CameraDevice::test_device("device1");
        let second = CameraDevice::test_device("device2");
        assert_ne!(first, second);
        let mut list = [second.clone(), first.clone()];
        CameraDevice::label_duplicates(&mut list);
        assert_eq!(list[0].name, "1 · Studio Cam");
        assert_eq!(list[1].name, "2 · Studio Cam");
        assert_eq!(list, [first, second]);
        assert_eq!(list[0], CameraDevice::test_device("DEVICE1"));
        for name in [
            "OBS Virtual Camera",
            "OBS-Camera2",
            "Default - obs virtual cam (test)",
            "OBS Studio Virtual Camera",
        ] {
            assert!(from(name, "any").is_none())
        }
        assert!(
            from(
                "Renamed",
                r"@device_sw_\{a3fce0f5-3493-419f-958a-aba1250ec20b}\global"
            )
            .is_none()
        );
        for name in ["Obsidian Camera", "Phone Virtual Camera", "USB Webcam"] {
            assert!(from(name, "camera").is_some())
        }
    }
    #[test]
    #[ignore = "enumerates installed video devices without activating a camera"]
    fn lists_installed_camera_inputs_without_recording() {
        let _runtime = Runtime::start().unwrap();
        let mf = device::list().unwrap();
        let ds = legacy::list().unwrap();
        let devices = CameraDevice::enumerate();
        eprintln!(
            "Camera inputs, {} modern, {} legacy, {} distinct",
            mf.len(),
            ds.len(),
            devices.len()
        );
        for d in &devices {
            assert!(
                !d.name.is_empty() && !d.id.is_empty() && !CameraDevice::excluded(&d.name, &d.id)
            )
        }
        for d in mf.iter().chain(&ds) {
            assert!(devices.iter().any(|r| r.id.eq_ignore_ascii_case(&d.id)));
        }
    }
    #[test]
    fn reused_camera_storage_never_leaves_pixels_in_the_new_letterbox() {
        let mut sink = Sink::new(Feed::default());
        let full = [193, 27, 71, 0].repeat((WIDTH * HEIGHT) as usize);
        for _ in 0..2 {
            sink.show([WIDTH, HEIGHT], &full, false).unwrap();
        }
        assert!(sink.scaled.is_empty());
        assert_eq!(sink.spare.len(), full.len());
        let held = sink.feed.get().unwrap();
        sink.show([320, 240], &[0, 70, 220, 255].repeat(320 * 240), true)
            .unwrap();
        let next = sink.feed.get().unwrap();
        assert_eq!(&held.bgra[..4], [193, 27, 71, 255]);
        assert_eq!(&next.bgra[..4], [0; 4]);
        assert_eq!(&next.bgra[640 * 4..641 * 4], [220, 70, 0, 255]);
        assert_eq!(&next.bgra[next.bgra.len() - 4..], [0; 4]);
        assert!(sink.spare.is_empty(), "a reader owns the previous buffer");
    }

    #[test]
    fn switching_between_illustrated_and_raw_keeps_one_camera_and_separate_feeds() {
        use eframe::egui::{Color32, ColorImage, Context};
        let mut studio = crate::app::Studio::new(
            &Context::default(),
            Default::default(),
            false,
            ColorImage::new([1, 1], vec![Color32::WHITE]),
        );
        let raw = Feed::default();
        let camera = Camera::run(raw.clone(), |sink| {
            while !sink.stopped() {
                thread::sleep(Duration::from_millis(2));
            }
        })
        .unwrap();
        raw.set(crate::capture::Pixels {
            width: 1280,
            height: 720,
            bgra: [0, 0, 255, 255].repeat(1280 * 720),
        });
        let original = raw.get().unwrap();
        let device = CameraDevice::test_device("studio-test");
        studio.camera = Some((device.clone(), camera));
        for _ in 0..2 {
            studio.change_camera(Some(device.clone()), true).unwrap();
            let current = studio.camera.as_ref().unwrap().1.feed().get().unwrap();
            assert!(Arc::ptr_eq(&original, &current));
            let start = Instant::now();
            let avatar = loop {
                if let Some(pixels) = studio.engine.program.camera.get() {
                    break pixels;
                }
                assert!(start.elapsed() < TIMEOUT, "avatar produced no image");
                thread::sleep(Duration::from_millis(10));
            };
            assert!(!Arc::ptr_eq(&avatar, &original));
            assert_eq!((avatar.width, avatar.height), (512, 512));
        }
        studio.change_camera(Some(device), false).unwrap();
        assert!(Arc::ptr_eq(
            &original,
            &studio.engine.program.camera.get().unwrap()
        ));
        studio.change_camera(None, false).unwrap();
        assert!(raw.get().is_none());
        assert!(studio.engine.program.camera.get().is_none());
    }

    #[test]
    fn synthetic_camera_frames_are_letterboxed_and_cleared_on_stop() {
        let feed = Feed::default();
        let camera = Camera::run(feed.clone(), |s| {
            s.show([320, 240], &[255, 0, 0, 255].repeat(320 * 240), true)
                .unwrap();
            while !s.stopped() {
                thread::sleep(Duration::from_millis(2))
            }
        })
        .unwrap();
        let start = Instant::now();
        let frame = loop {
            if let Some(f) = feed.get() {
                break f;
            }
            assert!(!camera.ended() && start.elapsed() < TIMEOUT);
            thread::sleep(Duration::from_millis(10));
        };
        assert_eq!((frame.width, frame.height), (1280, 720));
        let center = (1280 * 360 + 640) * 4;
        assert!(frame.bgra[2] < 12 && frame.bgra[center + 2] > 240);
        drop(camera);
        assert!(feed.get().is_none());
    }
}
