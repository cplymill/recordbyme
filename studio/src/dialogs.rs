use crate::{
    app::{Dialog, Studio},
    audio::device_name,
    destination::{Platform, Secret},
    encoder::Codec,
    publish::Broadcast,
    scene::Corner,
    style::*,
};
use eframe::egui::{self, *};
use egui_phosphor::regular as icon;
use zeroize::Zeroize;

pub(super) fn note(ui: &mut Ui, message: impl Into<String>) {
    ui.label(RichText::new(message).color(colors(ui).soft).size(14.));
}
fn option(ui: &mut Ui, label: &str, glyph: &str, selected: bool) -> bool {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 39.), Sense::hover());
    let res = hit(ui, r, ui.next_auto_id(), true);
    let c = colors(ui);
    paint(
        ui,
        r,
        8,
        if selected {
            c.select
        } else if res.hovered() {
            c.hover
        } else {
            c.field
        },
        if selected {
            c.mint
        } else if res.hovered() {
            c.muted
        } else {
            c.edge
        },
    );
    text(
        ui,
        r.left_center() + vec2(19., 0.),
        Align2::CENTER_CENTER,
        glyph,
        19.,
        if selected {
            colors(ui).mint
        } else {
            colors(ui).soft
        },
    );
    clipped(ui, r.shrink2(vec2(37., 0.)), label, 15., colors(ui).ink);
    if selected {
        text(
            ui,
            r.right_center() - vec2(19., 0.),
            Align2::CENTER_CENTER,
            icon::CHECK,
            18.,
            colors(ui).mint,
        );
    }
    res.on_hover_text(label).clicked()
}
pub(super) fn action(ui: &mut Ui, label: &str, glyph: &str, color: Color32, enabled: bool) -> bool {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 42.), Sense::hover());
    button(ui, r, label, glyph, color, enabled).clicked()
}

impl Studio {
    pub fn modal(&mut self, ctx: &Context, dialog: Dialog) {
        let result = Modal::new(Id::new(("studio-modal", dialog)))
            .frame(
                egui::Frame::popup(&ctx.style())
                    .inner_margin(22)
                    .corner_radius(16)
                    .stroke(Stroke::new(1_f32, canvas(ctx).edge)),
            )
            .backdrop_color(Color32::from_black_alpha(174))
            .show(ctx, |ui| {
                ui.set_width(match dialog {
                    Dialog::Settings => 640.,
                    Dialog::Clips => 492.,
                    Dialog::Avatar => (ctx.content_rect().width() - 92.).clamp(680., 864.),
                    _ => 402.,
                });
                // Modal areas remember the previous frame's height. Give a
                // growing device list or an added hint room up to the viewport.
                ui.set_max_height((ctx.content_rect().height() - 70.).max(160.));
                let title_text = match dialog {
                    Dialog::Screen => tr("Screen or window"),
                    Dialog::Camera => tr("Camera"),
                    Dialog::Avatar => tr("Avatar"),
                    Dialog::Clips => tr("Customize scenes"),
                    Dialog::Device(0) => tr("Desktop audio"),
                    Dialog::Device(_) => tr("Microphone"),
                    Dialog::Settings => tr("Output settings"),
                    Dialog::Key(Platform::YouTube) => tr("YouTube stream key"),
                    Dialog::Key(Platform::Twitch) => tr("Twitch stream key"),
                    Dialog::Live => tr("Go live"),
                    Dialog::Stop => tr("Stop streaming?"),
                    Dialog::Exit => tr("Close Studio?"),
                };
                let (r, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 31.), Sense::hover());
                title_in(
                    ui,
                    area(r.left(), r.top(), r.width() - 38., r.height()),
                    Align2::LEFT_CENTER,
                    title_text,
                    21.,
                    colors(ui).ink,
                );
                if dialog == Dialog::Avatar {
                    self.avatar_options.header(
                        ui,
                        area(r.left() + 140., r.top(), r.width() - 188., r.height()),
                        self.dialog_error,
                        !self.engine.active() || self.engine.program.scene.is_card(),
                    );
                }
                if icon_btn(
                    ui,
                    area(r.right() - 30., r.top(), 30., 30.),
                    tr("Close dialog"),
                    icon::X,
                    colors(ui).soft,
                ) {
                    self.dialog = None;
                }
                ui.add_space(3.);
                let chrome = if dialog == Dialog::Settings {
                    176.
                } else {
                    126.
                };
                let available = (ctx.content_rect().height() - chrome).max(120.);
                ScrollArea::vertical()
                    .id_salt(title_text)
                    .max_height(available)
                    .min_scrolled_height(available)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        if ctx.content_rect().height() < 670. {
                            ui.spacing_mut().item_spacing.y = 5.;
                        }
                        self.dialog_body(ui, dialog);
                        if let Some(error) = self.dialog_error
                            && dialog != Dialog::Avatar
                        {
                            ui.colored_label(colors(ui).gold, error);
                        }
                    });
                if dialog == Dialog::Settings && action(ui, tr("Done"), "", colors(ui).mint, true) {
                    self.dialog = None;
                }
            });
        if result.should_close() && self.dialog == Some(dialog) {
            self.dialog = None;
        }
        if self.dialog != Some(dialog) {
            self.draft.zeroize();
            self.dialog_error = None;
            if matches!(dialog, Dialog::Key(_)) && self.return_to_live && self.dialog.is_none() {
                self.dialog = Some(Dialog::Live);
                self.return_to_live = false;
            }
        }
    }

    fn dialog_body(&mut self, ui: &mut Ui, dialog: Dialog) {
        match dialog {
            Dialog::Screen | Dialog::Camera | Dialog::Device(_) => self.pick_input(ui, dialog),
            Dialog::Settings => self.settings(ui),
            Dialog::Avatar => self.avatar_dialog(ui),
            Dialog::Clips => self.clip_dialog(ui),
            Dialog::Key(platform) => self.key_editor(ui, platform),
            Dialog::Live => self.preflight(ui),
            Dialog::Stop => self.end_stream(ui),
            Dialog::Exit => {
                note(
                    ui,
                    tr("Stop all outputs and finish saving any recording before closing."),
                );
                if action(ui, tr("Stop and close"), icon::STOP, colors(ui).red, true) {
                    self.engine.stop_all();
                    self.closing = true;
                    self.dialog = None;
                }
                if action(ui, tr("Cancel"), "", colors(ui).ink, true) {
                    self.dialog = None;
                }
            }
        }
    }

    fn pick_input(&mut self, ui: &mut Ui, dialog: Dialog) {
        if self.engine.active() && matches!(dialog, Dialog::Screen | Dialog::Camera) {
            note(
                ui,
                tr("Changing an on-air source switches to a silent break. Pick a scene to resume."),
            );
        } else if dialog == Dialog::Screen {
            note(
                ui,
                tr("Select one window to keep the rest of your desktop private."),
            );
        } else if dialog == Dialog::Device(0) {
            note(
                ui,
                tr(
                    "Records everything playing through the selected output, including notifications.",
                ),
            );
        } else if dialog == Dialog::Device(1) {
            let connected = self.devices[1].is_some();
            ui.add_enabled_ui(!connected, |ui| {
                mic_cleanup(ui, &mut self.engine.microphone);
            });
            if connected {
                note(ui, tr("Select Off before changing microphone filters."));
            } else if self.engine.microphone.echo_cancellation {
                note(
                    ui,
                    tr("Echo reduction uses only sound from your selected desktop audio device."),
                );
            }
            ui.separator();
        }
        let mut choice = None;
        if dialog == Dialog::Camera
            && action(ui, tr("Use an avatar"), icon::SMILEY, colors(ui).ink, true)
        {
            self.show(Dialog::Avatar);
            return;
        }
        ScrollArea::vertical()
            .id_salt("inputs")
            .max_height(match dialog {
                Dialog::Camera => 252.,
                Dialog::Device(1) => 235.,
                _ => 310.,
            })
            .auto_shrink([false, true])
            .show(ui, |ui| {
                if option(ui, tr("Off"), icon::POWER, false) {
                    choice = Some(None);
                }
                match dialog {
                    Dialog::Screen => {
                        for (i, (source, label)) in self.screens.iter().enumerate() {
                            let glyph = match source {
                                crate::capture::Source::Display(_) => icon::MONITOR,
                                _ => icon::APP_WINDOW,
                            };
                            if option(ui, label, glyph, false) {
                                choice = Some(Some(i));
                            }
                        }
                        if self.screens.is_empty() {
                            note(ui, tr("No screens or windows available."));
                        }
                    }
                    Dialog::Camera => {
                        if self.camera_scan.is_some() {
                            ui.spinner();
                        } else {
                            for (i, cam) in self.cameras.iter().enumerate() {
                                if option(ui, &cam.name, icon::VIDEO_CAMERA, false) {
                                    choice = Some(Some(i));
                                }
                            }
                            if self.cameras.is_empty() {
                                note(ui, tr("No camera found. Connect a webcam and refresh."));
                            }
                        }
                    }
                    Dialog::Device(index) => {
                        let devices = if index == 0 {
                            &self.audio.speakers
                        } else {
                            &self.audio.microphones
                        };
                        for (i, d) in devices.iter().enumerate() {
                            if option(
                                ui,
                                &device_name(d),
                                if index == 0 {
                                    icon::SPEAKER_HIGH
                                } else {
                                    icon::MICROPHONE
                                },
                                false,
                            ) {
                                choice = Some(Some(i));
                            }
                        }
                        if devices.is_empty() {
                            note(
                                ui,
                                tr("No device available. Check Windows Sound, then refresh."),
                            );
                        }
                    }
                    _ => {}
                }
            });
        if action(
            ui,
            tr("Refresh devices and windows"),
            icon::ARROW_CLOCKWISE,
            colors(ui).ink,
            true,
        ) {
            self.show(dialog);
        }
        if let Some(selection) = choice {
            let result = match dialog {
                Dialog::Screen => self.select_screen(selection),
                Dialog::Camera => self.select_camera(selection),
                Dialog::Device(index) => self.select_audio(index, selection),
                _ => return,
            };
            match result {
                Ok(_) => self.dialog = None,
                Err(message) => self.dialog_error = Some(message),
            }
        }
    }

    pub(super) fn change_recordings_folder(&mut self) {
        if self.editor || self.engine.active() || self.closing {
            return;
        }
        match crate::library::choose_folder() {
            Ok(Some(dir)) => {
                self.engine.dir = dir;
                self.dialog_error = None;
            }
            Ok(None) => {}
            Err(error) => {
                self.engine.notice = Some(error);
                if self.dialog == Some(Dialog::Settings) {
                    self.dialog_error = Some(tr("Choose a folder you can write to."));
                }
            }
        }
    }

    fn settings(&mut self, ui: &mut Ui) {
        let running = self.engine.active();
        let compact = ui.ctx().content_rect().height() < 670.;
        let c = colors(ui);
        ui.horizontal(|ui| {
            let path = crate::library::display_directory(&self.engine.dir);
            let reserve = if self.editor {
                ui.available_width() * 0.5
            } else {
                204.
            };
            let width = (ui.available_width() - reserve).max(80.);
            let (rect, path_response) = ui.allocate_exact_size(vec2(width, 34.), Sense::hover());
            text(
                ui,
                rect.left_center() + vec2(11., 0.),
                Align2::CENTER_CENTER,
                icon::FOLDER_OPEN,
                19.,
                c.soft,
            );
            clipped(
                ui,
                area(rect.left() + 28., rect.top(), width - 32., rect.height()),
                &format!("{}  ·  {}", tr("Save to"), path),
                14.,
                c.soft,
            );
            path_response.on_hover_text(path.as_ref());
            if self.editor {
                note(ui, tr("Change it under More → Recordings Path."));
            } else if ui
                .add_enabled(
                    !running,
                    egui::Button::new(tr("Change folder…")).min_size(vec2(194., 34.)),
                )
                .clicked()
            {
                self.change_recordings_folder();
            }
        });
        ui.separator();
        ui.columns(2, |columns| {
            let ui = &mut columns[0];
            ui.strong(tr("Video quality"));
            note(
                ui,
                if running {
                    tr("Stop recording and streaming to change the quality.")
                } else {
                    tr("One quality preset for the MP4 and both streams.")
                },
            );
            let (r, _) = ui.allocate_exact_size(
                vec2(ui.available_width(), if compact { 112. } else { 124. }),
                Sense::hover(),
            );
            self.quality_grid(ui, r);
            let e = &mut self.engine;
            ui.add_enabled_ui(!running, |ui| match self.hardware {
                None => note(ui, tr("Checking hardware encoders…")),
                Some(Codec::Cpu) => note(
                    ui,
                    format!("{}  ·  {}", tr("Encoder"), tr("Software H.264")),
                ),
                Some(codec) => {
                    if ui
                        .checkbox(
                            &mut self.use_hardware,
                            format!("{} ({})", tr("Use hardware encoding"), codec.name()),
                        )
                        .changed()
                    {
                        e.codec = if self.use_hardware { codec } else { Codec::Cpu };
                    }
                }
            });
            let ui = &mut columns[1];
            ui.strong(tr("Overlay size and position"));
            note(ui, tr("Drag overlay to move  ·  Drag corner to resize"));
            let placement = &mut e.program.placement;
            ui.horizontal(|ui| {
                ui.spacing_mut().slider_width = ui.available_width() - 62.;
                ui.add(
                    Slider::new(&mut placement.size, 0.08..=1.)
                        .step_by(0.01)
                        .show_value(false),
                );
                ui.strong(format!("{:.0}%", placement.size * 100.));
            });
            let (r, _) = ui.allocate_exact_size(
                vec2(ui.available_width(), if compact { 84. } else { 96. }),
                Sense::hover(),
            );
            let size = (r.size() - Vec2::splat(8.)) * 0.5;
            for (i, corner) in Corner::ALL.into_iter().enumerate() {
                let caption = [
                    tr("Top left"),
                    tr("Top right"),
                    tr("Bottom left"),
                    tr("Bottom right"),
                ][i];
                let offset = vec2(
                    u8::from(corner.right()) as f32,
                    u8::from(corner.bottom()) as f32,
                ) * (size + Vec2::splat(8.));
                let rect = Rect::from_min_size(r.min + offset, size);
                let res = hit(ui, rect, ("overlay corner", i), true);
                let mut preset = *placement;
                preset.snap(corner);
                let chosen = *placement == preset;
                let fg = if chosen { c.mint } else { c.soft };
                paint(
                    ui,
                    rect,
                    7,
                    if chosen {
                        c.select
                    } else if res.hovered() {
                        c.hover
                    } else {
                        c.field
                    },
                    if chosen { c.mint } else { c.edge },
                );
                let icon =
                    Rect::from_center_size(rect.left_center() + vec2(23., 0.), vec2(28., 18.));
                paint(ui, icon, 3, Color32::TRANSPARENT, fg);
                let x = if corner.right() {
                    icon.right() - 12.
                } else {
                    icon.left() + 3.
                };
                let y = if corner.bottom() {
                    icon.bottom() - 9.
                } else {
                    icon.top() + 3.
                };
                ui.painter().rect_filled(area(x, y, 9., 6.), 1, fg);
                title_in(
                    ui,
                    area(
                        rect.left() + 46.,
                        rect.top(),
                        rect.width() - 52.,
                        rect.height(),
                    ),
                    Align2::LEFT_CENTER,
                    caption,
                    14.,
                    if chosen { c.mint } else { c.ink },
                );
                if res.on_hover_text(caption).clicked() {
                    *placement = preset;
                }
            }
        });
        ui.separator();
        appearance(ui);
        self.updates.panel(ui, !running);
    }

    fn key_editor(&mut self, ui: &mut Ui, platform: Platform) {
        let d = &mut self.destinations[platform as usize - 1];
        note(
            ui,
            match platform {
                Platform::YouTube => tr(
                    "Copy the stream key from YouTube Studio’s Live Control Room. Set visibility there before starting.",
                ),
                Platform::Twitch => tr(
                    "Copy your primary stream key from the Twitch Creator Dashboard under Settings → Stream.",
                ),
            },
        );
        if self.engine.active() && self.engine.program.scene.needs_screen() {
            note(
                ui,
                tr("Switch to Be right back before opening your dashboard to protect your key."),
            );
        } else {
            ui.hyperlink_to(
                format!(
                    "Open {} dashboard  {}",
                    platform.label(),
                    icon::ARROW_SQUARE_OUT
                ),
                platform.dashboard(),
            );
        }
        ui.add_space(3.);
        let hint = if d.key.is_empty() {
            tr("Paste stream key")
        } else {
            tr("Paste a replacement key")
        };
        let response = ui.add(
            TextEdit::singleline(&mut *self.draft)
                .id_salt(("stream-key", platform as usize))
                .password(true)
                .hint_text(hint)
                .char_limit(300)
                .margin(Margin::same(11))
                .desired_width(f32::INFINITY),
        );
        // egui keeps an undo history even in password fields. Never restore
        // a previous key after cancelling or clearing the dialog.
        if let Some(mut state) = egui::text_edit::TextEditState::load(ui.ctx(), response.id) {
            state.clear_undoer();
            state.store(ui.ctx(), response.id);
        }
        if response.changed() {
            self.dialog_error = None;
        }
        ui.checkbox(
            &mut self.remember,
            tr("Remember in Windows Credential Manager"),
        );
        note(
            ui,
            tr("Leave unchecked to keep the key only until Studio closes."),
        );
        let valid = platform.validate(self.draft.trim());
        if !self.draft.is_empty() && !valid {
            ui.colored_label(
                colors(ui).gold,
                if platform == Platform::Twitch {
                    tr("Use just the Twitch key beginning with live_.")
                } else {
                    tr("Enter only the YouTube key, without a server URL.")
                },
            );
        }
        if action(ui, tr("Use key"), icon::CHECK, colors(ui).mint, valid) {
            let key = Secret::new(self.draft.trim().to_owned());
            if self.remember && !platform.save(&key) {
                self.dialog_error = Some(tr(
                    "Could not save the key. Uncheck Remember to use it for this session.",
                ));
                return;
            }
            if !self.remember && d.saved && !platform.forget() {
                self.dialog_error = Some(tr("Could not remove the previously saved key."));
                return;
            }
            d.key = key;
            d.saved = self.remember;
            d.enabled = true;
            self.dialog = None;
        } else if !d.key.is_empty() && action(ui, tr("Remove key"), "", colors(ui).ink, true) {
            if d.saved && !platform.forget() {
                self.dialog_error = Some(tr("Could not remove the saved key."));
                return;
            }
            d.key.zeroize();
            d.enabled = false;
            d.saved = false;
            self.dialog = None;
        }
    }

    fn end_stream(&mut self, ui: &mut Ui) {
        let can_play = self.engine.can_end_with_outro();
        let recording = self.engine.recording().is_some_and(|task| !task.stopping());
        if can_play {
            let cards = &self.engine.program.cards;
            let ending = &cards.ending;
            let name = ending
                .file
                .as_deref()
                .and_then(|path| path.file_name())
                .and_then(|n| n.to_str())
                .unwrap_or_else(|| {
                    if ending.title.trim().is_empty() {
                        tr("Thanks for watching!")
                    } else {
                        ending.title.trim()
                    }
                });
            ui.add(Label::new(RichText::new(name).color(colors(ui).mint).size(17.)).truncate())
                .on_hover_text(name);
            let length = if cards.ending_video() {
                tr("Play once").to_owned()
            } else {
                format!("{} s", cards.duration())
            };
            let audio = if cards.ending_video() && ending.gain() > 0. {
                tr("Clip audio only")
            } else {
                tr("All audio muted")
            };
            note(ui, format!("{length}   ·   {audio}"));
            note(
                ui,
                tr(
                    "The ending stops all streams. Your microphone and desktop stay muted during playback.",
                ),
            );
            if recording {
                ui.checkbox(
                    &mut self.end_recording,
                    tr("Stop local recording with the stream"),
                );
            }
            ui.add_space(4.);
            if action(
                ui,
                tr("Play outro and end"),
                icon::PLAY,
                colors(ui).mint,
                true,
            ) {
                self.begin_ending();
                self.dialog = None;
                return;
            }
        } else {
            note(
                ui,
                if recording {
                    tr("This ends all streams. The local recording will continue.")
                } else {
                    tr("This disconnects Studio from all active streaming destinations.")
                },
            );
        }
        if action(
            ui,
            if can_play {
                tr("End now")
            } else {
                tr("Stop streaming")
            },
            icon::STOP,
            colors(ui).red,
            true,
        ) {
            self.engine.end_now(self.end_recording && can_play);
            self.dialog = None;
        }
        if action(ui, tr("Cancel"), "", colors(ui).ink, true) {
            self.dialog = None;
        }
    }

    fn preflight(&mut self, ui: &mut Ui) {
        let mut setup = None;
        for d in &mut self.destinations {
            let glyph = if d.service == Platform::YouTube {
                icon::YOUTUBE_LOGO
            } else {
                icon::TWITCH_LOGO
            };
            let label = if d.key.is_empty() {
                format!("Set up {}", d.service.label())
            } else if d.enabled {
                format!("{}    ✓", d.service.label())
            } else {
                d.service.label().into()
            };
            if option(ui, &label, glyph, d.enabled) {
                self.test = false;
                if d.key.is_empty() {
                    setup = Some(d.service);
                } else {
                    d.enabled = !d.enabled;
                }
            }
        }
        if let Some(service) = setup {
            self.show(Dialog::Key(service));
            return;
        }
        let count = self.destinations.iter().filter(|d| d.enabled).count();
        if self.destinations[1].enabled && count == 1 {
            ui.checkbox(&mut self.test, tr("Twitch bandwidth test only"));
        } else {
            self.test = false;
        }
        if self.engine.recording().is_some_and(|t| !t.stopping()) {
            ui.colored_label(colors(ui).mint, tr("Recording locally"));
        } else if !self.test {
            ui.checkbox(&mut self.record_with_stream, tr("Record a local copy"))
                .on_hover_text(self.engine.dir.display().to_string());
        }
        let program = &self.engine.program;
        let ready = self.engine.can_start() && program.scene != crate::scene::Scene::Ending;
        let audible = (program.channels[0].audible(), program.channels[1].audible());
        let sound = if program.scene.is_card() {
            tr(program.card_sound())
        } else {
            match audible {
                (true, true) => tr("Desktop audio and microphone"),
                (true, false) => tr("Desktop audio only"),
                (false, true) => tr("Microphone only"),
                (false, false) => tr("No audio enabled"),
            }
        };
        ui.separator();
        ui.label(format!(
            "{}   ·   {}",
            tr(program.title(program.scene)),
            self.engine.quality.label()
        ));
        if program.scene.needs_screen()
            && let Some((name, _)) = &self.screen
        {
            note(ui, name);
        }
        if program.scene.needs_camera() {
            if let Some(avatar) = &self.avatar {
                note(ui, &avatar.name);
                if avatar.live {
                    ui.colored_label(
                        colors(ui).gold,
                        tr("Live face shows your real eyes and mouth."),
                    );
                }
            } else if let Some((camera, _)) = &self.camera {
                note(ui, &camera.name);
            }
        }
        ui.colored_label(
            if !program.scene.is_card() && audible == (false, false) {
                colors(ui).gold
            } else {
                colors(ui).soft
            },
            sound,
        );
        if count > 0 {
            note(
                ui,
                format!(
                    "Allow at least {:.1} Mbps upload plus headroom.",
                    count as f32 * (self.engine.quality.kbps + 128) as f32 / 1000.
                ),
            );
        }
        if !ready {
            ui.colored_label(
                colors(ui).gold,
                if program.scene == crate::scene::Scene::Ending {
                    tr("Choose another scene before going live.")
                } else if program.active_clip().is_some() {
                    tr("Waiting for the scene clip.")
                } else {
                    tr("Choose a source or use Starting soon or Be right back.")
                },
            );
        } else if count == 0 {
            note(ui, tr("Select at least one destination."));
        } else if self.test {
            note(
                ui,
                tr("Sends to Twitch Inspector with live viewing disabled."),
            );
        } else {
            note(
                ui,
                tr(
                    "The channel may go live immediately. Check visibility and stream status on each dashboard.",
                ),
            );
        }
        let label = if self.test {
            tr("Start Twitch test")
        } else if count == 2 {
            tr("Send to YouTube and Twitch")
        } else if self.destinations[1].enabled {
            tr("Send to Twitch")
        } else if count == 1 {
            tr("Send to YouTube")
        } else {
            tr("Start stream")
        };
        if action(
            ui,
            label,
            icon::BROADCAST,
            colors(ui).mint,
            ready && count > 0,
        ) {
            if self.record_with_stream && !self.test && self.engine.recording().is_none() {
                self.engine.start_recording();
            }
            for d in self.destinations.iter().filter(|d| d.enabled) {
                self.engine.start_stream(Broadcast {
                    platform: d.service,
                    key: d.key.clone(),
                    test: self.test,
                });
            }
            self.dialog = None;
        }
    }
}
