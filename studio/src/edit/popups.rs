use super::{
    layout::{action, choose, hint, primary, section},
    settings::{self, Settings},
    subtitles::clock,
    workspace::{Dialog, Event, Workspace},
};
use crate::style::*;
use eframe::egui::{self, *};
use egui_phosphor::regular as icon;

fn display(ui: &mut Ui, title: &str) {
    ui.label(
        RichText::new(title)
            .font(heading(21.))
            .color(colors(ui).ink),
    );
    ui.add_space(4.);
}
fn export_row(ui: &mut Ui, label: &str, control: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(132., 36.), Sense::hover());
        title_in(ui, r, Align2::LEFT_CENTER, label, 14., colors(ui).soft);
        control(ui);
    });
}
impl Workspace {
    pub fn modals(&mut self, ctx: &Context) {
        if let Some(job) = &self.busy {
            let (label, progress) = job.progress.status();
            Modal::new(Id::new("processing")).show(ctx, |ui| {
                ui.set_width(375.);
                display(ui, tr(&label));
                ui.add(
                    ProgressBar::new(progress)
                        .fill(colors(ui).mint)
                        .show_percentage()
                        .desired_height(14.),
                );
                ui.add_space(5.);
                if ui.button(tr("Cancel")).clicked() {
                    job.progress.cancel()
                }
            });
            return;
        }
        let Some(dialog) = self.dialog.take() else {
            return;
        };
        let was_binding = self.change_key.is_some();
        let mut close = false;
        let id = Id::new(("editor-dialog", std::mem::discriminant(&dialog)));
        let height = (ctx.content_rect().height() - 80.).max(175.);
        let wide = matches!(dialog, Dialog::Export | Dialog::Settings);
        let width = if wide { 536. } else { 410. };
        let response=Modal::new(id)
            .area(Modal::default_area(id).default_size(vec2(width+50.,height+50.)))
            .frame(Frame::new().fill(canvas(ctx).panel).inner_margin(24).corner_radius(17).stroke(Stroke::new(1_f32,canvas(ctx).edge)))
            .show(ctx,|ui|{
                ui.set_width(width);
                ui.set_max_height(height);
                ui.spacing_mut().item_spacing.y=9.;
                let actions=if wide{63.}else{0.};
                ScrollArea::vertical().max_height(height-actions).auto_shrink([false,true]).show(ui,|ui|{
                    ui.set_width(ui.available_width());
                    match &dialog{
                        Dialog::Unsaved(next)=>{
                            display(ui,tr("Save your changes?"));
                            hint(ui,tr("Your video stays on disk. Save an editable project to keep your cuts, audio and effects."));
                            if primary(ui,tr("Save project")){
                                match self.save(false){
                                    Ok(true)=>{self.after(ctx,next.clone());close=true}
                                    Err(e)=>self.notice=Some(e),
                                    _=>{}
                                }
                            }
                            ui.horizontal(|ui|{
                                if ui.button(tr("Discard changes")).clicked(){self.after(ctx,next.clone());close=true}
                                if ui.button(tr("Cancel")).clicked(){close=true}
                            });
                        }
                        Dialog::Relink(file,error)=>{
                            display(ui,tr("Find your original video"));
                            ui.label(error);
                            hint(ui,tr("Choose the recording that belongs to this project. You can then save a new project with the updated location."));
                            if primary(ui,tr("Locate video")){self.event=Some(Event::Relink(file.clone()))}
                            if ui.button(tr("Cancel")).clicked(){close=true}
                        }
                        Dialog::Font(target)=>{
                            display(ui,"Google Fonts");
                            hint(ui,tr("Enter a font family or paste a Google Fonts link."));
                            ui.add(TextEdit::singleline(&mut self.name).desired_width(f32::INFINITY).hint_text("Crimson Pro").char_limit(2048));
                            let family=super::fonts::family(&self.name);
                            if let Ok(name)=&family {
                                ui.strong(name);
                                hint(ui,tr("Download the regular style to this PC for offline use."));
                            }else if !self.name.is_empty(){hint(ui,tr("Check the font name or link."));}
                            ui.horizontal(|ui|{
                                if ui.button(tr("Cancel")).clicked(){close=true}
                                if ui.add_enabled(family.is_ok(),Button::new(tr("Download font"))).clicked(){
                                    self.event=Some(Event::DownloadFont(target.clone(),self.name.clone()));
                                }
                            });
                        }
                        Dialog::DeleteModel=>{
                            display(ui,tr("Delete the downloaded model?"));
                            hint(ui,tr("Remove Whisper Small from this app to free 488 MB. You can download it again. Your captions and other models will stay on this PC."));
                            ui.horizontal(|ui|{
                                if ui.button(tr("Cancel")).clicked(){close=true}
                                if ui.button(RichText::new(tr("Delete model")).color(colors(ui).red)).clicked() {
                                    self.event=Some(Event::RemoveModel);
                                    close=true;
                                }
                            });
                        }
                        Dialog::Export=>self.export_dialog(ui,&mut close),
                        Dialog::Settings=>self.settings_dialog(ui),
                        Dialog::Presets=>self.presets_dialog(ui,&mut close),
                        Dialog::Done(path)=>{
                            display(ui,tr("Export complete"));
                            ui.label(path.to_string_lossy().as_ref());
                            if primary(ui,tr("Show in folder")){self.event=Some(Event::Reveal(path.clone()));close=true}
                            if ui.button(tr("Back to editor")).clicked(){close=true}
                        }
                        Dialog::Help=>{
                            display(ui,tr("Editing a recording"));
                            for (title,copy) in [
                                (tr("Append video"),tr("Choose a video to add it at the end on its own row. Drag the ruler to scrub.")),
                                (tr("Trim and cut"),tr("Drag the middle to move a clip or an edge to trim it. To remove a section, split at both ends, select it and press Delete.")),
                                (tr("Show the details"),tr("Add a zoom, then click the preview to set its focus. Drag a camera or annotation anywhere on the preview.")),
                                (tr("Audio and narration"),tr("Choose a video clip and detach recording audio to edit each track. Record a voice-over over a free passage, then listen and keep or redo the take.")),
                                (tr("Save and share"),tr("Ctrl+S saves an editable project. Keep your media files where they are. Ctrl+E exports an MP4 with sound or a silent GIF.")),
                            ]{section(ui,title);hint(ui,copy)}
                            if primary(ui,tr("Got it")){close=true}
                        }
                    }
                });
                if matches!(dialog,Dialog::Settings) {
                    ui.separator();
                    if primary(ui,tr("Done")){close=true}
                } else if matches!(dialog,Dialog::Export) && let Some(s)=&self.session {
                    ui.separator();
                    let gif=s.edit().output.export_format=="gif";
                    ui.horizontal(|ui|{
                        if ui.add_sized([135.,36.],Button::new(tr("Cancel"))).clicked(){close=true}
                        if primary(ui,if gif{tr("Export GIF…")}else{tr("Export MP4…")}){
                            self.event=Some(Event::StartExport)
                        }
                    });
                }
            });
        if response.should_close() && !was_binding && self.change_key.is_none() {
            close = true
        }
        if close {
            self.change_key = None;
            if matches!(dialog, Dialog::Settings | Dialog::Presets)
                && let Err(e) = self.settings.persist()
            {
                self.notice = Some(e)
            }
        } else {
            self.dialog = Some(dialog)
        }
    }

    fn export_dialog(&mut self, ui: &mut Ui, close: &mut bool) {
        let Some(s) = &mut self.session else {
            *close = true;
            return;
        };
        display(ui, tr("Export your edit"));
        let has_audio = !s.doc.source.tracks.is_empty()
            || !s.edit().audio_regions.is_empty()
            || s.edit()
                .video_layers
                .iter()
                .any(|v| v.has_audio && !v.muted);
        let has_cues = !s.edit().auto_captions.is_empty();
        let out = &mut s.model().output;
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 39.), Sense::hover());
        if let Some(i) = segments(
            ui,
            r,
            "export format",
            &[tr("MP4 video"), tr("GIF animation")],
            Some(usize::from(out.export_format == "gif")),
        ) {
            out.export_format = ["mp4", "gif"][i].into();
        }
        let gif = out.export_format == "gif";
        let summary = if gif {
            tr("Silent animation")
        } else if has_audio {
            tr("H.264 video with AAC audio")
        } else {
            tr("H.264 video · no audio tracks")
        };
        hint(ui, summary);
        ui.separator();
        export_row(ui, tr("Video size"), |ui| {
            if gif {
                choose(
                    ui,
                    "gif-size",
                    &mut out.gif_size_preset,
                    &[
                        ("medium", tr("Up to 800 px")),
                        ("large", tr("Up to 1280 px")),
                        ("original", tr("Original size")),
                    ],
                );
            } else {
                choose(
                    ui,
                    "quality",
                    &mut out.export_quality,
                    &[
                        ("source", tr("Source resolution")),
                        ("high", "90%"),
                        ("good", "75%"),
                        ("medium", "60%"),
                    ],
                );
            }
        });
        export_row(ui, tr("Frame rate"), |ui| {
            let (fps, values, labels): (&mut u32, &[u32], &[&str]) = if gif {
                (
                    &mut out.gif_frame_rate,
                    &[15, 20, 25, 30],
                    &["15 fps", "20 fps", "25 fps", "30 fps"],
                )
            } else {
                (
                    &mut out.mp4_frame_rate,
                    &[24, 30, 60],
                    &["24 fps", "30 fps", "60 fps"],
                )
            };
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 36.), Sense::hover());
            if let Some(i) = segments(
                ui,
                r,
                "export fps",
                labels,
                values.iter().position(|n| n == fps),
            ) {
                *fps = values[i];
            }
        });
        if gif {
            ui.checkbox(&mut out.gif_loop, tr("Loop animation"));
        } else {
            export_row(ui, tr("Encoder"), |ui| {
                choose(
                    ui,
                    "encoder",
                    &mut out.export_backend_preference,
                    &[
                        ("auto", tr("Automatic · hardware with software fallback")),
                        ("cpu", tr("Software H.264")),
                        ("nvenc", "NVIDIA NVENC"),
                        ("qsv", "Intel Quick Sync"),
                        ("amf", "AMD AMF"),
                    ],
                );
            });
            export_row(ui, tr("Encoding"), |ui| {
                choose(
                    ui,
                    "speed",
                    &mut out.export_encoding_mode,
                    &[
                        ("balanced", tr("Balanced")),
                        ("fast", tr("Faster export")),
                        ("quality", tr("Best quality")),
                    ],
                );
            });
        }
        if has_cues {
            section(ui, tr("Captions"));
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(&mut out.burn_captions, tr("On video"));
                ui.checkbox(&mut out.write_srt, tr("SRT file"));
                ui.checkbox(&mut out.write_vtt, tr("WebVTT file"));
            });
            if out.burn_captions && !s.edit().auto_caption_settings.enabled {
                hint(
                    ui,
                    tr("Show captions in the Captions panel to put them on the video."),
                )
            }
        }
        let [w, h] = s.edit().dimensions(&s.doc.source.info, None);
        let fps = s.edit().output.frame_rate();
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 33.), Sense::hover());
        centered_title(
            ui,
            r,
            &format!(
                "{w} × {h}    ·    {fps} fps    ·    {}",
                clock(s.map.duration)
            ),
            15.,
            colors(ui).mint,
        );
    }

    fn settings_dialog(&mut self, ui: &mut Ui) {
        display(ui, tr("Preferences"));
        appearance(ui);
        self.updates.panel(ui, true);
        ui.separator();
        section(ui, tr("Recordings folder"));
        ui.label(crate::library::display_directory(&self.dir).as_ref());
        if action(ui, icon::FOLDER_OPEN, tr("Change folder")) {
            self.event = Some(Event::Folder)
        }
        ui.checkbox(
            &mut self.settings.auto_zoom,
            tr("Suggest zooms on new cursor recordings"),
        );
        ui.checkbox(&mut self.settings.remember_style,tr("Reuse saved styles on new recordings"))
            .on_hover_text(tr("Remember the frame, motion and export settings when you save or export. Existing projects keep their own settings."));
        ui.separator();
        section(ui, tr("Keyboard shortcuts"));
        if let Some(index) = self.change_key {
            hint(ui, tr("Press a new key combination. Escape cancels."));
            if let Some((key, modifiers)) = ui.input(|i| {
                i.events.iter().find_map(|e| match e {
                    egui::Event::Key {
                        key,
                        modifiers,
                        pressed: true,
                        repeat: false,
                        ..
                    } => Some((*key, *modifiers)),
                    _ => None,
                })
            }) {
                if key != Key::Escape
                    && let Err(e) = self.settings.assign(index, key, modifiers)
                {
                    self.notice = Some(e)
                }
                self.change_key = None;
            }
        }
        for (i, (name, _)) in settings::COMMANDS.iter().enumerate() {
            ui.push_id(i, |ui| {
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(
                        vec2(ui.available_width() - 207., 34.),
                        Sense::hover(),
                    );
                    title_in(ui, r, Align2::LEFT_CENTER, tr(name), 14., colors(ui).ink);
                    let label = if self.change_key == Some(i) {
                        tr("Press keys…").into()
                    } else {
                        self.settings.shortcuts[i].display()
                    };
                    if ui.add_sized([197., 34.], Button::new(label)).clicked() {
                        self.change_key = Some(i)
                    }
                })
            });
        }
        if ui.small_button(tr("Reset shortcuts")).clicked() {
            self.settings.shortcuts = Settings::default().shortcuts
        }
        hint(
            ui,
            tr(
                "Ctrl+O opens a file. Ctrl+S saves. Ctrl+Shift+S saves a copy. Ctrl+E exports. Ctrl+Z and Ctrl+Y undo and redo.",
            ),
        );
        if self.settings.focus_shortcut_available() {
            hint(
                ui,
                &format!(
                    "{}  ·  F11     {}  ·  Esc",
                    tr("Focus preview"),
                    tr("Exit focus")
                ),
            );
        }
    }

    fn presets_dialog(&mut self, ui: &mut Ui, close: &mut bool) {
        display(ui, tr("Style presets"));
        hint(
            ui,
            tr(
                "Save the frame, camera placement, cursor, motion, caption style and export options for other recordings.",
            ),
        );
        let Some(s) = &mut self.session else {
            *close = true;
            return;
        };
        ui.add(
            TextEdit::singleline(&mut self.name)
                .char_limit(64)
                .hint_text(tr("Preset name"))
                .desired_width(f32::INFINITY),
        );
        let update = self.settings.presets.contains_key(self.name.trim());
        if primary(
            ui,
            if update {
                tr("Replace preset")
            } else {
                tr("Save preset")
            },
        ) {
            match self.settings.store_preset(&self.name, s.edit()) {
                Ok(()) => self.name.clear(),
                Err(e) => self.notice = Some(e),
            }
        }
        ui.separator();
        let mut remove = None;
        for (name, preset) in &self.settings.presets {
            ui.push_id(name, |ui| {
                ui.horizontal(|ui| {
                    if ui
                        .add_sized([300., 32.], Button::new(name).truncate())
                        .clicked()
                    {
                        settings::apply_preset(s.model(), preset);
                        s.commit(false);
                        *close = true
                    }
                    if ui
                        .button(icon::TRASH)
                        .on_hover_text(tr("Remove preset"))
                        .clicked()
                    {
                        remove = Some(name.clone())
                    }
                })
            });
        }
        if let Some(name) = remove {
            self.settings.presets.remove(&name);
        }
        if ui.button(tr("Close")).clicked() {
            *close = true
        }
    }
    pub fn notification(&mut self, ctx: &Context) {
        if let Some(message) = self.notice.clone() {
            let shown = Area::new(Id::new("editor-message"))
                .order(Order::Foreground)
                .anchor(Align2::CENTER_TOP, vec2(0., 66.))
                .show(ctx, |ui| {
                    Frame::new()
                        .fill(colors(ui).field)
                        .stroke(Stroke::new(1_f32, colors(ui).edge))
                        .inner_margin(12)
                        .corner_radius(11)
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.set_max_width(500.);
                                if ui.button(icon::X).on_hover_text(tr("Dismiss")).clicked() {
                                    self.notice = None
                                }
                                ui.add(Label::new(message).wrap());
                            });
                        });
                });
            if ctx.input(|i| {
                i.pointer.any_pressed()
                    && i.pointer
                        .interact_pos()
                        .is_some_and(|p| !shown.response.rect.contains(p))
            }) {
                self.notice = None
            }
        }
    }
}
