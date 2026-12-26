#![windows_subsystem = "windows"]
//! The same small native UI is the installer stub and the installed uninstaller.
mod install;
use eframe::egui::*;
use install::{Paths, Progress};
use recordbyme::{
    bundle::{APP, REMOVE, VERSION},
    recordings::Folder,
};
use std::{
    env, io,
    process::Command,
    sync::{Arc, atomic::Ordering},
    thread::{self, JoinHandle},
    time::Duration,
};
use windows::{
    Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW},
    core::{HSTRING, w},
};

const MINT: Color32 = Color32::from_rgb(86, 242, 194);
const BG: Color32 = Color32::from_rgb(12, 16, 25);
const INK: Color32 = Color32::from_rgb(239, 244, 251);
const SOFT: Color32 = Color32::from_rgb(165, 178, 199);
const RED: Color32 = Color32::from_rgb(255, 110, 117);

struct Setup {
    removing: bool,
    migrating: bool,
    desktop: bool,
    paths: Paths,
    recordings: Option<Folder>,
    folder_error: Option<String>,
    logo: TextureHandle,
    task: Option<JoinHandle<io::Result<String>>>,
    progress: Arc<Progress>,
    result: Option<Result<String, String>>,
}
impl Setup {
    fn start(&mut self) {
        if cfg!(feature = "screenshots") {
            return;
        }
        self.result = None;
        let desktop = self.desktop;
        let removing = self.removing;
        self.progress = Arc::new(Progress::default());
        let progress = self.progress.clone();
        let paths = self.paths.clone();
        let recordings = self.recordings.clone();
        self.task = Some(thread::spawn(move || {
            if removing {
                install::uninstall(&paths, &progress)
            } else {
                let mut message = install::install(&paths, desktop, &progress)?;
                // The verified installation has committed. Opening Setup,
                // cancelling or failing an upgrade must not change preferences.
                if let Some(folder) = recordings {
                    match folder.apply() {
                        Ok(()) => message.push_str(&format!("\n\nNew recordings will be saved in\n{}", folder.path.display())),
                        Err(e) => message.push_str(&format!("\n\nCould not set the recordings folder. Choose Change folder in Studio. {e}")),
                    }
                }
                Ok(message)
            }
        }));
    }
    fn locations(&mut self, ui: &mut Ui) {
        let location = if cfg!(feature = "screenshots") {
            r"Local AppData\Programs\RES Producer".to_owned()
        } else {
            self.paths.root.display().to_string()
        };
        Frame::NONE
            .fill(Color32::from_rgb(22, 30, 43))
            .stroke(Stroke::new(1_f32, Color32::from_rgb(45, 58, 77)))
            .corner_radius(10)
            .inner_margin(15)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 5.;
                ui.label(
                    RichText::new("Application folder")
                        .strong()
                        .color(INK)
                        .size(15.),
                );
                ui.add(Label::new(RichText::new(&location).size(14.).color(SOFT)).truncate())
                    .on_hover_text(location);
                let Some(output) = &mut self.recordings else {
                    return;
                };
                ui.add_space(5.);
                ui.separator();
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Recordings folder")
                            .strong()
                            .color(INK)
                            .size(15.),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add_sized(
                                [138., 30.],
                                Button::new(RichText::new("Change folder…").size(14.).color(MINT))
                                    .fill(Color32::from_rgb(22, 52, 53))
                                    .corner_radius(7),
                            )
                            .clicked()
                            && !cfg!(any(test, feature = "screenshots"))
                        {
                            self.folder_error = output.choose().err();
                        }
                        if !output.is_default() && ui.button("Use default").clicked() {
                            output.reset();
                            self.folder_error = None;
                        }
                    });
                });
                let path = output.path.display().to_string();
                ui.add(Label::new(RichText::new(&path).size(14.).color(SOFT)).truncate())
                    .on_hover_text(path);
                let (text, color) = match self.folder_error.as_deref() {
                    Some(message) => (message, RED),
                    None => ("Existing recordings stay where they are.", SOFT),
                };
                ui.label(RichText::new(text).size(13.).color(color));
            });
    }
    fn secondary(ui: &mut Ui, name: &str) -> bool {
        ui.add_sized(
            [104., 42.],
            Button::new(RichText::new(name).color(INK).size(15.))
                .fill(Color32::from_rgb(29, 38, 54))
                .corner_radius(9),
        )
        .clicked()
    }
    fn action(ui: &mut Ui, name: &str, color: Color32) -> bool {
        ui.add_sized(
            [166., 42.],
            Button::new(RichText::new(name).color(BG).size(16.).strong())
                .fill(color)
                .corner_radius(9),
        )
        .clicked()
    }
}
impl eframe::App for Setup {
    fn update(&mut self, ctx: &Context, _: &mut eframe::Frame) {
        if self.task.as_ref().is_some_and(JoinHandle::is_finished) {
            self.result = match self.task.take().unwrap().join() {
                Ok(Ok(s)) => Some(Ok(s)),
                Ok(Err(e)) if e.kind() == io::ErrorKind::Interrupted => Some(Err(
                    "Setup was cancelled. Your installation is unchanged.".into(),
                )),
                Ok(Err(e)) => Some(Err(e.to_string())),
                Err(_) => Some(Err("Setup stopped unexpectedly.".into())),
            };
        }
        let busy = self.task.is_some();
        let progress = self.progress.value.load(Ordering::Acquire);
        let done = matches!(self.result, Some(Ok(_)));
        let cancel = busy && progress < 880 && !self.removing;
        if busy {
            ctx.request_repaint_after(Duration::from_millis(50));
            if ctx.input(|i| i.viewport().close_requested()) {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                if cancel {
                    self.progress.cancel.store(true, Ordering::Release)
                }
            }
        }
        CentralPanel::default()
            .frame(Frame::NONE.fill(BG).inner_margin(30))
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing = vec2(10., 11.);
                ui.horizontal(|ui| {
                    ui.image((self.logo.id(), vec2(42.,42.)));
                    ui.label(RichText::new("RES Producer").size(21.).strong().color(INK));
                    ui.with_layout(Layout::right_to_left(Align::Center),|ui|{
                        ui.label(RichText::new(format!("Windows  ·  {VERSION}")).color(SOFT).size(13.));
                    });
                });
                ui.add_space(12.);
                let headline = match (self.removing, busy, done) {
                    (true,true,_) => "Removing RES Producer…",
                    (false,true,_) => "Installing RES Producer…",
                    (true,_,true) => "RES Producer was removed",
                    (false,_,true) => "You’re ready to record",
                    (true,_,_) => "Remove RES Producer?",
                    (false,_,_) if self.migrating => "Upgrade RES Producer",
                    (false,_,_) => "Install RES Producer",
                };
                ui.label(RichText::new(headline).strong().color(INK).size(27.));
                if busy {
                    ui.add_space(12.);
                    ui.add(ProgressBar::new(progress as f32 / 1000.).fill(MINT).desired_height(12.));
                    let activity = if self.removing {
                        "Checking installed files…"
                    } else if progress < 880 {
                        "Unpacking and checking application files…"
                    } else {
                        "Finishing setup…"
                    };
                    ui.label(RichText::new(activity).size(15.).color(SOFT));
                } else if let Some(result) = &self.result {
                    let (message,color) = match result { Ok(t) => (t,INK), Err(t) => (t,RED) };
                    ScrollArea::vertical().max_height(ui.available_height()-62.).show(ui, |ui| {
                        ui.label(RichText::new(message).color(color).size(16.));
                    });
                } else {
                    let intro = if self.removing {
                        "This removes the application and its shortcuts. Your recordings, projects and preferences will stay on this PC."
                    } else if self.migrating {
                        "Setup will move the app to the folder below and update its shortcuts."
                    } else {
                        "Install Studio, Quick Record and Video Editor for your Windows account."
                    };
                    ui.label(RichText::new(intro).color(INK).size(16.));
                    ui.add_space(2.);
                    self.locations(ui);
                    if !self.removing && self.paths.has_desktop() {
                        let label = if self.migrating { "Add a desktop shortcut if missing" } else { "Create a desktop shortcut" };
                        ui.checkbox(&mut self.desktop,RichText::new(label).size(15.).color(INK));
                    }
                }
                ui.with_layout(Layout::bottom_up(Align::Max),|ui| {
                    ui.allocate_ui_with_layout(vec2(ui.available_width(),42.), Layout::right_to_left(Align::Center), |ui| {
                        if done {
                            if self.removing {
                                if Self::action(ui,"Close",MINT) {
                                    ctx.send_viewport_cmd(ViewportCommand::Close);
                                }
                            } else {
                                if Self::action(ui,"Open RES Producer",MINT) {
                                    match Command::new(self.paths.root.join(APP)).current_dir(&self.paths.root).spawn() {
                                        Ok(_) => ctx.send_viewport_cmd(ViewportCommand::Close),
                                        Err(e) => self.result = Some(Err(e.to_string())),
                                    }
                                }
                                if Self::secondary(ui, "Finish") {ctx.send_viewport_cmd(ViewportCommand::Close)}
                            }
                        } else if !busy {
                            let label = if self.result.is_some() { "Try again" } else if self.removing { "Uninstall" }
                                else if self.migrating { "Upgrade" } else { "Install" };
                            if Self::action(ui,label,if self.removing {RED} else {MINT}) {
                                self.start()
                            }
                            if Self::secondary(ui,"Cancel") {ctx.send_viewport_cmd(ViewportCommand::Close)}
                        } else if cancel && Self::secondary(ui,"Cancel") {
                            self.progress.cancel.store(true,Ordering::Release);
                        }
                    });
                });
            });
    }
}
fn run() -> Result<(), Box<dyn std::error::Error>> {
    let path = env::current_exe()?;
    let paths = Paths::current()?;
    let removing = path
        .file_name()
        .is_some_and(|s| s.eq_ignore_ascii_case(REMOVE));
    if removing && path.canonicalize()? != paths.root.join(REMOVE).canonicalize()? {
        return Err("Please run the uninstaller from the installed application folder.".into());
    }
    let migrating = !removing
        && if cfg!(feature = "screenshots") {
            env::var_os("SETUP_UPGRADE").is_some()
        } else {
            install::previous_install(&paths.root)?.is_some()
        };
    let recordings = if removing {
        None
    } else {
        #[cfg(feature = "screenshots")]
        let folder = Folder::sample();
        #[cfg(not(feature = "screenshots"))]
        let folder = Folder::current()?;
        Some(folder)
    };
    let image =
        image::load_from_memory(include_bytes!("../../assets/RES-Producer-128.png"))?.into_rgba8();
    let logo = ColorImage::from_rgba_unmultiplied([128, 128], &image);
    let options = eframe::NativeOptions {
        centered: true,
        viewport: ViewportBuilder::default()
            .with_icon(IconData {
                width: 128,
                height: 128,
                rgba: image.into_raw(),
            })
            .with_inner_size([624., if removing { 376. } else { 472. }])
            .with_resizable(false)
            .with_maximize_button(false),
        ..Default::default()
    };
    eframe::run_native(
        "RES Producer Setup",
        options,
        Box::new(move |cc| {
            cc.egui_ctx.set_visuals(Visuals::dark());
            let logo = cc
                .egui_ctx
                .load_texture("RES Producer", logo, TextureOptions::LINEAR);
            Ok(Box::new(Setup {
                removing,
                migrating,
                desktop: false,
                paths,
                recordings,
                folder_error: None,
                logo,
                task: None,
                progress: Arc::new(Progress::default()),
                result: None,
            }))
        }),
    )?;
    Ok(())
}
fn main() {
    if env::args_os().nth(1).is_some_and(|arg| arg == "--verify") {
        if let Err(e) = env::current_exe().and_then(|path| install::verify(&path)) {
            eprintln!("Setup verification failed. {e}");
            std::process::exit(1)
        }
        return;
    }
    if let Err(e) = run() {
        // SAFETY: static title, live owned message, no window handle retained.
        unsafe {
            let _ = MessageBoxW(
                None,
                &HSTRING::from(e.to_string()),
                w!("RES Producer Setup"),
                MB_OK | MB_ICONERROR,
            );
        }
        std::process::exit(1)
    }
}
