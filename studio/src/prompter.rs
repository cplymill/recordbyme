//! Local presenter tools. This viewport has no route into Program, the
//! compositor, project files, or the streaming/recording control path.
mod controls;
mod layout;
mod privacy;
pub(crate) use privacy::TITLE as WINDOW_TITLE;
mod reader;
#[cfg(feature = "screenshots")]
mod sample;
mod script;
#[cfg(test)]
mod tests;
#[cfg(feature = "screenshots")]
pub use sample::{sample, sample_view};

use crate::style::{area, button, colors, icon_btn, paint, text, title_in, tr};
use eframe::egui::*;
use egui_phosphor::regular as icon;
use reader::Playback;
use script::Script;
use std::time::{Duration, Instant};

pub const MIN: [f32; 2] = [520., 226.];
pub const SIZE: [f32; 2] = [680., 360.];

pub fn shortcut_hint() -> String {
    format!("{}  ·  Ctrl+P", tr("Teleprompter"))
}

pub struct Prompter {
    open: bool,
    focus: bool,
    focus_text: bool,
    paste_next_frame: bool,
    reading: bool,
    script: Script,
    read_clipboard: fn() -> Result<String, &'static str>,
    speed: u16,
    size: u16,
    mirror: bool,
    play: Playback,
    wheel: f32,
}

impl Default for Prompter {
    fn default() -> Self {
        Self {
            open: false,
            focus: false,
            focus_text: false,
            paste_next_frame: false,
            reading: false,
            script: Script::default(),
            read_clipboard: script::clipboard,
            speed: reader::DEFAULT_SPEED,
            size: reader::DEFAULT_SIZE,
            mirror: false,
            play: Playback::default(),
            wheel: 0.,
        }
    }
}

impl Prompter {
    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn open(&mut self) {
        self.open = true;
        self.focus = true;
        self.focus_text = !self.reading;
    }

    pub fn check_shortcut(&mut self, ctx: &Context) {
        // consume_key also accepts extra Alt or Shift modifiers. Keep
        // Ctrl+Alt+P reserved for Quick Record's global pause shortcut.
        if ctx.input(|i| {
            i.events.iter().any(|event| {
                matches!(event,
                    Event::Key { key: Key::P, modifiers, pressed: true, repeat: false, .. }
                        if modifiers.matches_exact(Modifiers::CTRL)
                )
            })
        }) {
            self.open();
        }
    }

    fn close(&mut self) {
        self.open = false;
        self.paste_next_frame = false;
        self.play.pause();
        self.play.follow = false;
        self.script.replacement = None;
    }

    pub fn show(&mut self, ctx: &Context, presenting: bool, busy: bool) {
        if !self.open {
            return;
        }
        let window = ViewportBuilder::default()
            .with_title(WINDOW_TITLE)
            .with_inner_size(SIZE)
            .with_min_inner_size(MIN)
            .with_resizable(true)
            .with_always_on_top()
            .with_taskbar(false);
        #[cfg(test)]
        let window = window.with_active(false).with_position([-9000., -9000.]);
        let id = ViewportId::from_hash_of("res-prompter");
        ctx.show_viewport_immediate(id, window, |ctx, class| {
            if class == ViewportClass::Embedded {
                return;
            }
            if ctx.input(|i| i.viewport().close_requested()) {
                self.close();
                return;
            }
            if std::mem::take(&mut self.focus) {
                ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
                ctx.send_viewport_cmd(ViewportCommand::Focus);
            }
            self.panel(ctx, presenting, busy, privacy::protected());
        });
    }

    fn panel(&mut self, ctx: &Context, presenting: bool, busy: bool, protected: bool) {
        // An immediate viewport can briefly report tiny bounds when it
        // is minimized or switches monitors. Never build negative-size UI.
        let bounds = ctx.content_rect().size();
        if bounds.x + 1. < MIN[0] || bounds.y + 1. < MIN[1] {
            self.paste_next_frame = false;
            self.play.pause();
            return;
        }
        CentralPanel::default().frame(Frame::NONE.fill(crate::style::canvas(ctx).panel)).show(ctx, |ui| {
            if !protected {
                self.paste_next_frame = false;
                self.play.pause();
                ui.centered_and_justified(|ui| {
                    ui.label(tr("Windows could not exclude this window from capture. Your script is hidden."));
                });
                ctx.request_repaint_after(Duration::from_millis(500));
            } else if self.reading && self.script.words != 0 {
                self.play.tick(Instant::now(), presenting, self.script.words, self.speed);
                self.reader(ui, presenting);
                if self.play.playing(presenting, self.script.words) {
                    ctx.request_repaint_after(Duration::from_millis(16));
                }
            } else {
                self.editor(ui, busy);
            }
        });
    }

    fn editor(&mut self, ui: &mut Ui, busy: bool) {
        let c = colors(ui);
        let (w, h) = (ui.max_rect().width(), ui.max_rect().height());
        let confirming = self.script.replacement.is_some();
        if std::mem::take(&mut self.paste_next_frame) && !confirming {
            self.focus_text = true;
            match (self.read_clipboard)() {
                Ok(text) => ui.input_mut(|i| i.events.push(Event::Paste(text))),
                Err(note) => self.script.note = Some(note),
            }
        }
        let field = area(14., 55., w - 28., h - 120.);
        let id = ui.id().with("script-text");
        let ctrl_enter =
            !confirming && ui.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::Enter));

        if confirming {
            title_in(
                ui,
                area(15., 10., w - 259., 34.),
                Align2::LEFT_CENTER,
                tr("Replace your unsaved script?"),
                15.,
                c.gold,
            );
            if button(
                ui,
                area(w - 234., 10., 102., 34.),
                tr("Cancel"),
                "",
                c.ink,
                true,
            )
            .clicked()
            {
                self.script.replacement = None;
                self.focus_text = true;
            }
            if button(
                ui,
                area(w - 124., 10., 110., 34.),
                tr("Replace"),
                "",
                c.red,
                true,
            )
            .clicked()
            {
                self.script.dirty = false;
            }
        } else {
            text(
                ui,
                pos2(26., 27.),
                Align2::CENTER_CENTER,
                icon::SCROLL,
                23.,
                c.mint,
            );
            let save_width = (ui
                .painter()
                .layout_no_wrap(tr("Save as…").into(), crate::style::heading(15.), c.ink)
                .size()
                .x
                + 43.)
                .clamp(115., 164.);
            let save_left = w - 14. - save_width;
            title_in(
                ui,
                area(46., 10., save_left - 216., 34.),
                Align2::LEFT_CENTER,
                tr("Script"),
                18.,
                c.ink,
            );
            let paste = icon_btn(
                ui,
                area(save_left - 150., 10., 36., 34.),
                tr("Paste"),
                icon::CLIPBOARD_TEXT,
                c.soft,
            );
            let file_tip = tr("Open or save files before recording or streaming.");
            if button(
                ui,
                area(save_left - 108., 10., 100., 34.),
                tr("Open"),
                icon::FOLDER_OPEN,
                c.ink,
                !busy,
            )
            .on_hover_text(if busy {
                file_tip
            } else {
                tr("Open a UTF-8 text file")
            })
            .clicked()
                && !busy
                && let Err(err) = self.script.open()
            {
                self.script.note = Some(err);
            }
            if button(
                ui,
                area(save_left, 10., save_width, 34.),
                tr("Save as…"),
                icon::FLOPPY_DISK,
                c.ink,
                !busy && self.script.words > 0,
            )
            .on_hover_text(if busy {
                file_tip
            } else {
                tr("Save the script as a .txt file.")
            })
            .clicked()
                && !busy
                && let Err(err) = self.script.save()
            {
                self.script.note = Some(err);
            }
            if paste {
                // The click outside TextEdit surrenders its focus this frame.
                // Let the editor regain focus before delivering the event.
                self.paste_next_frame = true;
                ui.ctx().request_repaint();
            }
        }
        if !self.script.dirty
            && let Some(replacement) = self.script.replacement.take()
        {
            self.script.text = replacement;
            self.script.changed(false);
            self.rewind_script();
            text_edit::TextEditState::default().store(ui.ctx(), id);
            self.focus_text = true;
        }
        paint(ui, field, 9, c.bg, c.edge);
        let inside = field.shrink2(vec2(13., 9.));
        let mut editor = ui.new_child(UiBuilder::new().max_rect(inside));
        editor.set_clip_rect(inside.intersect(ui.clip_rect()));
        if confirming {
            editor.disable();
        } else if std::mem::take(&mut self.focus_text) {
            ui.memory_mut(|m| m.request_focus(id));
        }
        // A single batch can change the selection and then paste over it.
        // Only snapshot the editor when the result could exceed the limit.
        let mut paste_bytes = 0usize;
        let mut other_edit = false;
        if !confirming {
            ui.input_mut(|i| {
                i.events.retain_mut(|e| {
                    match e {
                        Event::Paste(text) => {
                            if !self.script.accept_paste(text) {
                                return false;
                            }
                            paste_bytes = paste_bytes.saturating_add(text.len());
                        }
                        Event::Text(_) | Event::Ime(_) | Event::Key { pressed: true, .. } => {
                            other_edit = true;
                        }
                        _ => {}
                    }
                    true
                })
            });
        }
        // UTF-8 bytes bound the character count. Verify the actual character
        // count below so multilingual text can use the full limit.
        let could_overflow = paste_bytes > 0
            && (other_edit || self.script.text.len().saturating_add(paste_bytes) > script::LIMIT);
        let before_paste = could_overflow.then(|| {
            let state = text_edit::TextEditState::load(ui.ctx(), id).unwrap_or_default();
            // TextEditState clones share their undo stack. Copy it separately.
            (self.script.text.clone(), state.undoer(), state)
        });
        ScrollArea::vertical()
            .id_salt("script-scroll")
            .auto_shrink([false; 2])
            .show(&mut editor, |ui| {
                let response = ui.add_sized(
                    ui.available_size(),
                    TextEdit::multiline(&mut self.script.text)
                        .id(id)
                        .font(FontId::proportional(20.))
                        .desired_rows(1)
                        .char_limit(script::LIMIT + usize::from(before_paste.is_some()))
                        .desired_width(f32::INFINITY)
                        .hint_text(tr("Type or paste your script here, or open a .txt file."))
                        .frame(false),
                );
                if response.changed() {
                    if let Some((previous, undo, mut state)) = before_paste
                        && self.script.text.chars().count() > script::LIMIT
                    {
                        self.script.text = previous;
                        self.script.note = Some(script::TOO_LONG);
                        state.set_undoer(undo);
                        state.store(ui.ctx(), id);
                        ui.ctx().request_discard("reject an oversized script");
                        return;
                    }
                    self.script.changed(true);
                    self.rewind_script();
                }
            });
        let bottom = h - 53.;
        let info = area(17., bottom, w - 349., 20.);
        let summary = format!(
            "{} {}  ·  {}",
            self.script.words,
            tr(if self.script.words == 1 {
                "word"
            } else {
                "words"
            }),
            self.duration(self.script.words as f64)
        );
        title_in(ui, info, Align2::LEFT_CENTER, &summary, 15., c.ink);
        let note = self.script.note.unwrap_or(if self.script.dirty {
            "Unsaved draft"
        } else {
            "Local script"
        });
        let note_rect = info.translate(vec2(0., 20.));
        let message = tr(note);
        title_in(
            ui,
            note_rect,
            Align2::LEFT_CENTER,
            message,
            13.,
            if self.script.note.is_some() {
                c.gold
            } else {
                c.soft
            },
        );
        ui.interact(note_rect, ui.id().with("script-status"), Sense::hover())
            .on_hover_text(if self.script.note.is_some() {
                message
            } else {
                tr("Save as .txt to keep this script after exiting.")
            });
        self.follow_button(ui, area(w - 317., bottom + 1., 153., 38.), true);
        if !confirming
            && (button(
                ui,
                area(w - 154., bottom + 1., 140., 38.),
                tr("Read script"),
                icon::BOOK_OPEN_TEXT,
                c.mint,
                self.script.words > 0,
            )
            .on_hover_text("Ctrl+Enter")
            .clicked()
                || ctrl_enter)
            && !self.paste_next_frame
            && self.script.words > 0
            && self.script.replacement.is_none()
        {
            ui.memory_mut(|m| m.surrender_focus(id));
            self.reading = true;
            self.play.pause();
        }
    }

    fn rewind_script(&mut self) {
        self.play.position = 0.;
        self.wheel = 0.;
    }
}
