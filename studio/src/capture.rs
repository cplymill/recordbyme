mod camera;
mod outline;
pub use camera::{Camera, CameraDevice};
pub use outline::Outline;
use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use windows_capture::{
    capture::{CaptureControl, Context, GraphicsCaptureApiHandler},
    frame::Frame,
    graphics_capture_api::{GraphicsCaptureApi, InternalCaptureControl},
    monitor::Monitor,
    settings::{
        ColorFormat, CursorCaptureSettings, DirtyRegionSettings, DrawBorderSettings,
        GraphicsCaptureItemType, MinimumUpdateIntervalSettings, SecondaryWindowSettings, Settings,
    },
    window::Window,
};

pub struct Pixels {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

impl Pixels {
    pub fn image(&self) -> eframe::egui::ColorImage {
        let rgb = self
            .bgra
            .as_chunks::<4>()
            .0
            .iter()
            .map(|c| eframe::egui::Color32::from_rgb(c[2], c[1], c[0]))
            .collect();
        eframe::egui::ColorImage::new([self.width as usize, self.height as usize], rgb)
    }
}

struct FeedFrame {
    pixels: Arc<Pixels>,
    arrived: Instant,
    // The capture worker cannot retract the last picture while a detector
    // stalls. Check the deadline at the point of use as well.
    expires: Option<Instant>,
    fallback: Option<Arc<Pixels>>,
}
#[derive(Default, Clone)]
pub struct Feed(Arc<Mutex<Option<FeedFrame>>>);
impl Feed {
    pub fn get(&self) -> Option<Arc<Pixels>> {
        self.timed().map(|(pixels, _)| pixels)
    }
    pub(crate) fn timed(&self) -> Option<(Arc<Pixels>, Instant)> {
        let mut lock = self.0.lock().unwrap();
        let frame = lock.as_mut()?;
        if frame.expires.is_some_and(|until| Instant::now() >= until) {
            let Some(safe) = frame.fallback.take() else {
                *lock = None;
                return None;
            };
            frame.pixels = safe;
            frame.expires = None;
        }
        Some((frame.pixels.clone(), frame.arrived))
    }
    fn publish(
        &self,
        pixels: Arc<Pixels>,
        expires: Option<Instant>,
        fallback: Option<Arc<Pixels>>,
    ) -> Option<Arc<Pixels>> {
        let old = self.0.lock().unwrap().replace(FeedFrame {
            pixels,
            arrived: Instant::now(),
            expires,
            fallback,
        });
        old.map(|frame| frame.pixels)
    }
    pub fn set(&self, image: Pixels) {
        self.show(Arc::new(image));
    }
    pub fn show(&self, pixels: Arc<Pixels>) {
        self.publish(pixels, None, None);
    }
    pub(crate) fn show_until(&self, pixels: Pixels, deadline: Instant, fallback: Arc<Pixels>) {
        self.publish(Arc::new(pixels), Some(deadline), Some(fallback));
    }
    // Return only the storage of a frame that no reader can still see.
    // A fresh Arc per publication keeps frame identity independent of reuse.
    fn exchange(&self, pixels: Pixels, expires: Option<Instant>) -> Vec<u8> {
        self.publish(Arc::new(pixels), expires, None)
            .and_then(Arc::into_inner)
            .map(|old| old.bgra)
            .unwrap_or_default()
    }
    fn clear(&self) {
        self.0.lock().unwrap().take();
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Display(Monitor),
    Window(Window, u32),
}

// Studio and Quick Record can be separate processes, so the PID filter
// alone cannot keep the other window's private reader out of the picker.
fn capturable_title(title: &str) -> bool {
    let title = title.trim();
    !title.is_empty() && title != crate::prompter::WINDOW_TITLE
}

impl Source {
    pub fn enumerate() -> Vec<(Self, String)> {
        let mut result = Vec::new();
        for (i, monitor) in Monitor::enumerate()
            .unwrap_or_default()
            .into_iter()
            .enumerate()
        {
            result.push((
                Self::Display(monitor),
                format!(
                    "Display {}  ·  {} × {}",
                    monitor.index().unwrap_or(i + 1),
                    monitor.width().unwrap_or(0),
                    monitor.height().unwrap_or(0)
                ),
            ));
        }
        for window in Window::enumerate().unwrap_or_default() {
            let Ok(pid) = window.process_id() else {
                continue;
            };
            let Ok(title) = window.title() else {
                continue;
            };
            if pid != std::process::id()
                && capturable_title(&title)
                && window.width().is_ok_and(|w| w > 0)
                && window.height().is_ok_and(|h| h > 0)
            {
                result.push((Self::Window(window, pid), title));
            }
        }
        result
    }

    pub fn start(self, feed: Feed) -> Result<Screen, &'static str> {
        self.capture(feed, CursorCaptureSettings::Default)
    }

    pub fn editable(self, feed: Feed) -> Result<(Screen, bool), &'static str> {
        if GraphicsCaptureApi::is_cursor_settings_supported().unwrap_or(false) {
            return self
                .capture(feed, CursorCaptureSettings::WithoutCursor)
                .map(|screen| (screen, true));
        }
        self.start(feed).map(|screen| (screen, false))
    }

    fn capture(self, feed: Feed, cursor: CursorCaptureSettings) -> Result<Screen, &'static str> {
        match self {
            Self::Display(m) => Screen::start(m, feed, cursor),
            Self::Window(w, pid)
                if w.is_valid()
                    && w.process_id().ok() == Some(pid)
                    && w.title().is_ok_and(|t| capturable_title(&t)) =>
            {
                Screen::start(w, feed, cursor)
            }
            Self::Window(..) => Err("That window is unavailable. Select another source."),
        }
    }
}

pub struct Screen(Option<CaptureControl<Frames, ()>>);

impl Screen {
    #[cfg(feature = "screenshots")]
    pub fn sample() -> Self {
        Self(None)
    }
    fn start<T: TryInto<GraphicsCaptureItemType> + Send + 'static>(
        item: T,
        feed: Feed,
        cursor: CursorCaptureSettings,
    ) -> Result<Self, &'static str> {
        // Throttle at the source when available. Dropping callbacks by time
        // here can lose the final repaint of a window that goes still.
        let interval =
            if GraphicsCaptureApi::is_minimum_update_interval_supported().unwrap_or(false) {
                MinimumUpdateIntervalSettings::Custom(Duration::from_millis(15))
            } else {
                MinimumUpdateIntervalSettings::Default
            };
        let settings = Settings::new(
            item,
            cursor,
            DrawBorderSettings::Default,
            SecondaryWindowSettings::Default,
            interval,
            DirtyRegionSettings::Default,
            ColorFormat::Bgra8,
            feed,
        );
        let control = Frames::start_free_threaded(settings).map_err(
            |_| "Windows could not start capture. Check the source or choose a different window.",
        )?;
        Ok(Self(Some(control)))
    }
    pub fn ended(&self) -> bool {
        self.0
            .as_ref()
            .map_or(!cfg!(feature = "screenshots"), |control| {
                control.is_finished()
            })
    }
}
impl Drop for Screen {
    fn drop(&mut self) {
        if let Some(control) = self.0.take() {
            let _ = control.stop();
        }
    }
}

struct Frames {
    feed: Feed,
    spare: Vec<u8>,
}
impl GraphicsCaptureApiHandler for Frames {
    type Flags = Feed;
    type Error = ();
    fn new(ctx: Context<Feed>) -> Result<Self, ()> {
        Ok(Self {
            feed: ctx.flags,
            spare: Vec::new(),
        })
    }
    fn on_frame_arrived(&mut self, frame: &mut Frame, _: InternalCaptureControl) -> Result<(), ()> {
        let width = frame.width();
        let height = frame.height();
        if width == 0 || height == 0 {
            self.feed.clear();
            return Ok(());
        }
        let length = crate::foundation::pixels::pixel_bytes([width, height])
            .map_err(|_| self.feed.clear())?;
        let buffer = frame.buffer().map_err(|_| {
            self.feed.clear();
        })?;
        let mut pixels = std::mem::take(&mut self.spare);
        if buffer.has_padding() {
            // The capture library grows the padded destination as needed but
            // does not shrink it if the user resizes the captured window.
            pixels.truncate(length);
            let _ = buffer.as_nopadding_buffer(&mut pixels);
        } else {
            pixels.clear();
            pixels.extend_from_slice(buffer.as_nopadding_buffer(&mut Vec::new()));
        }
        if pixels.len() != length {
            self.feed.clear();
            return Err(());
        }
        self.spare = self.feed.exchange(
            Pixels {
                width,
                height,
                bgra: pixels,
            },
            None,
        );
        Ok(())
    }
    fn on_closed(&mut self) -> Result<(), ()> {
        self.feed.clear();
        Ok(())
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::thread;
    #[test]
    fn capture_buffers_are_recycled_only_after_the_last_reader_and_expire_without_ui_polling() {
        let feed = Feed::default();
        let frame = |b| Pixels {
            width: 1,
            height: 1,
            bgra: vec![b, 1, 2, 255],
        };
        feed.exchange(frame(73), None);
        let reader = feed.get().unwrap();
        assert!(feed.exchange(frame(84), None).is_empty());
        assert_eq!(reader.bgra[0], 73);
        let released = feed.exchange(frame(99), Some(Instant::now()));
        assert_eq!(released, [84, 1, 2, 255]);
        assert!(feed.get().is_none());
        assert!(feed.get().is_none());
        feed.set(frame(17));
        assert_eq!(feed.get().unwrap().bgra[0], 17);
    }
    #[test]
    fn reserved_prompter_title_is_not_a_capture_source() {
        assert!(!capturable_title(crate::prompter::WINDOW_TITLE));
        assert!(!capturable_title(&format!(
            " {} ",
            crate::prompter::WINDOW_TITLE
        )));
        assert!(!capturable_title("  "));
        assert!(capturable_title("RES Producer"));
        assert!(capturable_title("My Teleprompter Notes"));
    }

    #[test]
    #[ignore = "requires an interactive Windows desktop, only captures the test's blank window"]
    fn captures_its_own_window_and_stops_on_close() {
        with_test_window(false, |_| {});
    }

    pub(crate) fn with_test_window<T>(editable: bool, check: impl FnOnce(Feed) -> T) -> T {
        use std::time::Instant;
        use windows::{
            Win32::{Graphics::Gdi::UpdateWindow, UI::WindowsAndMessaging::*},
            core::w,
        };
        // SAFETY: the test creates and owns the static control and pumps its
        // own window messages on this thread. No other HWND is passed to WGC.
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_NOACTIVATE,
                w!("STATIC"),
                w!("Studio capture check"),
                WS_POPUP | WS_VISIBLE | WINDOW_STYLE(6), // SS_WHITERECT
                40,
                40,
                319,
                179,
                None,
                None,
                None,
                None,
            )
            .unwrap()
        };
        let source = Window::from_raw_hwnd(hwnd.0);
        assert_eq!(source.process_id().unwrap(), std::process::id());
        // SAFETY: synchronously paint the test surface before starting capture.
        unsafe {
            let _ = UpdateWindow(hwnd);
        }
        let feed = Feed::default();
        let source = Source::Window(source, std::process::id());
        let capture = if editable {
            source.editable(feed.clone()).unwrap().0
        } else {
            source.start(feed.clone()).unwrap()
        };
        let start = Instant::now();
        let bright = |frame: &Pixels| {
            frame
                .bgra
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|p| p[0] > 210 && p[1] > 210 && p[2] > 210)
                .count()
        };
        while start.elapsed() < Duration::from_secs(5) {
            // SAFETY: hwnd lives until DestroyWindow below.
            unsafe {
                let mut msg = MSG::default();
                while PeekMessageW(&mut msg, Some(hwnd), 0, 0, PM_REMOVE).as_bool() {
                    DispatchMessageW(&msg);
                }
            }
            if feed
                .get()
                .as_deref()
                .is_some_and(|frame| bright(frame) > frame.bgra.len() / 5)
            {
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
        let pixels = feed.get();
        let result = check(feed.clone());
        // SAFETY: no further calls use this HWND after it is destroyed.
        unsafe {
            DestroyWindow(hwnd).unwrap();
        }
        let frame = pixels.expect("Windows Graphics Capture should deliver a frame");
        assert_eq!(
            frame.bgra.len(),
            frame.width as usize * frame.height as usize * 4
        );
        let light = bright(&frame);
        println!(
            "Own window {}x{}, {} light pixels, first BGRA {:?}",
            frame.width,
            frame.height,
            light,
            &frame.bgra[..4]
        );
        assert!(
            light > frame.bgra.len() / 5,
            "Expected a white frame, found {light} light pixels."
        );
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(3) && feed.get().is_some() {
            thread::sleep(Duration::from_millis(10));
        }
        assert!(
            feed.get().is_none(),
            "the last frame must be invalidated after closing"
        );
        drop(capture);
        result
    }
}
