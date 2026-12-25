//! Exercise the real editor on an in-memory egui viewport and a local
//! synthetic movie. Nothing opens on the desktop or touches the user's data.
use super::{
    project::Document,
    tests::sample,
    workspace::{After, Dialog, Workspace},
};
use eframe::egui::*;
use std::time::{Duration, Instant};

struct Editor {
    ctx: Context,
    app: Workspace,
    size: Vec2,
    labels: Vec<(String, Pos2)>,
}
impl Editor {
    fn new(root: &std::path::Path, size: Vec2) -> Self {
        let ctx = Context::default();
        let app = Workspace::new(
            &ctx,
            root.into(),
            ColorImage::filled([1, 1], Color32::WHITE),
            None,
        );
        let mut e = Self {
            ctx,
            app,
            size,
            labels: vec![],
        };
        e.settle();
        e
    }
    fn frame(&mut self, events: Vec<Event>) {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
            events,
            ..Default::default()
        };
        let out = self.ctx.run(input, |ctx| self.app.draw(ctx));
        self.labels = out
            .shapes
            .into_iter()
            .filter_map(|item| {
                if let Shape::Text(t) = item.shape
                    && item
                        .clip_rect
                        .expand(2.)
                        .contains_rect(t.visual_bounding_rect())
                {
                    Some((
                        t.galley.text().to_owned(),
                        t.visual_bounding_rect().center(),
                    ))
                } else {
                    None
                }
            })
            .collect();
    }
    fn settle(&mut self) {
        for _ in 0..3 {
            self.frame(vec![]);
        }
    }
    fn key(&mut self, key: Key, modifiers: Modifiers) {
        for pressed in [true, false] {
            self.frame(vec![Event::Key {
                key,
                modifiers,
                pressed,
                repeat: false,
                physical_key: None,
            }]);
        }
    }
    fn find(&self, name: &str) -> Pos2 {
        self.labels
            .iter()
            .find(|(s, _)| s == name || s.split("  ").any(|label| label == name))
            .unwrap_or_else(|| panic!("Invisible {name}: {:?}", self.labels))
            .1
    }
    fn click(&mut self, name: &str) {
        self.click_at(self.find(name));
    }
    fn click_at(&mut self, pos: Pos2) {
        for pressed in [true, false] {
            self.frame(vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ]);
        }
        self.settle()
    }
    fn session(&self) -> &super::session::Session {
        self.app.session.as_ref().unwrap()
    }
}

#[test]
fn hover_to_add_caption_previews_the_available_space_and_respects_the_switch() {
    let dir = tempfile::tempdir().unwrap();
    let video = sample(dir.path());
    let mut editor = Editor::new(dir.path(), vec2(1320., 830.));
    let mut doc = Document::open(&video, None).unwrap();
    doc.project
        .editor
        .add_cue(1500., "Existing".into())
        .unwrap();
    editor.app.session = Some(super::session::Session::new(&editor.ctx, doc, dir.path()));
    editor.settle();
    let y = editor
        .labels
        .iter()
        .find(|(label, p)| label == "Captions" && p.y > editor.size.y * 0.65)
        .unwrap()
        .1
        .y;
    let point = pos2(392., y);
    editor.frame(vec![Event::PointerMoved(point)]);
    editor.find("+ Caption");
    assert_eq!(editor.session().edit().auto_captions.len(), 1);
    editor.click_at(point);
    let cues = &editor.session().edit().auto_captions;
    assert_eq!(cues.len(), 2);
    assert_eq!(cues[1].span.start_ms, editor.session().cursor);
    assert_eq!(cues[1].span.end_ms, 1500.);
    editor.click_at(point + vec2(35., 0.));
    assert_eq!(editor.session().edit().auto_captions.len(), 2);
    editor.key(Key::Z, Modifiers::CTRL);
    editor.settle();
    assert_eq!(editor.session().edit().auto_captions.len(), 1);
    editor
        .app
        .session
        .as_mut()
        .unwrap()
        .model()
        .auto_caption_settings
        .timeline_quick_add = false;
    editor.settle();
    editor.frame(vec![Event::PointerMoved(point)]);
    assert!(!editor.labels.iter().any(|(text, _)| text == "+ Caption"));
    editor.click_at(point);
    assert_eq!(editor.session().edit().auto_captions.len(), 1);
}

#[test]
fn load_cut_undo_save_reopen_and_guard_close() {
    let dir = tempfile::tempdir().unwrap();
    let video = sample(dir.path());
    let path = video.with_extension("recordly");
    let mut doc = Document::open(&video, None).unwrap();
    doc.save(&path).unwrap();
    let mut e = Editor::new(dir.path(), vec2(1320., 830.));
    e.app.event = Some(super::workspace::Event::Open(Some(path.clone())));
    e.frame(vec![]);
    let start = Instant::now();
    while e.app.busy.is_some() {
        assert!(start.elapsed() < Duration::from_secs(20));
        std::thread::sleep(Duration::from_millis(8));
        e.frame(vec![]);
    }
    e.settle();
    assert!(e.app.session.is_some(), "{:?}", e.app.notice);
    e.app.session.as_mut().unwrap().seek(950.);
    e.key(Key::C, Modifiers::NONE);
    assert_eq!(e.session().edit().clip_regions.len(), 2);
    assert!(e.session().history.dirty());
    e.key(Key::Z, Modifiers::CTRL);
    assert_eq!(e.session().edit().clip_regions.len(), 1);
    assert!(!e.session().history.dirty());
    e.key(Key::Y, Modifiers::CTRL);
    e.key(Key::S, Modifiers::CTRL);
    assert!(!e.session().history.dirty());
    let saved = Document::open(&path, None).unwrap();
    assert_eq!(saved.project.editor.clip_regions.len(), 2);
    e.key(Key::A, Modifiers::NONE);
    assert_eq!(e.session().edit().annotation_regions.len(), 1);
    e.app.event = Some(super::workspace::Event::Exit);
    e.settle();
    assert!(matches!(e.app.dialog, Some(Dialog::Unsaved(After::Exit))));
    e.click("Cancel");
    assert!(e.app.dialog.is_none() && !e.app.closing);
    e.app.event = Some(super::workspace::Event::Library);
    e.settle();
    e.click("Discard changes");
    assert!(e.app.session.is_none());
    assert!(video.is_file() && path.is_file());
}

#[test]
fn narration_cleanup_can_be_changed_without_creating_an_edit_or_a_take() {
    let dir = tempfile::tempdir().unwrap();
    let video = sample(dir.path());
    let mut e = Editor::new(dir.path(), vec2(1410., 960.));
    let doc = Document::open(&video, None).unwrap();
    let mut session = super::session::Session::new(&e.ctx, doc, dir.path());
    session.tab = super::session::Tab::Audio;
    session.selected = None;
    e.app.session = Some(session);
    e.settle();
    e.click("Turn all off");
    assert_eq!(e.session().cleanup, crate::audio::Cleanup::OFF);
    e.click("Reduce speaker echo");
    assert!(e.session().cleanup.echo_cancellation);
    assert!(!e.session().cleanup.auto_gain_control);
    assert!(e.session().recording.is_none() && e.session().take.is_none());
    assert!(!e.session().history.dirty());
}
#[test]
fn compact_and_wide_layout_offer_export_without_obscuring_cancel() {
    let dir = tempfile::tempdir().unwrap();
    let video = sample(dir.path());
    for size in [vec2(960., 640.), vec2(1320., 830.)] {
        let mut e = Editor::new(dir.path(), size);
        let doc = Document::open(&video, None).unwrap();
        e.app.session = Some(super::session::Session::new(&e.ctx, doc, dir.path()));
        e.settle();
        e.find("Add layer");
        e.click("Export");
        assert!(matches!(e.app.dialog, Some(Dialog::Export)));
        e.find("Export MP4…");
        e.click("60 fps");
        assert_eq!(e.session().edit().output.frame_rate(), 60);
        e.click("GIF animation");
        e.find("Silent animation");
        e.find("Export GIF…");
        e.click("25 fps");
        assert_eq!(e.session().edit().output.frame_rate(), 25);
        e.click("MP4 video");
        assert_eq!(e.session().edit().output.frame_rate(), 60);
        e.click("Cancel");
        assert!(e.app.dialog.is_none());
        e.key(Key::F1, Modifiers::NONE);
        e.settle();
        e.click("Got it");
    }
}

#[test]
fn named_tools_and_focus_mode_keep_selection_and_custom_keys() {
    use super::session::{Session, Tab};
    let dir = tempfile::tempdir().unwrap();
    let video = sample(dir.path());
    let mut e = Editor::new(dir.path(), vec2(1320., 830.));
    let doc = Document::open(&video, None).unwrap();
    e.app.session = Some(Session::new(&e.ctx, doc, dir.path()));
    e.settle();
    e.click("Clip");
    assert_eq!(e.session().tab, Tab::Clip);
    let selection = e.session().selected;
    assert!(selection.is_some());
    e.key(Key::F11, Modifiers::NONE);
    assert!(e.session().focus);
    assert!(!e.labels.iter().any(|(s, _)| s == "Add layer"));
    e.key(Key::Escape, Modifiers::NONE);
    assert!(!e.session().focus);
    assert_eq!(e.session().tab, Tab::Clip);
    assert_eq!(e.session().selected, selection);
    e.click("Canvas");
    e.app.session.as_mut().unwrap().seek(900.);
    e.settle();
    let initial = e.session().edit().clip_regions.len();
    e.click("Split");
    assert_eq!(e.session().edit().clip_regions.len(), initial + 1);
    e.key(Key::Z, Modifiers::CTRL);
    assert_eq!(e.session().edit().clip_regions.len(), initial);
    e.app.settings.assign(1, Key::F11, Modifiers::NONE).unwrap();
    e.key(Key::F11, Modifiers::NONE);
    assert!(!e.session().focus);
    assert_eq!(e.session().edit().clip_regions.len(), initial + 1);
}

#[test]
fn compact_toolbar_adds_real_text_layers_in_every_language() {
    use crate::style::{LANGUAGES, set_language, tr};
    let dir = tempfile::tempdir().unwrap();
    let video = sample(dir.path());
    let mut e = Editor::new(dir.path(), vec2(960., 640.));
    let doc = Document::open(&video, None).unwrap();
    e.app.session = Some(super::session::Session::new(&e.ctx, doc, dir.path()));
    for (language, (code, _)) in LANGUAGES.iter().enumerate() {
        set_language(language);
        e.settle();
        e.find(tr("Presets"));
        e.find(tr("Export"));
        e.find(tr("Fit"));
        e.click(tr("Add layer"));
        e.click(tr("Text"));
        assert_eq!(e.session().edit().annotation_regions.len(), 1, "{code}");
        let revision = e.session().history.revision;
        e.key(Key::Z, Modifiers::CTRL);
        e.settle();
        assert!(
            e.session().edit().annotation_regions.is_empty(),
            "{code} revision {revision} -> {} focus {:?}",
            e.session().history.revision,
            e.ctx.memory(|m| m.focused())
        );
    }
    set_language(0);
}

#[test]
fn join_from_the_inspector_commits_once_for_both_video_and_audio() {
    use super::{
        session::{Command, Session},
        timeline::Item,
    };
    let dir = tempfile::tempdir().unwrap();
    let video = sample(dir.path());
    let doc = Document::open(&video, None).unwrap();
    let mut e = Editor::new(dir.path(), vec2(1320., 930.));
    let mut s = Session::new(&e.ctx, doc, dir.path());
    s.seek(800.);
    s.run(Command::Split);
    e.app.session = Some(s);
    e.settle();
    e.click("Join next");
    assert_eq!(e.session().edit().clip_regions.len(), 1);
    e.key(Key::Z, Modifiers::CTRL);
    assert_eq!(e.session().edit().clip_regions.len(), 2);
    e.key(Key::Y, Modifiers::CTRL);
    let s = e.app.session.as_mut().unwrap();
    s.select(Item::Video(0));
    s.run(Command::Detach);
    s.run(Command::Split);
    s.select(Item::Audio(1));
    s.model().audio_regions[1].gain.volume = 0.5;
    s.commit(false);
    e.settle();
    let before = e.session().edit().audio_regions.clone();
    e.click("Join previous");
    let start = Instant::now();
    while e.app.busy.is_some() {
        assert!(start.elapsed() < Duration::from_secs(20));
        std::thread::sleep(Duration::from_millis(8));
        e.frame(vec![]);
    }
    let result = &e.session().edit().audio_regions;
    assert_eq!(result.len(), 1, "{:?}", e.app.notice);
    assert_eq!(result[0].span.duration(), 2000.);
    assert!(std::path::Path::new(&result[0].audio_path).is_file());
    assert!(result[0].audio_path.contains("Joined-"));
    e.key(Key::Z, Modifiers::CTRL);
    assert_eq!(e.session().edit().audio_regions, before);
    e.key(Key::Y, Modifiers::CTRL);
    assert_eq!(e.session().edit().audio_regions.len(), 1);
}
