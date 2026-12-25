//! Shared text and caption layout. Fonts stay on this computer.
use super::{
    media,
    model::{Annotation, CaptionStyle, Cue},
    motion::Rect,
    paint,
};
use ab_glyph::{Font, FontArc, ScaleFont, point};
use std::{collections::HashMap, path::Path};
use tiny_skia::{Color, Pixmap};

#[derive(Default)]
pub struct Fonts {
    cache: HashMap<String, FontArc>,
    fallback: Vec<FontArc>,
}

fn system_font(name: &str) -> Option<FontArc> {
    crate::scene::windows_font(name).and_then(|data| FontArc::try_from_vec(data).ok())
}
fn font_key(family: &str, bold: bool, italic: bool) -> &'static str {
    let style = usize::from(bold) + usize::from(italic) * 2;
    let choices = match family
        .split(',')
        .next()
        .unwrap_or("")
        .trim_matches(['"', '\''])
        .to_ascii_lowercase()
        .as_str()
    {
        "arial" | "helvetica" => ["arial.ttf", "arialbd.ttf", "ariali.ttf", "arialbi.ttf"],
        "times new roman" => ["times.ttf", "timesbd.ttf", "timesi.ttf", "timesbi.ttf"],
        "georgia" => [
            "georgia.ttf",
            "georgiab.ttf",
            "georgiai.ttf",
            "georgiaz.ttf",
        ],
        "consolas" => [
            "consola.ttf",
            "consolab.ttf",
            "consolai.ttf",
            "consolaz.ttf",
        ],
        "verdana" => [
            "verdana.ttf",
            "verdanab.ttf",
            "verdanai.ttf",
            "verdanaz.ttf",
        ],
        "impact" => ["impact.ttf"; 4],
        _ => [
            "segoeui.ttf",
            "segoeuib.ttf",
            "segoeuii.ttf",
            "segoeuiz.ttf",
        ],
    };
    choices[style]
}

#[derive(Clone)]
struct Letter {
    c: char,
    font: FontArc,
    width: f32,
    color: Color,
}
#[derive(Default)]
struct Line {
    glyphs: Vec<Letter>,
    width: f32,
}
impl Line {
    fn push(&mut self, letter: Letter) {
        self.width += letter.width;
        self.glyphs.push(letter)
    }
    fn draw(&self, canvas: &mut Pixmap, mut x: f32, baseline: f32, size: f32) {
        let (w, h) = (canvas.width(), canvas.height());
        let pixels = canvas.data_mut();
        for letter in &self.glyphs {
            let scaled = letter.font.as_scaled(size);
            let mut glyph = scaled.scaled_glyph(letter.c);
            glyph.position = point(x, baseline);
            x += letter.width;
            if let Some(outline) = scaled.outline_glyph(glyph) {
                let origin = outline.px_bounds().min;
                let c = letter.color;
                let rgb = [c.red() * 255., c.green() * 255., c.blue() * 255.];
                outline.draw(|col, row, a| {
                    let (px, py) = (origin.x as i32 + col as i32, origin.y as i32 + row as i32);
                    if px < 0 || py < 0 || px >= w as i32 || py >= h as i32 {
                        return;
                    }
                    let offset = ((py as u32 * w + px as u32) * 4) as usize;
                    let alpha = a * c.alpha();
                    let pixel = &mut pixels[offset..offset + 4];
                    for i in 0..3 {
                        pixel[i] = (pixel[i] as f32 * (1. - alpha) + rgb[i] * alpha).round() as u8;
                    }
                    pixel[3] = (pixel[3] as f32 * (1. - alpha) + 255. * alpha).round() as u8;
                });
            }
        }
    }
}

impl Fonts {
    fn select(&mut self, family: &str, bold: bool, italic: bool) -> Option<FontArc> {
        let path = Path::new(family);
        let custom = media::extension_is(path, &["ttf", "otf", "ttc"])
            && media::local_path(family, Path::new("")).is_ok();
        let key = format!("{family}-{bold}-{italic}");
        if let Some(f) = self.cache.get(&key) {
            return Some(f.clone());
        }
        if self.cache.len() >= 16 {
            self.cache.clear()
        }
        let f = if custom {
            super::fonts::local_font(path).ok()
        } else {
            super::fonts::cached(family).or_else(|| system_font(font_key(family, bold, italic)))
        }
        .or_else(|| system_font("segoeui.ttf"))?;
        self.cache.insert(key, f.clone());
        Some(f)
    }

    fn wrap(
        &mut self,
        parts: &[(&str, Color)],
        font: &FontArc,
        size: f32,
        width: f32,
    ) -> Vec<Line> {
        let mut lines = vec![];
        let mut line = Line::default();
        let mut budget = 8192usize;
        for &(text, c) in parts {
            for word in text.split_inclusive(char::is_whitespace) {
                if budget == 0 {
                    break;
                }
                let mut glyphs = vec![];
                let mut total = 0.;
                for ch in word.chars().take(budget) {
                    budget -= 1;
                    if ch == '\r' || ch == '\n' {
                        continue;
                    }
                    let mut f = font;
                    if f.glyph_id(ch).0 == 0 {
                        if self.fallback.is_empty() {
                            self.fallback =
                                ["msyh.ttc", "malgun.ttf", "YuGothM.ttc", "seguisym.ttf"]
                                    .iter()
                                    .filter_map(|s| system_font(s))
                                    .collect()
                        }
                        f = self
                            .fallback
                            .iter()
                            .find(|f| f.glyph_id(ch).0 != 0)
                            .unwrap_or(font);
                    }
                    let scaled = f.as_scaled(size);
                    let advance = scaled.h_advance(scaled.glyph_id(ch));
                    glyphs.push(Letter {
                        c: ch,
                        font: f.clone(),
                        width: advance,
                        color: c,
                    });
                    total += advance;
                }
                if line.width > 0. && total + line.width > width {
                    lines.push(std::mem::take(&mut line));
                }
                for glyph in glyphs {
                    if line.width > 0. && line.width + glyph.width > width {
                        lines.push(std::mem::take(&mut line))
                    }
                    if !glyph.c.is_whitespace() || line.width > 0. {
                        line.push(glyph)
                    }
                }
                if word.ends_with('\n') {
                    lines.push(std::mem::take(&mut line));
                }
            }
        }
        if !line.glyphs.is_empty() {
            lines.push(line)
        }
        lines
    }

    pub fn annotation(&mut self, canvas: &mut Pixmap, note: &Annotation, rect: Rect) {
        let style = &note.style;
        let scale = canvas.width() as f32 / 1920.;
        let color = paint::color(&style.color);
        paint::panel(
            canvas,
            rect,
            style.border_radius * scale,
            paint::color(&style.background_color),
        );
        let Some(font) = self.select(
            &style.font_family,
            style.font_weight == "bold",
            style.font_style == "italic",
        ) else {
            return;
        };
        let size = (style.font_size * scale)
            .clamp(3., 800.)
            .min(rect.h.max(3.));
        let leading = size * 1.16;
        let lines = self.wrap(
            &[(note.value(), color)],
            &font,
            size,
            (rect.w - 8. * scale).max(1.),
        );
        let count = lines.len().min((rect.h / leading).floor().max(1.) as usize);
        let mut y = rect.center().1 - count as f32 * leading * 0.5 + size * 0.88;
        for line in lines.iter().take(count) {
            let x = match style.text_align.as_str() {
                "left" => rect.x + 4. * scale,
                "right" => rect.x + rect.w - line.width - 4. * scale,
                _ => rect.center().0 - line.width * 0.5,
            };
            line.draw(canvas, x, y, size);
            if style.text_decoration == "underline" {
                paint::panel(
                    canvas,
                    Rect::new(x, y + size * 0.1, line.width, (size / 18.).max(1.)),
                    0.,
                    color,
                )
            }
            y += leading;
        }
    }

    pub fn captions(&mut self, canvas: &mut Pixmap, cue: &Cue, style: &CaptionStyle, t: f64) {
        let (w, h) = (canvas.width() as f32, canvas.height() as f32);
        let scale = (w / 1920.).max(h / 1920.);
        let Some(font) = self.select(&style.font_family, true, false) else {
            return;
        };
        let opacity = if style.animation_style == "none" {
            1.
        } else {
            ((t - cue.span.start_ms).min(cue.span.end_ms - t) / 120.).clamp(0., 1.) as f32
        };
        let size = (style.font_size * scale).clamp(4., 500.)
            * if style.animation_style == "pop" {
                0.78 + 0.22 * opacity
            } else {
                1.
            };
        let active = paint::alpha(paint::color(&style.text_color), opacity);
        let inactive = paint::alpha(paint::color(&style.inactive_text_color), opacity);
        let mut parts = vec![];
        if cue.words.is_empty() {
            parts.push((cue.text.as_str(), active))
        } else {
            for (i, word) in cue.words.iter().take(1024).enumerate() {
                if i > 0 && word.leading_space {
                    parts.push((" ", inactive))
                }
                parts.push((
                    word.text.as_str(),
                    if t >= word.start_ms && t < word.end_ms {
                        active
                    } else {
                        inactive
                    },
                ));
            }
        }
        let width = w * style.max_width.clamp(5., 100.) / 100.;
        let lines = self.wrap(&parts, &font, size, width);
        if lines.is_empty() {
            return;
        }
        let rows = style.max_rows.clamp(1, 12);
        let progress = ((t - cue.span.start_ms) / cue.span.duration().max(1.)).clamp(0., 0.99999);
        let page = lines
            .iter()
            .position(|line| {
                line.glyphs
                    .iter()
                    .any(|g| g.color == active && active != inactive)
                    && !cue.words.is_empty()
            })
            .unwrap_or((progress * lines.len() as f64) as usize)
            / rows;
        let visible = &lines[page * rows..((page + 1) * rows).min(lines.len())];
        let leading = size * 1.15;
        let box_w = visible.iter().map(|l| l.width).fold(0., f32::max) + size * 1.05;
        let box_h = leading * visible.len() as f32 + size * 0.42;
        let rise = if style.animation_style == "rise" {
            (1. - opacity) * size * 0.5
        } else {
            0.
        };
        let y = (h * (1. - style.bottom_offset.clamp(0., 95.) / 100.) - box_h).max(0.) + rise;
        paint::panel(
            canvas,
            Rect::new((w - box_w) * 0.5, y, box_w, box_h),
            style.box_radius * scale,
            paint::alpha(Color::BLACK, opacity * style.background_opacity),
        );
        for (i, line) in visible.iter().enumerate() {
            line.draw(
                canvas,
                (w - line.width) * 0.5,
                y + size * 1.05 + leading * i as f32,
                size,
            );
        }
    }
}
