//! Headless egui checks. Drive the real controls through pointer and key
//! events, without opening a camera, reading a key or starting a stream.
use crate::{
    app::{Dialog, Studio},
    capture::Pixels,
    destination::Platform,
    scene::{Placement, Scene},
};
use eframe::{App, egui::*};

struct Screen {
    studio: Studio,
    ctx: Context,
    size: Vec2,
    labels: Vec<(String, Pos2)>,
    program: Option<Rect>,
    drop: Option<std::path::PathBuf>,
}
impl Screen {
    fn new(width: f32, height: f32) -> Self {
        let ctx = Context::default();
        let logo = ColorImage::new([1, 1], vec![Color32::WHITE]);
        let studio = Studio::new(&ctx, Default::default(), false, logo);
        let mut screen = Self {
            studio,
            ctx,
            size: vec2(width, height),
            labels: vec![],
            program: None,
            drop: None,
        };
        screen.settle();
        screen
    }
    fn frame(&mut self, events: Vec<Event>) {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
            events,
            dropped_files: self
                .drop
                .take()
                .map(|path| DroppedFile {
                    path: Some(path),
                    ..Default::default()
                })
                .into_iter()
                .collect(),
            ..Default::default()
        };
        let output = self.ctx.run(input, |ctx| {
            self.studio.update(ctx, &mut eframe::Frame::_new_kittest())
        });
        self.program = self.studio.texture.as_ref().and_then(|texture| {
            output.shapes.iter().find_map(|item| match &item.shape {
                Shape::Mesh(mesh) if mesh.texture_id == texture.id() => Some(mesh.calc_bounds()),
                _ => None,
            })
        });
        self.labels = output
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
    fn press(&mut self, pos: Pos2, pressed: bool) {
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
    fn click(&mut self, label: &str) {
        self.settle();
        let pos = self
            .labels
            .iter()
            .rev()
            .find(|(text, _)| text == label)
            .unwrap_or_else(|| panic!("Missing {label}"))
            .1;
        assert!(
            Rect::from_min_size(Pos2::ZERO, self.size).contains(pos),
            "{label} off screen at {pos:?} in {:?}",
            self.size
        );
        self.frame(vec![Event::PointerMoved(pos)]);
        self.press(pos, true);
        self.press(pos, false);
        self.settle();
    }
    fn key(&mut self, key: Key) {
        for pressed in [true, false] {
            self.frame(vec![Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: Modifiers::NONE,
            }]);
        }
    }
    fn drag(&mut self, from: Pos2, to: Pos2) {
        self.frame(vec![Event::PointerMoved(from)]);
        self.press(from, true);
        self.frame(vec![Event::PointerMoved(to)]);
        self.press(to, false);
    }
}

#[test]
fn drag_center_and_resize_handle_change_the_program_in_place() {
    let mut screen = Screen::new(1160., 755.);
    let p = &mut screen.studio.engine.program;
    p.scene = Scene::Together;
    p.placement = Placement {
        x: 0.5,
        y: 0.5,
        size: 0.25,
    };
    let frame = || Pixels {
        width: 320,
        height: 180,
        bgra: [20, 44, 120, 255].repeat(320 * 180),
    };
    p.camera.set(frame());
    p.screen.set(frame());
    screen.settle();
    let output = screen.program.unwrap();
    let center = output.center();
    let delta = output.size() * vec2(0.11, 0.082);
    screen.drag(center, center + delta);
    let moved = screen.studio.engine.program.placement;
    assert!(
        (moved.x - 0.647).abs() < 0.01 && (moved.y - 0.609).abs() < 0.01,
        "{moved:?}"
    );
    assert_eq!(moved.size, 0.25);
    let grip = center + delta + output.size() * 0.125 - Vec2::splat(8.);
    screen.drag(grip, grip + output.size() * 0.055);
    let size = screen.studio.engine.program.placement.size;
    assert!(size > 0.29 && size < 0.33, "got {size}");
    screen.key(Key::F4);
    assert_eq!(screen.studio.engine.program.scene, Scene::Break);
    screen.key(Key::F2);
    assert_eq!(screen.studio.engine.program.scene, Scene::Together);
}

#[test]
fn focus_enlarges_the_preview_and_keeps_audio_and_live_confirmation_reachable() {
    let mut screen = Screen::new(900., 596.);
    screen.click("Use avatar");
    assert_eq!(screen.studio.dialog, Some(Dialog::Avatar));
    screen.click("Use avatar");
    for _ in 0..400 {
        screen.frame(vec![]);
        if screen.program.is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(8));
    }
    let before = screen
        .program
        .expect("Avatar renderer did not submit a preview");
    screen.click(egui_phosphor::regular::ARROWS_OUT);
    assert!(screen.studio.focus);
    let after = screen.program.unwrap();
    assert!(after.width() > before.width() && after.height() > before.height());
    assert!(screen.labels.iter().any(|(s, _)| s == "Record"));
    assert!(!screen.labels.iter().any(|(s, _)| s == "Destinations"));
    screen.click(egui_phosphor::regular::MICROPHONE_SLASH);
    assert_eq!(screen.studio.dialog, Some(Dialog::Device(1)));
    screen.key(Key::F11);
    assert!(screen.studio.focus);
    screen.key(Key::Escape);
    assert!(screen.studio.focus);
    screen.click("Go live");
    assert_eq!(screen.studio.dialog, Some(Dialog::Live));
    assert!(!screen.studio.engine.active());
    screen.key(Key::Escape);
    screen.key(Key::F4);
    assert_eq!(screen.studio.engine.program.scene, Scene::Break);
    screen.key(Key::Escape);
    assert!(!screen.studio.focus);
    screen.key(Key::F11);
    assert!(screen.studio.focus);
    screen.click(egui_phosphor::regular::ARROWS_IN);
    assert!(!screen.studio.focus);
}

#[test]
fn update_notice_opens_the_installer_controls_only_on_click() {
    use crate::style::tr;
    for (width, height, target) in [
        (1160., 755., tr("Update available")),
        (900., 596., egui_phosphor::regular::ARROW_DOWN),
    ] {
        let mut screen = Screen::new(width, height);
        screen.ctx.style_mut(|style| {
            style.scroll_animation = eframe::egui::style::ScrollAnimation::none()
        });
        screen.studio.updates.simulate_update();
        screen.settle();
        assert!(screen.studio.dialog.is_none());
        assert!(screen.labels.iter().any(|(text, _)| text == tr("Go live")));
        assert!(screen.labels.iter().any(|(text, _)| text == tr("Record")));
        screen.click(target);
        assert_eq!(screen.studio.dialog, Some(Dialog::Settings));
        screen.click(tr("Remind me later"));
        assert!(!screen.studio.updates.available());
    }
}

#[test]
fn update_notice_waits_until_the_recording_is_saved() {
    use crate::{encoder::Quality, style::tr};
    use std::time::{Duration, Instant};

    let dir = tempfile::tempdir().unwrap();
    let mut screen = Screen::new(1160., 755.);
    screen.studio.engine.dir = dir.path().to_owned();
    screen.studio.engine.quality = Quality::new(320, 180, 30, 600);
    screen.studio.engine.switch(Scene::Break);
    screen.studio.updates.simulate_update();
    let visible = |s: &Screen| s.labels.iter().any(|(t, _)| t == tr("Update available"));
    screen.settle();
    assert!(visible(&screen));
    screen.click(tr("Record"));
    assert!(screen.studio.engine.active());
    let start = Instant::now();
    while screen.studio.engine.active() {
        assert!(start.elapsed() < Duration::from_secs(15));
        assert!(screen.studio.dialog.is_none());
        assert!(!visible(&screen) && !screen.studio.updates.available());
        assert!(!screen.labels.iter().any(|(s, _)| s == tr("Change folder…")));
        if let Some(task) = screen.studio.engine.recording()
            && !task.stopping()
            && task
                .started
                .is_some_and(|t| t.elapsed() >= Duration::from_millis(350))
        {
            screen.studio.record();
        }
        std::thread::sleep(Duration::from_millis(15));
        screen.frame(vec![]);
    }
    screen.settle();
    assert!(visible(&screen) && screen.studio.dialog.is_none());
    crate::rehearsal::check_movie(screen.studio.engine.last.as_ref().unwrap());
}

#[test]
fn about_shows_the_windows_features_and_accessible_license() {
    use crate::style::{LANGUAGES, set_language, tr};
    for i in 0..LANGUAGES.len() {
        let mut screen = Screen::new(1160., 755.);
        screen.ctx.style_mut(|style| {
            style.scroll_animation = eframe::egui::style::ScrollAnimation::none()
        });
        screen.studio.show(Dialog::Settings);
        screen.studio.updates.simulate_update();
        set_language(i);
        screen.settle();
        for label in ["About and updates", "Update available"] {
            assert!(
                screen.labels.iter().any(|(s, _)| s == tr(label)),
                "missing {label} in language {i}"
            );
        }
        screen.click(tr("About and updates"));
        screen.settle();
        for text in [
            "RES Producer for Windows is a complete Rust rewrite.",
            "Stream to YouTube and Twitch together, switch scenes and animate a custom avatar.",
        ] {
            if i != 0 {
                assert_ne!(tr(text), text, "untranslated {text} in language {i}");
            }
            assert!(
                screen.labels.iter().any(|(s, _)| s == tr(text)),
                "missing {text} in language {i}"
            );
        }
        for text in ["AGPL-3.0-only", tr("License"), tr("Source code")] {
            assert!(
                screen.labels.iter().any(|(s, _)| s.contains(text)),
                "missing {text} in language {i}"
            );
        }
        screen.click(tr("License"));
        screen.settle();
        assert!(
            screen
                .labels
                .iter()
                .any(|(s, _)| s == "GNU AFFERO GENERAL PUBLIC LICENSE")
        );
    }
    set_language(0);
}

#[test]
fn output_settings_and_folder_controls_stay_together_on_the_right() {
    use crate::style::{LANGUAGES, set_language, tr};
    for size in [vec2(900., 596.), vec2(1160., 755.)] {
        let mut screen = Screen::new(size.x, size.y);
        for language in 0..LANGUAGES.len() {
            set_language(language);
            screen.settle();
            let [settings, change, recordings] =
                ["Output settings", "Change folder…", "Recordings"].map(|label| {
                    screen
                        .labels
                        .iter()
                        .find(|(s, pos)| s == tr(label) && pos.y > size.y - 44.)
                        .unwrap_or_else(|| panic!("Missing {label} for {language} at {size:?}"))
                        .1
                        .x
                });
            assert!(settings < change && change < recordings);
            // Both gaps fit one neighboring button. The last one stays at the right edge.
            assert!(change - settings < 205. && recordings - change < 205.);
            assert!(recordings > size.x - 154. && recordings < size.x);
        }
        set_language(0);
        screen.click("Output settings");
        assert_eq!(screen.studio.dialog, Some(Dialog::Settings));
        assert!(
            screen
                .labels
                .iter()
                .any(|(s, at)| s == "Change folder…" && at.y < size.y * 0.5)
        );
        assert!(
            screen
                .labels
                .iter()
                .any(|(s, _)| s.contains("Videos / RES Producer"))
        );
        screen.click("Done");
        let (summary, at) = screen
            .labels
            .iter()
            .find(|(s, pos)| s.contains("kbps") && pos.y > size.y - 44.)
            .expect("The quality shortcut should remain at the bottom left");
        assert!(at.x < size.x / 2.);
        let label = summary.clone();
        screen.click(&label);
        assert_eq!(screen.studio.dialog, Some(Dialog::Settings));
        screen.click("Done");
        screen.studio.engine.last = Some("a previous recording.mp4".into());
        screen.settle();
        for label in [
            "Edit last take",
            "Output settings",
            "Recordings",
            "Change folder…",
        ] {
            assert!(screen.labels.iter().any(|(s, _)| s == label), "{label}");
        }
    }
}

#[test]
fn studio_settings_expose_the_lexicon_in_every_language() {
    use crate::style::{LANGUAGES, set_language, tr};
    let mut screen = Screen::new(1160., 755.);
    screen.studio.show(Dialog::Settings);
    for i in 0..LANGUAGES.len() {
        set_language(i);
        screen.settle();
        for label in ["Edit lexicon", "Check file", "About and updates", "Done"] {
            assert!(
                screen.labels.iter().any(|(s, at)| s == tr(label)
                    && at.x >= 0.
                    && at.x < screen.size.x
                    && at.y >= 0.
                    && at.y < screen.size.y),
                "missing {label} in language {i}"
            );
        }
    }
    set_language(0);
}

#[test]
fn compact_settings_and_tall_window_share_the_same_presets_and_position() {
    use crate::encoder::Quality;
    let mut screen = Screen::new(900., 596.);
    screen.click(egui_phosphor::regular::PICTURE_IN_PICTURE);
    assert_eq!(screen.studio.dialog, Some(Dialog::Settings));
    screen.click(&Quality::PRESETS[3].label());
    screen.click("Top left");
    screen.click("Done");
    assert_eq!(screen.studio.engine.quality, Quality::PRESETS[3]);
    let p = screen.studio.engine.program.placement;
    assert!(p.x < 0.1 && p.y < 0.1);
    screen.size = vec2(1600., 930.);
    screen.settle();
    screen.click(&Quality::PRESETS[0].label());
    assert_eq!(screen.studio.engine.quality, Quality::PRESETS[0]);
    screen.click("Desktop audio");
    assert_eq!(screen.studio.dialog, Some(Dialog::Device(0)));
    screen.key(Key::Escape);
    screen.click("Microphone");
    assert_eq!(screen.studio.dialog, Some(Dialog::Device(1)));
    screen.key(Key::Escape);
    screen.click("YouTube");
    assert_eq!(screen.studio.dialog, Some(Dialog::Key(Platform::YouTube)));
    screen.key(Key::Escape);
    screen.click("Twitch");
    assert_eq!(screen.studio.dialog, Some(Dialog::Key(Platform::Twitch)));
    assert!(screen.studio.destinations.iter().all(|d| !d.enabled));
}

#[test]
fn compact_window_allows_an_avatar_without_a_device_and_live_requires_confirmation() {
    let mut screen = Screen::new(900., 596.);
    screen.click("Avatar");
    assert!(screen.studio.dialog == Some(Dialog::Avatar));
    screen.click("Nova");
    screen.click("Use avatar");
    assert_eq!(screen.studio.avatar.as_ref().unwrap().name, "Nova");
    assert!(screen.studio.camera.is_none() && screen.studio.engine.program.avatar);
    screen.click("Go live");
    assert!(screen.studio.dialog == Some(Dialog::Live));
    screen.key(Key::F4);
    assert_eq!(screen.studio.engine.program.scene, Scene::Camera);
    screen.click("Set up YouTube");
    assert!(screen.studio.dialog == Some(Dialog::Key(Platform::YouTube)));
    screen.key(Key::Escape);
    assert_eq!(screen.studio.dialog, Some(Dialog::Live));
    screen.key(Key::Escape);
    assert!(!screen.studio.engine.active());
    screen.studio.show(Dialog::Settings);
    screen.click("Done");
    assert!(screen.studio.dialog.is_none());
}

#[test]
fn preflight_identifies_the_on_air_avatar_and_warns_about_real_features_only_in_live_face() {
    let mut s = Screen::new(900., 596.);
    s.click("Avatar");
    s.click("Miso");
    s.click("Use avatar");
    s.click("Go live");
    let warning = "Live face shows your real eyes and mouth.";
    let visible = |s: &Screen, label: &str| s.labels.iter().any(|(text, _)| text == label);
    assert!(visible(&s, "Miso"));
    assert!(!visible(&s, warning));
    s.studio.avatar.as_mut().unwrap().live = true;
    s.settle();
    assert!(visible(&s, warning));
    s.studio.engine.safe_break();
    s.settle();
    assert!(!visible(&s, warning));
    assert!(!s.studio.engine.active());
}

#[test]
fn full_window_keeps_the_avatar_action_visible_and_does_not_recall_a_key() {
    let mut screen = Screen::new(1160., 755.);
    screen.click("Avatar");
    screen.click("Use avatar");
    assert!(screen.studio.engine.program.avatar);
    screen.studio.show(Dialog::Key(Platform::YouTube));
    screen.settle();
    screen.click("Paste stream key");
    screen.frame(vec![Event::Text("synthetic-draft".into())]);
    assert_eq!(screen.studio.draft.as_str(), "synthetic-draft");
    screen.key(Key::Escape);
    if screen.studio.dialog.is_some() {
        assert_eq!(screen.studio.dialog, Some(Dialog::Key(Platform::YouTube)));
        screen.key(Key::Escape);
    }
    assert!(screen.studio.dialog.is_none());
    assert!(screen.studio.draft.is_empty());
    screen.studio.show(Dialog::Key(Platform::YouTube));
    screen.click("Paste stream key");
    screen.frame(vec![Event::Key {
        key: Key::Z,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers {
            ctrl: true,
            command: true,
            ..Modifiers::NONE
        },
    }]);
    assert!(screen.studio.draft.is_empty());
    assert!(screen.studio.destinations.iter().all(|d| !d.enabled));
}

#[test]
fn break_allows_setting_the_next_mic_state_without_sending_audio() {
    let mut screen = Screen::new(900., 596.);
    screen.studio.engine.program.channels[1].source = Some(crate::audio::Feed::default());
    screen.key(Key::F4);
    screen.click(egui_phosphor::regular::MICROPHONE);
    assert!(screen.studio.engine.program.channels[1].muted);
    screen.click(egui_phosphor::regular::MICROPHONE_SLASH);
    let program = &screen.studio.engine.program;
    assert_eq!(program.scene, Scene::Break);
    assert!(!program.channels[1].muted);
    assert_eq!(program.card_sound(), "All audio muted");
    assert!(
        screen
            .labels
            .iter()
            .any(|(label, _)| label == "Mic + desktop muted")
    );
}

#[test]
fn both_destinations_must_be_selected_explicitly_and_twitch_test_cannot_go_to_youtube() {
    let mut screen = Screen::new(1160., 755.);
    screen.studio.engine.switch(Scene::Break);
    for d in &mut screen.studio.destinations {
        d.key.push_str("synthetic-test");
    }
    screen.click("Go live");
    screen.click("Twitch");
    screen.click("Twitch bandwidth test only");
    assert!(screen.studio.test);
    screen.click("YouTube");
    assert!(!screen.studio.test);
    assert!(screen.studio.destinations.iter().all(|d| d.enabled));
    assert!(
        screen
            .labels
            .iter()
            .any(|(s, _)| s == "Send to YouTube and Twitch")
    );
    screen.key(Key::Escape);
    assert!(!screen.studio.engine.active());
}

#[test]
fn the_gallery_can_search_build_an_avatar_and_import_without_auto_starting() {
    use crate::{art::LIBRARY, avatar_sheet::Picture};
    let dir = tempfile::tempdir().unwrap();
    let sample = dir.path().join("River.rbm.png");
    Picture::template(&LIBRARY[4]).export(&sample).unwrap();
    let mut s = Screen::new(900., 596.);
    s.click("Avatar");
    for design in &LIBRARY {
        assert!(
            s.labels.iter().any(|(label, _)| label == design.name),
            "{} missing",
            design.name
        );
    }
    s.click(egui_phosphor::regular::QUESTION);
    assert!(
        s.labels
            .iter()
            .any(|(label, _)| label == "RES Producer Avatar v1")
    );
    assert!(
        s.labels
            .iter()
            .any(|(label, _)| label == "Save creator guide (PDF, English)…")
    );
    s.key(Key::Escape);
    assert_eq!(s.studio.dialog, Some(Dialog::Avatar));
    for mode in ["Rest", "Speaking", "Blink", "Both", "Auto"] {
        s.click(mode);
        assert!(s.studio.avatar.is_none() && s.studio.camera.is_none());
    }
    s.click("Search avatars");
    s.frame(vec![Event::Text("dragon".into())]);
    s.settle();
    assert!(!s.labels.iter().any(|(label, _)| label == "Pip"));
    s.click("Taro");
    s.click("Use as template");
    assert_eq!(s.studio.avatar_options.design().name(), "Taro");
    assert!(
        s.labels
            .iter()
            .any(|(label, _)| label == "Speaking + blink")
    );
    s.drop = Some(dir.path().join("missing.png"));
    s.settle();
    let message = s
        .studio
        .dialog_error
        .expect("invalid image must be rejected");
    assert!(s.labels.iter().any(|(label, _)| label == message));
    assert_eq!(s.studio.avatar_options.design().name(), "Taro");
    s.drop = Some(sample);
    s.settle();
    assert!(s.studio.dialog_error.is_none());
    assert!(s.studio.avatar.is_none() && s.studio.camera.is_none() && !s.studio.engine.active());
    assert_eq!(s.studio.avatar_options.design().name(), "River");
    s.click("Use avatar");
    assert_eq!(s.studio.avatar.as_ref().unwrap().name, "River");
    assert!(s.studio.camera.is_none());
}

#[test]
fn live_preview_is_explicit_and_does_not_replace_a_running_avatar_without_a_camera() {
    let mut s = Screen::new(900., 596.);
    s.click("Avatar");
    s.click("Nova");
    s.click("Use avatar");
    assert_eq!(s.studio.avatar.as_ref().unwrap().name, "Nova");
    s.click("Avatar");
    s.click("Live face");
    s.click("Miso");
    assert!(
        s.labels
            .iter()
            .any(|(t, _)| t == "Camera · real eyes and mouth")
    );
    s.click("Position features");
    let initial = s.studio.avatar_options.layout();
    // At minimum size the positioning canvas centers the 512 square at
    // (312,286) and uses 279 physical points. Drag one eye, then restore.
    let first = initial.0[0];
    let point = pos2(
        312. + (first[0] as f32 - 256.) * 279. / 512.,
        286. + (first[1] as f32 - 256.) * 279. / 512.,
    );
    s.drag(point, point + vec2(-12., -15.));
    s.settle();
    let moved = s.studio.avatar_options.layout();
    assert!(moved.0[0][0] < initial.0[0][0] && moved.0[0][1] < initial.0[0][1]);
    assert_eq!(moved.0[1..], initial.0[1..]);
    s.click("Reset");
    assert_eq!(s.studio.avatar_options.layout(), initial);
    s.click("Right eye");
    s.click("Mouth");
    s.click("Done");
    s.click("Start live face");
    assert_eq!(s.studio.dialog, Some(Dialog::Avatar));
    assert!(s.studio.change_camera(None, true).is_err());
    assert_eq!(s.studio.avatar.as_ref().unwrap().name, "Nova");
    assert!(s.studio.camera.is_none() && !s.studio.avatar.as_ref().unwrap().live);
    s.click("Illustrated");
    s.click("Use avatar");
    assert_eq!(s.studio.avatar.as_ref().unwrap().name, "Miso");
}

#[test]
fn custom_motion_and_live_placement_are_independent_of_the_background_and_library() {
    use crate::scene::AvatarBackground;
    let mut s = Screen::new(900., 596.);
    s.click("Avatar");
    s.click("Miso");
    s.click("Use as template");
    assert!(!s.studio.avatar_options.design().smooth());
    s.click("Portrait motion");
    assert!(s.studio.avatar_options.design().smooth());
    let initial = s.studio.avatar_options.layout();
    s.click("Position features");
    s.click("Mouth");
    let point = pos2(312., 286. + (initial.0[2][1] as f32 - 256.) * 279. / 512.);
    s.drag(point, point + vec2(12., 3.));
    s.settle();
    let moved = s.studio.avatar_options.layout();
    assert_ne!(moved, initial);
    s.key(Key::ArrowRight);
    s.key(Key::ArrowDown);
    let changed = s.studio.avatar_options.layout();
    assert_eq!(changed.0[2][0], moved.0[2][0] + 1);
    assert_eq!(changed.0[2][1], moved.0[2][1] + 1);
    s.click("Done");
    s.click("Portrait motion");
    assert!(!s.studio.avatar_options.design().smooth());
    s.click("Portrait motion");
    assert_eq!(s.studio.avatar_options.layout(), changed);
    s.click("Live face");
    s.click("Position features");
    s.key(Key::ArrowLeft);
    assert_ne!(s.studio.avatar_options.layout(), initial);
    s.click("Reset");
    assert_eq!(s.studio.avatar_options.layout(), initial);
    s.click("Done");
    assert_eq!(s.studio.avatar_options.layout(), initial);
    s.click("Background");
    s.click("Solid color");
    assert!(matches!(
        s.studio.engine.program.background,
        AvatarBackground::Transparent
    ));
    s.click("Done");
    s.click("Illustrated");
    assert_eq!(s.studio.avatar_options.layout(), changed);
    s.click("Use avatar");
    assert!(matches!(
        s.studio.engine.program.background,
        AvatarBackground::Color(_)
    ));
    assert!(s.studio.camera.is_none() && !s.studio.engine.active());
    s.click("Avatar");
    s.click("Background");
    s.click("Transparent");
    s.key(Key::Escape);
    assert!(matches!(
        s.studio.engine.program.background,
        AvatarBackground::Color(_)
    ));
}

#[test]
fn dropping_a_photo_changes_only_the_draft_until_the_avatar_is_applied() {
    use crate::scene::AvatarBackground;
    let dir = tempfile::tempdir().unwrap();
    let photo = dir.path().join("sunset.jpg");
    image::RgbImage::from_pixel(16, 9, image::Rgb([200, 54, 32]))
        .save(&photo)
        .unwrap();
    let mut s = Screen::new(1160., 755.);
    s.click("Avatar");
    s.click("Background");
    s.drop = Some(photo);
    s.settle();
    assert!(s.studio.dialog_error.is_none());
    assert!(matches!(
        s.studio.avatar_options.background,
        AvatarBackground::Picture(_)
    ));
    s.drop = Some(dir.path().join("missing.png"));
    s.settle();
    assert!(s.studio.dialog_error.is_some());
    assert!(s.studio.avatar.is_none());
    assert!(matches!(
        s.studio.engine.program.background,
        AvatarBackground::Transparent
    ));
    s.click("Done");
    s.click("Use avatar");
    assert!(matches!(
        s.studio.engine.program.background,
        AvatarBackground::Picture(_)
    ));
    s.studio.change_camera(None, false).unwrap();
    assert!(!s.studio.engine.program.avatar);
    assert!(matches!(
        s.studio.engine.program.background,
        AvatarBackground::Transparent
    ));
}

#[test]
fn small_avatar_window_shows_all_manual_expressions_in_every_language() {
    use crate::style::{LANGUAGES, set_language, tr};
    let mut screen = Screen::new(900., 596.);
    screen.click("Avatar");
    for language in 0..LANGUAGES.len() {
        set_language(language);
        screen.settle();
        for label in [
            "Auto",
            "Rest",
            "Speaking",
            "Blink",
            "Both",
            "Custom",
            "Illustrated",
            "Live face",
            "Background",
            "Import avatar",
            "Use as template",
            "Use avatar",
        ] {
            assert!(
                screen.labels.iter().any(|(s, _)| s == tr(label)),
                "missing {label} in language {language}"
            );
        }
        assert!(screen.studio.camera.is_none() && !screen.studio.engine.active());
    }
    set_language(0);
}

#[test]
fn record_an_avatar_cancel_quit_then_close_and_finish_the_mp4() {
    use crate::encoder::Quality;
    use std::{
        fs, thread,
        time::{Duration, Instant},
    };

    let mut screen = Screen::new(900., 596.);
    let dir = std::env::temp_dir().join(format!("studio-ui-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    screen.studio.engine.dir = dir.clone();
    screen.studio.engine.quality = Quality::new(320, 180, 30, 600);
    screen.click("Avatar");
    let gallery = tempfile::tempdir().unwrap();
    let sheet = crate::avatar_sheet::Picture::template(&crate::art::LIBRARY[12])
        .add(gallery.path())
        .unwrap();
    screen.drop = Some(sheet);
    screen.settle();
    screen.click("Use avatar");
    assert_eq!(screen.studio.avatar.as_ref().unwrap().name, "Byte");
    let start = Instant::now();
    while !screen.studio.engine.can_start() {
        assert!(start.elapsed() < Duration::from_secs(5));
        thread::sleep(Duration::from_millis(10));
        screen.frame(vec![]);
    }
    screen.click("Record");
    assert!(screen.studio.engine.recording().is_some());
    while screen.studio.engine.recording().unwrap().started.is_none() {
        assert!(start.elapsed() < Duration::from_secs(10));
        thread::sleep(Duration::from_millis(15));
        screen.frame(vec![]);
    }
    screen.key(Key::F4);
    assert_eq!(screen.studio.engine.program.scene, Scene::Break);
    screen.studio.show(Dialog::Exit);
    screen.click("Cancel");
    assert!(screen.studio.engine.active() && !screen.studio.closing);
    screen.key(Key::F3);
    assert_eq!(screen.studio.engine.program.scene, Scene::Camera);
    screen.studio.show(Dialog::Exit);
    screen.click("Stop and close");
    assert!(screen.studio.closing);
    while screen.studio.engine.active() {
        assert!(start.elapsed() < Duration::from_secs(25));
        thread::sleep(Duration::from_millis(15));
        screen.frame(vec![]);
    }
    assert!(
        screen.studio.engine.notice.is_none(),
        "{:?}",
        screen.studio.engine.notice
    );
    let file = screen.studio.engine.last.as_ref().unwrap();
    crate::rehearsal::check_movie(file);
    fs::remove_file(file).unwrap();
    fs::remove_dir(dir).unwrap();
}

#[test]
fn intro_and_break_keep_independent_customizations_and_shortcuts() {
    for (width, height) in [(900., 596.), (1160., 755.)] {
        let mut screen = Screen::new(width, height);
        assert!(screen.studio.devices.iter().all(Option::is_none));
        assert!(screen.studio.camera.is_none() && screen.studio.screen.is_none());
        assert!(screen.studio.engine.program.clip.is_none() && !screen.studio.engine.active());
        screen.key(Key::F5);
        assert_eq!(screen.studio.engine.program.scene, Scene::Starting);
        screen.click("Customize");
        assert_eq!(screen.studio.dialog, Some(Dialog::Clips));
        assert_eq!(screen.studio.clip_options.scene, Scene::Starting);
        screen.studio.clip_options.draft.starting.title = "Almost there".into();
        screen.click("Be right back");
        assert_eq!(screen.studio.clip_options.scene, Scene::Break);
        screen.studio.clip_options.draft.away.subtitle = "Back in five".into();
        screen.click("Save and preview");
        assert!(screen.studio.dialog.is_none());
        assert_eq!(screen.studio.engine.program.scene, Scene::Break);
        assert_eq!(
            screen.studio.engine.program.cards.away.subtitle,
            "Back in five"
        );
        assert_eq!(
            screen.studio.engine.program.cards.starting.title,
            "Almost there"
        );
        screen.key(Key::F5);
        assert_eq!(screen.studio.engine.program.scene, Scene::Starting);
        screen.click("Customize");
        screen.click("Reset this scene");
        assert_eq!(screen.studio.clip_options.draft.starting.title, "");
        screen.key(Key::Escape);
        assert_eq!(
            screen.studio.engine.program.cards.starting.title,
            "Almost there"
        );
        screen.key(Key::F4);
        assert_eq!(screen.studio.engine.program.scene, Scene::Break);
        assert_eq!(screen.studio.engine.program.card_sound(), "All audio muted");
    }
}

#[test]
fn clip_controls_change_only_the_selected_scene_and_local_listening_is_independent() {
    use crate::{encoder::Quality, rehearsal::sample_clip};
    use std::{
        fs,
        time::{Duration, Instant},
    };
    let dir = std::env::temp_dir().join(format!("studio-clip-controls-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("my intro.mp4");
    sample_clip(&path);
    let mut screen = Screen::new(900., 596.);
    screen.studio.engine.dir = dir.clone();
    screen.studio.engine.quality = Quality::new(320, 180, 30, 600);
    screen.click("Customize");
    screen.studio.clip_options.draft.starting.file = Some(path.clone());
    screen.click("Mute clip audio");
    assert!(screen.studio.clip_options.draft.starting.muted);
    screen.click("Save and preview");
    let start = Instant::now();
    while !screen.studio.engine.can_start() {
        assert!(start.elapsed() < Duration::from_secs(6));
        std::thread::sleep(Duration::from_millis(10));
        screen.frame(vec![]);
    }
    assert_eq!(screen.studio.engine.program.card_sound(), "Clip muted");
    screen.click("Listen on this PC");
    assert!(screen.studio.listen);
    assert_eq!(screen.studio.engine.program.card_sound(), "Clip muted");
    screen.click(egui_phosphor::regular::SPEAKER_SLASH);
    assert_eq!(screen.studio.engine.program.card_sound(), "Clip audio only");
    screen.click("Listen on this PC");
    assert!(!screen.studio.listen);
    assert_eq!(screen.studio.engine.program.card_sound(), "Clip audio only");
    assert!(
        screen
            .labels
            .iter()
            .any(|(label, _)| label == "my intro.mp4")
    );
    screen.click(egui_phosphor::regular::ARROW_COUNTER_CLOCKWISE);
    while !screen.studio.engine.can_start() {
        assert!(start.elapsed() < Duration::from_secs(10));
        std::thread::sleep(Duration::from_millis(10));
        screen.frame(vec![]);
    }
    assert!(screen.studio.dialog.is_none());
    assert_eq!(screen.studio.engine.program.card_sound(), "Clip audio only");
    assert!(
        screen
            .studio
            .engine
            .program
            .active_clip()
            .unwrap()
            .monitor
            .level()
            > 0.
    );
    screen.click("Go live");
    assert!(
        screen
            .labels
            .iter()
            .any(|(label, _)| label == "Clip audio only")
    );
    screen.key(Key::Escape);
    screen.key(Key::F4);
    assert_eq!(screen.studio.engine.program.card_sound(), "All audio muted");
    assert!(screen.studio.engine.program.clip.is_none());
    assert!(screen.studio.engine.program.cards.away.file.is_none());
    assert!(!screen.studio.engine.active());
    fs::remove_file(path).unwrap();
    fs::remove_dir(dir).unwrap();
}

#[test]
fn studio_microphone_options_never_open_an_input() {
    use crate::audio::Cleanup;
    let mut screen = Screen::new(900., 596.);
    assert_eq!(screen.studio.engine.microphone, Cleanup::OFF);
    screen.studio.show(Dialog::Device(1));
    assert!(screen.studio.audio.speakers.is_empty() && screen.studio.audio.microphones.is_empty());
    for name in [
        "Reduce background noise",
        "Reduce speaker echo",
        "Even out voice volume",
    ] {
        screen.click(name);
    }
    let filters = screen.studio.engine.microphone;
    assert!(filters.echo_cancellation && filters.noise_suppression && filters.auto_gain_control);
    assert!(screen.studio.devices.iter().all(Option::is_none));
    assert!(
        screen
            .studio
            .engine
            .program
            .channels
            .iter()
            .all(|c| c.source.is_none())
    );
    screen.click("Turn all off");
    assert_eq!(screen.studio.engine.microphone, Cleanup::OFF);
    assert!(!screen.studio.engine.active());
}

#[test]
fn prompter_is_reachable_without_changing_the_scene_or_starting_an_output() {
    for (width, height) in [(900., 596.), (1040., 620.), (1160., 755.)] {
        let mut screen = Screen::new(width, height);
        let scene = screen.studio.engine.program.scene;
        screen.studio.updates.simulate_update();
        screen.click(crate::style::tr("Prompter"));
        assert!(screen.studio.prompter.is_open());
        assert_eq!(scene, screen.studio.engine.program.scene);
        assert!(!screen.studio.engine.active());
        assert!(screen.studio.dialog.is_none());
        for name in ["Quick Record", "Editor", "Record", "Go live"] {
            assert!(
                screen
                    .labels
                    .iter()
                    .any(|(s, _)| s == crate::style::tr(name)),
                "{width} {name}"
            );
        }
    }
}

#[test]
fn ending_controls_rehearse_offline_and_never_stop_on_a_single_shortcut() {
    use crate::encoder::Quality;
    for (width, height) in [(900., 596.), (1240., 770.)] {
        let mut s = Screen::new(width, height);
        s.key(Key::F6);
        assert_eq!(s.studio.engine.program.scene, Scene::Ending);
        assert!(!s.studio.engine.active() && s.studio.engine.ending().is_none());
        s.click("Customize");
        assert_eq!(s.studio.clip_options.scene, Scene::Ending);
        s.studio.clip_options.draft.ending.title = "See you tomorrow".into();
        s.studio.clip_options.draft.ending_seconds = 9;
        s.click("Fade into ending");
        s.click("Save and preview");
        assert_eq!(
            s.studio.engine.program.cards.ending.title,
            "See you tomorrow"
        );
        assert!(!s.studio.engine.program.cards.fade_to_ending);
        s.key(Key::F5);
        s.click("Go live");
        s.click("Record a local copy");
        assert!(s.studio.record_with_stream);
        s.key(Key::Escape);
        s.click("Go live");
        assert!(!s.studio.record_with_stream);
        s.key(Key::Escape);
        s.studio.engine.quality = Quality::new(320, 180, 30, 800);
        let receiver = s.studio.engine.local_stream(Platform::Twitch);
        s.key(Key::F6);
        assert_eq!(s.studio.dialog, Some(Dialog::Stop));
        assert_eq!(s.studio.engine.program.scene, Scene::Starting);
        s.click("Cancel");
        assert!(s.studio.engine.streaming());
        s.click("End stream");
        s.click("Play outro and end");
        assert!(s.studio.engine.ending().is_some());
        s.key(Key::F1);
        assert_eq!(s.studio.engine.program.scene, Scene::Ending);
        s.click("Cancel ending");
        assert!(s.studio.engine.ending().is_none());
        assert_eq!(s.studio.engine.program.scene, Scene::Starting);
        s.key(Key::F6);
        s.click("End now");
        assert!(
            s.studio
                .engine
                .stream(Platform::Twitch)
                .is_none_or(|t| t.stopping())
        );
        drop(s);
        receiver.join().unwrap();
    }
}

#[test]
fn ending_controls_fit_the_compact_window_in_every_language() {
    use crate::style::{LANGUAGES, set_language, tr};
    let mut s = Screen::new(900., 596.);
    s.key(Key::F6);
    s.click("Customize");
    for lang in 0..LANGUAGES.len() {
        set_language(lang);
        for asset in [None, Some("outro.mp4"), Some("farewell.png")] {
            s.studio.clip_options.draft.ending.file = asset.map(Into::into);
            s.settle();
            for key in [
                "Ending",
                "Fade into ending",
                "Stop local recording with the stream",
                "Save and preview",
            ] {
                assert!(
                    s.labels.iter().any(|(label, pos)| label == tr(key)
                        && Rect::from_min_size(Pos2::ZERO, s.size).contains(*pos)),
                    "Missing {key} in {lang} with {asset:?}"
                );
            }
            assert_eq!(
                s.studio.engine.program.ending_message,
                tr("Thanks for watching!")
            );
            assert!(s.studio.engine.program.cards.ending.title.is_empty());
        }
    }
    set_language(0);
}
