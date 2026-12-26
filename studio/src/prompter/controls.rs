use super::Prompter;
use crate::style::{
    area, button, centered_title, colors, hit, icon_btn, line, paint, text, title_in, tr,
};
use eframe::egui::*;
use egui_phosphor::regular as icon;

impl Prompter {
    pub(super) fn duration(&self, words: f64) -> String {
        let seconds = (words * 60. / f64::from(self.speed)).ceil() as u64;
        format!("{:02}:{:02}", seconds / 60, seconds % 60)
    }

    pub(super) fn follow_button(&mut self, ui: &mut Ui, r: Rect, label: bool) {
        let c = colors(ui);
        let action = hit(ui, r, "follow-output", true);
        if self.play.follow {
            paint(ui, r, 8, c.select, c.mint.gamma_multiply(0.6));
        } else if action.hovered() {
            ui.painter().rect_filled(r, 8, c.hover);
        }
        let ink = if self.play.follow { c.mint } else { c.soft };
        let at = if label {
            r.left_center() + vec2(18., 0.)
        } else {
            r.center()
        };
        text(ui, at, Align2::CENTER_CENTER, icon::LINK_SIMPLE, 21., ink);
        if label {
            let mut rect = r;
            rect.min.x += 33.;
            rect.max.x -= 4.;
            centered_title(ui, rect, tr("Follow output"), 14., ink);
        }
        let tip = tr("Scroll with recording or streaming. Pause on breaks.");
        action.widget_info(|| {
            WidgetInfo::selected(
                WidgetType::Checkbox,
                true,
                self.play.follow,
                tr("Follow output"),
            )
        });
        if action.on_hover_text(tip).clicked() {
            self.play.follow = !self.play.follow;
            self.play.pause();
        }
    }

    pub(super) fn reader(&mut self, ui: &mut Ui, presenting: bool) {
        let c = colors(ui);
        let (w, h) = (ui.max_rect().width(), ui.max_rect().height());
        let top = h - 72.;
        let page = area(0., 0., w, top);
        // A held key must not keep switching play/pause. Consume its repeat
        // events too, or Space will also activate the last focused button.
        let toggle = ui.input_mut(|i| {
            let mut toggle = false;
            i.events.retain(|event| {
                if let Event::Key {
                    key: Key::Space,
                    pressed: true,
                    repeat,
                    modifiers,
                    ..
                } = event
                {
                    toggle ^= !repeat && modifiers.is_none();
                    return false;
                }
                true
            });
            toggle
        });
        if toggle {
            self.play.toggle(presenting, self.script.words);
        }
        self.page(ui, page, presenting);
        line(ui, page.left_bottom(), page.right_bottom());
        self.progress(ui, top, w, presenting);

        let y = top + 25.;
        let compact = w < 596.;
        let control_widths = if compact {
            [106., 32., 126., 100., 32., 32., 32.]
        } else {
            [106., 36., 140., 115., 36., 36., 86.]
        };
        let gap = (w - 24. - control_widths.iter().sum::<f32>()) / 6.;
        let mut x = 12.;
        let [play, restart, pace, size, mirror, follow, edit] = control_widths.map(|width| {
            let r = area(x, y, width, 36.);
            x += width + gap;
            r
        });
        let playing = self.play.playing(presenting, self.script.words);
        let (label, glyph) = if playing {
            ("Pause", icon::PAUSE)
        } else {
            ("Play", icon::PLAY)
        };
        if button(ui, play, tr(label), glyph, c.mint, true)
            .on_hover_text(tr("Space to play or pause"))
            .clicked()
        {
            self.play.toggle(presenting, self.script.words);
        }
        if icon_btn(
            ui,
            restart,
            tr("Restart from the top (Home)"),
            icon::SKIP_BACK,
            c.soft,
        ) {
            self.rewind_script();
        }
        let speed = format!("{} {}", self.speed, tr("wpm"));
        let step = stepper(ui, pace, &speed, tr("Slower"), tr("Faster"));
        self.speed = self.speed.saturating_add_signed(step * 5).clamp(40, 360);
        let point_size = format!("{} {}", icon::TEXT_AA, self.size);
        let step = stepper(ui, size, &point_size, tr("Smaller text"), tr("Larger text"));
        self.size = self.size.saturating_add_signed(step * 2).clamp(18, 72);
        if self.mirror {
            paint(ui, mirror, 8, c.select, c.mint.gamma_multiply(0.6));
        }
        if icon_btn(
            ui,
            mirror,
            tr("Mirror text for teleprompter glass"),
            icon::FLIP_HORIZONTAL,
            if self.mirror { c.mint } else { c.soft },
        ) {
            self.mirror = !self.mirror;
        }
        self.follow_button(ui, follow, false);
        let editing = if compact {
            icon_btn(ui, edit, tr("Edit script"), icon::PENCIL_SIMPLE, c.ink)
        } else {
            button(ui, edit, tr("Edit"), icon::PENCIL_SIMPLE, c.ink, true).clicked()
        };
        if editing || ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            self.reading = false;
            self.wheel = 0.;
            self.play.pause();
            self.focus_text = true;
        }
    }

    fn progress(&mut self, ui: &mut Ui, top: f32, w: f32, presenting: bool) {
        let c = colors(ui);
        let total = self.script.words as f64;
        let mut x = 13.;
        if self.play.follow && !presenting && self.play.position < total {
            title_in(
                ui,
                area(x, top + 2., 145., 20.),
                Align2::LEFT_CENTER,
                tr("Waiting for output"),
                13.,
                c.mint,
            );
            x += 152.;
        }
        let target = area(x, top + 2., w - x - 81., 20.);
        let scrub = ui
            .interact(target, ui.id().with("seek-script"), Sense::click_and_drag())
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(tr("Drag to seek, or use the mouse wheel or arrow keys."));
        if let Some(p) = scrub.interact_pointer_pos() {
            self.wheel = 0.;
            self.play.position =
                total * f64::from(((p.x - target.left()) / target.width()).clamp(0., 1.));
        }
        let track = Rect::from_center_size(target.center(), vec2(target.width(), 4.));
        let cursor = track.left() + track.width() * (self.play.position / total) as f32;
        ui.painter().rect_filled(track, 2, c.edge);
        ui.painter().rect_filled(
            Rect::from_min_max(track.min, pos2(cursor, track.bottom())),
            2,
            c.mint,
        );
        ui.painter().circle_filled(
            pos2(cursor, track.center().y),
            if scrub.hovered() { 6. } else { 4. },
            c.mint,
        );
        title_in(
            ui,
            area(w - 76., top + 2., 62., 20.),
            Align2::RIGHT_CENTER,
            &self.duration(total - self.play.position),
            13.,
            c.soft,
        );
    }
}

fn stepper(ui: &mut Ui, rect: Rect, value: &str, down: &str, up: &str) -> i16 {
    let c = colors(ui);
    paint(ui, rect, 8, c.field, c.edge);
    centered_title(ui, rect.shrink2(vec2(27., 0.)), value, 14., c.ink);
    if icon_btn(
        ui,
        area(rect.left(), rect.top(), 28., rect.height()),
        down,
        icon::MINUS,
        c.soft,
    ) {
        -1
    } else if icon_btn(
        ui,
        area(rect.right() - 28., rect.top(), 28., rect.height()),
        up,
        icon::PLUS,
        c.soft,
    ) {
        1
    } else {
        0
    }
}
