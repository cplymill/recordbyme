use super::*;
use eframe::egui::*;
use std::collections::HashMap;

struct Bar {
    ctx: Context,
    app: Quick,
    text: HashMap<String, Pos2>,
}
impl Bar {
    fn new() -> Self {
        let ctx = Context::default();
        let logo = ColorImage::filled([1, 1], Color32::WHITE);
        let app = Quick::new(&ctx, PathBuf::new(), logo);
        let mut bar = Bar {
            ctx,
            app,
            text: HashMap::new(),
        };
        bar.settle();
        bar
    }
    fn frame(&mut self, events: Vec<Event>) {
        let size = vec2(SIZE[0], self.app.height);
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
            events,
            ..Default::default()
        };
        let output = self.ctx.run(input, |ctx| self.app.draw(ctx));
        self.text = output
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
    fn click(&mut self, pos: Pos2) {
        for pressed in [true, false] {
            self.frame(vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    pressed,
                    button: PointerButton::Primary,
                    modifiers: Modifiers::NONE,
                },
            ])
        }
        self.settle()
    }
    fn label(&self, name: &str) -> Pos2 {
        *self
            .text
            .get(name)
            .unwrap_or_else(|| panic!("Missing {name} in {:?}", self.text.keys()))
    }
}
#[test]
fn update_highlights_the_gear_without_opening_or_resizing_the_toolbar() {
    let mut b = Bar::new();
    b.ctx
        .style_mut(|s| s.scroll_animation = eframe::egui::style::ScrollAnimation::none());
    b.app.updates.simulate_update();
    b.settle();
    assert!(b.app.panel.is_none());
    assert_eq!(b.app.height, SIZE[1]);
    b.label("Record");
    b.click(b.label(egui_phosphor::regular::ARROW_DOWN));
    assert_eq!(b.app.panel, Some(Panel::Settings));
    b.label("Download installer");
    b.click(b.label("Skip this version"));
    assert!(!b.app.updates.available());
}

#[test]
fn recording_requires_a_source_and_audio_and_camera_are_opt_in() {
    let mut b = Bar::new();
    assert_eq!(b.app.height, SIZE[1]);
    b.click(b.label("Record"));
    assert_eq!(b.app.panel, Some(Panel::Source));
    b.label("Displays");
    b.label("Windows");
    assert!(b.app.recorder.is_none() && b.app.live.is_none());
    for (label, panel) in [
        ("Sound", Panel::Sound),
        ("Mic", Panel::Microphone),
        ("Camera", Panel::Camera),
    ] {
        b.click(b.label(label));
        assert_eq!(b.app.panel, Some(panel));
        b.click(b.label("Off"));
        assert!(b.app.panel.is_none());
        assert_eq!(b.app.height, SIZE[1]);
    }
    assert!(b.app.audio.iter().all(Option::is_none));
    assert!(b.app.camera.is_none() && b.app.preview.is_none());
}
#[test]
fn choosing_mic_processing_does_not_turn_on_capture() {
    let mut b = Bar::new();
    b.click(b.label("Mic"));
    b.click(b.label("Turn all off"));
    assert_eq!(b.app.settings.cleanup, audio::Cleanup::OFF);
    b.click(b.label("Reduce background noise"));
    b.click(b.label("Even out voice volume"));
    b.click(b.label("Reduce speaker echo"));
    let opts = b.app.settings.cleanup;
    assert!(opts.noise_suppression && opts.echo_cancellation && opts.auto_gain_control);
    assert!(b.app.audio.iter().all(Option::is_none));
    assert!(b.app.live.is_none());
}
#[test]
fn countdown_resolution_and_frame_rate_controls_change_the_capture_request() {
    let mut b = Bar::new();
    b.click(b.label("3 s"));
    b.click(b.label("5 seconds"));
    assert_eq!(b.app.settings.delay, 5);
    b.click(b.label(egui_phosphor::regular::GEAR_SIX));
    assert_eq!(b.app.panel, Some(Panel::Settings));
    b.click(b.label("1080p"));
    b.click(b.label("60 fps"));
    assert_eq!((b.app.settings.height, b.app.settings.fps), (1080, 60));
    assert!(b.app.settings.protected && b.app.settings.edit_after);
    b.click(b.label("Open the editor after recording"));
    assert!(!b.app.settings.edit_after);
    b.click(b.label(egui_phosphor::regular::GEAR_SIX));
    assert_eq!(b.app.height, SIZE[1]);
}

#[test]
fn compact_controls_are_named_in_every_language() {
    use crate::style::{LANGUAGES, set_language, tr};
    let mut b = Bar::new();
    for language in 0..LANGUAGES.len() {
        set_language(language);
        b.settle();
        for label in ["Sound", "Mic", "Camera", "Record", "Studio", "Prompter"] {
            b.label(tr(label));
        }
        b.click(b.label(egui_phosphor::regular::GEAR_SIX));
        for label in [
            "Video size",
            "Recording",
            "Editor & library",
            "Open video or project",
            "Recordings folder",
            "Change folder…",
            "1080p",
            "60 fps",
        ] {
            b.label(tr(label));
        }
        b.click(b.label(egui_phosphor::regular::GEAR_SIX));
        b.click(b.label("3 s"));
        for delay in ["No delay", "3 seconds", "5 seconds", "10 seconds"] {
            b.label(tr(delay));
        }
        b.click(b.label(tr("3 seconds")));
        assert!(b.app.live.is_none() && b.app.preview.is_none());
    }
    set_language(0);
}

#[test]
fn prompter_uses_no_additional_toolbar_space_and_never_starts_a_take() {
    let mut b = Bar::new();
    assert_eq!(SIZE, [804., 78.]);
    b.click(b.label("Prompter"));
    assert!(b.app.prompter.is_open());
    assert!(b.app.panel.is_none());
    assert!(b.app.live.is_none() && b.app.recorder.is_none());
    assert_eq!(b.app.height, SIZE[1]);
    b.label("Record");
    b.label("Camera");
    b.label("Studio");
}

#[test]
fn ctrl_p_opens_the_prompter_but_the_recording_pause_shortcut_does_not() {
    let mut b = Bar::new();
    let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
    for modifiers in [ctrl | Modifiers::ALT, ctrl] {
        for pressed in [true, false] {
            b.frame(vec![Event::Key {
                key: Key::P,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers,
            }]);
        }
        assert_eq!(b.app.prompter.is_open(), !modifiers.alt);
    }
}
