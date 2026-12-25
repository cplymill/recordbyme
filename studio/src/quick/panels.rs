use super::{FIXTURE, Panel, Quick, SIZE};
use crate::{audio, capture::Source, library, picker, style::*};
use eframe::egui::*;
use egui_phosphor::regular as icon;

fn row(ui: &mut Ui, id: impl std::hash::Hash, label: &str, glyph: &str, selected: bool) -> bool {
    let (_, r) = ui.allocate_space(vec2(ui.available_width(), 38.));
    let response = hit(ui, r, id, true);
    let color = if selected {
        colors(ui).mint
    } else {
        colors(ui).soft
    };
    ui.painter().rect_filled(
        r,
        7,
        if selected {
            colors(ui).select
        } else if response.hovered() {
            colors(ui).hover
        } else {
            colors(ui).panel
        },
    );
    text(
        ui,
        r.left_center() + vec2(20., 0.),
        Align2::CENTER_CENTER,
        glyph,
        18.,
        color,
    );
    clipped(
        ui,
        r.shrink2(vec2(37., 0.)),
        label,
        14.5,
        if selected {
            colors(ui).mint
        } else {
            colors(ui).ink
        },
    );
    if selected {
        text(
            ui,
            r.right_center() - vec2(20., 0.),
            Align2::CENTER_CENTER,
            icon::CHECK,
            18.,
            color,
        )
    }
    response.on_hover_text(label).clicked()
}
fn label(ui: &mut Ui, s: &str) {
    ui.label(RichText::new(s).font(heading(15.)).color(colors(ui).ink));
}
fn help(ui: &mut Ui, s: &str) {
    ui.label(RichText::new(s).size(13.).color(colors(ui).soft));
}

impl Quick {
    pub(super) fn panel_body(&mut self, ui: &mut Ui, panel: Panel) {
        let body = area(0., SIZE[1], SIZE[0], panel.height());
        line(ui, body.left_top(), body.right_top());
        let r = body.shrink2(vec2(21., 15.));
        ui.scope_builder(UiBuilder::new().id_salt(panel).max_rect(r), |ui| {
            ui.set_clip_rect(r.intersect(ui.clip_rect()));
            ui.spacing_mut().item_spacing = vec2(9., 7.);
            match panel {
                Panel::Source => self.sources_panel(ui),
                Panel::Sound | Panel::Microphone => {
                    self.audio_panel(ui, usize::from(panel == Panel::Microphone))
                }
                Panel::Camera => self.camera_panel(ui),
                Panel::Delay => {
                    label(ui, tr("Start recording after"));
                    let times = [0, 3, 5, 10];
                    let (r, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 38.), Sense::hover());
                    if let Some(i) = segments(
                        ui,
                        r,
                        "delay",
                        &[
                            tr("No delay"),
                            tr("3 seconds"),
                            tr("5 seconds"),
                            tr("10 seconds"),
                        ],
                        times.iter().position(|&t| t == self.settings.delay),
                    ) {
                        self.settings.delay = times[i];
                        self.panel = None;
                        self.save_settings(ui.ctx());
                    }
                }
                Panel::Settings => {
                    ScrollArea::vertical()
                        .auto_shrink(false)
                        .max_height(r.height())
                        .show(ui, |ui| {
                            self.settings_panel(ui);
                            self.updates
                                .panel(ui, self.live.is_none() && self.recorder.is_none());
                        });
                }
                Panel::Discard => {
                    label(ui, tr("Discard the current take?"));
                    help(
                        ui,
                        tr("This will remove the unsaved screen, camera and audio for this take."),
                    );
                    ui.horizontal(|ui| {
                        if ui.button(tr("Keep recording")).clicked() {
                            self.panel = None
                        }
                        if ui.button(tr("Discard and restart")).clicked() {
                            self.restart = true;
                            self.stop(true)
                        }
                        if ui
                            .button(RichText::new(tr("Discard take")).color(colors(ui).red))
                            .clicked()
                        {
                            self.stop(true)
                        }
                    });
                }
                Panel::Notice => {
                    ScrollArea::vertical().max_height(77.).show(ui, |ui| {
                        ui.label(&self.notice);
                    });
                    ui.horizontal(|ui| {
                        if ui.button(tr("Dismiss")).clicked() {
                            self.panel = None;
                        }
                        if let Some(file) = self.last.clone() {
                            if ui.button(tr("Edit last recording")).clicked() {
                                self.open_editor(ui.ctx(), Some(file));
                            }
                            if ui.button(tr("Open folder")).clicked()
                                && !FIXTURE
                                && let Err(e) = library::reveal(&self.dir)
                            {
                                self.message(e)
                            }
                        }
                    });
                }
            }
        });
    }
    fn sources_panel(&mut self, ui: &mut Ui) {
        let mut selected = None;
        ui.columns(2, |columns| {
            for (i, ui) in columns.iter_mut().enumerate() {
                label(ui, [tr("Displays"), tr("Windows")][i]);
                ScrollArea::vertical()
                    .id_salt(i)
                    .max_height(260.)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        let mut any = false;
                        for (idx, (source, name)) in self.sources.iter().enumerate() {
                            if matches!(source, Source::Display(_)) != (i == 0) {
                                continue;
                            }
                            any = true;
                            let active = self.source.as_ref().is_some_and(|(s, _)| s == source);
                            if row(
                                ui,
                                ("source", idx),
                                name,
                                [icon::MONITOR, icon::APP_WINDOW][i],
                                active,
                            ) {
                                selected = Some((*source, name.clone()))
                            }
                        }
                        if !any {
                            help(
                                ui,
                                [
                                    tr("No displays available."),
                                    tr("No visible windows available."),
                                ][i],
                            )
                        }
                    });
            }
        });
        if let Some(source) = selected {
            self.outline.show(source.0);
            self.source = Some(source);
            self.panel = None;
        }
    }
    fn audio_panel(&mut self, ui: &mut Ui, i: usize) {
        label(ui, [tr("System sound"), tr("Microphone")][i]);
        help(
            ui,
            [
                tr(
                    "Choose the device you listen through. This records sound from every app that uses it.",
                ),
                tr("Your microphone is saved as a separate track in the editor."),
            ][i],
        );
        if i == 1 {
            if mic_cleanup(ui, &mut self.settings.cleanup) {
                self.save_settings(ui.ctx())
            }
            if self.settings.cleanup.echo_cancellation {
                help(
                    ui,
                    tr(
                        "Echo reduction uses the selected system sound device. It stays off when system sound is off.",
                    ),
                );
            }
        }
        let devices = if i == 0 {
            &self.devices.speakers
        } else {
            &self.devices.microphones
        };
        ScrollArea::vertical()
            .auto_shrink([false, true])
            .show(ui, |ui| {
                if row(
                    ui,
                    "off",
                    tr("Off"),
                    [icon::SPEAKER_SLASH, icon::MICROPHONE_SLASH][i],
                    self.audio[i].is_none(),
                ) {
                    self.audio[i] = None;
                    self.panel = None;
                }
                if devices.is_empty() {
                    help(
                        ui,
                        tr("No audio devices found. Connect a device and reopen this menu."),
                    )
                }
                for (j, device) in devices.iter().enumerate() {
                    if row(
                        ui,
                        j,
                        &audio::device_name(device),
                        [icon::SPEAKER_HIGH, icon::MICROPHONE][i],
                        self.audio[i].as_ref() == Some(device),
                    ) {
                        self.audio[i] = Some(device.clone());
                        self.panel = None;
                    }
                }
            });
    }
    fn camera_panel(&mut self, ui: &mut Ui) {
        let mut choice = None;
        ui.horizontal(|ui| {
            label(ui, tr("Camera"));
            if ui
                .checkbox(&mut self.settings.preview, tr("Floating preview"))
                .changed()
            {
                if self.settings.preview {
                    if let Err(e) = self.open_preview() {
                        self.message(e)
                    }
                } else {
                    self.end_preview()
                }
                self.save_settings(ui.ctx());
            }
        });
        help(
            ui,
            tr(
                "Your camera is recorded separately. Drag and resize it over the video in the editor.",
            ),
        );
        ScrollArea::vertical()
            .auto_shrink([false, true])
            .show(ui, |ui| {
                if row(
                    ui,
                    "off",
                    tr("Off"),
                    icon::VIDEO_CAMERA_SLASH,
                    self.camera.is_none(),
                ) {
                    choice = Some(None)
                }
                if self.scanning.is_some() {
                    ui.spinner();
                } else if self.cameras.is_empty() {
                    help(
                        ui,
                        tr("No cameras available. Connect a camera and reopen this menu."),
                    )
                }
                for (i, camera) in self.cameras.iter().enumerate() {
                    if row(
                        ui,
                        i,
                        &camera.name,
                        icon::VIDEO_CAMERA,
                        self.camera.as_ref() == Some(camera),
                    ) {
                        choice = Some(Some(camera.clone()))
                    }
                }
            });
        if let Some(device) = choice {
            if device != self.camera {
                self.end_preview();
                self.camera = device;
            }
            self.panel = None;
            if self.settings.preview
                && let Err(e) = self.open_preview()
            {
                self.message(e)
            }
        }
    }
    pub(super) fn open_editor(&mut self, ctx: &Context, file: Option<std::path::PathBuf>) {
        if FIXTURE {
            return;
        }
        self.end_preview();
        if let Err(e) = library::start("--edit", file.as_deref()) {
            self.message(e)
        } else {
            self.panel = None;
            ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
        }
    }
    fn settings_panel(&mut self, ui: &mut Ui) {
        let mut changed = false;
        ui.columns(2, |cols| {
            let ui = &mut cols[0];
            label(ui, tr("Video size"));
            let (r, _) =
                ui.allocate_exact_size(vec2(ui.available_width() - 12., 34.), Sense::hover());
            let heights = [0, 720, 1080, 1440];
            if let Some(i) = segments(
                ui,
                r,
                "quick size",
                &[tr("Source"), "720p", "1080p", "1440p"],
                heights.iter().position(|&h| h == self.settings.height),
            ) && heights[i] != self.settings.height
            {
                self.settings.height = heights[i];
                changed = true;
            }
            let (r, _) =
                ui.allocate_exact_size(vec2(ui.available_width() - 12., 34.), Sense::hover());
            title_in(
                ui,
                area(r.left(), r.top(), r.width() - 196., 34.),
                Align2::LEFT_CENTER,
                tr("Frame rate"),
                14.,
                colors(ui).ink,
            );
            let right = area(r.right() - 188., r.top(), 188., 34.);
            if let Some(i) = segments(
                ui,
                right,
                "quick rate",
                &["30 fps", "60 fps"],
                Some(usize::from(self.settings.fps == 60)),
            ) && [30, 60][i] != self.settings.fps
            {
                self.settings.fps = [30, 60][i];
                changed = true;
            }
            changed |= ui
                .checkbox(
                    &mut self.settings.hardware,
                    tr("Use hardware encoding when available"),
                )
                .changed();
            help(
                ui,
                tr("Source size fits within 4096 × 2304, or the portrait equivalent."),
            );
            let ui = &mut cols[1];
            label(ui, tr("Recording"));
            changed |= ui
                .checkbox(
                    &mut self.settings.protected,
                    tr("Hide toolbar from screen captures"),
                )
                .changed();
            changed |= ui
                .checkbox(
                    &mut self.settings.editable_pointer,
                    tr("Record editable cursor and clicks"),
                )
                .changed();
            changed |= ui
                .checkbox(
                    &mut self.settings.edit_after,
                    tr("Open the editor after recording"),
                )
                .changed();
            ui.add_space(6.);
            help(ui, tr("Ctrl+Alt+P pauses or resumes a take."));
            help(ui, tr("Ctrl+Alt+R stops and saves it."));
        });
        if changed {
            self.save_settings(ui.ctx());
        }
        ui.separator();
        let c = colors(ui);
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.), Sense::hover());
        let display = library::display_directory(&self.dir);
        let path = area(row.left(), row.top(), row.width() - 186., row.height());
        let open = hit(ui, path, "quick recordings", true);
        text(
            ui,
            path.left_center() + vec2(12., 0.),
            Align2::CENTER_CENTER,
            icon::FOLDER_OPEN,
            21.,
            if open.hovered() { c.mint } else { c.soft },
        );
        title_in(
            ui,
            area(path.left() + 33., path.top(), path.width() - 33., 21.),
            Align2::LEFT_CENTER,
            tr("Recordings folder"),
            14.,
            c.ink,
        );
        clipped(
            ui,
            area(path.left() + 33., path.top() + 22., path.width() - 33., 21.),
            display.as_ref(),
            13.,
            c.soft,
        );
        if open.on_hover_text(display.as_ref()).clicked()
            && !FIXTURE
            && let Err(e) = library::reveal(&self.dir)
        {
            self.message(e);
        }
        if button(
            ui,
            area(row.right() - 175., row.top() + 4., 175., 36.),
            tr("Change folder…"),
            icon::PENCIL_SIMPLE,
            c.ink,
            true,
        )
        .clicked()
            && !FIXTURE
        {
            match library::choose_folder() {
                Ok(Some(dir)) => self.dir = dir,
                Err(e) => self.message(e),
                _ => {}
            }
        }
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 36.), Sense::hover());
        let half = (row.width() - 9.) / 2.;
        if button(
            ui,
            area(row.left(), row.top(), half, 36.),
            tr("Editor & library"),
            icon::STACK,
            c.ink,
            true,
        )
        .clicked()
        {
            self.open_editor(ui.ctx(), None);
        }
        if button(
            ui,
            area(row.right() - half, row.top(), half, 36.),
            tr("Open video or project"),
            icon::FOLDER_OPEN,
            c.ink,
            true,
        )
        .clicked()
            && !FIXTURE
        {
            match picker::choose(picker::Media::Any) {
                Ok(Some(p)) => self.open_editor(ui.ctx(), Some(p)),
                Err(e) => self.message(e),
                _ => {}
            }
        }
        ui.separator();
        appearance(ui);
    }
}
