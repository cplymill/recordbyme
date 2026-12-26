use crate::{
    app::{Dialog, Studio},
    scene::Scene,
    style::*,
};
use eframe::egui::*;
use egui_phosphor::regular as icon;

const HEADER: f32 = 64.;
const FOOTER: f32 = 44.;

/// Share the extra height between controls until there is space to keep
/// the output presets visible. A portrait display need not stretch a slider
/// or a two-row destination list to fill the entire screen.
struct StudioLayout {
    preview: Rect,
    scenes: Rect,
    sources: Rect,
    mixer: Rect,
    destinations: Rect,
    presets: Option<Rect>,
}

impl StudioLayout {
    fn content(w: f32, h: f32) -> (Rect, f32) {
        let gap = if w < 1000. || h < 675. { 12. } else { 16. };
        let body = area(
            gap,
            HEADER + gap,
            w - 2. * gap,
            h - HEADER - FOOTER - 2. * gap,
        );
        (body, gap)
    }
    fn new(body: Rect, gap: f32) -> Self {
        let width = ((body.width() + 2. * gap) * 0.28).round().clamp(300., 364.);
        let x = body.right() - width;
        let left = x - gap - body.left();
        let scenes_h = if body.height() < 530. { 96. } else { 114. };
        let scenes = area(body.left(), body.bottom() - scenes_h, left, scenes_h);
        let preview = area(
            body.left(),
            body.top(),
            left,
            scenes.top() - gap - body.top(),
        );

        let available = body.height() - gap * 2.;
        let preset_h = if available >= 644. {
            (available * 0.21).round().clamp(136., 190.)
        } else {
            0.
        };
        let controls = (available - preset_h - if preset_h > 0. { gap } else { 0. }).min(700.);
        let sources_h = (controls * 0.29).round().max(132.);
        let mixer_h = (controls * 0.405).round().max(180.);
        let sources = area(x, body.top(), width, sources_h);
        let mixer = area(x, sources.bottom() + gap, width, mixer_h);
        let destinations = area(
            x,
            mixer.bottom() + gap,
            width,
            controls - sources_h - mixer_h,
        );
        let presets =
            (preset_h > 0.).then(|| area(x, destinations.bottom() + gap, width, preset_h));
        Self {
            preview,
            scenes,
            sources,
            mixer,
            destinations,
            presets,
        }
    }
}

impl Studio {
    pub fn surface(&mut self, ui: &mut Ui) {
        let bounds = ui.max_rect();
        let (w, h) = (bounds.width(), bounds.height());
        let (body, gap) = StudioLayout::content(w, h);
        let ending = self.engine.ending().is_some();
        self.header(ui, w);
        if self.focus || ending {
            self.stage(ui, body);
        } else {
            let layout = StudioLayout::new(body, gap);
            self.stage(ui, layout.preview);
            self.scenes(ui, layout.scenes);
            self.sources(ui, layout.sources);
            self.mixer(ui, layout.mixer);
            self.destinations(ui, layout.destinations);
            if let Some(rect) = layout.presets {
                self.presets_panel(ui, rect);
            }
        }
        self.footer(ui, area(0., h - FOOTER, w, FOOTER));
        if let Some(message) = self.engine.notice.clone() {
            let width = (w - 60.).min(740.);
            let galley = ui.painter().layout(
                message,
                FontId::proportional(15.),
                colors(ui).ink,
                width - 86.,
            );
            let r = area(
                (w - width) / 2.,
                body.top() + 14.,
                width,
                galley.size().y + 32.,
            );
            // Do not let clicks on a notice operate a covered source control.
            ui.interact(r, ui.id().with("studio notice"), Sense::click());
            paint(ui, r, 10, colors(ui).field, colors(ui).gold);
            text(
                ui,
                r.left_center() + vec2(22., 0.),
                Align2::CENTER_CENTER,
                icon::WARNING,
                20.,
                colors(ui).gold,
            );
            ui.painter()
                .galley(r.min + vec2(42., 16.), galley, colors(ui).ink);
            if icon_btn(
                ui,
                area(r.right() - 38., r.center().y - 16., 32., 32.),
                tr("Dismiss"),
                icon::X,
                colors(ui).soft,
            ) {
                self.engine.notice = None;
            }
        }
    }

    fn header(&mut self, ui: &mut Ui, w: f32) {
        let row = area(0., 0., w, HEADER);
        let c = colors(ui);
        ui.painter().rect_filled(row, 0, c.panel);
        line(ui, row.left_bottom(), row.right_bottom());
        ui.painter().image(
            self.logo.id(),
            area(16., 14., 36., 36.),
            area(0., 0., 1., 1.),
            Color32::WHITE,
        );
        if let Some(ending) = self.engine.ending() {
            let clock = match ending.seconds {
                Some(s) => format!("{}  {:02}:{:02}", tr("Ending in"), s / 60, s % 60),
                None => tr("Loading clip…").to_owned(),
            };
            let recording = self.engine.recording().is_some_and(|t| !t.stopping());
            let status = if recording && ending.stop_recording {
                tr("Recording will stop")
            } else if recording {
                tr("Recording will continue")
            } else {
                tr("Microphone and desktop muted")
            };
            title_in(
                ui,
                area(64., 7., w - 462., 28.),
                Align2::LEFT_CENTER,
                &clock,
                20.,
                c.mint,
            );
            title_in(
                ui,
                area(64., 33., w - 462., 24.),
                Align2::LEFT_CENTER,
                status,
                14.,
                c.soft,
            );
            if button(
                ui,
                area(w - 382., 12., 202., 40.),
                tr("Cancel ending"),
                icon::ARROW_COUNTER_CLOCKWISE,
                c.ink,
                !self.closing,
            )
            .on_hover_text(tr("Return to the previous scene"))
            .clicked()
            {
                self.cancel_ending();
            }
            if button(
                ui,
                area(w - 170., 12., 154., 40.),
                tr("End now"),
                icon::STOP,
                c.red,
                !self.closing,
            )
            .clicked()
            {
                self.engine.end_now(ending.stop_recording);
            }
            return;
        }
        let compact = w < 1040.;
        if !compact {
            title(
                ui,
                pos2(62., 32.),
                Align2::LEFT_CENTER,
                "RES Producer",
                19.,
                c.ink,
            );
        }
        let start = if compact { 72. } else { 209. };
        line(ui, pos2(start - 13., 20.), pos2(start - 13., 44.));
        let busy = self.engine.active() || self.closing;
        let studio = area(start, 13., if compact { 72. } else { 86. }, 38.);
        centered_title(ui, studio, "Studio", 16., c.mint);
        ui.painter().rect_filled(
            area(studio.left() + 8., HEADER - 3., studio.width() - 16., 3.),
            1,
            c.mint,
        );
        let gear = area(w - 342., 13., 38., 38.);
        let prompt = area(gear.left() - 136., 13., 126., 38.);
        let room = prompt.left() - studio.right() - 22.;
        let notice = (self.updates.available() && (self.editor || room >= 360.))
            .then(|| area(prompt.left() - 158., 15., 150., 34.));
        if !self.editor {
            let width = (room - if notice.is_some() { 158. } else { 0. }).min(296.);
            let quick = area(studio.right() + 6., 13., (width * 0.58).round(), 38.);
            let editor = area(quick.right() + 8., 13., width - quick.width(), 38.);
            if button(
                ui,
                quick,
                tr("Quick Record"),
                icon::MONITOR_PLAY,
                c.ink,
                !busy,
            )
            .clicked()
                && let Err(error) = crate::library::start("--quick", None)
            {
                self.engine.notice = Some(error);
            }
            if button(
                ui,
                editor,
                tr("Editor"),
                icon::FILM_SLATE,
                c.ink,
                !self.closing,
            )
            .on_hover_text(tr("Projects and recordings"))
            .clicked()
                && let Err(error) = crate::library::start("--edit", None)
            {
                self.engine.notice = Some(error);
            }
        }
        if button(
            ui,
            prompt,
            tr("Prompter"),
            icon::SCROLL,
            c.ink,
            !self.closing,
        )
        .on_hover_text(crate::prompter::shortcut_hint())
        .clicked()
        {
            self.prompter.open();
        }
        if self
            .updates
            .settings_button(ui, gear, tr("Output settings"), notice)
        {
            self.show(Dialog::Settings);
        }
        line(ui, pos2(w - 292., 20.), pos2(w - 292., 44.));
        let rec = self.engine.recording();
        let ready = self.engine.can_start() && !self.closing;
        let (label, glyph, color, enabled) = match rec {
            Some(t) if t.stopping() => (tr("Saving…"), "", colors(ui).red, false),
            Some(_) => (tr("Stop rec"), icon::STOP, colors(ui).red, true),
            None => (tr("Record"), icon::RECORD, colors(ui).ink, ready),
        };
        if button(
            ui,
            area(w - 276., 12., 120., 40.),
            label,
            glyph,
            color,
            enabled,
        )
        .on_hover_text(if enabled {
            format!("{label}  ·  Ctrl+R")
        } else {
            tr("Choose a scene to record").to_owned()
        })
        .clicked()
        {
            self.record();
        }
        let live = self.engine.streaming();
        let testing = self
            .engine
            .stream(crate::destination::Platform::Twitch)
            .is_some_and(|s| s.test);
        let stopping = live
            && crate::destination::Platform::BOTH
                .iter()
                .filter_map(|&p| self.engine.stream(p))
                .all(|t| t.stopping());
        let label = if stopping {
            tr("Stopping")
        } else if testing {
            tr("End test")
        } else if live {
            tr("End stream")
        } else {
            tr("Go live")
        };
        if button(
            ui,
            area(w - 146., 12., 130., 40.),
            label,
            if live { icon::STOP } else { icon::BROADCAST },
            if live {
                colors(ui).red
            } else {
                colors(ui).mint
            },
            !self.closing && !stopping && (live || !self.engine.active() || ready),
        )
        .on_hover_text(if live {
            tr("Review and end streaming")
        } else {
            tr("Choose destinations before sending")
        })
        .clicked()
        {
            self.show(if live { Dialog::Stop } else { Dialog::Live });
        }
    }

    fn stage(&mut self, ui: &mut Ui, r: Rect) {
        let c = colors(ui);
        paint(ui, r, 13, c.panel, c.edge);
        let y = r.top() + 21.;
        let expand = area(r.right() - 40., y - 16., 32., 32.);
        let tip = if self.focus {
            format!("{}  ·  Esc", tr("Show controls"))
        } else {
            format!("{}  ·  F11", tr("Focus preview"))
        };
        if icon_btn(
            ui,
            expand,
            &tip,
            if self.focus {
                icon::ARROWS_IN
            } else {
                icon::ARROWS_OUT
            },
            c.soft,
        ) {
            self.focus = !self.focus;
        }
        let scene = self.engine.program.scene;
        let mut right = expand.left() - 9.;
        if self.focus {
            right = self.focus_audio(ui, right, y);
        }
        let mut x = r.left() + 16.;
        let rec = self.engine.recording();
        if let Some(task) = rec {
            ui.painter().circle_filled(pos2(x + 4., y), 4., c.red);
            let label = if task.stopping() {
                tr("SAVING")
            } else if task.started.is_some() {
                "REC"
            } else {
                tr("STARTING")
            };
            x += 16.;
            let status = fitted(ui, label, 90., 13., c.red);
            let width = status.size().x;
            ui.painter()
                .galley(pos2(x, y - status.size().y * 0.5), status, c.red);
            x += width + 10.;
            if let Some(start) = task.started {
                title(
                    ui,
                    pos2(x, y),
                    Align2::LEFT_CENTER,
                    &time_label(start.elapsed().as_secs()),
                    14.,
                    c.ink,
                );
                x += 76.;
            }
        }
        if let Some(stream) = crate::destination::Platform::BOTH
            .into_iter()
            .filter_map(|p| self.engine.stream(p))
            .max_by_key(|t| t.bytes())
        {
            let label = stream.status().to_uppercase();
            let status = fitted(ui, &label, 110., 13., c.mint);
            let width = status.size().x;
            ui.painter()
                .galley(pos2(x, y - status.size().y * 0.5), status, c.mint);
            x += width + 10.;
            if let Some(start) = stream.started
                && !stream.reconnecting()
            {
                title(
                    ui,
                    pos2(x, y),
                    Align2::LEFT_CENTER,
                    &time_label(start.elapsed().as_secs()),
                    14.,
                    c.ink,
                );
                x += 76.;
            }
        } else if rec.is_none() {
            ui.painter().circle_filled(
                pos2(x + 4., y),
                4.,
                if self.engine.can_start() {
                    c.mint
                } else {
                    c.muted
                },
            );
            title_in(
                ui,
                area(x + 16., y - 15., 158., 30.),
                Align2::LEFT_CENTER,
                tr("Preview"),
                15.,
                c.ink,
            );
            x += 182.;
        }
        let note = if scene.is_card() {
            tr(self.engine.program.card_sound())
        } else {
            tr(self.engine.program.title(scene))
        };
        title_in(
            ui,
            area(x, y - 15., (right - x).max(1.), 30.),
            Align2::RIGHT_CENTER,
            note,
            14.,
            if scene.is_card() { c.gold } else { c.soft },
        );
        line(
            ui,
            pos2(expand.left() - 3., y - 9.),
            pos2(expand.left() - 3., y + 9.),
        );
        let inner = Rect::from_min_max(r.min + vec2(2., 42.), r.max - vec2(2., 2.));
        ui.painter()
            .rect_filled(inner, 12, Color32::from_rgb(4, 8, 15));
        if let Some(tex) = self.texture.as_ref() {
            let viewport = inner.shrink(5.);
            let size = vec2(16., 9.) * (viewport.width() / 16.).min(viewport.height() / 9.);
            let output = Rect::from_center_size(inner.center(), size);
            ui.painter()
                .image(tex.id(), output, area(0., 0., 1., 1.), Color32::WHITE);
            if scene == Scene::Together && self.dialog.is_none() {
                self.overlay_controls(ui, output);
            }
        } else {
            self.empty_preview(ui, inner);
        }
    }

    fn focus_audio(&mut self, ui: &mut Ui, right: f32, y: f32) -> f32 {
        let c = colors(ui);
        let p = &mut self.engine.program;
        if p.scene.is_card() {
            let mut edge = right;
            if p.active_clip().is_some_and(|clip| clip.has_audio()) {
                let card = p.cards.get(p.scene);
                let (tip, glyph, color) = if card.muted {
                    (tr("Unmute clip"), icon::SPEAKER_SLASH, c.red)
                } else {
                    (tr("Mute clip"), icon::SPEAKER_HIGH, c.mint)
                };
                if icon_btn(ui, area(right - 34., y - 16., 32., 32.), tip, glyph, color) {
                    let card = std::sync::Arc::make_mut(&mut p.cards).get_mut(p.scene);
                    card.muted = !card.muted;
                }
                edge -= 40.;
            }
            title_in(
                ui,
                area(edge - 184., y - 14., 184., 28.),
                Align2::RIGHT_CENTER,
                tr("Mic + desktop muted"),
                13.,
                c.gold,
            );
            edge - 196.
        } else {
            for i in 0..2 {
                let x = right - 76. + i as f32 * 39.;
                if self.channel_button(ui, area(x, y - 16., 34., 32.), i, false) {
                    self.toggle_audio(i);
                }
            }
            right - 90.
        }
    }

    fn overlay_controls(&mut self, ui: &mut Ui, output: Rect) {
        let program = &mut self.engine.program;
        let Some(image) = program.camera.get() else {
            return;
        };
        let placement = &mut program.placement;
        let [x, y, w, h] = placement.bounds(1920, 1080, &image);
        let scale = output.width() / 1920.;
        let rect = Rect::from_min_size(
            output.min + vec2(x as f32, y as f32) * scale,
            vec2(w as f32, h as f32) * scale,
        );
        let drag = ui
            .interact(rect, ui.id().with("move camera"), Sense::drag())
            .on_hover_cursor(CursorIcon::Grab);
        let grip = 19_f32.min(rect.width().min(rect.height()) * 0.43);
        let handle = Rect::from_min_max(rect.max - Vec2::splat(grip), rect.max);
        let resize = ui
            .interact(handle, ui.id().with("resize camera"), Sense::drag())
            .on_hover_cursor(CursorIcon::ResizeNwSe);
        if drag.hovered() || resize.hovered() || drag.dragged() || resize.dragged() {
            ui.painter().rect_stroke(
                rect,
                2,
                Stroke::new(2_f32, colors(ui).mint),
                StrokeKind::Inside,
            );
            ui.painter()
                .rect_filled(handle.shrink((grip * 0.16).min(3.)), 3, colors(ui).mint);
        }
        if resize.dragged() || drag.dragged() {
            let delta = if resize.dragged() {
                resize.drag_delta()
            } else {
                drag.drag_delta()
            };
            placement.drag(
                [delta.x / output.width(), delta.y / output.height()],
                [
                    rect.width() / output.width(),
                    rect.height() / output.height(),
                ],
                resize.dragged(),
            );
        }
    }

    fn empty_preview(&mut self, ui: &mut Ui, r: Rect) {
        let center = r.center();
        let p = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
        let size = r.height().min(r.width());
        for i in (0..48).rev() {
            let t = i as f32 / 48.;
            let color = Color32::from_rgb(13, 39, 50).lerp_to_gamma(Color32::from_rgb(4, 8, 15), t);
            p.circle_filled(center, size * (0.22 + 0.73 * t), color);
        }
        for i in 0..(r.width() / 22.) as i32 {
            for j in 0..(r.height() / 22.) as i32 {
                let at = r.min + vec2(12. + i as f32 * 22., 12. + j as f32 * 22.);
                if at.distance(center) > size * 0.32 {
                    p.circle_filled(at, 1., Color32::from_white_alpha(19));
                }
            }
        }
        let point = center - vec2(0., 57.);
        for i in 0..3 {
            p.circle_stroke(
                point,
                45. + i as f32 * 13.,
                Stroke::new(1_f32, DARK.mint.gamma_multiply(0.19 - i as f32 * 0.05)),
            );
        }
        paint(
            ui,
            Rect::from_center_size(point, vec2(70., 49.)),
            8,
            Color32::from_rgb(20, 62, 66),
            DARK.mint,
        );
        p.line_segment(
            [point + vec2(0., 24.), point + vec2(0., 32.)],
            Stroke::new(2_f32, DARK.mint),
        );
        p.line_segment(
            [point + vec2(-14., 32.), point + vec2(14., 32.)],
            Stroke::new(2_f32, DARK.mint),
        );
        for (i, h) in [6., 12., 20., 10., 26., 17., 7.].into_iter().enumerate() {
            p.rect_filled(
                Rect::from_center_size(point + vec2((i as f32 - 3.) * 6., 0.), vec2(3., h)),
                1,
                DARK.mint,
            );
        }
        let badge = Rect::from_center_size(point + vec2(36., 17.), vec2(36., 32.));
        paint(ui, badge, 9, DARK.panel, DARK.mint);
        text(
            ui,
            badge.center(),
            Align2::CENTER_CENTER,
            icon::VIDEO_CAMERA,
            21.,
            DARK.mint,
        );
        let camera = self.engine.program.scene == Scene::Camera;
        let waiting = if camera {
            self.camera.is_some()
        } else {
            self.screen.is_some()
        };
        title_in(
            ui,
            Rect::from_center_size(center + vec2(0., 19.), vec2(r.width() - 36., 37.)),
            Align2::CENTER_CENTER,
            if waiting {
                tr("Waiting for video…")
            } else {
                tr("What would you like to share?")
            },
            22.,
            DARK.ink,
        );
        let y = center.y + 54.;
        if button(
            ui,
            area(center.x - 224., y, 182., 42.),
            tr("Screen or window"),
            icon::MONITOR,
            colors(ui).mint,
            true,
        )
        .clicked()
        {
            self.show(Dialog::Screen);
        }
        if button(
            ui,
            area(center.x - 32., y, 116., 42.),
            tr("Camera"),
            icon::VIDEO_CAMERA,
            colors(ui).ink,
            true,
        )
        .clicked()
        {
            self.show(Dialog::Camera);
        }
        if button(
            ui,
            area(center.x + 94., y, 130., 42.),
            tr("Use avatar"),
            icon::SMILEY,
            colors(ui).ink,
            true,
        )
        .clicked()
        {
            self.show(Dialog::Avatar);
        }
    }

    fn scenes(&mut self, ui: &mut Ui, r: Rect) {
        let c = colors(ui);
        title_in(
            ui,
            area(r.left(), r.top() - 3., 95., 28.),
            Align2::LEFT_CENTER,
            tr("Scenes"),
            17.,
            colors(ui).ink,
        );
        let edit = button(
            ui,
            area(r.right() - 142., r.top() - 5., 142., 30.),
            tr("Customize"),
            icon::PENCIL_SIMPLE,
            colors(ui).ink,
            !self.engine.active(),
        );
        if edit
            .on_hover_text(if self.engine.active() {
                tr("Stop outputs to customize your scenes")
            } else {
                tr("Customize scenes")
            })
            .clicked()
        {
            self.show(Dialog::Clips);
        }
        let help = if self.engine.program.scene == Scene::Together {
            tr("Drag overlay to move  ·  Drag corner to resize")
        } else {
            tr("Switch with F1 – F6")
        };
        title_in(
            ui,
            area(r.left() + 104., r.top() - 2., r.width() - 258., 26.),
            Align2::LEFT_CENTER,
            help,
            13.,
            colors(ui).muted,
        );
        let w = (r.width() + 8.) / Scene::ALL.len() as f32 - 8.;
        for (i, scene) in Scene::ALL.into_iter().enumerate() {
            let x = r.left() + (w + 8.) * i as f32;
            let card = area(x, r.top() + 31., w, r.height() - 31.);
            let active = self.engine.program.scene == scene;
            let res = hit(ui, card, ("scene", i), true);
            let (bg, edge, fg) = if active {
                (colors(ui).select, colors(ui).mint, colors(ui).mint)
            } else {
                (
                    if res.hovered() {
                        colors(ui).hover
                    } else {
                        colors(ui).panel
                    },
                    colors(ui).edge,
                    colors(ui).soft,
                )
            };
            paint(ui, card, 10, bg, edge);
            let glyph = [
                icon::MONITOR,
                icon::PICTURE_IN_PICTURE,
                if self.engine.program.avatar {
                    icon::SMILEY
                } else {
                    icon::VIDEO_CAMERA
                },
                icon::PAUSE_CIRCLE,
                icon::BROADCAST,
                icon::FLAG_CHECKERED,
            ][i];
            text(
                ui,
                card.center() - vec2(0., 11.),
                Align2::CENTER_CENTER,
                glyph,
                25.,
                fg,
            );
            let name = tr(self.engine.program.title(scene));
            let short = if fitted(ui, name, w - 10., 11., fg).elided {
                match scene {
                    Scene::Starting => tr("Soon"),
                    Scene::Break => tr("Break"),
                    _ => name,
                }
            } else {
                name
            };
            let res = res.on_hover_text(if scene == Scene::Ending && self.engine.streaming() {
                tr("Review and end streaming")
            } else {
                name
            });
            centered_title(
                ui,
                Rect::from_center_size(card.center() + vec2(0., 14.), vec2(w - 10., 21.)),
                short,
                if w < 120. { 12. } else { 14. },
                if active {
                    colors(ui).ink
                } else {
                    colors(ui).soft
                },
            );
            ui.painter().rect_filled(
                area(card.left() + 5., card.top() + 5., 22., 18.),
                4,
                if active { c.select } else { c.field },
            );
            text(
                ui,
                card.left_top() + vec2(9., 6.),
                Align2::LEFT_TOP,
                &format!("F{}", i + 1),
                11.5,
                if active {
                    colors(ui).mint
                } else {
                    colors(ui).muted
                },
            );
            if active {
                ui.painter()
                    .circle_filled(card.right_top() + vec2(-13., 13.), 3., colors(ui).mint);
            }
            if res.clicked() {
                self.choose_scene(scene);
            }
        }
    }

    fn footer(&mut self, ui: &mut Ui, r: Rect) {
        let c = colors(ui);
        ui.painter().rect_filled(r, 0, c.panel);
        line(ui, r.left_top(), r.right_top());
        let item = |x, width| area(x, r.top() + 5., width, 34.);
        let mut end = r.right() - 12.;
        let mut next = |width| {
            let rect = item(end - width, width);
            end = rect.left() - 8.;
            rect
        };
        let folder = next(154.);
        let idle = !self.engine.active() && !self.closing;
        if idle && !self.editor {
            let change = next(164.);
            if button(
                ui,
                change,
                tr("Change folder…"),
                icon::PENCIL_SIMPLE,
                c.ink,
                true,
            )
            .on_hover_text(crate::library::display_directory(&self.engine.dir).as_ref())
            .clicked()
            {
                self.change_recordings_folder();
            }
        }
        let settings = next(180.);
        if button(
            ui,
            settings,
            tr("Output settings"),
            icon::SLIDERS_HORIZONTAL,
            c.ink,
            true,
        )
        .clicked()
        {
            self.show(Dialog::Settings);
        }

        let last = self.engine.last.is_some() && idle;
        if last {
            let edit = next(150.);
            if button(
                ui,
                edit,
                tr("Edit last take"),
                icon::FILM_SLATE,
                c.ink,
                true,
            )
            .on_hover_text(format!("{}  ·  Ctrl+E", tr("Edit last take")))
            .clicked()
            {
                self.edit_last();
            }
        }

        let e = &self.engine;
        let directory = crate::library::display_directory(&e.dir);
        if button(ui, folder, tr("Recordings"), icon::FOLDER_OPEN, c.ink, true)
            .on_hover_text(directory.as_ref())
            .clicked()
            && !cfg!(any(test, feature = "screenshots"))
        {
            if crate::library::reveal(&e.dir).is_err() {
                self.engine.notice = Some(tr("Could not open the recordings folder.").into());
            }
            return;
        }
        let mut info = item(16., (end - 16.).max(0.));
        let mut open_quality = false;
        // The recording status and the saved filename take precedence over
        // the format summary when a compact window cannot fit both.
        if info.width() >= 478. || (idle && !last && e.dropped() == 0) {
            let quality = item(info.left(), info.width().min(313.));
            let label = format!(
                "{}   ·   {} kbps   ·   {}",
                e.quality.label(),
                e.quality.kbps,
                tr(e.codec.name())
            );
            let action = hit(ui, quality, "quality", true);
            title_in(
                ui,
                quality,
                Align2::LEFT_CENTER,
                &label,
                13.5,
                if action.hovered() { c.mint } else { c.soft },
            );
            open_quality = action.on_hover_text(tr("Output settings")).clicked();
            info.min.x = quality.right() + 12.;
        }
        if e.dropped() > 0 {
            clipped(
                ui,
                info,
                &format!(
                    "{} skipped frames  ·  Lower the preset if this continues",
                    e.dropped()
                ),
                13.5,
                colors(ui).gold,
            );
        } else if let Some(task) = e.recording() {
            clipped(
                ui,
                info,
                &format!(
                    "{}  ·  {:.1} MB",
                    tr("Recording"),
                    task.bytes() as f64 / 1e6
                ),
                13.5,
                colors(ui).soft,
            );
        } else if e.streaming() {
            clipped(
                ui,
                info,
                tr("Check the channel dashboard for public status"),
                13.5,
                colors(ui).soft,
            );
        } else if let Some(path) = &e.last {
            clipped(
                ui,
                info,
                &format!(
                    "{}  ·  {}",
                    tr("Saved"),
                    path.file_name().unwrap_or_default().to_string_lossy()
                ),
                13.5,
                colors(ui).mint,
            );
        } else if info.width() >= 175. {
            let name = std::path::Path::new(directory.as_ref())
                .file_name()
                .map(|v| v.to_string_lossy())
                .unwrap_or_else(|| directory.clone());
            let name = name.trim();
            clipped(
                ui,
                info,
                &format!("{}  ·  {}", tr("Save to"), name),
                13.5,
                c.soft,
            );
            ui.interact(info, ui.id().with("recordings-location"), Sense::hover())
                .on_hover_text(directory.as_ref());
        }
        if open_quality {
            self.show(Dialog::Settings);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn studio_controls_stay_separate_across_window_sizes() {
        for w in [900., 978., 1160., 1600., 1920., 3440.] {
            for h in (596..=1210).chain([1440, 2160]) {
                let (body, gap) = StudioLayout::content(w, h as f32);
                let l = StudioLayout::new(body, gap);
                assert!(l.sources.height() >= 132. && l.mixer.height() >= 180.);
                assert!(l.destinations.height() >= 128.);
                assert!(l.preview.width() >= 560. && l.preview.height() >= 330.);
                let mut rects = vec![l.preview, l.scenes, l.sources, l.mixer, l.destinations];
                rects.extend(l.presets);
                for (i, r) in rects.iter().enumerate() {
                    assert!(
                        body.expand(0.1).contains_rect(*r),
                        "window {w} × {h}, {r:?}"
                    );
                    assert!(rects[..i].iter().all(|t| !r.intersects(*t)));
                }
            }
        }
    }
}
