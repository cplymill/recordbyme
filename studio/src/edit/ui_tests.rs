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
    fn drag(&mut self, from: Pos2, to: Pos2) {
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        self.frame(vec![Event::PointerMoved(from), button(from, true)]);
        // Include a fast initial move and a final change on mouse-up.
        self.frame(vec![Event::PointerMoved(from.lerp(to, 0.5))]);
        self.frame(vec![Event::PointerMoved(from.lerp(to, 0.92))]);
        self.frame(vec![Event::PointerMoved(to), button(to, false)]);
        self.settle();
    }

    // Only replace the OS chooser. The click, handler, import, job
    // completion and history all run in the real editor.
    fn pick_video(&mut self, button: &str, path: std::path::PathBuf) {
        self.app.video_choice = Some(path);
        self.click(crate::style::tr(button));
        assert!(self.app.video_choice.is_none());
        self.finish_job();
    }

    fn finish_job(&mut self) {
        let start = Instant::now();
        while self.app.busy.is_some() {
            assert!(start.elapsed() < Duration::from_secs(20));
            std::thread::sleep(Duration::from_millis(8));
            self.frame(vec![]);
        }
        self.settle();
    }
    fn session(&self) -> &super::session::Session {
        self.app.session.as_ref().unwrap()
    }
}

#[test]
fn editor_update_badge_opens_preferences_without_starting_a_download() {
    let dir = tempfile::tempdir().unwrap();
    let mut e = Editor::new(dir.path(), vec2(960., 640.));
    e.ctx
        .style_mut(|s| s.scroll_animation = eframe::egui::style::ScrollAnimation::none());
    e.app.updates.simulate_update();
    e.settle();
    assert!(e.app.dialog.is_none());
    e.click("Update available");
    assert!(matches!(e.app.dialog, Some(Dialog::Settings)));
    e.find("Download installer");
    e.click("Include preview releases");
    assert!(!e.app.updates.available());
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
    e.finish_job();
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
        e.find(tr("Append video"));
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
    e.finish_job();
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

#[test]
fn drag_the_remaining_video_back_to_zero_without_restoring_the_deleted_front() {
    use super::{session::Session, timeline::Item};
    let dir = tempfile::tempdir().unwrap();
    let video = sample(dir.path());
    for size in [vec2(960., 640.), vec2(1320., 830.)] {
        let mut e = Editor::new(dir.path(), size);
        let doc = Document::open(&video, None).unwrap();
        e.app.session = Some(Session::new(&e.ctx, doc, dir.path()));
        e.settle();
        e.app.session.as_mut().unwrap().seek(500.);
        e.key(Key::C, Modifiers::NONE);
        e.settle();
        let y = e.find("Video").y;
        let point = |fraction| pos2(111. + (size.x - 126.) * fraction, y);
        e.click_at(point(0.1));
        e.key(Key::Delete, Modifiers::NONE);
        e.settle();
        let before = e.session().edit().clone();
        assert_eq!(before.clip_regions.len(), 1);
        assert_eq!(before.clip_regions[0].span.start_ms, 500.);
        e.drag(point(0.61), point(0.31));
        let clip = &e.session().edit().clip_regions[0];
        assert_eq!(clip.span.start_ms, 0.);
        assert_eq!(clip.span.duration(), before.clip_regions[0].span.duration());
        assert_eq!(clip.source_at(0.), 500.);
        assert_eq!(e.session().selected, Some(Item::Video(0)));
        e.key(Key::Z, Modifiers::CTRL);
        assert_eq!(e.session().edit(), &before, "A drag must undo in one step");
        e.key(Key::Y, Modifiers::CTRL);
        e.settle();
        assert_eq!(e.session().edit().clip_regions[0].span.start_ms, 0.);
        // A handle trims, and dragging the ruler still scrubs.
        e.drag(point(0.) + vec2(3., 0.), point(0.12));
        let clip = &e.session().edit().clip_regions[0];
        assert!(clip.span.start_ms > 100.);
        assert_eq!(clip.source_start(), 500. + clip.span.start_ms);
        let trimmed = e.session().edit().clone();
        let ruler = e
            .labels
            .iter()
            .find(|(text, p)| text == "00.000" && p.y < y && y - p.y < 55.)
            .unwrap()
            .1
            .y;
        e.drag(pos2(point(0.8).x, ruler), pos2(point(0.4).x, ruler));
        assert_eq!(e.session().edit(), &trimmed);
        assert!((e.session().cursor - 0.4 * trimmed.last_ms()).abs() < 2.);
        e.click("Close gap before clip");
        let clip = &e.session().edit().clip_regions[0];
        assert_eq!(clip.span.start_ms, 0.);
        assert_eq!(clip.source_start(), trimmed.clip_regions[0].source_start());
        e.key(Key::Z, Modifiers::CTRL);
        assert_eq!(e.session().edit(), &trimmed);
    }
}

#[test]
fn append_button_adds_independent_rows_and_keeps_the_project_on_import_failure() {
    use super::{session::Session, timeline::Item};
    use crate::rehearsal::fixture;
    let dir = tempfile::tempdir().unwrap();
    let video = sample(dir.path());
    let mut e = Editor::new(dir.path(), vec2(1320., 880.));
    let doc = Document::open(&video, None).unwrap();
    e.app.session = Some(Session::new(&e.ctx, doc, dir.path()));
    e.settle();
    let original = e.session().edit().clone();
    let end = original.last_ms();
    e.click("Append video"); // Cancelling the chooser does nothing.
    assert!(e.app.busy.is_none() && !e.session().history.dirty());
    e.pick_video("Append video", fixture("delayed.mov"));
    assert_eq!(
        e.session().selected,
        Some(Item::VideoLayer(0)),
        "{:?}",
        e.app.notice
    );
    assert_eq!(e.session().cursor, end);
    assert!(e.session().edit().video_layers[0].has_audio);
    assert!(e.session().history.dirty());
    let linked = e.session().edit().clone();
    e.pick_video("Relink video file", video);
    assert_eq!(e.session().edit().video_layers.len(), 1);
    assert_ne!(
        e.session().edit().video_layers[0].video_path,
        linked.video_layers[0].video_path
    );
    e.key(Key::Z, Modifiers::CTRL);
    assert_eq!(e.session().edit(), &linked);
    e.settle();
    let y = e.find("Video 2").y;
    let first = e.session().edit().clone();
    assert_eq!(first.video_layers[0].span.start_ms, end);
    e.drag(pos2(960., y), pos2(335., y));
    let moved = e.session().edit();
    assert_eq!(moved.video_layers[0].span.start_ms, 0.);
    assert_eq!(moved.clip_regions, original.clip_regions);
    e.key(Key::Z, Modifiers::CTRL);
    assert_eq!(e.session().edit(), &first);
    e.settle();
    e.pick_video("Append video", fixture("portrait.mp4"));
    e.find("Video 3");
    let second = e.session().edit().clone();
    assert_eq!(second.video_layers[1].span.start_ms, first.last_ms());
    assert_eq!(second.video_layers[1].track_index, 1);
    assert_eq!(second.video_layers[0], first.video_layers[0]);
    assert!(!second.video_layers[1].has_audio);
    e.pick_video("Append video", dir.path().join("missing.mp4"));
    assert!(e.app.notice.is_some());
    assert_eq!(e.session().edit(), &second);
    e.key(Key::Z, Modifiers::CTRL);
    assert_eq!(e.session().edit(), &first);
    e.key(Key::Z, Modifiers::CTRL);
    assert_eq!(e.session().edit(), &original);
    assert!(!e.session().history.dirty());
}

#[test]
fn split_and_rejoin_a_video_layer_only_if_the_settings_match() {
    use super::{model::VideoLayer, session::Session, timeline::Item};
    let dir = tempfile::tempdir().unwrap();
    let video = sample(dir.path());
    let doc = Document::open(&video, None).unwrap();
    let mut e = Editor::new(dir.path(), vec2(1320., 880.));
    let mut s = Session::new(&e.ctx, doc, dir.path());
    s.place_video(VideoLayer::open(&video).unwrap(), None)
        .unwrap();
    let first = s.edit().clone();
    s.seek(s.cursor + 700.);
    e.app.session = Some(s);
    e.settle();
    e.key(Key::C, Modifiers::NONE);
    e.settle();
    let split = e.session().edit().clone();
    assert_eq!(split.video_layers.len(), 2);
    assert_eq!(split.video_layers[1].source_offset_ms, 700.);
    e.click("Join next");
    assert_eq!(e.session().edit(), &first);
    e.key(Key::Z, Modifiers::CTRL);
    assert_eq!(e.session().edit(), &split);
    let s = e.app.session.as_mut().unwrap();
    s.model().video_layers[1].size = 72.;
    assert!(s.edit().join_pair(Item::VideoLayer(0), true).is_none());
}

#[test]
fn drag_overlay_to_the_edge_of_the_preview_without_moving_the_cut() {
    use super::{model::VideoLayer, session::Session};
    let dir = tempfile::tempdir().unwrap();
    let video = sample(dir.path());
    let mut e = Editor::new(dir.path(), vec2(1320., 830.));
    let mut s = Session::new(&e.ctx, Document::open(&video, None).unwrap(), dir.path());
    let mut overlay = VideoLayer::open(&video).unwrap();
    overlay.size = 48.;
    s.place_video(overlay, None).unwrap();
    let before = s.edit().clone();
    e.app.session = Some(s);
    e.settle();
    e.drag(pos2(860., 305.), pos2(1250., 85.));
    let layer = &e.session().edit().video_layers[0];
    assert_eq!((layer.position.x, layer.position.y), (100., 0.));
    assert_eq!(layer.span, before.video_layers[0].span);
    e.key(Key::Z, Modifiers::CTRL);
    assert_eq!(e.session().edit(), &before);
}
