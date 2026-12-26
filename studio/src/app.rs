use crate::{
    audio::{self, DeviceList},
    avatar::{Avatar, Status},
    avatar_dialog::AvatarOptions,
    capture::{Camera, CameraDevice, Feed, Pixels, Screen, Source},
    clip_dialog::ClipOptions,
    destination::{Platform, Secret},
    encoder::Codec,
    engine::Engine,
    preferences::Preferences,
    scene::{Compositor, Scene},
    style,
};
use eframe::egui::{self, *};
use std::{
    io::{BufRead, Write},
    path::PathBuf,
    sync::{
        Arc, Weak,
        mpsc::{self, Receiver, TryRecvError},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use zeroize::Zeroize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Dialog {
    Screen,
    Camera,
    Avatar,
    Clips,
    Device(usize),
    Settings,
    Key(Platform),
    Live,
    Stop,
    Exit,
}

pub struct Destination {
    pub service: Platform,
    pub key: Secret,
    pub saved: bool,
    pub enabled: bool,
}
impl Destination {
    fn new(service: Platform) -> Self {
        let key = if cfg!(any(test, feature = "screenshots")) {
            None
        } else {
            service.load()
        };
        Self {
            service,
            saved: key.is_some(),
            key: key.unwrap_or_default(),
            enabled: false,
        }
    }
}

pub struct Studio {
    pub prompter: crate::prompter::Prompter,
    tray: crate::tray::Tray,
    outline: crate::capture::Outline,
    pub updates: crate::updates::Updates,
    pub engine: Engine,
    pub logo: TextureHandle,
    pub texture: Option<TextureHandle>,
    compositor: Compositor,
    last_preview: Option<Instant>,
    displayed: Weak<Pixels>,
    pub screen: Option<(String, Screen)>,
    pub camera: Option<(CameraDevice, Camera)>,
    pub avatar: Option<Avatar>,
    pub avatar_options: AvatarOptions,
    pub clip_options: ClipOptions,
    pub listen: bool,
    pub focus: bool,
    monitor: Option<audio::Monitor>,
    reference: audio::Reference,
    pub devices: [Option<(String, cpal::Stream)>; 2],
    pub screens: Vec<(Source, String)>,
    pub cameras: Vec<CameraDevice>,
    pub audio: DeviceList,
    pub hardware: Option<Codec>,
    pub use_hardware: bool,
    initial: Preferences,
    detection: Option<JoinHandle<Codec>>,
    pub camera_scan: Option<JoinHandle<Vec<CameraDevice>>>,
    pub destinations: [Destination; 2],
    pub draft: Secret,
    pub remember: bool,
    pub test: bool,
    pub record_with_stream: bool,
    pub end_recording: bool,
    pub dialog: Option<Dialog>,
    pub return_to_live: bool,
    pub dialog_error: Option<&'static str>,
    pub editor: bool,
    pub closing: bool,
    parent: Option<Receiver<()>>,
    quit_app: bool,
}

impl Studio {
    pub fn new(ctx: &Context, dir: PathBuf, editor: bool, logo: ColorImage) -> Self {
        style::setup(ctx);
        ctx.send_viewport_cmd(ViewportCommand::ContentProtected(true));
        let (quit, parent) = mpsc::channel();
        if editor {
            let ctx = ctx.clone();
            thread::spawn(move || {
                for line in std::io::stdin().lock().lines().map_while(Result::ok) {
                    if line == "quit" {
                        let _ = quit.send(());
                    }
                    if line == "focus" || line == "quit" {
                        ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
                        ctx.send_viewport_cmd(ViewportCommand::Focus);
                        ctx.request_repaint();
                    }
                }
                drop(quit);
                ctx.request_repaint();
            });
        }
        let mut engine = Engine::new(dir);
        let initial = Preferences::load().unwrap_or_else(|| Preferences::new(&engine, true));
        engine.quality = initial.quality();
        let initial_quality = engine.quality;
        engine.microphone = initial.microphone;
        engine.program.placement = initial.overlay;
        engine.program.cards = initial.cards.clone().into();
        Self {
            engine,
            prompter: Default::default(),
            tray: crate::tray::Tray::default(),
            outline: crate::capture::Outline::default(),
            use_hardware: initial.use_hardware,
            initial,
            updates: crate::updates::Updates::new(false),
            logo: ctx.load_texture("logo", logo, TextureOptions::LINEAR),
            texture: None,
            compositor: Compositor::default(),
            last_preview: None,
            displayed: Weak::new(),
            screen: None,
            camera: None,
            avatar: None,
            avatar_options: AvatarOptions::default(),
            clip_options: ClipOptions::default(),
            listen: !cfg!(test),
            focus: false,
            monitor: None,
            reference: audio::Reference::default(),
            devices: [None, None],
            screens: vec![],
            cameras: vec![],
            audio: DeviceList::default(),
            hardware: None,
            detection: (!cfg!(any(test, feature = "screenshots")))
                .then(|| thread::spawn(move || crate::encoder::detect(initial_quality))),
            camera_scan: None,
            destinations: Platform::BOTH.map(Destination::new),
            draft: Secret::default(),
            remember: false,
            test: false,
            record_with_stream: false,
            end_recording: false,
            dialog: None,
            return_to_live: false,
            dialog_error: None,
            editor,
            closing: false,
            parent: editor.then_some(parent),
            quit_app: false,
        }
    }

    pub fn show(&mut self, dialog: Dialog) {
        self.dialog_error = None;
        self.draft.zeroize();
        match dialog {
            Dialog::Screen if !cfg!(any(test, feature = "screenshots")) => {
                self.screens = Source::enumerate()
            }
            Dialog::Clips => self.clip_options = ClipOptions::new(&self.engine.program),
            Dialog::Camera | Dialog::Avatar => {
                if dialog == Dialog::Avatar {
                    let tracking = self
                        .avatar
                        .as_ref()
                        .and(self.camera.as_ref())
                        .map(|(device, _)| device);
                    self.avatar_options
                        .open(&self.engine.program.background, tracking);
                    self.avatar_options.live =
                        self.avatar.as_ref().is_some_and(|avatar| avatar.live);
                }
                if self.camera_scan.is_none() && !cfg!(any(test, feature = "screenshots")) {
                    self.camera_scan = Some(thread::spawn(CameraDevice::enumerate));
                }
            }
            Dialog::Device(_) if !cfg!(any(test, feature = "screenshots")) => {
                self.audio = DeviceList::enumerate()
            }
            Dialog::Key(service) => {
                self.return_to_live = self.dialog == Some(Dialog::Live);
                let dest = &self.destinations[service as usize - 1];
                self.remember = dest.saved;
            }
            Dialog::Live => {
                self.test = false;
                self.record_with_stream = false;
            }
            Dialog::Stop => self.end_recording = self.engine.program.cards.stop_recording,
            _ => {}
        }
        self.dialog = Some(dialog);
    }

    pub fn select_screen(&mut self, index: Option<usize>) -> Result<(), &'static str> {
        let feed = Feed::default();
        let next = if let Some(index) = index {
            let (source, label) = &self.screens[index];
            Some((label.clone(), source.start(feed.clone())?))
        } else {
            None
        };
        let e = &mut self.engine;
        if e.active() && e.program.scene.needs_screen() {
            e.safe_break();
        } else if !e.active() && next.is_some() && !e.program.scene.needs_screen() {
            e.program.scene = if e.program.camera.get().is_some() {
                Scene::Together
            } else {
                Scene::Screen
            };
        } else if !e.active()
            && next.is_none()
            && e.program.scene.needs_screen()
            && e.program.camera.get().is_some()
        {
            e.program.scene = Scene::Camera;
        }
        self.outline.clear();
        if !e.active()
            && let Some(i) = index
        {
            self.outline.show(self.screens[i].0)
        }
        self.screen = next;
        self.last_preview = None;
        e.program.screen = feed;
        Ok(())
    }

    pub fn select_camera(&mut self, index: Option<usize>) -> Result<(), &'static str> {
        let cam = index.map(|i| self.cameras[i].clone());
        self.change_camera(cam, false)
    }

    pub fn change_camera(
        &mut self,
        cam: Option<CameraDevice>,
        avatar: bool,
    ) -> Result<(), &'static str> {
        let live = (avatar && self.avatar_options.live).then(|| self.avatar_options.layout());
        if live.is_some() && cam.is_none() {
            return Err("Select a camera for Live face.");
        }
        // Editing the backdrop or face alignment must not reopen an exclusive
        // camera. Keep its raw feed separate from the illustrated output.
        let next = match cam {
            Some(device)
                if self
                    .camera
                    .as_ref()
                    .is_some_and(|(old, capture)| *old == device && !capture.ended()) =>
            {
                self.camera.take()
            }
            Some(device) => {
                let capture = device.start(Feed::default())?;
                Some((device, capture))
            }
            None => None,
        };
        let e = &mut self.engine;
        if e.active() && e.program.scene.needs_camera() {
            e.safe_break();
        }
        self.camera = next;
        self.last_preview = None;
        let raw = self.camera.as_ref().map(|(_, camera)| camera.feed());
        e.program.avatar = avatar;
        if avatar {
            e.program.background = self.avatar_options.background.clone();
            e.program.camera = Feed::default();
            self.avatar = Some(Avatar::start(
                self.avatar_options.design(),
                raw,
                e.program.camera.clone(),
                live,
            ));
        } else {
            self.avatar = None;
            e.program.background = Default::default();
            e.program.camera = raw.unwrap_or_default();
        }
        if self.camera.is_some() || avatar {
            if !e.active() {
                e.program.scene = if e.program.screen.get().is_some() {
                    Scene::Together
                } else {
                    Scene::Camera
                };
            }
        } else if !e.active() && e.program.scene.needs_camera() {
            e.program.scene = Scene::Screen;
        }
        Ok(())
    }

    pub fn select_audio(
        &mut self,
        channel: usize,
        index: Option<usize>,
    ) -> Result<(), &'static str> {
        let inputs = if channel == 0 {
            &self.audio.speakers
        } else {
            &self.audio.microphones
        };
        let track = &mut self.engine.program.channels[channel];
        if let Some(device) = index.and_then(|idx| inputs.get(idx)) {
            let input = if channel == 0 {
                audio::Input::System
            } else {
                audio::Input::Mic(self.engine.microphone)
            };
            // Either input may be chosen first or changed later. The only
            // writer to this echo reference is an explicitly selected output.
            let (stream, feed) = audio::open(device, input, Some(self.reference.clone()))?;
            self.devices[channel] = Some((audio::device_name(device), stream));
            track.source = Some(feed);
            track.muted = false;
        } else {
            track.source = None;
            self.devices[channel] = None;
            track.muted = false;
        }
        self.reference.clear();
        Ok(())
    }

    pub fn toggle_audio(&mut self, index: usize) {
        let track = &mut self.engine.program.channels[index];
        if track.source.is_none() {
            self.show(Dialog::Device(index));
        } else {
            track.muted = !track.muted;
            track.flush();
        }
    }

    pub fn begin_ending(&mut self) {
        self.monitor = None;
        self.last_preview = None;
        self.engine.play_outro(self.end_recording);
    }

    pub fn cancel_ending(&mut self) {
        self.monitor = None;
        self.last_preview = None;
        self.engine.cancel_ending();
    }

    pub fn choose_scene(&mut self, scene: Scene) {
        if self.engine.ending().is_some() {
            return;
        }
        if scene == Scene::Ending && self.engine.streaming() {
            self.show(Dialog::Stop);
            return;
        }
        if scene.needs_screen() && self.engine.program.screen.get().is_none() {
            self.show(Dialog::Screen);
        } else if scene.needs_camera() && self.engine.program.camera.get().is_none() {
            self.show(Dialog::Camera);
        } else {
            // Stop local playback before the new scene restores loopback.
            self.monitor = None;
            self.engine.switch(scene);
            self.last_preview = None;
        }
    }

    pub fn record(&mut self) {
        if self.engine.recording().is_some() {
            self.engine.stop_recording();
        } else if self.engine.can_start() {
            self.outline.clear();
            self.engine.start_recording();
        } else if !self.engine.program.scene.is_card() {
            self.choose_scene(self.engine.program.scene);
        }
    }

    pub fn edit_last(&mut self) {
        if !self.editor && !self.closing && self.dialog.is_none() && !self.engine.active() {
            if let Err(e) = crate::library::start("--edit", self.engine.last.as_deref()) {
                self.engine.notice = Some(e)
            }
            return;
        }
        if self.editor
            && !self.closing
            && self.dialog.is_none()
            && !self.engine.active()
            && let Some(name) = self.engine.last.as_ref().and_then(|p| p.file_name())
        {
            // Only a generated basename goes back to the existing editor.
            if writeln!(std::io::stdout().lock(), "edit:{}", name.to_string_lossy()).is_ok() {
                self.closing = true;
            } else {
                self.engine.notice =
                    Some("The editor did not respond. Open your MP4 from Recordings.".into());
            }
        }
    }

    fn poll(&mut self) {
        if self.detection.as_ref().is_some_and(|t| t.is_finished()) {
            let codec = self.detection.take().unwrap().join().unwrap_or_default();
            self.hardware = Some(codec);
        }
        if !self.engine.active()
            && self.use_hardware
            && let Some(codec) = self.hardware
        {
            self.engine.codec = codec;
        }
        if self.camera_scan.as_ref().is_some_and(|t| t.is_finished()) {
            self.cameras = self.camera_scan.take().unwrap().join().unwrap_or_default();
            self.avatar_options.refresh(&self.cameras);
        }
        if self.screen.as_ref().is_some_and(|(_, s)| s.ended()) {
            self.engine.program.screen = Feed::default();
            self.last_preview = None;
            self.screen = None;
            self.engine.notice = Some("Screen capture ended. Choose another source.".into());
        }
        if self
            .camera
            .as_mut()
            .is_some_and(|(_, camera)| camera.ended())
        {
            if self.avatar.is_none() {
                self.engine.program.camera = Feed::default();
                self.last_preview = None;
            }
            self.camera = None;
            self.engine.notice = Some(
                "Camera unavailable. Check Windows permissions or start your virtual camera."
                    .into(),
            );
        }
        if let Some(avatar) = &self.avatar {
            avatar.update_mic(&self.engine.program.channels[1]);
            if avatar.status() == Status::Unavailable && self.camera.take().is_some() {
                self.engine.notice = Some("Face tracking unavailable. Camera stopped. Avatar stays on with voice control.".into());
            }
        }
        for i in 0..2 {
            if self.engine.program.channels[i]
                .source
                .as_ref()
                .is_some_and(|f| f.lost())
            {
                let _ = self.select_audio(i, None);
                self.engine.notice = Some(format!(
                    "{} disconnected. Choose a device to restore audio.",
                    ["Desktop audio", "Microphone"][i]
                ));
            }
        }
        let scene = self.engine.program.scene;
        self.engine.program.ending_message = style::tr("Thanks for watching!");
        self.engine.sync();
        if scene != self.engine.program.scene {
            self.last_preview = None;
        }
        let source = self
            .engine
            .program
            .active_clip()
            .filter(|c| self.listen && c.has_audio() && self.engine.program.clip_gain() > 0.)
            .map(|c| &c.monitor);
        if let Some(input) = source
            && !cfg!(any(test, feature = "screenshots"))
        {
            if self.monitor.as_ref().is_none_or(|m| !m.follows(input)) {
                self.monitor = audio::Monitor::open(input.clone(), None);
            }
            if self.monitor.is_none() || input.lost() {
                self.monitor = None;
                self.listen = false;
                self.engine.notice = Some(
                    "Local listening is unavailable. Clip audio still goes to the recording and stream.".into(),
                );
            }
        } else {
            self.monitor = None;
        }
    }

    fn update_texture(&mut self, ctx: &Context) {
        if self.texture.is_some()
            && self
                .last_preview
                .is_some_and(|t| t.elapsed() < Duration::from_millis(45))
        {
            return;
        }
        self.last_preview = Some(Instant::now());
        let frame = self
            .engine
            .preview()
            .or_else(|| self.compositor.render(&self.engine.program, 960, 540));
        let Some(frame) = frame else {
            self.texture = None;
            return;
        };
        let identity = Arc::downgrade(&frame);
        if self.texture.is_some() && self.displayed.ptr_eq(&identity) {
            return;
        }
        self.displayed = identity;
        let image = frame.image();
        if let Some(texture) = &mut self.texture {
            texture.set(image, TextureOptions::LINEAR);
        } else {
            self.texture = Some(ctx.load_texture("Program", image, TextureOptions::LINEAR));
        }
    }

    fn shortcuts(&mut self, ctx: &Context) {
        if self.dialog.is_some() || self.closing || self.engine.ending().is_some() {
            return;
        }
        self.prompter.check_shortcut(ctx);
        if ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::F11)) {
            self.focus = !self.focus;
        }
        if self.focus && ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape)) {
            self.focus = false;
        }
        for (i, key) in [Key::F1, Key::F2, Key::F3, Key::F4, Key::F5, Key::F6]
            .iter()
            .enumerate()
        {
            if ctx.input_mut(|input| input.consume_key(Modifiers::NONE, *key)) {
                self.choose_scene(Scene::ALL[i]);
            }
        }
        if ctx.input_mut(|input| input.consume_key(Modifiers::CTRL, Key::M)) {
            self.toggle_audio(1);
        }
        if ctx.input_mut(|input| input.consume_key(Modifiers::CTRL, Key::R)) {
            self.record();
        }
        if ctx.input_mut(|input| input.consume_key(Modifiers::CTRL, Key::E)) {
            self.edit_last();
        }
    }
}

impl eframe::App for Studio {
    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        let current = Preferences::new(&self.engine, self.use_hardware);
        if current != self.initial {
            current.save();
        }
    }

    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        let status = crate::tray::Status::Studio {
            recording: self.engine.recording().is_some(),
            streaming: self.engine.streaming(),
        };
        match self.tray.poll(frame, status) {
            Some(crate::tray::Action::StopRecording) => self.engine.stop_recording(),
            Some(crate::tray::Action::EndStream)
                if !self.closing && self.engine.ending().is_none() =>
            {
                self.show(Dialog::Stop)
            }
            _ => {}
        }
        match self.parent.as_ref().map(Receiver::try_recv) {
            Some(Ok(())) => {
                self.quit_app = true;
                if self.engine.active() {
                    self.show(Dialog::Exit);
                } else {
                    self.closing = true;
                }
            }
            Some(Err(TryRecvError::Disconnected)) => {
                self.parent = None;
                self.closing = true;
                self.engine.stop_all();
            }
            _ => {}
        }
        if ctx.input(|i| i.viewport().close_requested()) && self.engine.active() {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            if !self.closing {
                self.show(Dialog::Exit);
            }
        }
        self.poll();
        if self.dialog == Some(Dialog::Stop) && !self.engine.streaming() {
            self.dialog = None;
        }
        if self.engine.active() {
            self.outline.clear()
        } else {
            self.outline.tick(ctx)
        }
        if self.closing && !self.engine.active() {
            if std::mem::take(&mut self.quit_app) {
                let _ = writeln!(std::io::stdout().lock(), "quit");
            }
            ctx.send_viewport_cmd(ViewportCommand::Close);
            return;
        }
        self.shortcuts(ctx);
        self.updates
            .tick(ctx, !self.engine.active() && !self.closing);
        self.update_texture(ctx);
        CentralPanel::default()
            .frame(egui::Frame::NONE.fill(style::canvas(ctx).bg))
            .show(ctx, |ui| {
                self.surface(ui);
            });
        self.prompter
            .show(ctx, self.engine.presenting(), self.engine.active());
        if let Some(dialog) = self.dialog {
            self.modal(ctx, dialog);
            if dialog == Dialog::Exit && self.dialog.is_none() && !self.closing {
                self.quit_app = false;
            }
        }
        ctx.request_repaint_after(Duration::from_millis(
            if self.engine.active()
                || self.screen.is_some()
                || self.camera.is_some()
                || self.avatar.is_some()
                || self.engine.program.scene.is_card()
                || self.devices.iter().any(Option::is_some)
            {
                32
            } else {
                150
            },
        ));
    }
}
