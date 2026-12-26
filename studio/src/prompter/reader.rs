use super::Prompter;
use crate::style::{DARK, heading};
use eframe::egui::*;
use std::{sync::Arc, time::Instant};

pub(super) const DEFAULT_SPEED: u16 = 150;
pub(super) const DEFAULT_SIZE: u16 = 34;

#[derive(Default)]
pub(super) struct Playback {
    // A word position survives window, DPI, type size and speed changes.
    pub position: f64,
    pub follow: bool,
    pub manual: bool,
    last: Option<Instant>,
}

impl Playback {
    pub fn playing(&self, presenting: bool, words: usize) -> bool {
        self.position < words as f64 && if self.follow { presenting } else { self.manual }
    }

    pub fn pause(&mut self) {
        self.manual = false;
        self.last = None;
    }

    pub fn toggle(&mut self, presenting: bool, words: usize) {
        let playing = self.playing(presenting, words);
        if self.position >= words as f64 {
            self.position = 0.;
        }
        self.follow = false;
        self.manual = !playing;
        self.last = None;
    }

    pub fn tick(&mut self, now: Instant, presenting: bool, words: usize, speed: u16) {
        if !self.playing(presenting, words) {
            self.pause();
            return;
        }
        if let Some(last) = self.last.replace(now) {
            // Do not skip paragraphs after sleep or a blocking window move.
            let elapsed = now.saturating_duration_since(last).as_secs_f64().min(1.);
            self.position += elapsed * f64::from(speed) / 60.;
            if self.position >= words as f64 {
                self.position = words as f64;
                self.pause();
            }
        }
    }
}

impl Prompter {
    pub(super) fn page(&mut self, ui: &mut Ui, page: Rect, presenting: bool) {
        let size = f32::from(self.size);
        let pitch = size * 1.48;
        let focus = page.top() + page.height() * 0.39;
        let width = (page.width() - 72.).min(size * 27.);
        let layout = &mut self.script.layout;
        layout.wrap(ui, &self.script.text, width, self.size);
        if layout.lines.is_empty() {
            return;
        }
        let response = ui
            .interact(page, ui.id().with("reader"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        if response.clicked() {
            self.play.toggle(presenting, self.script.words);
        }
        let hovered = response.hovered();
        if !hovered {
            self.wheel = 0.;
        }
        ui.input_mut(|i| {
            // Dispatch in order, including multiple detents or a direction
            // reversal in a single frame. Only the reader owns these keys.
            i.events.retain(|event| {
                let jump = match event {
                    Event::Key {
                        key,
                        pressed: true,
                        modifiers,
                        ..
                    } if modifiers.is_none() => {
                        let jump = match key {
                            Key::Home => isize::MIN,
                            Key::ArrowUp => -1,
                            Key::ArrowDown => 1,
                            Key::PageUp => -3,
                            Key::PageDown => 3,
                            _ => return true,
                        };
                        self.wheel = 0.;
                        jump
                    }
                    Event::MouseWheel {
                        unit,
                        delta,
                        modifiers,
                    } if hovered && modifiers.is_none() => {
                        let lines = match unit {
                            MouseWheelUnit::Line => -delta.y,
                            MouseWheelUnit::Page => -delta.y * 3.,
                            MouseWheelUnit::Point => -delta.y / 24.,
                        };
                        if !lines.is_finite() {
                            return false;
                        }
                        if self.wheel * lines < 0. {
                            self.wheel = 0.;
                        }
                        self.wheel += lines;
                        let jump = self.wheel as isize;
                        self.wheel = self.wheel.fract();
                        jump
                    }
                    _ => return true,
                };
                if jump != 0 {
                    self.play.position = layout.step(self.play.position, jump);
                }
                false
            });
        });

        let painter = ui.painter().with_clip_rect(page.intersect(ui.clip_rect()));
        painter.rect_filled(page, 0, DARK.bg);
        let guide = Rect::from_center_size(pos2(page.center().x, focus), vec2(page.width(), pitch));
        painter.rect_filled(guide, 0, Color32::from_rgb(20, 33, 43));
        for (x, dir) in [(page.left() + 13., 1.), (page.right() - 13., -1.)] {
            painter.add(Shape::convex_polygon(
                vec![
                    pos2(x, focus - 7.),
                    pos2(x + 9. * dir, focus),
                    pos2(x, focus + 7.),
                ],
                DARK.mint,
                Stroke::NONE,
            ));
        }
        let offset = layout.offset(self.play.position);
        let lines = &layout.lines;
        let first = lines.partition_point(|l| focus + (l.y - offset + 0.5) * pitch < page.top());
        let text = &self.script.text;
        let font = heading(size);
        for line in &lines[first..] {
            let y = focus + (line.y - offset) * pitch;
            if y - pitch / 2. > page.bottom() {
                break;
            }
            let distance = (line.y - offset).abs();
            let dim = if y < focus { DARK.muted } else { DARK.soft };
            let color = DARK.ink.lerp_to_gamma(dim, (distance * 0.94).min(1.));
            let mut g =
                painter.layout_no_wrap(text[line.bytes.clone()].into(), font.clone(), DARK.ink);
            if self.mirror {
                mirror(&mut g);
            }
            let pos = pos2(page.center().x, y) - g.size() * 0.5;
            painter.galley_with_override_text_color(pos, g, color);
        }
        let edge = (pitch * 0.5).min(page.height() * 0.14);
        let mut fade = Mesh::default();
        for (outer, inner) in [
            (page.top(), page.top() + edge),
            (page.bottom(), page.bottom() - edge),
        ] {
            let base = fade.vertices.len() as u32;
            for x in [page.left(), page.right()] {
                fade.colored_vertex(pos2(x, outer), DARK.bg);
                fade.colored_vertex(pos2(x, inner), Color32::TRANSPARENT);
            }
            fade.add_triangle(base, base + 1, base + 2);
            fade.add_triangle(base + 1, base + 3, base + 2);
        }
        painter.add(fade);
    }
}

// Reflect only the visible glyphs. Controls stay usable on the local monitor,
// and egui's shared glyph cache and the saved text are never modified.
fn mirror(galley: &mut Arc<Galley>) {
    let width = galley.size().x;
    for placed in &mut Arc::make_mut(galley).rows {
        let row = Arc::make_mut(&mut placed.row);
        let mesh = &mut row.visuals.mesh;
        for vertex in &mut mesh.vertices {
            vertex.pos.x = width - vertex.pos.x;
        }
        for triangle in mesh.indices.as_chunks_mut::<3>().0 {
            triangle.swap(0, 2);
        }
        row.visuals.mesh_bounds = mesh.calc_bounds();
    }
}

#[cfg(test)]
#[test]
fn reflecting_a_line_keeps_the_cached_original_for_unmirrored_reading() {
    let ctx = Context::default();
    crate::style::setup(&ctx);
    let _ = ctx.run(RawInput::default(), |ctx| {
        CentralPanel::default().show(ctx, |ui| {
            let line = || {
                ui.painter()
                    .layout_no_wrap("Read this".into(), heading(34.), DARK.ink)
            };
            let original = line();
            let before = original.rows[0].visuals.mesh.clone();
            let mut reflected = original.clone();
            mirror(&mut reflected);
            let after = &reflected.rows[0].visuals.mesh;
            assert!(!after.vertices.is_empty());
            for (a, b) in before.vertices.iter().zip(&after.vertices) {
                assert_eq!(b.pos.x, original.size().x - a.pos.x);
                assert_eq!(b.pos.y, a.pos.y);
                assert_eq!(b.uv, a.uv);
            }
            assert_eq!(original.rows[0].visuals.mesh, before);
            assert_eq!(line().rows[0].visuals.mesh, before);
        });
    });
}
