use super::{
    Result,
    inspector::{file_label, font, slider, tint},
    layout::{action, choose, hint, primary, section},
    model::{CaptionStyle, Motion, Pointer},
    project::save_bytes,
    session::{Command, Session, Tab},
    settings::Settings,
    subtitles,
    timeline::Item,
    transcribe,
    workspace::Event,
};
use crate::picker::{self, Media};
use crate::style::tr;
use eframe::egui::*;
use egui_phosphor::regular as icon;

fn ease(ui: &mut Ui, name: &str, value: &mut String) {
    hint(ui, name);
    choose(
        ui,
        name,
        value,
        &[
            ("recordly", tr("Classic")),
            ("glide", tr("Glide")),
            ("smooth", tr("Smooth")),
            ("snappy", tr("Snappy")),
            ("linear", tr("Linear")),
        ],
    );
}

fn zoom_motion(ui: &mut Ui, v: &mut Motion) {
    ui.checkbox(&mut v.connect_zooms, tr("Connect nearby zooms"));
    ui.checkbox(&mut v.zoom_classic_mode, tr("Lock zoom focus"));
    slider(
        ui,
        tr("Zoom in (ms)"),
        &mut v.zoom_in_duration_ms,
        60.0..=4000.,
    );
    slider(
        ui,
        tr("Start early (ms)"),
        &mut v.zoom_in_overlap_ms,
        0.0..=v.zoom_in_duration_ms.max(0.),
    );
    slider(
        ui,
        tr("Zoom out (ms)"),
        &mut v.zoom_out_duration_ms,
        60.0..=4000.,
    );
    ease(ui, tr("Zoom in easing"), &mut v.zoom_in_easing);
    ease(ui, tr("Zoom out easing"), &mut v.zoom_out_easing);
    if v.connect_zooms {
        slider(
            ui,
            tr("Connect if within (ms)"),
            &mut v.connected_zoom_gap_ms,
            0.0..=5000.,
        );
        slider(
            ui,
            tr("Pan duration (ms)"),
            &mut v.connected_zoom_duration_ms,
            60.0..=4000.,
        );
        ease(ui, tr("Pan easing"), &mut v.connected_zoom_easing);
    }
    slider(ui, tr("Smoothness"), &mut v.zoom_smoothness, 0.0..=1.);
    if slider(ui, tr("Motion blur"), &mut v.zoom_motion_blur, 0.0..=2.) {
        v.zoom_temporal_motion_blur = v.zoom_motion_blur
    }
    ui.collapsing(tr("Advanced motion"), |ui| {
        slider(
            ui,
            tr("Camera stiffness"),
            &mut v.camera_spring_stiffness_multiplier,
            0.25..=3.,
        );
        slider(
            ui,
            tr("Camera damping"),
            &mut v.camera_spring_damping_multiplier,
            0.25..=3.,
        );
        slider(
            ui,
            tr("Camera mass"),
            &mut v.camera_spring_mass_multiplier,
            0.25..=3.,
        );
        let mut samples = v.zoom_motion_blur_sample_count.unwrap_or(3);
        if slider(
            ui,
            tr("Blur samples"),
            &mut samples,
            1..=Motion::MAX_SAMPLES as u32,
        ) {
            v.zoom_motion_blur_sample_count = Some(samples)
        }
        let mut shutter = v.zoom_motion_blur_shutter_fraction.unwrap_or(0.5);
        if slider(
            ui,
            tr("Shutter fraction"),
            &mut shutter,
            0.0..=Motion::MAX_SHUTTER,
        ) {
            v.zoom_motion_blur_shutter_fraction = Some(shutter)
        }
        slider(
            ui,
            tr("Temporal blur"),
            &mut v.zoom_temporal_motion_blur,
            0.0..=2.,
        );
        let tuning = &mut v.zoom_motion_blur_tuning;
        slider(
            ui,
            tr("Pan threshold (px/s)"),
            &mut tuning.pan_velocity_threshold,
            0.0..=240.,
        );
        slider(
            ui,
            tr("Zoom threshold (/s)"),
            &mut tuning.zoom_velocity_threshold,
            0.0..=0.4,
        );
        slider(
            ui,
            tr("Pan blur (px)"),
            &mut tuning.max_directional_blur_px,
            0.0..=96.,
        );
        slider(
            ui,
            tr("Zoom blur strength"),
            &mut tuning.max_radial_blur_strength,
            0.0..=1.5,
        );
    });
    if ui.button(tr("Reset zoom settings")).clicked() {
        *v = Motion::default()
    }
}

fn pointer(ui: &mut Ui, v: &mut Pointer) -> Result<()> {
    ui.checkbox(&mut v.show_cursor, tr("Show cursor"));
    ui.checkbox(&mut v.loop_cursor, tr("Loop cursor motion"));
    choose(
        ui,
        "cursor",
        &mut v.cursor_style,
        &[
            ("windows11", tr("Pearl")),
            ("macos", tr("Ink")),
            ("tahoe", tr("Mint")),
            ("tahoe-inverted", tr("Coral")),
            ("dot", tr("Dot")),
            ("figma", tr("Minimal")),
        ],
    );
    if action(ui, icon::IMAGE_SQUARE, tr("Use custom pointer"))
        && let Some(path) = picker::choose(Media::Image)?
    {
        v.cursor_style = path.to_string_lossy().into_owned();
    }
    slider(ui, tr("Pointer size"), &mut v.cursor_size, 0.5..=10.);
    ui.horizontal_wrapped(|ui| {
        for (label, s, b, w) in [
            (tr("Precise"), 0., 0., 0.),
            (tr("Smooth"), 0.67, 2., 0.4),
            (tr("Fluid"), 0.96, 2.5, 0.8),
        ] {
            if ui.small_button(label).clicked() {
                v.cursor_smoothing = s;
                v.cursor_click_bounce = b;
                v.cursor_sway = w;
            }
        }
    });
    slider(ui, tr("Smoothing"), &mut v.cursor_smoothing, 0.0..=1.);
    slider(ui, tr("Motion blur"), &mut v.cursor_motion_blur, 0.0..=2.);
    slider(ui, tr("Sway"), &mut v.cursor_sway, 0.0..=2.);
    ui.collapsing(tr("Spring settings"), |ui| {
        slider(
            ui,
            tr("Stiffness"),
            &mut v.cursor_spring_stiffness_multiplier,
            0.25..=3.,
        );
        slider(
            ui,
            tr("Damping"),
            &mut v.cursor_spring_damping_multiplier,
            0.25..=3.,
        );
        slider(
            ui,
            tr("Mass"),
            &mut v.cursor_spring_mass_multiplier,
            0.25..=3.,
        );
    });
    section(ui, tr("Click effect"));
    choose(
        ui,
        "click",
        &mut v.cursor_click_effect,
        &[
            ("none", tr("None")),
            ("spotlight", tr("Spotlight")),
            ("ripple", tr("Ripple")),
            ("echo", tr("Echo")),
        ],
    );
    if v.cursor_click_effect != "none" {
        tint(ui, tr("Click color"), &mut v.cursor_click_effect_color);
        slider(
            ui,
            tr("Effect size"),
            &mut v.cursor_click_effect_scale,
            0.1..=4.,
        );
        slider(
            ui,
            tr("Opacity"),
            &mut v.cursor_click_effect_opacity,
            0.0..=1.,
        );
        slider(
            ui,
            tr("Effect duration (ms)"),
            &mut v.cursor_click_effect_duration_ms,
            50.0..=3000.,
        );
    }
    slider(ui, tr("Click bounce"), &mut v.cursor_click_bounce, 0.0..=5.);
    slider(
        ui,
        tr("Bounce duration (ms)"),
        &mut v.cursor_click_bounce_duration,
        50.0..=2000.,
    );
    if ui.button(tr("Reset cursor")).clicked() {
        *v = Pointer::default()
    }
    Ok(())
}

fn captions(
    ui: &mut Ui,
    v: &mut CaptionStyle,
    settings: &mut Settings,
    event: &mut Option<Event>,
) -> Result<()> {
    ui.checkbox(&mut v.timeline_quick_add, tr("Quick add on timeline"));
    font(
        ui,
        &mut v.font_family,
        settings,
        event,
        super::fonts::Target::Captions,
    )?;
    slider(ui, tr("Font size"), &mut v.font_size, 12.0..=120.);
    slider(ui, tr("Bottom offset (%)"), &mut v.bottom_offset, 0.0..=90.);
    slider(ui, tr("Maximum width (%)"), &mut v.max_width, 15.0..=100.);
    slider(ui, tr("Rows"), &mut v.max_rows, 1..=6);
    choose(
        ui,
        "animation",
        &mut v.animation_style,
        &[
            ("none", tr("No animation")),
            ("fade", tr("Fade")),
            ("rise", tr("Rise")),
            ("pop", tr("Pop")),
        ],
    );
    slider(ui, tr("Box radius"), &mut v.box_radius, 0.0..=80.);
    slider(
        ui,
        tr("Background opacity"),
        &mut v.background_opacity,
        0.0..=1.,
    );
    tint(ui, tr("Active text"), &mut v.text_color);
    tint(ui, tr("Other words"), &mut v.inactive_text_color);
    Ok(())
}

impl Session {
    pub fn motion_settings(&mut self, ui: &mut Ui, settings: &mut Settings) -> Result<()> {
        if self.tab == Tab::Zoom {
            section(ui, tr("Zoom"));
            if let Some(Item::Zoom(i)) = self.selected {
                let z = &mut self.model().zoom_regions[i];
                choose(
                    ui,
                    "zoom-type",
                    &mut z.mode,
                    &[
                        ("manual", tr("Manual focus")),
                        ("auto", tr("Follow cursor")),
                    ],
                );
                slider(ui, tr("Zoom depth"), &mut z.depth, 1..=6);
                if z.mode == "manual" {
                    hint(ui, tr("Click the preview to set the zoom center."));
                    slider(ui, tr("Horizontal focus"), &mut z.focus.cx, 0.0..=1.);
                    slider(ui, tr("Vertical focus"), &mut z.focus.cy, 0.0..=1.);
                }
                if action(ui, icon::TRASH, tr("Remove zoom")) {
                    self.run(Command::Delete)
                }
            } else if primary(ui, tr("Add zoom here")) {
                self.run(Command::Zoom)
            }
        } else {
            section(ui, tr("Cursor"));
            if self.doc.source.cursor.is_empty() {
                hint(
                    ui,
                    tr(
                        "This video has no separate cursor track. Use Quick record to capture cursor activity.",
                    ),
                );
            } else {
                pointer(ui, &mut self.model().pointer)?;
            }
        }
        if !self.doc.source.cursor.is_empty() && action(ui, icon::MAGIC_WAND, tr("Suggest zooms")) {
            self.run(Command::Suggest)
        }
        if ui
            .checkbox(&mut settings.auto_zoom, tr("Auto zoom new recordings"))
            .changed()
        {
            settings.persist()?
        }
        ui.separator();
        section(ui, tr("Zoom motion"));
        zoom_motion(ui, &mut self.model().motion);
        Ok(())
    }

    pub fn caption_settings(
        &mut self,
        ui: &mut Ui,
        event: &mut Option<Event>,
        settings: &mut Settings,
    ) -> Result<()> {
        section(ui, tr("Captions"));
        ui.checkbox(
            &mut self.model().auto_caption_settings.enabled,
            tr("Show captions"),
        );
        ui.horizontal_wrapped(|ui| {
            if action(ui, icon::PLUS, tr("Add")) {
                self.run(Command::Caption)
            }
            if action(ui, icon::FOLDER_OPEN, tr("Import")) {
                self.run(Command::Subtitles)
            }
        });
        if let Some(Item::Caption(i)) = self.selected
            && let Some(cue) = self.model().auto_captions.get_mut(i)
        {
            hint(
                ui,
                &format!(
                    "{} – {}",
                    subtitles::clock(cue.span.start_ms),
                    subtitles::clock(cue.span.end_ms)
                ),
            );
            if ui
                .add(
                    TextEdit::multiline(&mut cue.text)
                        .desired_width(f32::INFINITY)
                        .desired_rows(3),
                )
                .changed()
            {
                cue.edited_text()
            }
            let (mut start, mut end) = (cue.span.start_ms / 1000., cue.span.end_ms / 1000.);
            let mut changed = false;
            ui.horizontal_wrapped(|ui| {
                changed |= ui
                    .add(
                        DragValue::new(&mut start)
                            .speed(0.01)
                            .fixed_decimals(3)
                            .suffix(" s"),
                    )
                    .on_hover_text(tr("Start"))
                    .changed();
                ui.label("–");
                changed |= ui
                    .add(
                        DragValue::new(&mut end)
                            .speed(0.01)
                            .fixed_decimals(3)
                            .suffix(" s"),
                    )
                    .on_hover_text(tr("End"))
                    .changed();
            });
            if changed {
                self.model()
                    .set_range(Item::Caption(i), start * 1000., end * 1000., false)?;
            }
            ui.horizontal_wrapped(|ui| {
                if ui.small_button(tr("Split")).clicked() {
                    self.run(Command::Split)
                }
                if ui.small_button(tr("Merge next")).clicked() {
                    match self.model().merge_next_caption(i) {
                        Ok(index) => {
                            self.select(Item::Caption(index));
                            self.commit(false);
                        }
                        Err(message) => self.notice = Some(message),
                    }
                }
                if ui.small_button(tr("Remove")).clicked() {
                    self.run(Command::Delete)
                }
            });
        }
        if !self.edit().auto_captions.is_empty() {
            let mut select = None;
            ScrollArea::vertical()
                .max_height(128.)
                .id_salt("cues")
                .show(ui, |ui| {
                    for i in self.edit().caption_order() {
                        let c = &self.edit().auto_captions[i];
                        let text = format!(
                            "{}  {}",
                            &subtitles::clock(c.span.start_ms)[3..8],
                            c.text.replace('\n', " ")
                        );
                        if ui
                            .add(
                                Button::selectable(
                                    self.selected == Some(Item::Caption(i)),
                                    RichText::new(text).size(13.),
                                )
                                .truncate(),
                            )
                            .clicked()
                        {
                            select = Some((i, c.span.start_ms))
                        }
                    }
                });
            if let Some((i, t)) = select {
                self.seek(t);
                self.select(Item::Caption(i))
            }
            for ext in ["srt", "vtt"] {
                if ui
                    .small_button(if ext == "srt" {
                        tr("Save SRT file")
                    } else {
                        tr("Save VTT file")
                    })
                    .clicked()
                    && let Some(path) = picker::save(&self.doc.source.video.with_extension(ext))?
                {
                    if !super::media::extension_is(&path, &[ext]) {
                        return Err(format!("Choose a .{ext} file."));
                    }
                    let cues = self.map.project_cues(&self.edit().auto_captions);
                    save_bytes(&path, subtitles::serialize(&cues, ext == "vtt").as_bytes())?;
                    self.notice = Some(tr("Captions saved.").into())
                }
            }
        }
        ui.separator();
        section(ui, tr("Local transcription"));
        choose(
            ui,
            "spoken-language",
            &mut self.model().auto_caption_settings.language,
            &[
                ("auto", tr("Detect language")),
                ("en", "English"),
                ("es", "Español"),
                ("de", "Deutsch"),
                ("fr", "Français"),
                ("pt", "Português"),
                ("it", "Italiano"),
                ("nl", "Nederlands"),
                ("ru", tr("Russian")),
                ("zh", tr("Chinese")),
                ("ja", tr("Japanese")),
                ("ko", tr("Korean")),
                ("hi", tr("Hindi")),
            ],
        );
        if let Some(path) = transcribe::model(settings.model.as_deref()) {
            hint(ui, &file_label(&path.to_string_lossy()));
            if primary(ui, tr("Generate captions")) {
                *event = Some(Event::Generate);
            }
            if !self.edit().auto_captions.is_empty() {
                hint(ui, tr("Replaces these captions. Use Undo to restore them."))
            }
        } else {
            hint(
                ui,
                tr("Whisper runs on this computer. Use an existing model or download one once."),
            );
            if primary(ui, &format!("{} · 488 MB", tr("Download model"))) {
                *event = Some(Event::Download)
            }
        }
        if ui.button(tr("Choose local model")).clicked()
            && let Some(p) = picker::choose(Media::Model)?
        {
            settings.model = Some(p);
            settings.persist()?;
        }
        if settings.model.is_some() && settings.model!=transcribe::model(None) && ui.small_button(tr("Clear model")).on_hover_text(tr("Forget the selected file. Keep it on disk and use the default model when available.")).clicked() {
            settings.model=None;
            settings.persist()?;
        }
        if let Some(path) = transcribe::managed().filter(|p| p.is_file()) {
            if ui.small_button(tr("Delete downloaded model…")).clicked() {
                *event = Some(Event::ConfirmModelRemoval);
            }
            if ui.small_button(tr("Show in folder")).clicked() {
                *event = Some(Event::Reveal(path));
            }
        }
        ui.separator();
        section(ui, tr("Caption style"));
        captions(ui, &mut self.model().auto_caption_settings, settings, event)?;
        Ok(())
    }
}
