use super::{
    Result, export, fonts,
    job::Job,
    media::{self, extension_is},
    model::{Cue, VideoLayer},
    project::Document,
    session::{Command, Session},
    settings::Settings,
};
use crate::{
    library::{self, Recent},
    picker::{self, Media},
    quick, style,
};
use eframe::egui::{self, ColorImage, Context, TextureHandle, TextureOptions, ViewportCommand};
use std::{path::PathBuf, time::Duration};

#[derive(Clone)]
pub enum After {
    Exit,
    Library,
    Open(PathBuf),
}
pub enum Dialog {
    Unsaved(After),
    Export,
    Settings,
    Presets,
    Done(PathBuf),
    Relink(PathBuf, String),
    DeleteModel,
    Font(fonts::Target),
    Help,
}
pub enum Event {
    Open(Option<PathBuf>),
    AddVideo(Option<usize>),
    Save(bool),
    Library,
    Export,
    StartExport,
    Settings,
    Presets,
    Help,
    Exit,
    Studio,
    Quick,
    Folder,
    Reveal(PathBuf),
    Generate,
    Download,
    Font(fonts::Target),
    DownloadFont(fonts::Target, String),
    ConfirmModelRemoval,
    RemoveModel,
    Relink(PathBuf),
    Forget(PathBuf),
    Recover(PathBuf),
    Join(super::timeline::Item, bool),
}

pub enum Finished {
    Loaded(Box<Document>, bool),
    Video(Box<VideoLayer>, Option<usize>),
    Saved(PathBuf),
    Recovered(quick::Saved),
    Joined(Box<super::join::Joined>),
    Captions(Vec<Cue>),
    Model(PathBuf),
    ModelRemoved(PathBuf),
    Font(fonts::Target, String),
}

pub struct Workspace {
    pub updates: crate::updates::Updates,
    pub logo: TextureHandle,
    pub dir: PathBuf,
    pub session: Option<Session>,
    pub recent: Vec<PathBuf>,
    pub thumbnails: super::thumbnails::Thumbnails,
    pub interrupted: Vec<(PathBuf, String)>,
    pub search: String,
    pub settings: Settings,
    pub dialog: Option<Dialog>,
    pub notice: Option<String>,
    pub busy: Option<Job<Finished>>,
    pub event: Option<Event>,
    pub name: String,
    pub change_key: Option<usize>,
    pub closing: bool,
    loading: Option<PathBuf>,
    #[cfg(test)]
    pub(super) video_choice: Option<PathBuf>,
}
impl Workspace {
    pub fn new(ctx: &Context, dir: PathBuf, logo: ColorImage, file: Option<PathBuf>) -> Self {
        style::setup(ctx);
        let settings = Settings::load();
        let logo = ctx.load_texture("RES Producer", logo, TextureOptions::LINEAR);
        let recent = Recent::list(&dir);
        let mut app = Self {
            logo,
            updates: crate::updates::Updates::new(true),
            interrupted: quick::take::Take::library(&dir),
            dir,
            settings,
            thumbnails: super::thumbnails::Thumbnails::load(&recent),
            recent,
            session: None,
            search: String::new(),
            dialog: None,
            notice: None,
            busy: None,
            event: None,
            name: String::new(),
            change_key: None,
            closing: false,
            loading: None,
            #[cfg(test)]
            video_choice: None,
        };
        if let Some(path) = file {
            #[cfg(all(feature = "screenshots", not(test)))]
            {
                let doc = Document::open(&path, None).unwrap();
                app.attach(ctx, doc, false);
                app.fixture(ctx);
                return app;
            }
            #[cfg(any(not(feature = "screenshots"), test))]
            app.load(path, None);
        }
        app
    }
    fn load(&mut self, path: PathBuf, relink: Option<PathBuf>) {
        self.session
            .as_mut()
            .iter_mut()
            .for_each(|s| s.playing = None);
        self.loading = Some(path.clone());
        self.busy = Some(Job::start("Opening media", move |progress| {
            progress.check()?;
            let doc = Document::open(&path, relink.as_deref())?;
            progress.check()?;
            Ok(Finished::Loaded(Box::new(doc), relink.is_some()))
        }));
    }

    fn import_video(&mut self, path: PathBuf, relink: Option<usize>) {
        self.busy = Some(Job::start("Opening media", move |progress| {
            progress.check()?;
            let layer = VideoLayer::open(&path)?;
            progress.check()?;
            Ok(Finished::Video(Box::new(layer), relink))
        }));
    }

    fn attach(&mut self, ctx: &Context, mut doc: Document, relinked: bool) {
        let fresh = doc.file.is_none();
        if fresh
            && self.settings.remember_style
            && let Some(style) = &self.settings.defaults
        {
            super::settings::apply_preset(&mut doc.project.editor, style);
        }
        let origin = doc.file.as_ref().unwrap_or(&doc.source.video);
        if !relinked && (fresh || extension_is(origin, media::PROJECT)) {
            Recent::remember(origin)
        }
        let mut session = Session::new(ctx, doc, &self.dir);
        if relinked {
            session.doc.file = None;
            session.history.mark_unsaved();
            session.notice.get_or_insert_with(|| {
                style::tr("Media relinked. Save a new project to keep this reference.").into()
            });
        }
        if fresh && self.settings.auto_zoom && !session.doc.source.cursor.is_empty() {
            let points = session.doc.source.cursor.clone();
            super::motion::suggest(session.model(), &points);
            session.commit(false);
        }
        self.session = Some(session);
        self.notice = None;
    }
    fn poll(&mut self, ctx: &Context) {
        let Some(done) = self.busy.as_mut().and_then(Job::poll) else {
            return;
        };
        let cancelled = self
            .busy
            .as_ref()
            .is_some_and(|job| job.progress.check().is_err());
        self.busy = None;
        let loading = self.loading.take();
        match done {
            Err(error) => {
                if error.starts_with("Missing or unsupported media.")
                    && let Some(path) = loading.filter(|p| super::project::project_input(p))
                {
                    self.dialog = Some(Dialog::Relink(path, error));
                } else {
                    self.notice = Some(error)
                }
            }
            Ok(Finished::Loaded(doc, relinked)) => self.attach(ctx, *doc, relinked),
            Ok(Finished::Video(layer, relink)) => {
                if !cancelled
                    && let Some(s) = &mut self.session
                    && let Err(e) = s.place_video(*layer, relink)
                {
                    self.notice = Some(e);
                }
            }
            Ok(Finished::Recovered(saved)) => {
                Recent::remember(&saved.path);
                self.refresh();
                self.notice = Some(saved.warning.unwrap_or_else(|| {
                    format!(
                        "{}  {}",
                        style::tr("Recovered recording"),
                        saved.path.file_name().unwrap_or_default().to_string_lossy()
                    )
                }));
            }
            Ok(Finished::Saved(path)) => {
                if let Some(s) = &self.session
                    && let Err(e) = self.settings.remember(s.edit())
                {
                    self.notice = Some(e);
                }
                self.dialog = Some(Dialog::Done(path))
            }
            Ok(Finished::Joined(joined)) => {
                if !cancelled && let Some(s) = &mut self.session {
                    let revision = s.history.revision;
                    match joined.apply(s.model(), revision) {
                        Ok(item) => {
                            s.select(item);
                            s.commit(false);
                        }
                        Err(e) => self.notice = Some(e),
                    }
                }
            }
            Ok(Finished::Captions(cues)) => {
                if let Some(s) = &mut self.session {
                    s.model().auto_captions = cues;
                    s.model().auto_caption_settings.enabled = true;
                    s.select(super::timeline::Item::Caption(0));
                    s.commit(false);
                }
            }
            Ok(Finished::Font(target, name)) => {
                self.settings.fonts.insert(name.clone(), name.clone());
                if let Err(e) = self.settings.persist() {
                    self.notice = Some(e)
                }
                if let Some(s) = &mut self.session {
                    match target.apply(s.model(), name) {
                        Ok(()) => s.commit(false),
                        Err(e) => self.notice = Some(e),
                    }
                }
            }
            Ok(Finished::Model(path)) => {
                self.settings.model =
                    (Some(&path) != super::transcribe::managed().as_ref()).then_some(path);
                if let Err(e) = self.settings.persist() {
                    self.notice = Some(e)
                }
            }
            Ok(Finished::ModelRemoved(path)) => {
                if self.settings.model.as_ref() == Some(&path) {
                    self.settings.model = None;
                    if let Err(e) = self.settings.persist() {
                        self.notice = Some(e)
                    }
                }
            }
        }
    }
    pub fn after(&mut self, ctx: &Context, next: After) {
        match next {
            After::Exit => {
                self.closing = true;
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
            After::Library => {
                self.session = None;
                self.search.clear();
                self.refresh();
            }
            After::Open(path) => self.load(path, None),
        }
    }
    fn guard(&mut self, ctx: &Context, next: After) {
        if let Some(s) = &mut self.session {
            if s.occupied() {
                self.notice =
                    Some("Stop the voice-over and keep or discard your take first.".into());
                return;
            }
            s.playing = None;
            s.commit(false);
            if s.history.dirty() {
                self.dialog = Some(Dialog::Unsaved(next));
                return;
            }
        }
        self.after(ctx, next)
    }
    pub fn save(&mut self, save_as: bool) -> Result<bool> {
        let Some(s) = &mut self.session else {
            return Ok(false);
        };
        s.commit(false);
        let path = if let Some(p) = &s.doc.file
            && !save_as
            && extension_is(p, media::PROJECT)
        {
            p.clone()
        } else {
            let suggested = s
                .doc
                .file
                .as_ref()
                .unwrap_or(&s.doc.source.video)
                .with_extension(media::PROJECT_EXT);
            let Some(path) = picker::save(&suggested)? else {
                return Ok(false);
            };
            path
        };
        s.doc.project.res_producer_preview = s.preview.thumbnail(s.history.revision);
        s.doc.save(&path)?;
        s.history.mark_saved();
        Recent::remember(&path);
        s.notice = Some(match self.settings.remember(s.edit()) {
            Ok(()) => style::tr("Project saved.").into(),
            Err(e) => format!("Project saved. The default style could not be saved. {e}"),
        });
        Ok(true)
    }
    fn start_export(&mut self) -> Result<()> {
        let Some(s) = &mut self.session else {
            return Ok(());
        };
        s.commit(false);
        let base = s.doc.file.as_ref().unwrap_or(&s.doc.source.video);
        let ext = if s.edit().output.export_format == "gif" {
            "gif"
        } else {
            "mp4"
        };
        let name = format!(
            "{} - edited.{ext}",
            base.file_stem().unwrap_or_default().to_string_lossy()
        );
        let Some(path) = picker::save(&base.with_file_name(name))? else {
            return Ok(());
        };
        let source = s.doc.source.clone();
        let edit = s.history.current.clone();
        self.dialog = None;
        self.busy = Some(Job::start("Preparing export", move |progress| {
            export::export(&source, &edit, &path, progress).map(Finished::Saved)
        }));
        Ok(())
    }

    fn refresh(&mut self) {
        self.recent = Recent::list(&self.dir);
        self.thumbnails = super::thumbnails::Thumbnails::load(&self.recent);
        self.interrupted = quick::take::Take::library(&self.dir);
    }
    fn handle(&mut self, ctx: &Context, event: Event) -> Result<()> {
        if self.busy.is_some() {
            return Ok(());
        }
        if let Some(s) = &mut self.session {
            if s.occupied() {
                return Err("Stop the voice-over and keep or discard your take first.".into());
            }
            s.playing = None;
        }
        match event {
            Event::Open(file) => {
                if let Some(p) = match file {
                    Some(p) => Some(p),
                    None => picker::choose(Media::Any)?,
                } {
                    self.guard(ctx, After::Open(p))
                }
            }
            Event::AddVideo(relink) => {
                #[cfg(not(test))]
                let file = picker::choose(Media::Video)?;
                #[cfg(test)]
                let file = self.video_choice.take();
                if self.session.is_some()
                    && let Some(path) = file
                {
                    self.import_video(path, relink);
                }
            }
            Event::Relink(file) => {
                if let Some(video) = picker::choose(Media::Video)? {
                    self.dialog = None;
                    self.load(file, Some(video))
                }
            }
            Event::Exit => self.guard(ctx, After::Exit),
            Event::Library => self.guard(ctx, After::Library),
            Event::Save(as_new) => {
                self.save(as_new)?;
            }
            Event::Export => self.dialog = Some(Dialog::Export),
            Event::StartExport => self.start_export()?,
            Event::Settings => self.dialog = Some(Dialog::Settings),
            Event::Presets => self.dialog = Some(Dialog::Presets),
            Event::Help => self.dialog = Some(Dialog::Help),
            Event::Studio => library::start("--studio", None)?,
            Event::Quick => library::start("--quick", None)?,
            Event::Reveal(path) => library::reveal(&path)?,
            Event::Recover(take) => {
                let root = self.dir.clone();
                self.busy = Some(Job::start("Recovering video", move |progress| {
                    quick::recover(&root, &take, progress).map(Finished::Recovered)
                }));
            }
            Event::Forget(path) => {
                Recent::forget(&path)?;
                self.recent.retain(|p| p != &path);
            }
            Event::Folder => {
                if let Some(dir) = library::choose_folder()? {
                    self.dir = dir.clone();
                    self.refresh();
                    if let Some(s) = &mut self.session {
                        s.directory = dir
                    }
                }
            }
            Event::Join(item, next) => self.join(item, next)?,
            Event::Generate => self.transcribe()?,
            Event::Download => self.download_model()?,
            Event::Font(target) => {
                self.name.clear();
                self.dialog = Some(Dialog::Font(target));
            }
            Event::DownloadFont(target, input) => {
                let name = fonts::family(&input)?;
                let root = library::local().ok_or("The local font library is unavailable.")?;
                self.dialog = None;
                self.busy = Some(Job::start("Downloading font", move |progress| {
                    fonts::download(&root, &name, progress)?;
                    Ok(Finished::Font(target, name))
                }));
            }
            Event::ConfirmModelRemoval => self.dialog = Some(Dialog::DeleteModel),
            Event::RemoveModel => self.remove_model()?,
        }
        Ok(())
    }
    fn shortcuts(&mut self, ctx: &Context) {
        if self.dialog.is_some()
            || self.busy.is_some()
            || ctx.wants_keyboard_input()
            || self.session.as_ref().is_some_and(|s| s.drag.is_some())
        {
            return;
        }
        use egui::{Key, Modifiers};
        let key = |modifiers: Modifiers, k| ctx.input_mut(|i| i.consume_key(modifiers, k));
        if key(Modifiers::CTRL, Key::O) {
            self.event = Some(Event::Open(None));
            return;
        }
        if key(Modifiers::NONE, Key::F1) {
            self.event = Some(Event::Help);
            return;
        }
        let Some(s) = &mut self.session else { return };
        if key(Modifiers::CTRL | Modifiers::SHIFT, Key::S) {
            self.event = Some(Event::Save(true))
        } else if key(Modifiers::CTRL, Key::S) {
            self.event = Some(Event::Save(false))
        } else if key(Modifiers::CTRL, Key::E) {
            self.event = Some(Event::Export)
        } else if key(Modifiers::CTRL | Modifiers::SHIFT, Key::Z) || key(Modifiers::CTRL, Key::Y) {
            s.run(Command::Redo)
        } else if key(Modifiers::CTRL, Key::Z) {
            s.run(Command::Undo)
        } else if key(Modifiers::NONE, Key::Delete) || key(Modifiers::NONE, Key::Backspace) {
            s.run(Command::Delete)
        } else if key(Modifiers::NONE, Key::Escape) {
            if s.focus {
                s.focus=false;
            } else {
                s.selected = None;
                s.tab = super::session::Tab::Frame;
            }
        } else if key(Modifiers::NONE, Key::ArrowLeft) {
            s.seek(s.cursor - 1000. / s.doc.source.info.fps.max(1.))
        } else if key(Modifiers::NONE, Key::ArrowRight) {
            s.seek(s.cursor + 1000. / s.doc.source.info.fps.max(1.))
        } else if key(Modifiers::NONE, Key::Home) {
            s.seek(0.)
        } else if key(Modifiers::NONE, Key::End) {
            s.seek(s.edit().last_ms())
        } else if key(Modifiers::CTRL, Key::ArrowLeft) {
            s.run(Command::Previous)
        } else if key(Modifiers::CTRL, Key::ArrowRight) {
            s.run(Command::Next)
        } else if key(Modifiers::NONE, Key::Tab) {
            s.cycle_annotations(ctx.input(|i| i.modifiers.shift))
        } else if let Some(command) = self.settings.shortcut(ctx) {
            s.run(command)
        } else if self.settings.focus_shortcut_available() && ctx.input(|i| i.events.iter().any(|e|
            matches!(e,egui::Event::Key {key: Key::F11, pressed:true, repeat:false, modifiers,..} if modifiers.is_none())
        )) && key(Modifiers::NONE,Key::F11) {
            s.focus = !s.focus;
        }
    }
    pub fn draw(&mut self, ctx: &Context) {
        self.poll(ctx);
        if ctx.input(|i| i.viewport().close_requested()) && !self.closing {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            if self.busy.is_none() {
                self.event = Some(Event::Exit);
            } else {
                self.notice =
                    Some("Cancel the current operation or let it finish before closing.".into())
            }
        }
        if self.dialog.is_none()
            && self.busy.is_none()
            && let Some(path) =
                ctx.input(|i| i.raw.dropped_files.iter().find_map(|p| p.path.clone()))
        {
            self.event = Some(Event::Open(Some(path)));
        }
        self.shortcuts(ctx);
        let mut title = String::from("RES Producer");
        if let Some(s) = &mut self.session {
            s.tick();
            title = format!(
                "{}{} — RES Producer",
                if s.history.dirty() { "• " } else { "" },
                s.display_name()
            );
        }
        self.updates.tick(
            ctx,
            !self.closing
                && self.busy.is_none()
                && self
                    .session
                    .as_ref()
                    .is_none_or(|s| s.playing.is_none() && !s.occupied()),
        );
        ctx.send_viewport_cmd(ViewportCommand::Title(title));
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(style::canvas(ctx).bg))
            .show(ctx, |ui| {
                if self.busy.is_some() || self.dialog.is_some() {
                    ui.disable()
                }
                self.surface(ui)
            });
        if let Some(s) = &mut self.session {
            // Losing focus while dragging can end capture without a final
            // widget response. Do not leave the editor in a drag gesture.
            if s.drag.is_some() && !ctx.input(|i| i.pointer.any_down()) {
                s.drag = None;
            }
            s.commit(ctx.input(|i| i.pointer.primary_down()) || ctx.wants_keyboard_input());
            if let Some(msg) = s.notice.take() {
                self.notice = Some(msg)
            }
        }
        self.modals(ctx);
        if let Some(event) = self.event.take()
            && let Err(e) = self.handle(ctx, event)
        {
            self.notice = Some(e)
        }
        self.notification(ctx);
        if self.busy.is_some() || self.session.as_ref().is_some_and(|s| s.playing.is_some()) {
            ctx.request_repaint_after(Duration::from_millis(16))
        }
    }
}
impl eframe::App for Workspace {
    fn update(&mut self, ctx: &Context, _: &mut eframe::Frame) {
        self.draw(ctx)
    }
}

#[cfg(all(feature = "screenshots", not(test)))]
impl Workspace {
    fn fixture(&mut self, ctx: &Context) {
        use super::{session::Tab, timeline::Item};
        let mode = std::env::var("STUDIO_VIEW").unwrap_or_default();
        let Some(s) = &mut self.session else { return };
        if mode == "append" {
            let file = PathBuf::from(
                std::env::var_os("STUDIO_TEST_CLIP")
                    .expect("Set STUDIO_TEST_CLIP for the append screenshot"),
            );
            let layer = VideoLayer::open(&file).expect("test footage");
            let start = s.edit().last_ms();
            s.place_video(layer, None).unwrap();
            s.seek(start + (s.edit().last_ms() - start) * 0.32);
        } else if mode == "gap" {
            let cut = (s.map.duration * 0.24).round();
            let item = Item::Video(0);
            s.model().split(item, cut).unwrap();
            s.model().delete(item).unwrap();
            s.select(item);
            s.seek(cut + 400.);
            s.commit(false);
        } else if mode == "guide" {
            // Accept both short and long clips produced by the rehearsal.
            let scale = (s.map.duration / 19000.).min(1.);
            let e = s.model();
            e.split(Item::Video(0), 6000. * scale).unwrap();
            e.split(Item::Video(1), 12500. * scale).unwrap();
            e.add_cue(6150. * scale, "Welcome to the studio".into())
                .unwrap();
            e.auto_caption_settings.font_size = 48.;
            e.add_zoom(
                9400. * scale,
                false,
                super::model::Focus { cx: 0.62, cy: 0.42 },
            )
            .unwrap();
            e.markers = vec![6000. * scale, 12500. * scale];
            e.wallpaper = "/wallpapers/mint-current.jpg".into();
            e.padding = super::model::Padding {
                top: 9.,
                bottom: 9.,
                left: 9.,
                right: 9.,
                linked: true,
            };
            s.cursor = 7060. * scale;
            s.selected = Some(Item::Video(1));
            s.commit(false);
        } else if mode != "plain" {
            let length = s.map.duration;
            s.model()
                .split(Item::Video(0), length * 0.44)
                .expect("test movie needs a splittable clip");
            s.model()
                .add_note(length * 0.22, "figure", String::new())
                .expect("test annotation");
            let note = &mut s.model().annotation_regions[0];
            note.position.x = 75.;
            note.position.y = 28.;
            note.size.width = 14.;
            note.figure_data.arrow_direction = "up-right".into();
            note.figure_data.stroke_width = 9.;
            s.model()
                .add_cue(length * 0.30, "Welcome to RES Producer".into())
                .expect("test caption");
            s.model().auto_caption_settings.font_size = 48.;
            s.cursor = length * 0.58;
            s.selected = Some(Item::Video(1));
            s.commit(false);
        }
        match mode.as_str() {
            "export" => self.dialog = Some(Dialog::Export),
            "help" => self.dialog = Some(Dialog::Help),
            "options" => self.dialog = Some(Dialog::Settings),
            "clip" => s.tab = Tab::Clip,
            "captions" => s.select(Item::Caption(0)),
            "audio" => s.run(Command::Detach),
            "voice" => {
                s.selected = None;
                s.tab = Tab::Audio;
            }
            "camera" => s.tab = Tab::Camera,
            "cursor" => s.tab = Tab::Pointer,
            "text" => s.select(Item::Note(0)),
            _ => {}
        }
        let time = s.map.at_timeline(s.cursor);
        let size = s.edit().dimensions(&s.doc.source.info, Some([1120, 720]));
        s.preview
            .prepare(ctx, &s.doc.source, &s.history.current, time, size);
    }
}
