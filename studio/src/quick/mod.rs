mod controls;
mod hotkeys;
mod panels;
mod pointer;
mod record;
mod recover;
pub(crate) use record::Saved;
pub(crate) use recover::recover;
pub(crate) mod take;
#[cfg(test)]
mod tests;

use crate::{
    audio::{self, DeviceList},
    capture::{Camera, CameraDevice, Feed, Screen, Source},
    library,
    scene::Program,
    style,
};
use eframe::egui::{self, ColorImage, Context, TextureHandle, ViewportCommand};
use hotkeys::{Action, Hotkeys};
use record::{Recorder, Request};
use serde::{Deserialize, Serialize};
use std::{
    path::PathBuf,
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

pub const SIZE: [f32; 2] = [804., 78.];
const FIXTURE: bool = cfg!(any(test, feature = "screenshots"));

#[derive(Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Settings {
    delay: u32,
    fps: u32,
    height: u32,
    protected: bool,
    preview: bool,
    editable_pointer: bool,
    hardware: bool,
    edit_after: bool,
    cleanup: audio::Cleanup,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            delay: 3,
            fps: 30,
            height: 0,
            protected: true,
            preview: true,
            editable_pointer: true,
            hardware: true,
            edit_after: true,
            cleanup: audio::Cleanup {
                auto_gain_control: true,
                ..Default::default()
            },
        }
    }
}
impl Settings {
    fn load() -> Self {
        let mut s = library::load::<Option<Self>>("quick.json").unwrap_or_else(|| {
            let delay = library::legacy()
                .and_then(|dir| {
                    crate::edit::project::read_json(&dir.join("countdown-settings.json")).ok()
                })
                .and_then(|v| v["delay"].as_u64())
                .and_then(|n| u32::try_from(n).ok())
                .unwrap_or(3);
            Self {
                delay,
                ..Default::default()
            }
        });
        if !matches!(s.height, 0 | 720 | 1080 | 1440) {
            s.height = 0;
        }
        if !matches!(s.fps, 30 | 60) {
            s.fps = 30;
        }
        if !matches!(s.delay, 0 | 3 | 5 | 10) {
            s.delay = 3;
        }
        s
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Panel {
    Source,
    Sound,
    Microphone,
    Camera,
    Delay,
    Settings,
    Discard,
    Notice,
}
impl Panel {
    fn height(self) -> f32 {
        match self {
            Self::Source => 332.,
            Self::Settings => 444.,
            Self::Sound | Self::Camera => 255.,
            Self::Microphone => 325.,
            Self::Delay => 105.,
            Self::Discard => 133.,
            Self::Notice => 165.,
        }
    }
}
struct Live {
    screen: Screen,
    _streams: Vec<cpal::Stream>,
    program: Program,
    pointer: Option<Source>,
    opened: Instant,
    deadline: Option<Instant>,
}

pub struct Quick {
    prompter: crate::prompter::Prompter,
    updates: crate::updates::Updates,
    dir: PathBuf,
    settings: Settings,
    tray: crate::tray::Tray,
    outline: crate::capture::Outline,
    logo: TextureHandle,
    panel: Option<Panel>,
    height: f32,
    source: Option<(Source, String)>,
    sources: Vec<(Source, String)>,
    audio: [Option<cpal::Device>; 2],
    devices: DeviceList,
    cameras: Vec<CameraDevice>,
    scanning: Option<JoinHandle<Vec<CameraDevice>>>,
    camera: Option<CameraDevice>,
    preview: Option<(Camera, Feed)>,
    texture: Option<TextureHandle>,
    last_preview: Option<Instant>,
    live: Option<Live>,
    recorder: Option<Recorder>,
    hotkeys: Option<Hotkeys>,
    shortcuts_blocked: bool,
    notice: String,
    last: Option<PathBuf>,
    closing: bool,
    exit: bool,
    restart: bool,
}
impl Quick {
    pub fn new(ctx: &Context, dir: PathBuf, logo: ColorImage) -> Self {
        style::setup(ctx);
        let settings = Settings::load();
        ctx.send_viewport_cmd(ViewportCommand::ContentProtected(settings.protected));
        let mut app = Self {
            dir,
            prompter: Default::default(),
            settings,
            tray: crate::tray::Tray::default(),
            outline: crate::capture::Outline::default(),
            updates: crate::updates::Updates::new(false),
            logo: ctx.load_texture("Quick Record", logo, egui::TextureOptions::LINEAR),
            panel: None,
            height: SIZE[1],
            source: None,
            sources: vec![],
            audio: [None, None],
            devices: DeviceList::default(),
            cameras: vec![],
            scanning: None,
            camera: None,
            preview: None,
            texture: None,
            last_preview: None,
            live: None,
            recorder: None,
            hotkeys: None,
            shortcuts_blocked: false,
            notice: String::new(),
            last: None,
            closing: false,
            exit: false,
            restart: false,
        };
        if !FIXTURE {
            app.sources = Source::enumerate();
            app.source = app
                .sources
                .iter()
                .find(|(source, _)| matches!(source, Source::Display(_)))
                .cloned();
        }
        #[cfg(all(feature = "screenshots", not(test)))]
        match std::env::var("STUDIO_VIEW").as_deref() {
            Ok("settings") => app.panel = Some(Panel::Settings),
            Ok("mic") => app.panel = Some(Panel::Microphone),
            Ok("delay") => app.panel = Some(Panel::Delay),
            Ok("sources") => app.panel = Some(Panel::Source),
            _ => {}
        }
        app
    }
    fn show(&mut self, panel: Panel) {
        if self.panel == Some(panel) {
            self.panel = None;
            return;
        }
        if !FIXTURE {
            match panel {
                Panel::Source => self.sources = Source::enumerate(),
                Panel::Sound | Panel::Microphone => self.devices = DeviceList::enumerate(),
                Panel::Camera if self.scanning.is_none() => {
                    self.cameras.clear();
                    self.scanning = Some(thread::spawn(CameraDevice::enumerate));
                }
                _ => {}
            }
        }
        self.panel = Some(panel);
    }
    fn message(&mut self, text: impl Into<String>) {
        self.notice = text.into();
        self.panel = Some(Panel::Notice);
    }
    fn save_settings(&mut self, ctx: &Context) {
        ctx.send_viewport_cmd(ViewportCommand::ContentProtected(self.settings.protected));
        if let Err(e) = library::store("quick.json", &self.settings) {
            self.message(e)
        }
    }
    fn open_preview(&mut self) -> Result<(), &'static str> {
        if self.preview.is_none()
            && let Some(device) = &self.camera
        {
            let feed = Feed::default();
            let cam = device.start(feed.clone())?;
            self.preview = Some((cam, feed));
        }
        Ok(())
    }
    fn end_preview(&mut self) {
        self.preview = None;
        self.texture = None;
        self.last_preview = None;
    }
    fn release(&mut self) {
        self.hotkeys = None;
        self.live = None;
        self.end_preview();
        self.shortcuts_blocked = false;
    }
    fn prepare(&mut self) -> Result<Live, &'static str> {
        let source = self
            .source
            .as_ref()
            .ok_or("Select a source before you start.")?
            .0;
        let mut program = Program::default();
        let (screen, tracked) = if self.settings.editable_pointer {
            source.editable(program.screen.clone())?
        } else {
            (source.start(program.screen.clone())?, false)
        };
        let mut streams = vec![];
        let reference = (self.audio.iter().all(Option::is_some)
            && self.settings.cleanup.echo_cancellation)
            .then(audio::Reference::default);
        for (i, device) in self.audio.iter().enumerate() {
            if let Some(device) = device {
                let input = if i == 0 {
                    audio::Input::System
                } else {
                    audio::Input::Mic(self.settings.cleanup)
                };
                let (stream, feed) = audio::open(device, input, reference.clone())?;
                program.channels[i].source = Some(feed);
                streams.push(stream);
            }
        }
        self.open_preview()?;
        if let Some((_, feed)) = &self.preview {
            program.camera = feed.clone();
        }
        Ok(Live {
            screen,
            _streams: streams,
            program,
            pointer: tracked.then_some(source),
            opened: Instant::now(),
            deadline: None,
        })
    }
    fn begin(&mut self) {
        if self.live.is_some() || self.recorder.is_some() {
            return;
        }
        if self.source.is_none() {
            self.show(Panel::Source);
            return;
        }
        if FIXTURE {
            return;
        }
        self.panel = None;
        self.outline.clear();
        match self.prepare() {
            Ok(live) => self.live = Some(live),
            Err(e) => {
                self.release();
                self.message(e)
            }
        }
    }
    fn countdown(&mut self, ctx: &Context) {
        let Some(live) = self.live.as_mut() else {
            return;
        };
        let ready = live.program.screen.get().is_some()
            && (self.camera.is_none() || live.program.camera.get().is_some());
        if !ready {
            if live.opened.elapsed() > Duration::from_secs(10) {
                self.release();
                self.message("No frames received. Check the selected source and camera.")
            }
            return;
        }
        let deadline = *live.deadline.get_or_insert_with(|| {
            Instant::now() + Duration::from_secs(self.settings.delay.into())
        });
        if Instant::now() < deadline {
            return;
        }
        self.recorder = Some(Recorder::start(Request {
            dir: self.dir.clone(),
            program: live.program.clone(),
            pointer: live.pointer,
            camera: self.camera.is_some(),
            fps: self.settings.fps,
            height: self.settings.height,
            hardware: self.settings.hardware,
        }));
        if !FIXTURE {
            self.hotkeys = Some(Hotkeys::listen(ctx.clone()))
        }
    }
    fn stop(&mut self, discard: bool) {
        if let Some(r) = &mut self.recorder {
            r.stop(discard);
            self.panel = None;
        } else {
            self.release();
        }
    }
    fn completed(&mut self, ctx: &Context) {
        let Some(rec) = self.recorder.take() else {
            return;
        };
        self.release();
        self.panel = None;
        let restart = std::mem::take(&mut self.restart);
        match rec.join() {
            Ok(Some(saved)) => {
                self.last = Some(saved.path.clone());
                library::Recent::remember(&saved.path);
                if let Some(warning) = saved.warning {
                    self.message(format!("Recording saved. {warning}"));
                    self.closing = false;
                } else if !self.closing && self.settings.edit_after && !FIXTURE {
                    if let Err(e) = library::start("--edit", Some(&saved.path)) {
                        self.message(e)
                    } else {
                        ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
                    }
                } else if !self.closing {
                    self.message(format!("Recording saved to {}", saved.path.display()))
                }
            }
            Ok(None) if restart && !self.closing => self.begin(),
            Ok(None) => {}
            Err(e) => {
                self.closing = false;
                self.message(e)
            }
        }
        if self.closing {
            self.close(ctx)
        }
    }
    fn close(&mut self, ctx: &Context) {
        if self.recorder.is_some() {
            self.closing = true;
            self.stop(false);
        } else {
            self.release();
            self.exit = true;
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    }
    fn poll(&mut self, ctx: &Context) {
        if ctx.input(|i| i.viewport().close_requested()) && !self.exit {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.close(ctx);
        }
        if self.scanning.as_ref().is_some_and(JoinHandle::is_finished) {
            self.cameras = self.scanning.take().unwrap().join().unwrap_or_default();
        }
        let lost_camera = self.preview.as_mut().is_some_and(|(c, _)| c.ended());
        let lost_screen = self.live.as_ref().is_some_and(|l| l.screen.ended());
        if self.recorder.as_ref().is_some_and(Recorder::finished) {
            self.completed(ctx);
        } else if lost_screen || lost_camera {
            if self.recorder.is_some() {
                self.stop(false)
            } else {
                self.release();
                self.message(if lost_screen {
                    "That source closed. Choose another window or display."
                } else {
                    "Camera unavailable. Check camera access or choose another device."
                });
            }
        } else if self.live.is_some() && self.recorder.is_none() {
            self.countdown(ctx)
        }
        while let Some(action) = self
            .hotkeys
            .as_ref()
            .and_then(|k| k.receiver.try_recv().ok())
        {
            match action {
                Action::Pause => {
                    if let Some(r) = &mut self.recorder {
                        r.pause()
                    }
                }
                Action::Stop => self.stop(false),
                Action::Unavailable => self.shortcuts_blocked = true,
            }
        }
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            if self.panel.is_some() {
                self.panel = None
            } else if self.recorder.is_none() && self.live.is_some() {
                self.release()
            }
        }
        if self.live.is_none() && self.recorder.is_none() && !FIXTURE {
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::O)) {
                match crate::picker::choose(crate::picker::Media::Any) {
                    Ok(Some(file)) => self.open_editor(ctx, Some(file)),
                    Err(e) => self.message(e),
                    _ => {}
                }
            }
            if let Some(file) =
                ctx.input(|i| i.raw.dropped_files.iter().find_map(|f| f.path.clone()))
            {
                self.open_editor(ctx, Some(file));
            }
        }
    }
    fn draw(&mut self, ctx: &Context) {
        self.poll(ctx);
        if !self.closing {
            self.prompter.check_shortcut(ctx);
        }
        self.updates.tick(
            ctx,
            self.live.is_none() && self.recorder.is_none() && !self.closing && !self.exit,
        );
        self.outline.tick(ctx);
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(style::canvas(ctx).bg))
            .show(ctx, |ui| {
                self.toolbar(ui);
                if let Some(panel) = self.panel {
                    self.panel_body(ui, panel)
                }
            });
        let presenting = self.recorder.as_ref().is_some_and(Recorder::presenting);
        self.prompter.show(
            ctx,
            presenting,
            self.live.is_some() || self.recorder.is_some(),
        );
        let height = SIZE[1] + self.panel.map_or(0., Panel::height);
        if self.height != height {
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(egui::vec2(SIZE[0], height)));
            self.height = height;
        }
        if self.settings.preview && self.preview.is_some() && !FIXTURE {
            self.floating_camera(ctx);
        }
        if self.live.is_some()
            || self.preview.is_some()
            || self.scanning.is_some()
            || self.recorder.is_some()
        {
            ctx.request_repaint_after(Duration::from_millis(40));
        }
    }
}
impl eframe::App for Quick {
    fn update(&mut self, ctx: &Context, frame: &mut eframe::Frame) {
        let status = crate::tray::Status::Quick {
            paused: self.recorder.as_ref().map(|r| r.paused),
        };
        match self.tray.poll(frame, status) {
            Some(crate::tray::Action::Pause | crate::tray::Action::Resume) => {
                if let Some(r) = &mut self.recorder {
                    r.pause();
                }
            }
            Some(crate::tray::Action::StopRecording) => self.stop(false),
            _ => {}
        }
        self.draw(ctx)
    }
}
