use super::{
    gallery::Gallery,
    layout::{action, choose, hint, section},
    model::{Crop, Edit, Gain, Padding, TextStyle},
    session::{Command, Session, Tab},
    settings::Settings,
    timeline::Item,
    workspace::Event,
};
use crate::{
    picker::{self, Media},
    style::*,
};
use eframe::egui::*;
use egui_phosphor::regular as icon;
use std::path::Path;

pub fn slider<T: emath::Numeric>(
    ui: &mut Ui,
    label: &str,
    value: &mut T,
    range: std::ops::RangeInclusive<T>,
) -> bool {
    ui.push_id(label, |ui| {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 0.;
            ui.label(RichText::new(label).size(13.).color(colors(ui).soft));
            ui.add(Slider::new(value, range).clamping(SliderClamping::Edits))
                .changed()
        })
        .inner
    })
    .inner
}
pub fn tint(ui: &mut Ui, label: &str, val: &mut String) {
    let color = super::paint::color(val).to_color_u8();
    let mut rgba = [color.red(), color.green(), color.blue(), color.alpha()];
    ui.horizontal(|ui| {
        if ui.color_edit_button_srgba_unmultiplied(&mut rgba).changed() {
            *val = format!(
                "#{:02X}{:02X}{:02X}{:02X}",
                rgba[0], rgba[1], rgba[2], rgba[3]
            );
        }
        ui.label(RichText::new(label).size(13.).color(colors(ui).soft));
    });
}
pub fn file_label(value: &str) -> String {
    Path::new(value)
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}
fn crop(ui: &mut Ui, region: &mut Crop) {
    if ui.small_button(tr("Reset crop")).clicked() {
        *region = Crop::default()
    }
    let (mut x, mut y) = (region.x * 100., region.y * 100.);
    let (mut right, mut bottom) = (
        (1. - region.x - region.width) * 100.,
        (1. - region.y - region.height) * 100.,
    );
    let mut changed = slider(ui, tr("Left (%)"), &mut x, 0.0..=(99. - right).max(0.));
    changed |= slider(ui, tr("Right (%)"), &mut right, 0.0..=(99. - x).max(0.));
    changed |= slider(ui, tr("Top (%)"), &mut y, 0.0..=(99. - bottom).max(0.));
    changed |= slider(ui, tr("Bottom (%)"), &mut bottom, 0.0..=(99. - y).max(0.));
    if changed {
        *region = Crop {
            x: x / 100.,
            y: y / 100.,
            width: 1. - (x + right) / 100.,
            height: 1. - (y + bottom) / 100.,
        };
        region.constrain();
    }
}
fn pick(media: Media, into: &mut String) -> super::Result<bool> {
    let Some(path) = picker::choose(media)? else {
        return Ok(false);
    };
    *into = path.to_string_lossy().into_owned();
    Ok(true)
}
pub fn font(
    ui: &mut Ui,
    value: &mut String,
    settings: &mut Settings,
    event: &mut Option<Event>,
    target: super::fonts::Target,
) -> super::Result<()> {
    let mut choices = vec![
        ("Segoe UI", "Segoe UI"),
        ("Arial", "Arial"),
        ("Georgia", "Georgia"),
        ("Times New Roman", "Times New Roman"),
        ("Consolas", "Consolas"),
        ("Verdana", "Verdana"),
        ("Impact", "Impact"),
    ];
    choices.extend(
        settings
            .fonts
            .iter()
            .map(|(v, label)| (v.as_str(), label.as_str())),
    );
    choose(ui, "typeface", value, &choices);
    let mut file = false;
    ui.horizontal_wrapped(|ui| {
        file = ui.small_button(tr("Custom font…")).clicked();
        if ui.small_button("Google Fonts…").clicked() {
            *event = Some(Event::Font(target));
        }
    });
    if file && let Some(path) = picker::choose(Media::Font)? {
        super::fonts::local_font(&path)?;
        *value = path.to_string_lossy().into_owned();
        let label = path
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        settings.fonts.insert(value.clone(), label);
        settings.persist()?;
    }
    if settings.fonts.contains_key(value) && ui.small_button(tr("Remove from font list")).clicked()
    {
        settings.fonts.remove(value);
        settings.persist()?;
    }
    Ok(())
}

fn frame(ui: &mut Ui, e: &mut Edit, gallery: &mut Gallery) -> super::Result<()> {
    section(ui, tr("Canvas"));
    choose(
        ui,
        "aspect",
        &mut e.aspect_ratio,
        &[
            ("native", tr("Source aspect ratio")),
            ("16:9", "16:9   Widescreen"),
            ("9:16", "9:16   Vertical"),
            ("1:1", "1:1   Square"),
            ("4:3", "4:3"),
            ("4:5", "4:5"),
            ("16:10", "16:10"),
            ("10:16", "10:16"),
        ],
    );
    ui.collapsing(tr("Custom aspect ratio"), |ui| {
        ui.horizontal(|ui| {
            ui.add(
                TextEdit::singleline(&mut gallery.aspect)
                    .desired_width(90.)
                    .char_limit(16),
            );
            if ui
                .add_enabled(
                    super::motion::ratio(&gallery.aspect).is_some(),
                    Button::new(tr("Apply")),
                )
                .clicked()
            {
                e.aspect_ratio.clone_from(&gallery.aspect)
            }
        });
    });
    ui.separator();
    section(ui, tr("Background"));
    gallery.draw(ui, &mut e.wallpaper)?;
    let selected = [
        e.wallpaper.starts_with('#'),
        e.wallpaper.contains("gradient("),
        e.wallpaper == "transparent",
    ]
    .iter()
    .position(|&b| b);
    let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 32.), Sense::hover());
    match segments(
        ui,
        bar,
        "background type",
        &[tr("Color"), tr("Gradient"), tr("None")],
        selected,
    ) {
        Some(0) if selected != Some(0) => e.wallpaper = "#12212D".into(),
        Some(1) if selected != Some(1) => {
            e.wallpaper = "linear-gradient(135deg, #103451, #14AD91)".into()
        }
        Some(2) if selected != Some(2) => {
            e.wallpaper = "transparent".into();
            e.padding = Padding {
                top: 0.,
                bottom: 0.,
                left: 0.,
                right: 0.,
                linked: true,
            };
            e.border_radius = 0.;
            e.shadow_intensity = 0.;
            e.background_blur = 0.;
        }
        _ => {}
    }
    if e.wallpaper.starts_with('#') {
        tint(ui, tr("Background color"), &mut e.wallpaper)
    }
    if e.wallpaper.contains("gradient(") {
        for (i, key) in [
            "linear-gradient(135deg, #103451, #14AD91)",
            "linear-gradient(40deg, #461D64, #E85572, #FFBE6F)",
            "radial-gradient(circle, #395A92, #061023)",
        ]
        .iter()
        .enumerate()
        {
            if ui
                .small_button([tr("Lagoon"), tr("Sunset"), tr("Deep blue")][i])
                .clicked()
            {
                e.wallpaper = key.to_string()
            }
        }
        ui.text_edit_singleline(&mut e.wallpaper);
    }
    if action(ui, icon::IMAGE_SQUARE, tr("Use image or video"))
        && pick(Media::Scene, &mut e.wallpaper)?
    {
        gallery.remember(&e.wallpaper)?;
    }
    slider(ui, tr("Background blur"), &mut e.background_blur, 0.0..=8.);
    ui.separator();
    section(ui, tr("Frame"));
    slider(ui, tr("Shadow"), &mut e.shadow_intensity, 0.0..=1.);
    slider(ui, tr("Corner radius (%)"), &mut e.border_radius, 0.0..=50.);
    let p = &mut e.padding;
    let relink = ui.checkbox(&mut p.linked, tr("Link padding")).changed();
    if p.linked {
        if slider(ui, tr("Padding"), &mut p.top, 0.0..=100.) || relink {
            p.bottom = p.top;
            p.left = p.top;
            p.right = p.top
        }
    } else {
        slider(ui, tr("Top padding"), &mut p.top, 0.0..=250.);
        slider(ui, tr("Bottom padding"), &mut p.bottom, 0.0..=250.);
        slider(ui, tr("Left padding"), &mut p.left, 0.0..=100.);
        slider(ui, tr("Right padding"), &mut p.right, 0.0..=100.);
    }
    ui.collapsing(tr("Crop video"), |ui| crop(ui, &mut e.crop_region));
    if action(ui, icon::ARROW_U_UP_LEFT, tr("Reset frame")) {
        let original = Edit::default();
        e.wallpaper = original.wallpaper;
        e.shadow_intensity = original.shadow_intensity;
        e.background_blur = 0.;
        e.border_radius = original.border_radius;
        e.padding = original.padding;
        e.crop_region = original.crop_region;
    }
    Ok(())
}

fn webcam(ui: &mut Ui, e: &mut Edit) -> super::Result<()> {
    let c = &mut e.webcam;
    section(ui, tr("Webcam"));
    if let Some(path) = &c.source_path {
        hint(ui, &file_label(path));
        ui.checkbox(&mut c.enabled, tr("Show webcam"));
    } else {
        hint(
            ui,
            tr("Choose a camera recording to overlay on this video."),
        )
    }
    if action(ui, icon::VIDEO_CAMERA, tr("Choose camera video"))
        && let Some(path) = picker::choose(Media::Video)?
    {
        c.source_path = Some(path.to_string_lossy().into_owned());
        c.enabled = true;
    }
    if c.source_path.is_none() {
        return Ok(());
    }
    ui.checkbox(&mut c.mirror, tr("Mirror horizontally"));
    ui.checkbox(&mut c.react_to_zoom, tr("Shrink during zooms"));
    section(ui, tr("Position"));
    hint(ui, tr("Drag the camera on the preview or pick a position."));
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 90.), Sense::hover());
    for (i, key) in [
        "top-left",
        "top-center",
        "top-right",
        "center-left",
        "center",
        "center-right",
        "bottom-left",
        "bottom-center",
        "bottom-right",
    ]
    .into_iter()
    .enumerate()
    {
        let w = (r.width() - 8.) / 3.;
        let b = area(
            r.left() + (i % 3) as f32 * (w + 4.),
            r.top() + (i / 3) as f32 * 31.,
            w,
            27.,
        );
        let response = hit(ui, b, key, true);
        let on = c.position_preset == key;
        paint(
            ui,
            b,
            5,
            if on {
                colors(ui).select
            } else {
                colors(ui).field
            },
            if on || response.hovered() {
                colors(ui).mint
            } else {
                colors(ui).edge
            },
        );
        ui.painter().circle_filled(
            b.center() + vec2((i % 3) as f32 - 1., (i / 3) as f32 - 1.) * 6.,
            3.,
            if on { colors(ui).mint } else { colors(ui).soft },
        );
        if response.clicked() {
            c.position_preset = key.into();
            c.position_x = (i % 3) as f32 * 0.5;
            c.position_y = (i / 3) as f32 * 0.5;
        }
    }
    if slider(ui, tr("Size (%)"), &mut c.size, 10.0..=100.) {
        c.width = c.size;
        c.height = c.size;
    }
    ui.collapsing(tr("Independent dimensions"), |ui| {
        slider(ui, tr("Width (%)"), &mut c.width, 10.0..=100.);
        slider(ui, tr("Height (%)"), &mut c.height, 10.0..=100.);
        if slider(ui, tr("Horizontal"), &mut c.position_x, 0.0..=1.) {
            c.position_preset = "custom".into()
        }
        if slider(ui, tr("Vertical"), &mut c.position_y, 0.0..=1.) {
            c.position_preset = "custom".into()
        }
    });
    slider(ui, tr("Roundness"), &mut c.roundness, 0.0..=100.);
    slider(ui, tr("Shadow"), &mut c.shadow, 0.0..=1.);
    slider(ui, tr("Margin"), &mut c.margin, 0.0..=96.);
    ui.horizontal(|ui| {
        ui.label(tr("Sync offset"));
        ui.add(
            DragValue::new(&mut c.time_offset_ms)
                .speed(2.)
                .range(-60_000.0..=60_000.)
                .suffix(" ms"),
        );
    });
    ui.collapsing(tr("Crop camera"), |ui| crop(ui, &mut c.crop_region));
    if ui.button(tr("Remove camera")).clicked() {
        c.source_path = None;
        c.enabled = false
    }
    Ok(())
}

fn playback_speed(ui: &mut Ui, current: f64) -> f64 {
    let mut speed = current;
    ComboBox::from_id_salt("speed")
        .selected_text(format!("{}   {speed}×", tr("Playback")))
        .width(ui.available_width())
        .show_ui(ui, |ui| {
            for s in [0.25, 0.5, 0.75, 1., 1.25, 1.5, 1.75, 2., 3., 4.] {
                ui.selectable_value(&mut speed, s, format!("{s}×"));
            }
        });
    speed
}

fn gain(ui: &mut Ui, v: &mut Gain) {
    slider(ui, tr("Volume"), &mut v.volume, 0.0..=2.);
    ui.checkbox(&mut v.normalize, tr("Normalize"));
}
fn text_style(
    ui: &mut Ui,
    s: &mut TextStyle,
    settings: &mut Settings,
    event: &mut Option<Event>,
    id: String,
) -> super::Result<()> {
    font(
        ui,
        &mut s.font_family,
        settings,
        event,
        super::fonts::Target::Annotation(id),
    )?;
    slider(ui, tr("Font size"), &mut s.font_size, 8.0..=200.);
    ui.horizontal_wrapped(|ui| {
        for (v, on, off, label) in [
            (&mut s.font_weight, "bold", "normal", tr("Bold")),
            (&mut s.font_style, "italic", "normal", tr("Italic")),
            (&mut s.text_decoration, "underline", "none", tr("Underline")),
        ] {
            if ui.selectable_label(v == on, label).clicked() {
                *v = if v == on { off } else { on }.into()
            }
        }
    });
    choose(
        ui,
        "alignment",
        &mut s.text_align,
        &[
            ("left", tr("Left")),
            ("center", tr("Center")),
            ("right", tr("Right")),
        ],
    );
    tint(ui, tr("Text color"), &mut s.color);
    tint(ui, tr("Background"), &mut s.background_color);
    slider(ui, tr("Text box radius"), &mut s.border_radius, 0.0..=100.);
    Ok(())
}

impl Session {
    pub fn inspector(&mut self, ui: &mut Ui, settings: &mut Settings, event: &mut Option<Event>) {
        let result = match self.tab {
            Tab::Frame => frame(ui, &mut self.doc.project.editor, &mut self.gallery),
            Tab::Camera => webcam(ui, self.model()),
            Tab::Clip => self.clip_settings(ui, event),
            Tab::Audio => self.audio_settings(ui, event),
            Tab::Note => self.note_settings(ui, settings, event),
            Tab::Zoom | Tab::Pointer => self.motion_settings(ui, settings),
            Tab::Captions => self.caption_settings(ui, event, settings),
        };
        if let Err(e) = result {
            self.notice = Some(e)
        }
    }
    fn clip_settings(&mut self, ui: &mut Ui, event: &mut Option<Event>) -> super::Result<()> {
        let item = self
            .selected
            .filter(|s| matches!(s, Item::Video(_) | Item::VideoLayer(_)))
            .or_else(|| self.video_at_cursor());
        let i = match item {
            Some(Item::Video(i)) => i,
            Some(Item::VideoLayer(i)) => return self.layer_settings(ui, i, event),
            _ => return Ok(()),
        };
        section(ui, &format!("{} {}", tr("Video clip"), i + 1));
        let clip = &self.edit().clip_regions[i];
        hint(
            ui,
            &format!(
                "{:.2} seconds   ·   {} × {}",
                clip.span.duration() / 1000.,
                self.doc.source.info.width,
                self.doc.source.info.height
            ),
        );
        let speed = playback_speed(ui, clip.speed);
        if speed != clip.speed {
            self.model().retime(i, speed)?;
        }
        let item = Item::Video(i);
        let target = self.edit().video_bounds(item).0;
        let span = &self.edit().clip_regions[i].span;
        if span.start_ms > target + 0.001
            && action(ui, icon::ARROW_LEFT, tr("Close gap before clip"))
        {
            let end = target + span.duration();
            self.model().set_range(item, target, end, true)?;
            self.select(item);
            self.seek(target);
            self.scroll = self.scroll.min(target);
        }
        self.trim_tools(ui, item, event);
        if self.doc.source.tracks.is_empty() {
            hint(ui, tr("This video has no source audio."));
            return Ok(());
        }
        section(ui, tr("Recording audio"));
        let clip = &mut self.doc.project.editor.clip_regions[i];
        ui.checkbox(&mut clip.muted, tr("Mute this clip"));
        ui.checkbox(&mut clip.show_source_audio, tr("Show waveform"));
        let id = clip.span.id.clone();
        for tr in &self.doc.source.tracks {
            let e = &mut self.doc.project.editor;
            let mut current = e.track(&e.clip_regions[i], tr);
            let old = current.clone();
            ui.push_id(&tr.id, |ui| {
                hint(ui, &tr.label);
                gain(ui, &mut current);
            });
            if old != current {
                e.source_audio_track_settings_by_clip
                    .entry(id.clone())
                    .or_default()
                    .insert(tr.id.clone(), current);
            }
        }
        if action(ui, icon::WAVEFORM, tr("Detach recording audio")) {
            self.selected = Some(Item::Video(i));
            self.run(Command::Detach)
        }
        if ui.button(tr("Apply levels to all clips")).clicked() {
            let e = self.model();
            if let Some(map) = e.source_audio_track_settings_by_clip.get(&id).cloned() {
                e.default_source_audio_track_settings = map;
                e.source_audio_track_settings_by_clip.clear();
            }
        }
        Ok(())
    }
    fn layer_settings(
        &mut self,
        ui: &mut Ui,
        i: usize,
        event: &mut Option<Event>,
    ) -> super::Result<()> {
        let layer = &self.edit().video_layers[i];
        section(
            ui,
            &format!("{} {}", tr("Video layer"), layer.track_index + 2),
        );
        ui.add(Label::new(file_label(&layer.video_path)).truncate())
            .on_hover_text(&layer.video_path);
        if ui
            .small_button(tr("Relink video file"))
            .on_hover_text(tr("Updates every clip that uses this file."))
            .clicked()
        {
            *event = Some(Event::AddVideo(Some(i)));
        }
        let speed = playback_speed(ui, layer.speed);
        if speed != layer.speed {
            self.model().retime_layer(i, speed)?;
        }
        self.trim_tools(ui, Item::VideoLayer(i), event);
        let layer = &mut self.model().video_layers[i];
        section(ui, tr("Clip audio"));
        if layer.has_audio {
            ui.checkbox(&mut layer.muted, tr("Mute this clip"));
            gain(ui, &mut layer.gain);
        } else {
            hint(ui, tr("This video has no source audio."));
        }
        section(ui, tr("Position"));
        slider(ui, tr("Size (%)"), &mut layer.size, 1.0..=100.);
        ui.horizontal_wrapped(|ui| {
            ui.add(
                DragValue::new(&mut layer.position.x)
                    .prefix("X ")
                    .range(0.0..=100.),
            );
            ui.add(
                DragValue::new(&mut layer.position.y)
                    .prefix("Y ")
                    .range(0.0..=100.),
            );
        });
        hint(
            ui,
            if layer.size >= 100. {
                tr("Reduce the size to move the video in the preview.")
            } else {
                tr("Drag this layer on the preview.")
            },
        );
        Ok(())
    }
    fn trim_tools(&mut self, ui: &mut Ui, item: Item, event: &mut Option<Event>) {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 32.), Sense::hover());
        if let Some(i) = segments(
            ui,
            r,
            "clip actions",
            &[tr("Trim start"), tr("Trim end"), tr("Split")],
            None,
        ) {
            self.selected = Some(item);
            self.run([Command::TrimStart, Command::TrimEnd, Command::Split][i]);
            return;
        }
        let before = self.edit().join_pair(item, false).is_some();
        let after = self.edit().join_pair(item, true).is_some();
        if before || after {
            let labels = [tr("Join previous"), tr("Join next")];
            let actions = match (before, after) {
                (true, true) => &labels[..],
                (true, false) => &labels[..1],
                _ => &labels[1..],
            };
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 32.), Sense::hover());
            if let Some(i) = segments(ui, r, "join clip", actions, None) {
                *event = Some(Event::Join(item, !before || i == 1));
            }
        }
    }
    fn audio_settings(&mut self, ui: &mut Ui, event: &mut Option<Event>) -> super::Result<()> {
        section(ui, tr("Audio"));
        if action(ui, icon::PLUS, tr("Add audio file")) {
            self.run(Command::Sound)
        }
        let recording = matches!(self.selected, Some(Item::Video(_)));
        if recording
            && !self.doc.source.tracks.is_empty()
            && action(ui, icon::WAVEFORM, tr("Detach recording audio"))
        {
            self.run(Command::Detach)
        }
        if let Some(Item::Audio(i)) = self.selected {
            hint(ui, &file_label(&self.edit().audio_regions[i].audio_path));
            if ui
                .small_button(tr("Relink audio file"))
                .on_hover_text(tr("Updates every clip that uses this file."))
                .clicked()
            {
                self.run(Command::RelinkAudio);
            }
            let a = &mut self.model().audio_regions[i];
            gain(ui, &mut a.gain);
            if a.voice() {
                let mut clean = a.denoise();
                if ui
                    .checkbox(&mut clean, tr("Reduce fan and HVAC noise"))
                    .changed()
                {
                    a.set_denoise(clean)
                }
            } else {
                let mut enabled = a.ducking_amount > 0.;
                if ui
                    .checkbox(&mut enabled, tr("Lower audio while I speak"))
                    .changed()
                {
                    a.ducking_amount = if enabled { 0.65 } else { 0. };
                }
                if enabled {
                    slider(ui, tr("Lower volume by"), &mut a.ducking_amount, 0.01..=1.);
                    hint(
                        ui,
                        tr("Uses speech in voice-overs and detached microphone tracks."),
                    );
                }
            }
            self.trim_tools(ui, Item::Audio(i), event);
            if action(ui, icon::TRASH, tr("Remove audio")) {
                self.run(Command::Delete)
            }
        } else {
            hint(ui, tr("Select an audio clip on the timeline to adjust it."))
        }
        ui.separator();
        section(ui, tr("Voice-over"));
        if self.mics.is_empty() && ui.button(tr("Choose microphone")).clicked() {
            self.mics = super::voice::microphones();
            if self.mics.is_empty() {
                self.notice = Some(tr("No microphones available.").into())
            }
        }
        if !self.mics.is_empty() {
            self.mic = self.mic.min(self.mics.len() - 1);
            let before = self.mic;
            ComboBox::from_id_salt("mic")
                .width(ui.available_width())
                .selected_text(&self.mics[self.mic].0)
                .show_ui(ui, |ui| {
                    for (i, (label, _)) in self.mics.iter().enumerate() {
                        ui.selectable_value(&mut self.mic, i, label);
                    }
                });
            if self.mic != before {
                crate::library::store("narration-input.json", &self.mics[self.mic].0)?;
            }
            if ui.small_button(tr("Refresh microphones")).clicked() {
                let selected = self.mics.get(self.mic).map(|(name, _)| name.clone());
                self.mics = super::voice::microphones();
                self.mic = self
                    .mics
                    .iter()
                    .position(|(name, _)| Some(name) == selected.as_ref())
                    .unwrap_or(0);
            }
        }
        section(ui, tr("Mic cleanup"));
        let before = self.cleanup;
        if crate::style::mic_cleanup(ui, &mut self.cleanup)
            && let Err(e) = crate::library::store("narration.json", &self.cleanup)
        {
            self.cleanup = before;
            return Err(e);
        }
        hint(
            ui,
            tr("Applies to the next take. Echo reduction uses only the editor’s playback."),
        );
        if action(ui, icon::MICROPHONE, tr("Record voice-over")) {
            self.run(Command::Record)
        }
        Ok(())
    }

    fn note_settings(
        &mut self,
        ui: &mut Ui,
        settings: &mut Settings,
        event: &mut Option<Event>,
    ) -> super::Result<()> {
        section(ui, tr("Annotation"));
        ui.horizontal_wrapped(|ui| {
            for (name, cmd) in [
                (tr("Text"), Command::Text),
                (tr("Image"), Command::Image),
                (tr("Arrow"), Command::Arrow),
                (tr("Blur"), Command::Blur),
            ] {
                if ui.small_button(name).clicked() {
                    self.run(cmd)
                }
            }
        });
        let Some(Item::Note(i)) = self.selected else {
            hint(ui, tr("Add a layer or select one on the timeline."));
            return Ok(());
        };
        let note = &mut self.model().annotation_regions[i];
        match note.kind.as_str() {
            "text" => {
                // Merely selecting a legacy annotation must not create an undo step.
                let val = note.text_content.as_mut().unwrap_or(&mut note.content);
                if ui
                    .add(
                        TextEdit::multiline(val)
                            .desired_width(f32::INFINITY)
                            .desired_rows(3),
                    )
                    .changed()
                {
                    if let Some(text) = &note.text_content {
                        note.content.clone_from(text)
                    } else {
                        note.text_content = Some(note.content.clone())
                    }
                }
                text_style(ui, &mut note.style, settings, event, note.span.id.clone())?;
            }
            "image" => {
                if ui.button(tr("Replace image")).clicked()
                    && pick(Media::Image, &mut note.content)?
                {
                    note.image_content = None
                }
            }
            "figure" => {
                let f = &mut note.figure_data;
                choose(
                    ui,
                    "direction",
                    &mut f.arrow_direction,
                    &[
                        ("up", tr("Up")),
                        ("up-right", tr("Up right")),
                        ("right", tr("Right")),
                        ("down-right", tr("Down right")),
                        ("down", tr("Down")),
                        ("down-left", tr("Down left")),
                        ("left", tr("Left")),
                        ("up-left", tr("Up left")),
                    ],
                );
                tint(ui, tr("Arrow color"), &mut f.color);
                slider(ui, tr("Stroke"), &mut f.stroke_width, 1.0..=48.);
            }
            "blur" => {
                slider(
                    ui,
                    tr("Blur strength"),
                    &mut note.blur_intensity,
                    1.0..=100.,
                );
                tint(ui, tr("Blur tint"), &mut note.blur_color);
            }
            _ => {}
        }
        ui.separator();
        hint(ui, tr("Drag this layer on the preview."));
        slider(ui, tr("Width (%)"), &mut note.size.width, 1.0..=100.);
        slider(ui, tr("Height (%)"), &mut note.size.height, 1.0..=100.);
        ui.horizontal_wrapped(|ui| {
            ui.add(
                DragValue::new(&mut note.position.x)
                    .prefix("X ")
                    .range(0.0..=100.),
            );
            ui.add(
                DragValue::new(&mut note.position.y)
                    .prefix("Y ")
                    .range(0.0..=100.),
            );
            ui.add(DragValue::new(&mut note.z_index).prefix("Order "));
        });
        if action(ui, icon::TRASH, tr("Remove layer")) {
            self.run(Command::Delete)
        }
        Ok(())
    }
}
