//! Measure each grapheme once. Resizing and changing type size then only
//! recompute line breaks. Only visible lines need glyph meshes.
use crate::style::heading;
use eframe::egui::Ui;
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

#[derive(Default)]
pub(super) struct Layout {
    clusters: Vec<Cluster>,
    words: Vec<usize>,
    width_em: f32,
    fonts: Vec<String>,
    pub lines: Vec<Line>,
}

struct Cluster {
    byte: usize,
    advance: f32,
    kind: Break,
}

#[derive(Clone, Copy, PartialEq)]
enum Break {
    Hard,
    Space,
    Soft,
    None,
}

pub(super) struct Line {
    pub bytes: Range<usize>,
    pub word: f64,
    pub y: f32,
}

impl Layout {
    /// Invalidate the previous measurements and index the source before it
    /// wraps. Returns the number of spoken intervals for timing and seeking.
    pub fn reset(&mut self, text: &str) -> usize {
        self.lines.clear();
        self.clusters.clear();
        self.words.clear();
        self.width_em = 0.;
        let content = text.trim();
        if content.is_empty() {
            return 0;
        }
        // Leading punctuation belongs to the first word. A symbol-only
        // script still has one interval. The final offset is a sentinel.
        let start = text.len() - text.trim_start().len();
        self.words.push(start);
        self.words.extend(
            content
                .unicode_word_indices()
                .skip(1)
                .map(|(byte, _)| start + byte),
        );
        self.words.push(start + content.len());
        self.words.len() - 1
    }

    fn measure(&mut self, ui: &Ui, text: &str, start: usize) {
        // Store distances in em units, independent of the monitor scale.
        ui.fonts_mut(|fonts| {
            let family = heading(1.).family;
            self.fonts
                .clone_from(&fonts.definitions().families[&family]);
            let mut font = fonts.fonts.font(&family);
            self.clusters.reserve(text.len().min(super::script::LIMIT));
            for (byte, g) in text.grapheme_indices(true) {
                let kind = match g {
                    "\n" | "\r\n" | "\r" | "\u{2028}" | "\u{2029}" => Break::Hard,
                    "\u{a0}" | "\u{202f}" => Break::None,
                    _ if g.starts_with(char::is_whitespace) => Break::Space,
                    "-" | "‐" | "—" | "\u{200b}" => Break::Soft,
                    _ => Break::None,
                };
                let advance = if kind == Break::Hard {
                    0.
                } else {
                    g.chars().map(|ch| font.glyph_width(ch, 1.)).sum()
                };
                self.clusters.push(Cluster {
                    byte: start + byte,
                    advance,
                    kind,
                });
            }
        });
    }

    fn position(&self, byte: usize) -> f64 {
        let word = self.words.partition_point(|&offset| offset <= byte) - 1;
        let start = self.words[word];
        word as f64 + (byte - start) as f64 / (self.words[word + 1] - start) as f64
    }

    pub fn wrap(&mut self, ui: &Ui, script: &str, width: f32, size: u16) {
        let width_em = width / f32::from(size);
        if self.words.is_empty() {
            return;
        }
        // A language change can reorder Windows fallback fonts, even at
        // the same width and text size. DPI alone doesn't change em units.
        let same_fonts =
            ui.fonts(|fonts| fonts.definitions().families[&heading(1.).family] == self.fonts);
        if self.width_em == width_em && same_fonts {
            return;
        }
        let start = self.words[0];
        let end_byte = self.words[self.words.len() - 1];
        if self.clusters.is_empty() || !same_fonts {
            self.clusters.clear();
            self.measure(ui, &script[start..end_byte], start);
        }
        self.width_em = width_em;
        self.lines.clear();
        let mut i = 0;
        let mut y = 0.;
        let mut gap = 0.;
        while i < self.clusters.len() {
            // Fold blank lines into a short paragraph gap. Never scroll an
            // entire screen of empty space, even on a whitespace-heavy paste.
            if self.clusters[i].kind == Break::Hard {
                gap = if gap > 0. { 0.55 } else { 0.16 };
                i += 1;
                continue;
            }
            if self.clusters[i].kind == Break::Space {
                i += 1;
                continue;
            }
            let first = i;
            let mut last_break = None;
            let mut used = 0.;
            while let Some(cluster) = self.clusters.get(i) {
                if cluster.kind == Break::Hard {
                    break;
                }
                used += cluster.advance;
                if i > first && used > width_em && cluster.kind != Break::Space {
                    // A long, unbroken word can span lines, but a combining
                    // mark or an emoji sequence must stay with its base.
                    if let Some(index) = last_break {
                        i = index;
                    }
                    break;
                }
                i += 1;
                if matches!(cluster.kind, Break::Space | Break::Soft) {
                    last_break = Some(i);
                }
            }
            let start = self.clusters[first].byte;
            let end = self.clusters.get(i).map_or(end_byte, |c| c.byte);
            let len = script[start..end].trim_end().len();
            if len > 0 {
                y += gap;
                self.lines.push(Line {
                    bytes: start..start + len,
                    word: self.position(start),
                    y,
                });
                y += 1.;
                gap = 0.;
            }
        }
    }

    fn current(&self, position: f64) -> usize {
        self.lines
            .partition_point(|line| line.word <= position)
            .saturating_sub(1)
    }

    pub fn step(&self, position: f64, delta: isize) -> f64 {
        let current = self.current(position);
        if delta == 0 || (delta > 0 && current == self.lines.len() - 1) {
            // Already reading the final line. Don't jump back to its start.
            return position;
        }
        let i = current.saturating_add_signed(delta);
        self.lines[i.min(self.lines.len() - 1)].word
    }

    pub fn offset(&self, position: f64) -> f32 {
        let i = self.current(position);
        let line = &self.lines[i];
        let Some(next) = self.lines.get(i + 1) else {
            return line.y;
        };
        let fraction = (position - line.word) / (next.word - line.word);
        line.y + (next.y - line.y) * fraction as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{CentralPanel, Context, RawInput};
    use std::collections::HashSet;

    #[test]
    fn remeasure_after_switching_the_heading_fonts_at_the_same_width() {
        use eframe::egui::FontFamily;
        let ctx = Context::default();
        crate::style::setup(&ctx);
        let text = "i".repeat(240);
        let mut layout = Layout::default();
        layout.reset(&text);
        let paint = |layout: &mut Layout| {
            let _ = ctx.run(RawInput::default(), |ctx| {
                CentralPanel::default().show(ctx, |ui| layout.wrap(ui, &text, 448., 34));
            });
        };
        paint(&mut layout);
        let first = layout.lines.len();
        let mut fonts = ctx.fonts(|f| f.definitions().clone());
        let mono = fonts.families[&FontFamily::Monospace].clone();
        fonts.families.insert(heading(1.).family, mono);
        ctx.set_fonts(fonts);
        paint(&mut layout);
        assert_ne!(layout.lines.len(), first);
    }

    #[test]
    fn wrapped_text_clears_the_side_markers_at_different_monitor_scales() {
        let ctx = Context::default();
        crate::style::setup(&ctx);
        for scale in [1., 1.25, 1.5, 2.] {
            ctx.set_pixels_per_point(scale);
            let _ = ctx.run(RawInput::default(), |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    assert!((ui.pixels_per_point() - scale).abs() < 0.01);
                    for token in [
                        "iii", "W", "AV", "one two ", "12:30 ", "äëîó", "示例", "한글", "A\tB ",
                        "…",
                    ] {
                        let script = token.repeat(120);
                        let mut layout = Layout::default();
                        layout.reset(&script);
                        for (width, size) in [(448., 18), (608., 34), (448., 72)] {
                            layout.wrap(ui, &script, width, size);
                            for line in &layout.lines {
                                let text = &script[line.bytes.clone()];
                                let galley = ui.painter().layout_no_wrap(
                                    text.into(),
                                    heading(f32::from(size)),
                                    eframe::egui::Color32::WHITE,
                                );
                                // There is 14pt of space on either side between
                                // the wrap margin and the reading guide.
                                assert!(
                                    galley.size().x < width + 28.,
                                    "scale {scale}, {size}pt, width {width}, got {} for {text:?}",
                                    galley.size().x
                                );
                            }
                        }
                    }
                });
            });
        }
    }

    #[test]
    fn reflow_keeps_unicode_clusters_and_word_timings_at_every_size() {
        let ctx = Context::default();
        crate::style::setup(&ctx);
        let _ = ctx.run(RawInput::default(), |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                for script in [
                    format!(
                        "  Start here.\n{}\nAnchor stays.\n\nFinish.  ",
                        "W".repeat(283)
                    ),
                    "  Cafe\u{301}  déjà-vu  你好世界 🧑‍🚀\n\n👋🏽  🙂\tΚαλημέρα.   ".repeat(12),
                    "\n\n\t\u{a0}...\n🇩🇪🇪🇸👨‍👩‍👧‍👦🎉\n…\n".repeat(7),
                    "Open https://example.com/a/very-long-address/now, please.\n".repeat(12),
                ] {
                    let content = script.split_whitespace().collect::<String>();
                    let boundaries = script
                        .grapheme_indices(true)
                        .map(|(i, _)| i)
                        .chain([script.len()])
                        .collect::<HashSet<_>>();
                    let mut layout = Layout::default();
                    let words = layout.reset(&script);
                    assert_eq!(words, script.unicode_words().count().max(1));
                    for (width, size) in [(448., 72), (608., 34), (800., 18), (449., 71)] {
                        layout.wrap(ui, &script, width, size);
                        let lines = &layout.lines;
                        assert_eq!(lines[0].word, 0.);
                        assert!(
                            lines
                                .windows(2)
                                .all(|ab| ab[0].word < ab[1].word && ab[0].y < ab[1].y)
                        );
                        assert!(lines.last().unwrap().word < words as f64);
                        let mut painted = String::new();
                        for line in lines {
                            assert!(boundaries.contains(&line.bytes.start));
                            assert!(boundaries.contains(&line.bytes.end));
                            let part = &script[line.bytes.clone()];
                            if part.starts_with("Anchor") {
                                assert_eq!(line.word, 3., "a wrapped word must keep its own time");
                            }
                            painted.extend(part.split_whitespace());
                        }
                        assert_eq!(painted, content);
                        assert!(layout.offset(0.).is_finite());
                        assert!(layout.offset(words as f64).is_finite());
                        assert_eq!(layout.step(words as f64, isize::MIN), 0.);
                        assert_eq!(layout.step(0., isize::MAX), lines.last().unwrap().word);
                    }
                    assert_eq!(layout.reset(" \t\n"), 0);
                    layout.wrap(ui, " \t\n", 448., 72);
                    assert!(layout.lines.is_empty());
                }
            });
        });
    }
}
