use super::*;

struct Screen {
    app: Prompter,
    ctx: Context,
    size: Vec2,
    protected: bool,
    busy: bool,
    presenting: bool,
    labels: Vec<(String, Pos2)>,
}

impl Screen {
    fn new(size: [f32; 2]) -> Self {
        let ctx = Context::default();
        crate::style::setup(&ctx);
        let mut app = Prompter {
            read_clipboard: || Ok("\u{feff}Pasted once.\r\nNext line.".into()),
            ..Default::default()
        };
        app.open();
        let mut screen = Self {
            app,
            ctx,
            size: size.into(),
            protected: true,
            busy: false,
            presenting: false,
            labels: vec![],
        };
        screen.settle();
        screen
    }

    fn frame(&mut self, events: Vec<Event>) {
        let bounds = Rect::from_min_size(Pos2::ZERO, self.size);
        let input = RawInput {
            screen_rect: Some(bounds),
            events,
            ..Default::default()
        };
        let output = self.ctx.run(input, |ctx| {
            self.app
                .panel(ctx, self.presenting, self.busy, self.protected)
        });
        self.labels = output
            .shapes
            .into_iter()
            .filter_map(|item| {
                if let Shape::Text(t) = item.shape {
                    if [
                        "Save as…",
                        "Read script",
                        "Play",
                        "Pause",
                        "Open",
                        "Follow output",
                    ]
                    .iter()
                    .any(|name| tr(name) == t.galley.text())
                    {
                        assert!(!t.galley.elided, "truncated control {}", t.galley.text());
                    }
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

    fn key(&mut self, key: Key) {
        for pressed in [true, false] {
            self.frame(vec![Event::Key {
                key,
                pressed,
                physical_key: None,
                repeat: false,
                modifiers: Modifiers::NONE,
            }]);
        }
        self.settle();
    }

    fn click(&mut self, name: &str) {
        self.settle();
        let pos = self
            .labels
            .iter()
            .find(|(s, _)| s == name)
            .unwrap_or_else(|| panic!("{name} missing from {:?}", self.labels))
            .1;
        assert!(Rect::from_min_size(Pos2::ZERO, self.size).contains(pos));
        self.click_at(pos);
    }

    fn click_at(&mut self, pos: Pos2) {
        self.frame(vec![Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            self.frame(vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    pressed,
                    button: PointerButton::Primary,
                    modifiers: Modifiers::NONE,
                },
            ]);
        }
        self.settle();
    }
}

#[test]
fn paste_read_rehearse_resize_edit_and_reopen_keep_the_draft() {
    let mut screen = Screen::new(SIZE);
    let script = "Start here.\nThen read this line.\n\nEnd here.";
    screen.click("Read script");
    assert!(!screen.app.reading);
    screen.click_at(pos2(72., 96.));
    screen.frame(vec![Event::Paste(script.into())]);
    assert_eq!(screen.app.script.words, 8);
    screen.click("Read script");
    assert!(screen.app.reading);
    screen.click("Play");
    assert!(screen.app.play.manual);
    screen.key(Key::Space);
    assert!(!screen.app.play.manual);
    screen.key(Key::ArrowDown);
    assert_eq!(screen.app.play.position, 2.);
    screen.size = MIN.into();
    screen.click(icon::PLUS);
    assert_eq!(screen.app.speed, 155);
    screen.click(icon::FLIP_HORIZONTAL);
    assert!(screen.app.mirror);
    assert_eq!(screen.app.play.position, 2.);
    screen.key(Key::Home);
    assert_eq!(screen.app.play.position, 0.);
    screen.key(Key::Escape);
    assert!(!screen.app.reading);
    screen.app.close();
    assert!(!screen.app.is_open());
    screen.app.open();
    screen.settle();
    assert_eq!(screen.app.script.text, script);
    assert!(screen.app.script.dirty);
}

#[test]
fn private_text_never_reaches_an_unprotected_or_embedded_surface() {
    let mut s = Screen::new(MIN);
    let secret = "Fixture-only script";
    s.frame(vec![Event::Paste(secret.into())]);
    assert_eq!(s.app.script.text, secret);
    s.protected = false;
    s.settle();
    assert!(s.labels.iter().all(|(l, _)| !l.contains(secret)));
    s.app.reading = true;
    s.app.play.manual = true;
    s.settle();
    assert!(!s.app.play.manual);
    assert!(s.labels.iter().all(|(l, _)| !l.contains(secret)));
    assert!(s.labels.iter().any(|(l, _)| l.contains("hidden")));
    s.ctx.set_embed_viewports(true);
    let output = s
        .ctx
        .run(RawInput::default(), |ctx| s.app.show(ctx, true, true));
    assert!(output.shapes.is_empty());
}

#[test]
fn follow_output_waits_and_holds_position_and_manual_pause_overrides_it() {
    let mut s = Screen::new(MIN);
    s.frame(vec![Event::Paste(
        "A little practice before going live.".into(),
    )]);
    s.click("Follow output");
    s.click("Read script");
    assert!(s.app.play.follow);
    assert_eq!(s.app.play.position, 0.);
    s.busy = true;
    s.presenting = true;
    s.settle();
    assert!(s.app.play.playing(s.presenting, s.app.script.words));
    s.presenting = false;
    s.settle();
    let saved = s.app.play.position;
    s.settle();
    assert_eq!(s.app.play.position, saved);
    s.presenting = true;
    s.click("Pause");
    assert!(!s.app.play.follow && !s.app.play.manual);
    s.key(Key::Escape);
    s.frame(vec![Event::Text(" Still editable.".into())]);
    assert!(s.app.script.text.contains("Still editable."));
}

#[test]
fn replacing_unsaved_text_requires_confirmation_and_resets_the_place() {
    let mut s = Screen::new(MIN);
    s.frame(vec![Event::Paste("Retain me first.".into())]);
    s.app.script.replacement = Some("New draft".into());
    s.click("Cancel");
    assert_eq!(s.app.script.text, "Retain me first.");
    s.app.play.position = 1.;
    s.app.script.replacement = Some("New draft".into());
    s.click("Replace");
    assert_eq!(s.app.script.text, "New draft");
    assert!(!s.app.script.dirty);
    assert_eq!(s.app.play.position, 0.);
    assert_eq!(s.app.script.words, 2);
}

#[test]
fn playback_is_clock_based_does_not_jump_after_a_pause_and_stops_at_the_end() {
    let start = Instant::now();
    let mut p = Playback::default();
    p.toggle(false, 5);
    for ms in [0, 100, 220, 460, 1000] {
        p.tick(start + Duration::from_millis(ms), false, 5, 120);
    }
    assert!((p.position - 2.).abs() < 0.0001);
    p.toggle(false, 5);
    p.tick(start + Duration::from_secs(10), false, 5, 120);
    p.toggle(false, 5);
    p.tick(start + Duration::from_secs(11), false, 5, 120);
    assert!((p.position - 2.).abs() < 0.0001);
    p.tick(start + Duration::from_secs(12), false, 5, 210);
    assert_eq!(p.position, 5.);
    assert!(!p.playing(false, 5));
    p.toggle(false, 5);
    assert_eq!(p.position, 0.);
    assert!(p.playing(false, 5));
}

#[test]
#[ignore = "requires a composited Windows desktop and an OpenGL context"]
fn native_prompter_is_excluded_and_runs_while_the_parent_is_minimized() {
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };
    use winit::platform::windows::EventLoopBuilderExtWindows;

    struct Probe {
        prompt: Prompter,
        start: Instant,
        minimized_at: Option<f64>,
        passed: Arc<AtomicBool>,
    }
    impl eframe::App for Probe {
        fn update(&mut self, ctx: &Context, _: &mut eframe::Frame) {
            self.prompt.show(ctx, true, true);
            let elapsed = self.start.elapsed();
            let position = self.prompt.play.position;
            if ctx.input(|i| i.viewport().minimized == Some(true)) {
                let at = self.minimized_at.get_or_insert(position);
                if position - *at >= 0.6 && privacy::protected() {
                    self.passed.store(true, Ordering::Relaxed);
                }
            } else if elapsed > Duration::from_millis(250) && self.minimized_at.is_none() {
                ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
            }
            if self.passed.load(Ordering::Relaxed) || elapsed > Duration::from_secs(4) {
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
        }
    }
    assert!(!privacy::protected(), "no viewport exists before startup");
    let passed = Arc::new(AtomicBool::new(false));
    let result = passed.clone();
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_title("Synthetic recording window")
            .with_active(false)
            .with_inner_size([200., 120.])
            .with_position([-9000., -9000.]),
        event_loop_builder: Some(Box::new(|builder| {
            builder.with_any_thread(true);
        })),
        ..Default::default()
    };
    eframe::run_native(
        "Prompter check",
        options,
        Box::new(move |cc| {
            crate::style::setup(&cc.egui_ctx);
            let mut prompt = Prompter {
                open: true,
                reading: true,
                ..Default::default()
            };
            prompt.script.text =
                "This is an isolated test of the presenter window and its clock. ".repeat(4);
            prompt.script.changed(false);
            prompt.play.follow = true;
            Ok(Box::new(Probe {
                prompt,
                start: Instant::now(),
                minimized_at: None,
                passed,
            }))
        }),
    )
    .unwrap();
    assert!(result.load(Ordering::Relaxed));
}

#[test]
fn pasted_text_is_unicode_aware_and_an_oversized_paste_leaves_the_draft_alone() {
    let mut s = Screen::new(SIZE);
    s.frame(vec![Event::Paste("\u{FEFF}Cafe\u{301}\r\n你好".into())]);
    assert_eq!(s.app.script.text, "Cafe\u{301}\n你好");
    assert_eq!(s.app.script.words, 3);
    s.frame(vec![Event::Paste("z".repeat(script::LIMIT))]);
    assert_eq!(s.app.script.text, "Cafe\u{301}\n你好");
    assert!(s.app.script.note.unwrap().contains("50,000"));
    s.frame(vec![Event::Paste("\0".into())]);
    assert_eq!(s.app.script.text, "Cafe\u{301}\n你好");
    assert!(s.app.script.note.unwrap().contains("UTF-8"));
    s.app.script.text = "👋".into();
    s.app.script.changed(true);
    assert_eq!(s.app.script.words, 1);
    s.app.script.text = " \n\t ".into();
    s.app.script.changed(true);
    assert_eq!(s.app.script.words, 0);
}

#[test]
fn large_script_remains_seekable_at_both_font_limits() {
    let mut s = Screen::new(MIN);
    s.app.script.text = "A new line with more words.\n".repeat(1700);
    s.app.script.changed(false);
    s.app.reading = true;
    s.app.size = 72;
    s.settle();
    assert!(s.labels.len() < 40, "should only paint visible lines");
    s.click_at(pos2(227., MIN[1] - 60.));
    let word = s.app.play.position;
    assert!(word > 4800. && word < 5400.);
    s.app.mirror = true;
    s.app.size = 18;
    s.size = SIZE.into();
    s.settle();
    assert_eq!(s.app.play.position, word);
    s.key(Key::PageUp);
    assert!(s.app.play.position < word);
    s.click_at(pos2(90., 120.));
    assert!(s.app.play.manual);
    s.click_at(pos2(90., 120.));
    assert!(!s.app.play.manual);
}

#[test]
fn translated_editor_and_reader_actions_fit_the_small_window() {
    use crate::style::{LANGUAGES, set_language};
    let mut s = Screen::new(MIN);
    s.frame(vec![Event::Paste("Local text for testing.".into())]);
    for index in 0..LANGUAGES.len() {
        set_language(index);
        s.settle();
        s.click(tr("Read script"));
        s.click(tr("Play"));
        s.click(tr("Pause"));
        s.click(icon::PENCIL_SIMPLE);
        assert!(!s.app.reading);
    }
    set_language(0);
}

#[test]
fn paste_near_the_limit_can_replace_a_selection_but_cannot_truncate_the_draft() {
    let mut s = Screen::new(SIZE);
    let text = "one two three four ".repeat(2631);
    let room = script::LIMIT - text.len();
    assert!(room < 20);
    s.frame(vec![Event::Paste(text.clone())]);
    assert_eq!(s.app.script.text, text);
    s.frame(vec![Event::Paste("x".repeat(room + 1))]);
    assert_eq!(s.app.script.text, text);
    assert_eq!(s.app.script.note, Some(script::TOO_LONG));
    let replacement = "A fresh script that replaces the whole selection.";
    s.frame(vec![
        Event::Key {
            key: Key::A,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::COMMAND,
        },
        Event::Paste(replacement.into()),
    ]);
    assert_eq!(s.app.script.text, replacement);
    assert!(s.app.script.note.is_none());
}

/// Compare the reader on the same PC in release mode. Do not gate CI on
/// wall-clock thresholds. This measures egui, without GPU presentation.
#[test]
#[ignore = "manual CPU timings with synthetic scripts"]
fn profile_prompter() {
    fn sample(s: &mut Screen, name: &str, n: usize, mut prepare: impl FnMut(&mut Screen, usize)) {
        let mut times = Vec::with_capacity(n);
        for i in 0..n {
            prepare(s, i);
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, s.size)),
                ..Default::default()
            };
            let start = Instant::now();
            let out = s.ctx.run(input, |ctx| s.app.panel(ctx, true, true, true));
            let meshes = s.ctx.tessellate(out.shapes, out.pixels_per_point);
            assert!(!meshes.is_empty());
            drop(meshes);
            times.push(start.elapsed().as_secs_f64() * 1e6);
        }
        times.sort_by(f64::total_cmp);
        println!(
            "case={name} samples={n} median_us={:.1} p95_us={:.1}",
            times[n / 2],
            times[(n * 95).div_ceil(100) - 1]
        );
    }
    let mut s = Screen::new(SIZE);
    s.app.script.text = (0..890)
        .map(|i| format!("Line {i}. We are testing the prompter at a steady pace.\n"))
        .collect();
    assert!(s.app.script.text.chars().count() <= script::LIMIT);
    s.app.script.changed(false);
    println!(
        "chars={} words={}",
        s.app.script.text.chars().count(),
        s.app.script.words
    );
    s.settle();
    sample(&mut s, "editor", 100, |_, _| {});
    s.app.reading = true;
    s.settle();
    let scroll = |s: &mut Screen, i: usize| {
        s.app.play.position = 5770. + i as f64 / 24.;
    };
    sample(&mut s, "reading", 800, scroll);
    s.app.mirror = true;
    sample(&mut s, "mirror", 800, scroll);
    s.app.mirror = false;
    sample(&mut s, "resize", 60, |s, i| s.size.x = 535. + i as f32 * 7.);
    sample(&mut s, "resize_large_type", 36, |s, i| {
        s.app.size = 64;
        s.size.x = 732. - i as f32 * 5.;
    });
}

#[test]
fn paste_button_uses_the_same_editor_rules_while_recording() {
    let mut s = Screen::new(MIN);
    s.busy = true;
    s.frame(vec![Event::Paste("Old text".into())]);
    s.frame(vec![Event::Key {
        key: Key::A,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::COMMAND,
    }]);
    s.click(icon::CLIPBOARD_TEXT);
    let expected = "Pasted once.\nNext line.";
    assert_eq!(s.app.script.text, expected);
    assert_eq!(s.app.script.words, 4);
    s.app.read_clipboard = || Err("No clipboard text available.");
    s.click(icon::CLIPBOARD_TEXT);
    assert_eq!(s.app.script.note, Some("No clipboard text available."));
    s.app.read_clipboard = || Ok("🌲".repeat(script::LIMIT + 1));
    s.click(icon::CLIPBOARD_TEXT);
    assert_eq!(s.app.script.note, Some(script::TOO_LONG));
    assert_eq!(s.app.script.text, expected);
    s.frame(vec![Event::Paste(" Added.".into())]);
    assert_eq!(s.app.script.text, format!("{expected} Added."));
}

#[test]
fn pending_file_and_hidden_editor_never_accept_stray_input() {
    let mut s = Screen::new(SIZE);
    s.frame(vec![Event::Paste("Original".into())]);
    s.app.script.replacement = Some("New".into());
    s.frame(vec![
        Event::Paste("Ignored".into()),
        Event::Text("!".into()),
    ]);
    assert_eq!(s.app.script.text, "Original");
    s.click("Cancel");
    s.frame(vec![Event::Text(" revised".into())]);
    assert_eq!(s.app.script.text, "Original revised");
    s.protected = false;
    s.frame(vec![Event::Paste("Hidden".into())]);
    s.protected = true;
    s.settle();
    assert_eq!(s.app.script.text, "Original revised");
    s.app.script.replacement = Some("New".into());
    s.click("Replace");
    s.frame(vec![Event::Paste(" script".into())]);
    assert_eq!(s.app.script.text, "New script");
}

#[test]
fn held_space_toggles_once_and_a_final_line_cannot_step_backwards_on_down() {
    let mut s = Screen::new(MIN);
    s.frame(vec![Event::Paste("First\nSecond\nLast line here".into())]);
    s.click("Read script");
    for repeat in [false, true, true, true] {
        s.frame(vec![Event::Key {
            key: Key::Space,
            physical_key: None,
            pressed: true,
            repeat,
            modifiers: Modifiers::NONE,
        }]);
        assert!(s.app.play.manual);
    }
    s.frame(vec![Event::Key {
        key: Key::Space,
        physical_key: None,
        pressed: false,
        repeat: false,
        modifiers: Modifiers::NONE,
    }]);
    s.key(Key::Space);
    assert!(!s.app.play.manual);
    for at in [3.25, 5.] {
        s.app.play.position = at;
        s.key(Key::ArrowDown);
        s.key(Key::PageDown);
        assert_eq!(s.app.play.position, at);
    }
    s.key(Key::ArrowUp);
    assert_eq!(s.app.play.position, 1.);
}

#[test]
fn trackpad_and_wheel_handle_batched_input_and_ignore_the_toolbar() {
    let mut s = Screen::new(SIZE);
    s.frame(vec![Event::Paste("Line\n".repeat(16))]);
    s.click("Read script");
    let scroll = |unit, y| Event::MouseWheel {
        unit,
        delta: vec2(0., y),
        modifiers: Modifiers::NONE,
    };
    let over = Event::PointerMoved(pos2(50., 90.));
    s.frame(vec![over.clone(), scroll(MouseWheelUnit::Line, -2.)]);
    assert_eq!(s.app.play.position, 2.);
    s.frame(vec![
        scroll(MouseWheelUnit::Point, -11.),
        scroll(MouseWheelUnit::Point, -31.),
    ]);
    assert_eq!(s.app.play.position, 3.);
    s.frame(vec![scroll(MouseWheelUnit::Point, -6.)]);
    assert_eq!(s.app.play.position, 4.);
    s.frame(vec![scroll(MouseWheelUnit::Page, 1.)]);
    assert_eq!(s.app.play.position, 1.);
    s.frame(vec![scroll(MouseWheelUnit::Point, 16.)]);
    s.frame(vec![
        Event::PointerMoved(pos2(50., SIZE[1] - 24.)),
        scroll(MouseWheelUnit::Line, -6.),
    ]);
    s.frame(vec![over, scroll(MouseWheelUnit::Point, 10.)]);
    assert_eq!(s.app.play.position, 1.);
    s.frame(vec![scroll(MouseWheelUnit::Point, -24.)]);
    assert_eq!(s.app.play.position, 2.);
    s.frame(vec![
        scroll(MouseWheelUnit::Line, -4.),
        scroll(MouseWheelUnit::Line, 1.),
    ]);
    assert_eq!(s.app.play.position, 5.);
}

#[test]
fn suspended_editor_cancels_pending_paste_before_accessing_clipboard() {
    let mut s = Screen::new(MIN);
    s.frame(vec![Event::Text("Protected".into())]);
    let paste_pos = s
        .labels
        .iter()
        .find(|(name, _)| name == icon::CLIPBOARD_TEXT)
        .unwrap()
        .1;
    s.app.read_clipboard = || panic!("do not read a stale clipboard request");
    s.app.paste_next_frame = true;
    s.protected = false;
    s.settle();
    s.click_at(paste_pos);
    assert!(
        !s.labels
            .iter()
            .any(|(name, _)| name == icon::CLIPBOARD_TEXT)
    );
    s.protected = true;
    s.settle();
    s.app.paste_next_frame = true;
    s.size = vec2(5., 5.);
    s.settle();
    assert!(s.labels.is_empty());
    s.size = SIZE.into();
    s.settle();
    assert_eq!(s.app.script.text, "Protected");
}

#[test]
fn multibyte_pastes_are_limited_by_characters_not_bytes() {
    let mut script = Script::default();
    for unit in ["語", "🌲", "\r\n"] {
        let mut at_limit = format!("\u{feff}{}", unit.repeat(script::LIMIT));
        assert!(script.accept_paste(&mut at_limit));
        assert_eq!(at_limit.chars().count(), script::LIMIT);
        assert!(!script.accept_paste(&mut unit.repeat(script::LIMIT + 1)));
        assert_eq!(script.note, Some(script::TOO_LONG));
    }
}

#[test]
fn rejected_paste_keeps_the_cursor_and_the_previous_undo_history() {
    let mut s = Screen::new(SIZE);
    let original = "Stay here";
    s.frame(vec![Event::Paste(original.into())]);
    s.key(Key::Home);
    let too_long = "x ".repeat(script::LIMIT / 2);
    s.frame(vec![Event::Paste(too_long)]);
    assert_eq!(s.app.script.text, original);
    assert_eq!(s.app.script.words, 2);
    assert!(s.app.script.dirty);
    assert_eq!(s.app.script.note, Some(script::TOO_LONG));
    s.frame(vec![Event::Text("Please ".into())]);
    assert_eq!(s.app.script.text, "Please Stay here");
    let command = |key| Event::Key {
        key,
        pressed: true,
        repeat: false,
        physical_key: None,
        modifiers: Modifiers::COMMAND,
    };
    s.frame(vec![command(Key::Z)]);
    assert!(s.app.script.text.is_empty());
    s.frame(vec![command(Key::Y)]);
    assert_eq!(s.app.script.text, "Please Stay here");
}
