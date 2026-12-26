use super::{
    layout::within,
    model::{Edit, Span},
    session::{Command, Drag, Edge, Move, Session},
    settings::Settings,
    subtitles::clock,
    timeline::Item,
    workspace::Event,
};
use crate::style::*;
use eframe::egui::*;
use egui_phosphor::regular as icon;
use std::path::Path;

#[derive(Clone, Copy, PartialEq)]
enum Lane {
    Video,
    VideoLayer(usize),
    Audio(usize),
    Zoom,
    Note(usize),
    Captions,
}
fn lanes(e: &Edit) -> Vec<Lane> {
    let mut rows = vec![Lane::Video];
    for v in &e.video_layers {
        let lane = Lane::VideoLayer(v.track_index);
        if rows.last() != Some(&lane) {
            rows.push(lane);
        }
    }
    let mut audio: Vec<_> = e.audio_regions.iter().map(|a| a.track_index).collect();
    audio.sort_unstable();
    audio.dedup();
    rows.extend(audio.into_iter().map(Lane::Audio));
    if !e.zoom_regions.is_empty() {
        rows.push(Lane::Zoom)
    }
    let mut notes: Vec<_> = e.annotation_regions.iter().map(|a| a.track_index).collect();
    notes.sort_unstable();
    notes.dedup();
    rows.extend(notes.into_iter().map(Lane::Note));
    if !e.auto_captions.is_empty() || e.auto_caption_settings.enabled {
        rows.push(Lane::Captions)
    }
    rows
}
fn lane(edit: &Edit, item: Item) -> Lane {
    match item {
        Item::Video(_) => Lane::Video,
        Item::VideoLayer(i) => Lane::VideoLayer(edit.video_layers[i].track_index),
        Item::Zoom(_) => Lane::Zoom,
        Item::Audio(i) => Lane::Audio(edit.audio_regions[i].track_index),
        Item::Note(i) => Lane::Note(edit.annotation_regions[i].track_index),
        Item::Caption(_) => Lane::Captions,
    }
}
impl Lane {
    fn info(self, ui: &Ui) -> (&'static str, String, Color32) {
        match self {
            Self::Video => (icon::FILM_STRIP, tr("Video").into(), colors(ui).video),
            Self::VideoLayer(i) => (
                icon::FILM_STRIP,
                format!("{} {}", tr("Video"), i + 2),
                colors(ui).purple,
            ),
            Self::Audio(i) => (
                icon::WAVEFORM,
                format!("{} {}", tr("Audio"), i + 1),
                colors(ui).mint,
            ),
            Self::Note(i) => (
                icon::TEXT_T,
                format!("{} {}", tr("Layer"), i + 1),
                colors(ui).gold,
            ),
            Self::Zoom => (
                icon::MAGNIFYING_GLASS_PLUS,
                tr("Zoom").into(),
                colors(ui).purple,
            ),
            Self::Captions => (icon::SUBTITLES, tr("Captions").into(), colors(ui).captions),
        }
    }
}
#[derive(Clone, Copy)]
struct Axis {
    view: Rect,
    ms: f64,
    first: f64,
}
impl Axis {
    fn x(self, time: f64) -> f32 {
        self.view.left() + ((time - self.first) / self.ms) as f32
    }
    fn t(self, x: f32) -> f64 {
        self.first + (x - self.view.left()) as f64 * self.ms
    }
}

impl Session {
    fn track_tools(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        settings: &Settings,
        event: &mut Option<Event>,
    ) {
        let y = r.top() + 7.;
        let at = |x| area(x, y, 33., 32.);
        if button(
            ui,
            area(14., y, 155., 32.),
            tr("Append video"),
            icon::FILM_STRIP,
            colors(ui).mint,
            !self.occupied(),
        )
        .on_hover_text(tr("Append to the end on a new video layer"))
        .clicked()
        {
            *event = Some(Event::AddVideo(None));
        }
        let add = button(
            ui,
            area(176., y, 128., 32.),
            tr("Add layer"),
            icon::PLUS,
            colors(ui).ink,
            !self.occupied(),
        );
        if !self.occupied() {
            Popup::menu(&add).show(|ui| {
                ui.set_min_width(202.);
                self.add_menu(ui, event)
            });
        }
        let c = colors(ui);
        let available = !self.occupied();
        let mut x = 311.;
        for (width, min_w, label, help, glyph, cmd) in [
            (
                78.,
                960.,
                tr("Split"),
                tr("Split clip"),
                icon::SCISSORS,
                Command::Split,
            ),
            (
                97.,
                1100.,
                tr("Delete"),
                tr("Delete selection"),
                icon::TRASH,
                Command::Delete,
            ),
            (
                100.,
                1240.,
                tr("Marker"),
                tr("Add or remove a marker"),
                icon::BOOKMARK_SIMPLE,
                Command::Mark,
            ),
        ] {
            let tip = settings.shortcut_tip(cmd, help);
            let named = r.width() >= min_w;
            let w = if named { width } else { 33. };
            let rect = area(x, y, w, 32.);
            let clicked = if named {
                button(ui, rect, label, glyph, c.ink, available)
                    .on_hover_text(tip)
                    .clicked()
            } else {
                icon_action(ui, rect, &tip, glyph, c.soft, available)
            };
            if clicked {
                self.run(cmd);
            }
            x += w + 5.;
        }
        if icon_action(
            ui,
            at(x),
            tr("Suggest zooms from cursor activity"),
            icon::MAGIC_WAND,
            c.soft,
            available,
        ) {
            self.run(Command::Suggest)
        }
        let snap = at(x + 38.);
        if self.snap {
            ui.painter().rect_filled(snap, 7, c.select);
        }
        if icon_btn(
            ui,
            snap,
            tr("Snap to clips and playhead"),
            icon::MAGNET,
            if self.snap { c.mint } else { c.muted },
        ) {
            self.snap = !self.snap;
        }
        if button(
            ui,
            area(r.right() - 404., y, 136., 32.),
            if self.expanded {
                tr("Collapse")
            } else {
                tr("Expand tracks")
            },
            icon::ARROWS_VERTICAL,
            colors(ui).ink,
            true,
        )
        .clicked()
        {
            self.expanded = !self.expanded
        }
        if icon_btn(
            ui,
            at(r.right() - 253.),
            tr("Zoom timeline out"),
            icon::MAGNIFYING_GLASS_MINUS,
            colors(ui).soft,
        ) {
            self.zoom(0.75, self.cursor)
        }
        if icon_btn(
            ui,
            at(r.right() - 135.),
            tr("Zoom timeline in"),
            icon::MAGNIFYING_GLASS_PLUS,
            colors(ui).soft,
        ) {
            self.zoom(1.35, self.cursor)
        }
        within(ui, "scale", area(r.right() - 214., y, 73., 33.), |ui| {
            ui.spacing_mut().slider_width = 72.;
            let mut scale = self.scale;
            if ui
                .add(
                    Slider::new(&mut scale, 1.0..=80.)
                        .logarithmic(true)
                        .show_value(false),
                )
                .changed()
            {
                self.zoom(scale / self.scale, self.cursor)
            }
        });
        if button(
            ui,
            area(r.right() - 92., y, 78., 32.),
            tr("Fit"),
            "",
            colors(ui).ink,
            true,
        )
        .clicked()
        {
            self.scale = 1.;
            self.scroll = 0.;
        }
    }
    fn zoom(&mut self, factor: f64, about: f64) {
        let old = self.scale;
        self.scale = (self.scale * factor).clamp(1., 80.);
        self.scroll = about - (about - self.scroll) * old / self.scale;
    }
    pub fn tracks(&mut self, ui: &mut Ui, r: Rect, settings: &Settings, event: &mut Option<Event>) {
        ui.painter().rect_filled(r, 0, colors(ui).panel);
        line(ui, r.left_top(), r.right_top());
        self.track_tools(ui, r, settings, event);
        let header = r.top() + 45.;
        let clip = area(
            r.left() + 111.,
            header,
            r.width() - 126.,
            r.height() - header + r.top() - 14.,
        );
        let rows = lanes(self.edit());
        let lanes_rect = Rect::from_min_max(pos2(0., header + 26.), clip.max);
        // There is always a video lane. Size whole rows below the ruler.
        let visible_rows = ((lanes_rect.height() / 34.).floor() as usize).clamp(1, rows.len());
        let h = (lanes_rect.height() / visible_rows as f32).min(56.);
        let max_y = h * (rows.len() - visible_rows) as f32;
        if std::mem::take(&mut self.reveal_layer)
            && let Some(Item::VideoLayer(i)) = self.selected
            && let Some(v) = self.edit().video_layers.get(i)
            && let Some(n) = rows
                .iter()
                .position(|row| *row == Lane::VideoLayer(v.track_index))
        {
            self.track_scroll = (n + 1).saturating_sub(visible_rows) as f32 * h;
        }
        // Freeze the scale from button-down until release, especially when
        // the clip being dragged defines the right edge of the timeline.
        let total = match self.drag.as_ref().map(|d| &d.what) {
            Some(Move::Layer(_, _, _, original, _)) => original.last_ms(),
            _ => self.edit().last_ms(),
        }
        .max(1.);
        let before = total / self.scale;
        let hovered = ui.ctx().pointer_hover_pos().filter(|p| r.contains(*p));
        if let Some(p) = hovered {
            let (delta, ctrl) = ui.input(|i| {
                (
                    i.smooth_scroll_delta,
                    i.modifiers.ctrl || i.modifiers.command,
                )
            });
            if ctrl && delta.y != 0. {
                self.zoom(
                    (delta.y as f64 * 0.008).exp(),
                    self.scroll + before * ((p.x - clip.left()) / clip.width()) as f64,
                );
            } else {
                self.track_scroll -= delta.y;
                self.scroll -= delta.x as f64 * before / clip.width() as f64;
            }
        }
        self.track_scroll = self.track_scroll.clamp(0., max_y);
        let visible = total / self.scale;
        if self.playing.is_some()
            && (self.cursor < self.scroll || self.cursor > self.scroll + visible)
        {
            self.scroll = self.cursor - visible * 0.1
        }
        self.scroll = self.scroll.clamp(0., (total - visible).max(0.));
        let axis = Axis {
            view: clip,
            ms: visible / clip.width() as f64,
            first: self.scroll,
        };
        let response = ui.interact(clip, ui.id().with("timeline"), Sense::click_and_drag());
        let pointer = if response.drag_started() {
            ui.input(|i| i.pointer.press_origin())
        } else {
            response
                .interact_pointer_pos()
                .or_else(|| response.hover_pos())
        };
        let mut hit = None;
        let mut add_caption = None;
        let scale = axis.ms * 94.;
        let decade = 10f64.powf(scale.max(0.001).log10().floor());
        let spacing = [1., 2., 5., 10.]
            .into_iter()
            .map(|n| n * decade)
            .find(|&v| v >= scale)
            .unwrap_or(1000.);
        let mut tick = (self.scroll / spacing).ceil() * spacing;
        let painter = ui.painter().with_clip_rect(clip);
        for _ in 0..200 {
            let x = axis.x(tick);
            if x > clip.right() + 2. {
                break;
            }
            let stamp = clock(tick);
            let label = if spacing < 1000. {
                stamp.trim_start_matches("00:").to_owned()
            } else if tick >= 3_600_000. {
                stamp[..8].to_owned()
            } else {
                stamp[3..8].to_owned()
            };
            painter.text(
                pos2(x + 4., header + 11.),
                Align2::LEFT_CENTER,
                label,
                FontId::proportional(12.),
                colors(ui).muted,
            );
            painter.line_segment(
                [pos2(x, header + 20.), pos2(x, clip.bottom())],
                Stroke::new(1_f32, colors(ui).edge),
            );
            tick += spacing;
        }
        let label_paint = ui.painter().with_clip_rect(lanes_rect);
        let strip = clip.intersect(lanes_rect);
        let layer_paint = ui.painter().with_clip_rect(strip);
        let items: Vec<_> = self.edit().items().collect();
        for (row, &kind) in rows.iter().enumerate() {
            let y = header + 26. + row as f32 * h - self.track_scroll;
            if y + h < lanes_rect.top() || y > lanes_rect.bottom() {
                continue;
            }
            let (glyph, title, color) = kind.info(ui);
            let center = y + h * 0.5;
            label_paint.text(
                pos2(22., center),
                Align2::CENTER_CENTER,
                glyph,
                FontId::proportional(17.),
                color,
            );
            let caption = fitted(ui, &title, clip.left() - 44., 13., colors(ui).soft);
            label_paint.galley(
                pos2(38., center - caption.size().y * 0.5),
                caption,
                colors(ui).soft,
            );
            layer_paint.rect_filled(
                area(clip.left(), y + 2., clip.width(), h - 4.),
                6,
                colors(ui).bg.gamma_multiply(0.8),
            );
            for &item in &items {
                if lane(self.edit(), item) != kind {
                    continue;
                }
                let span = self.edit().span(item).unwrap();
                let (left, right) = (axis.x(span.start_ms), axis.x(span.end_ms));
                if right < clip.left() || left > clip.right() {
                    continue;
                }
                let region = area(left + 0.5, y + 2., (right - left - 1.).max(2.), h - 4.);
                let selected = self.selected == Some(item);
                let hovered = pointer.is_some_and(|p| region.intersect(strip).contains(p));
                let edge = if selected {
                    colors(ui).mint
                } else if hovered {
                    colors(ui).ink
                } else {
                    color.gamma_multiply(0.62)
                };
                layer_paint.rect_filled(
                    region,
                    6,
                    colors(ui)
                        .bg
                        .lerp_to_gamma(color, if selected { 0.37 } else { 0.23 }),
                );
                layer_paint.rect_stroke(
                    region,
                    6,
                    Stroke::new(if selected { 1.8_f32 } else { 1. }, edge),
                    StrokeKind::Inside,
                );
                if hovered {
                    let edge = if region.width() > 20. && pointer.is_some_and(|p| p.x - left < 7.) {
                        Edge::Start
                    } else if region.width() > 20. && pointer.is_some_and(|p| right - p.x < 7.) {
                        Edge::End
                    } else {
                        Edge::Both
                    };
                    if edge != Edge::Both {
                        ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal)
                    } else {
                        ui.ctx().set_cursor_icon(CursorIcon::Grab)
                    }
                    hit = Some((item, span.clone(), edge));
                }
                let (label, sound) = match item {
                    Item::Video(i) => {
                        let c = &self.edit().clip_regions[i];
                        let tag = if c.muted {
                            format!("  ·  {}", tr("Muted"))
                        } else if c.speed != 1. {
                            format!("  ·  {}×", c.speed)
                        } else {
                            String::new()
                        };
                        let sound = self
                            .doc
                            .source
                            .tracks
                            .first()
                            .filter(|_| c.show_source_audio && !c.muted)
                            .map(|tr| {
                                (
                                    tr.path.clone(),
                                    tr.stream,
                                    c.source_start() - tr.start_delay_ms,
                                    c.speed,
                                )
                            });
                        (format!("{} {}{tag}", tr("Clip"), i + 1), sound)
                    }
                    Item::VideoLayer(i) => {
                        let v = &self.edit().video_layers[i];
                        let path = Path::new(&v.video_path);
                        let mut name = path
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .into_owned();
                        if v.muted {
                            name.push_str(&format!("  ·  {}", tr("Muted")));
                        }
                        let sound = (v.has_audio && !v.muted)
                            .then(|| (path.to_owned(), 0, v.source_offset_ms, v.speed));
                        (name, sound)
                    }
                    Item::Caption(i) => (self.edit().auto_captions[i].text.clone(), None),
                    Item::Zoom(i) => (
                        format!("{} {}", tr("Zoom"), self.edit().zoom_regions[i].depth),
                        None,
                    ),
                    Item::Note(i) => {
                        let a = &self.edit().annotation_regions[i];
                        (
                            match a.kind.as_str() {
                                "figure" => tr("Arrow").into(),
                                "text" => a.value().into(),
                                "blur" => tr("Blur").into(),
                                _ => tr("Image").into(),
                            },
                            None,
                        )
                    }
                    Item::Audio(i) => {
                        let a = &self.edit().audio_regions[i];
                        let file = Path::new(&a.audio_path);
                        let label = if a.is_voice_over {
                            tr("Voice-over").into()
                        } else if a.is_microphone {
                            tr("Microphone").into()
                        } else {
                            file.file_name()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .into_owned()
                        };
                        (
                            label,
                            Some((file.to_owned(), a.stream, a.source_offset_ms, a.speed)),
                        )
                    }
                };
                let visible = region.intersect(strip);
                let text_clip = layer_paint.with_clip_rect(visible.shrink(1.));
                let mut text_center = visible.center().y;
                if let Some((path, index, mut t, speed)) = sound
                    && let Some(peaks) = self.waves.get(&path, index)
                {
                    // Give names and waveforms separate rows, even in compact mode.
                    let top = region.top() + 16.;
                    let center = (top + region.bottom() - 2.) / 2.;
                    text_center = region.top() + 9.;
                    let mut x = visible.left() + 2.;
                    let step = axis.ms * 2. * speed;
                    t += ((x - left) as f64 * axis.ms) * speed;
                    while x < visible.right() - 2. {
                        let height = peaks.level(t, step) * (center - top).max(1.);
                        text_clip.line_segment(
                            [pos2(x, center - height), pos2(x, center + height)],
                            Stroke::new(1_f32, color.gamma_multiply(0.68)),
                        );
                        x += 2.;
                        t += step;
                    }
                }
                // Keep the resize handles and the waveform clear of the label.
                let name = label.chars().take(120).collect::<String>();
                if visible.width() > 30. {
                    let g = fitted(ui, &name, visible.width() - 18., 13., colors(ui).ink);
                    text_clip.galley(
                        pos2(visible.left() + 9., text_center - g.size().y * 0.5),
                        g,
                        colors(ui).ink,
                    );
                }
                if hovered && !response.dragged() && !name.is_empty() {
                    let tip = if matches!(item, Item::Video(_) | Item::VideoLayer(_)) {
                        format!(
                            "{name}\n{}",
                            tr("Drag the middle to move the clip. Drag an edge to trim it.")
                        )
                    } else {
                        name
                    };
                    response.clone().on_hover_text(tip);
                }
                if selected && region.width() > 25. {
                    for x in [left + 5., right - 5.] {
                        layer_paint.line_segment(
                            [pos2(x, center - 5.), pos2(x, center + 5.)],
                            Stroke::new(1.5_f32, colors(ui).mint),
                        );
                    }
                }
            }
            if kind == Lane::Captions
                && self.edit().auto_caption_settings.timeline_quick_add
                && !self.occupied()
                && hit.is_none()
                && self.drag.is_none()
                && let Some(pos) = response.hover_pos()
                && strip.contains(pos)
                && pos.y >= y + 2.
                && pos.y < y + h - 2.
            {
                let t = axis.t(pos.x).round();
                // Never preview a cue in footage that was cut out. Reuse
                // insertion's duration and collision checks for the ghost.
                if self.map.at_timeline(t).timeline == t
                    && let Ok(span) = self.edit().cue_span(t)
                {
                    let ghost = Rect::from_min_max(
                        pos2(axis.x(span.start_ms), y + 2.),
                        pos2(axis.x(span.end_ms), y + h - 2.),
                    )
                    .intersect(strip);
                    layer_paint.rect_filled(ghost, 6, color.gamma_multiply(0.15));
                    layer_paint.rect_stroke(
                        ghost,
                        6,
                        Stroke::new(1_f32, color),
                        StrokeKind::Inside,
                    );
                    let label = if ghost.width() > 100. {
                        format!("+ {}", tr("Caption"))
                    } else {
                        "+".to_owned()
                    };
                    layer_paint.with_clip_rect(ghost).text(
                        ghost.center(),
                        Align2::CENTER_CENTER,
                        label,
                        heading(13.),
                        colors(ui).ink,
                    );
                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                    add_caption = Some(t);
                }
            }
        }
        for &marker in &self.edit().markers {
            let x = axis.x(marker);
            painter.line_segment(
                [pos2(x, header + 18.), pos2(x, clip.bottom())],
                Stroke::new(1_f32, colors(ui).gold.gamma_multiply(0.68)),
            );
            painter.circle_filled(pos2(x, header + 18.), 3.5, colors(ui).gold);
        }
        let x = axis
            .x(self.cursor)
            .clamp(clip.left() + 1., clip.right() - 1.);
        painter.line_segment(
            [pos2(x, header + 14.), pos2(x, clip.bottom())],
            Stroke::new(2_f32, colors(ui).mint),
        );
        painter.rect_filled(area(x - 4., header + 7., 8., 11.), 3, colors(ui).mint);
        if !self.occupied() {
            if let Some(t) = add_caption
                && response.clicked()
            {
                self.seek(t);
                self.run(Command::Caption);
            } else {
                self.track_input(ui, &response, hit, axis);
            }
            response.context_menu(|ui| {
                if ui.button(tr("Split here")).clicked() {
                    ui.close();
                    self.run(Command::Split)
                }
                if ui.button(tr("Trim to playhead")).clicked() {
                    ui.close();
                    self.run(Command::TrimStart)
                }
                if ui.button(tr("Trim after playhead")).clicked() {
                    ui.close();
                    self.run(Command::TrimEnd)
                }
                if ui.button(tr("Duplicate layer")).clicked() {
                    ui.close();
                    self.run(Command::Duplicate)
                }
                if ui.button(tr("Delete selection")).clicked() {
                    ui.close();
                    self.run(Command::Delete)
                }
            });
        }
        if self.scale > 1. {
            let bar = area(clip.left(), r.bottom() - 11., clip.width(), 7.);
            let response = ui.interact(
                bar.expand2(vec2(0., 3.)),
                ui.id().with("timeline-pan"),
                Sense::click_and_drag(),
            );
            paint(ui, bar, 4, colors(ui).bg, colors(ui).bg);
            ui.painter().rect_filled(
                area(
                    clip.left() + clip.width() * (self.scroll / total) as f32,
                    bar.top(),
                    clip.width() / self.scale as f32,
                    7.,
                ),
                4,
                colors(ui).soft,
            );
            if let Some(p) = response.interact_pointer_pos() {
                self.scroll = (p.x - bar.left()) as f64 / bar.width() as f64 * total - visible / 2.;
            }
        }
        if max_y > 0. {
            let bar = area(r.right() - 11., strip.top(), 6., strip.height());
            let res = ui.interact(
                bar.expand2(vec2(3., 0.)),
                ui.id().with("rows"),
                Sense::click_and_drag(),
            );
            let height = (bar.height().powi(2) / (max_y + bar.height())).max(18.);
            ui.painter().rect_filled(
                area(
                    bar.left(),
                    bar.top() + (bar.height() - height) * self.track_scroll / max_y,
                    6.,
                    height,
                ),
                3,
                colors(ui).muted,
            );
            if let Some(p) = res.interact_pointer_pos() {
                self.track_scroll = ((p.y - bar.top() - height * 0.5) / (bar.height() - height))
                    .clamp(0., 1.)
                    * max_y;
            }
        }
    }
    fn track_input(
        &mut self,
        ui: &mut Ui,
        response: &Response,
        hit: Option<(Item, Span, Edge)>,
        axis: Axis,
    ) {
        let stopping = response.drag_stopped();
        let Some(p) = response.interact_pointer_pos().or_else(|| {
            stopping
                .then(|| ui.input(|i| i.pointer.latest_pos()))
                .flatten()
        }) else {
            if stopping {
                self.drag = None;
            }
            return;
        };
        let t = axis.t(p.x).round().clamp(0., self.edit().last_ms());
        if response.clicked() || response.secondary_clicked() {
            self.seek(t);
            if let Some((item, _, _)) = hit {
                self.select(item)
            }
            return;
        }
        if response.drag_started() {
            self.playing = None;
            let what = if let Some((item, span, edge)) = hit {
                self.select(item);
                Move::Layer(item, span, edge, self.history.current.clone(), self.cursor)
            } else {
                Move::Scrub
            };
            self.drag = Some(Drag {
                begin: ui.input(|i| i.pointer.press_origin()).unwrap_or(p),
                what,
            });
        }
        if !(response.dragged() || stopping) {
            return;
        }
        let finished = stopping.then(|| self.drag.take()).flatten();
        if let Some(d) = finished.as_ref().or(self.drag.as_ref()) {
            match d.what.clone() {
                Move::Scrub => self.seek(t),
                Move::Layer(item, span, edge, original, cursor) => {
                    let delta = ((p.x - d.begin.x) as f64 * axis.ms).round();
                    let total = original.last_ms();
                    let video = matches!(item, Item::Video(_) | Item::VideoLayer(_));
                    let snap = |t: f64| {
                        if self.snap && (t - cursor).abs() < axis.ms * 6. {
                            cursor
                        } else {
                            t
                        }
                    };
                    let (a, b) = match edge {
                        Edge::Both => {
                            let (lo, hi) = original.video_bounds(item);
                            let limit = if video {
                                hi - span.duration()
                            } else {
                                total - span.duration()
                            };
                            let mut a = span.start_ms + delta;
                            if self.snap && video {
                                let mut distance = axis.ms * 6.;
                                let proposed = a;
                                let mut consider = |target: f64| {
                                    let d = (target - proposed).abs();
                                    if d < distance {
                                        distance = d;
                                        a = target
                                    }
                                };
                                consider(lo);
                                consider(cursor);
                                for other in original.items().filter(|x| {
                                    *x != item && matches!(x, Item::Video(_) | Item::VideoLayer(_))
                                }) {
                                    if let Some(s) = original.span(other) {
                                        consider(s.end_ms);
                                        consider(s.start_ms - span.duration());
                                    }
                                }
                            } else if !video {
                                a = snap(a);
                            }
                            a = a.clamp(lo, limit.max(lo));
                            (a, a + span.duration())
                        }
                        Edge::Start => (
                            snap(span.start_ms + delta).max(0.).min(span.end_ms - 1.),
                            span.end_ms,
                        ),
                        Edge::End => (
                            span.start_ms,
                            snap(span.end_ms + delta).max(span.start_ms + 1.).min(total),
                        ),
                    };
                    // Recompute from the original press, never the prior frame.
                    let mut updated = (*original).clone();
                    if updated.set_range(item, a, b, edge == Edge::Both).is_ok() {
                        *self.model() = updated;
                        if video && edge == Edge::Both {
                            self.cursor = if span.contains(cursor) {
                                a + (cursor - span.start_ms)
                            } else {
                                a
                            };
                        }
                    } else {
                        ui.ctx().set_cursor_icon(CursorIcon::NotAllowed);
                        return;
                    }
                    ui.ctx().set_cursor_icon(if edge == Edge::Both {
                        CursorIcon::Grabbing
                    } else {
                        CursorIcon::ResizeHorizontal
                    });
                }
                _ => {}
            }
        }
    }
}
