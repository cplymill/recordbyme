//! Common drawing and keyboard focus for the compact Studio surface.
use crate::scene::windows_font;
use eframe::egui::{self, *};
use egui_phosphor::regular as icon;

mod appearance;
mod labels;
mod palette;
pub use appearance::appearance;
pub use labels::tr;
#[cfg(test)]
pub(crate) use labels::{LANGUAGES, set_language};
pub use palette::{DARK, canvas, colors};
use palette::{LIGHT, Palette};

pub fn setup(ctx: &Context) {
    apply(ctx, Theme::Dark, &DARK);
    apply(ctx, Theme::Light, &LIGHT);
    appearance::init(ctx);
}
fn fonts(ctx: &Context, language: &str) {
    let mut fonts = FontDefinitions::default();
    if let Some(data) = windows_font("segoeui.ttf") {
        fonts
            .font_data
            .insert("Segoe".into(), FontData::from_owned(data).into());
        fonts
            .families
            .get_mut(&FontFamily::Proportional)
            .unwrap()
            .insert(0, "Segoe".into());
    }
    egui_phosphor::add_to_fonts(&mut fonts, egui_phosphor::Variant::Regular);
    // Windows ships these fonts as optional language features. Keep the
    // selected writing system first and share the files across font families.
    let order = if language == "zh-TW" {
        ["msjh.ttc", "msyh.ttc", "malgun.ttf"]
    } else if language == "ko" {
        ["malgun.ttf", "msyh.ttc", "msjh.ttc"]
    } else {
        ["msyh.ttc", "msjh.ttc", "malgun.ttf"]
    };
    if !cfg!(test) || matches!(language, "zh-TW" | "zh-CN" | "ko") {
        for name in order {
            if let Some(data) = windows_font(name) {
                fonts
                    .font_data
                    .insert(name.into(), FontData::from_owned(data).into());
                fonts
                    .families
                    .get_mut(&FontFamily::Proportional)
                    .unwrap()
                    .push(name.into());
            }
        }
    }
    let mut strong = fonts.families[&FontFamily::Proportional].clone();
    if let Some(data) = windows_font("seguisb.ttf") {
        fonts
            .font_data
            .insert("Semibold".into(), FontData::from_owned(data).into());
        strong.insert(0, "Semibold".into());
    }
    fonts
        .families
        .insert(FontFamily::Name("heading".into()), strong);
    ctx.set_fonts(fonts);
}

fn apply(ctx: &Context, mode: Theme, palette: &Palette) {
    let mut style = (*ctx.style_of(mode)).clone();
    style.visuals = match mode {
        Theme::Dark => Visuals::dark(),
        Theme::Light => Visuals::light(),
    };
    style.visuals.override_text_color = Some(palette.ink);
    style.visuals.selection.bg_fill = palette.select;
    style.visuals.selection.stroke = Stroke::new(1_f32, palette.mint);
    style.visuals.extreme_bg_color = palette.bg;
    style.visuals.hyperlink_color = palette.mint;
    style.visuals.handle_shape = egui::style::HandleShape::Circle;
    style.visuals.slider_trailing_fill = true;
    style.spacing.slider_rail_height = 5.;
    style.spacing.scroll.floating_allocated_width = 6.;
    style.spacing.scroll.dormant_handle_opacity = 0.55;
    style.spacing.icon_width = 17.;
    style.visuals.widgets.inactive.bg_stroke =
        Stroke::new(1_f32, palette.edge.lerp_to_gamma(palette.muted, 0.46));
    style.visuals.widgets.inactive.fg_stroke = Stroke::new(1.5_f32, palette.soft);
    style.visuals.widgets.inactive.corner_radius = CornerRadius::same(6);
    style.visuals.widgets.hovered.corner_radius = CornerRadius::same(6);
    style.visuals.widgets.hovered.bg_stroke = Stroke::new(1_f32, palette.muted);
    style.visuals.widgets.hovered.fg_stroke = Stroke::new(1.5_f32, palette.ink);
    style.visuals.widgets.active.corner_radius = CornerRadius::same(6);
    style.visuals.widgets.active.fg_stroke = Stroke::new(1.5_f32, palette.mint);
    style.visuals.widgets.active.weak_bg_fill = palette.select;
    style.visuals.widgets.hovered.bg_fill = palette.hover;
    style.visuals.widgets.hovered.weak_bg_fill = palette.hover;
    style.visuals.widgets.active.bg_fill = palette.select;
    style.visuals.widgets.active.bg_stroke = Stroke::new(1_f32, palette.mint);
    style.visuals.widgets.inactive.bg_fill = palette.field;
    style.visuals.widgets.inactive.weak_bg_fill = palette.field;
    style.visuals.window_fill = palette.panel;
    style.visuals.window_stroke = Stroke::new(1_f32, palette.edge);
    style.spacing.item_spacing = vec2(9., 9.);
    style.spacing.button_padding = vec2(12., 8.);
    style.spacing.interact_size = vec2(36., 24.);
    style
        .text_styles
        .insert(TextStyle::Body, FontId::proportional(15.));
    style.text_styles.insert(TextStyle::Button, heading(15.));
    style.animation_time = 0.12;
    ctx.set_style_of(mode, style);
}

pub fn heading(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("heading".into()))
}

pub fn mic_cleanup(ui: &mut Ui, options: &mut crate::audio::Cleanup) -> bool {
    let old = *options;
    ui.horizontal_wrapped(|ui| {
        ui.checkbox(
            &mut options.noise_suppression,
            tr("Reduce background noise"),
        );
        ui.checkbox(&mut options.echo_cancellation, tr("Reduce speaker echo"));
        ui.checkbox(&mut options.auto_gain_control, tr("Even out voice volume"));
        if ui.small_button(tr("Turn all off")).clicked() {
            *options = crate::audio::Cleanup::OFF;
        }
    });
    *options != old
}
pub fn area(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(pos2(x, y), vec2(w, h))
}
pub fn paint(ui: &Ui, r: Rect, radius: u8, fill: Color32, edge: Color32) {
    ui.painter().rect(
        r,
        radius,
        fill,
        Stroke::new(1_f32, edge),
        StrokeKind::Inside,
    );
}
pub fn line(ui: &Ui, a: Pos2, b: Pos2) {
    ui.painter()
        .line_segment([a, b], Stroke::new(1_f32, colors(ui).edge));
}
pub fn text(ui: &Ui, at: Pos2, align: Align2, s: &str, sz: f32, color: Color32) {
    ui.painter()
        .text(at, align, s, FontId::proportional(sz), color);
}
pub fn title(ui: &Ui, at: Pos2, align: Align2, s: &str, sz: f32, color: Color32) {
    ui.painter().text(at, align, s, heading(sz), color);
}

/// Fixed toolbars have little space. Shrink a translated heading only
/// where necessary, then ellipsize instead of drawing across its neighbor.
pub(crate) fn fitted(
    ui: &Ui,
    name: &str,
    width: f32,
    size: f32,
    color: Color32,
) -> std::sync::Arc<Galley> {
    let galley = ui
        .painter()
        .layout_no_wrap(name.into(), heading(size), color);
    if name.is_empty() || galley.size().x <= width {
        return galley;
    }
    let width = width.max(1.);
    // Leave room for rounding when glyphs are fitted to the display pixel grid.
    let size = (size * (width - 3.) / galley.size().x).clamp(11., size.max(11.));
    let mut job = egui::text::LayoutJob::simple_singleline(name.into(), heading(size), color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width);
    ui.painter().layout_job(job)
}
pub fn centered_title(ui: &Ui, rect: Rect, name: &str, size: f32, color: Color32) {
    title_in(ui, rect, Align2::CENTER_CENTER, name, size, color);
}
pub fn title_in(ui: &Ui, rect: Rect, align: Align2, name: &str, size: f32, color: Color32) {
    let g = fitted(ui, name, rect.width(), size, color);
    let pos = align.align_size_within_rect(g.size(), rect).min;
    ui.painter()
        .with_clip_rect(rect.intersect(ui.clip_rect()))
        .galley(pos, g, color);
}
pub fn clipped(ui: &Ui, r: Rect, s: &str, size: f32, color: Color32) {
    let mut job =
        egui::text::LayoutJob::simple_singleline(s.to_string(), FontId::proportional(size), color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(r.width());
    let galley = ui.painter().layout_job(job);
    ui.painter()
        .with_clip_rect(r.intersect(ui.clip_rect()))
        .galley(
            pos2(r.left(), r.center().y - galley.size().y / 2.),
            galley,
            color,
        );
}

pub fn hit(ui: &mut Ui, r: Rect, id: impl std::hash::Hash, enabled: bool) -> Response {
    let response = ui.interact(
        r,
        ui.make_persistent_id(id),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    if response.has_focus() {
        ui.painter().rect_stroke(
            r.expand(2.),
            9,
            Stroke::new(1_f32, colors(ui).mint),
            StrokeKind::Outside,
        );
    }
    if enabled {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response.on_hover_cursor(CursorIcon::NotAllowed)
    }
}

pub fn button(
    ui: &mut Ui,
    r: Rect,
    label: &str,
    glyph: &str,
    color: Color32,
    enabled: bool,
) -> Response {
    let res = hit(ui, r, label, enabled);
    let solid = color == colors(ui).mint || color == colors(ui).red;
    let mut bg = if solid { color } else { colors(ui).field };
    if enabled && res.hovered() {
        bg = if solid {
            color.lerp_to_gamma(Color32::WHITE, 0.15)
        } else {
            colors(ui).hover
        };
    }
    if !enabled {
        bg = colors(ui).field;
    }
    let fg = if !enabled {
        colors(ui).muted
    } else if solid {
        colors(ui).bg
    } else {
        colors(ui).ink
    };
    paint(
        ui,
        r,
        9,
        bg,
        if solid && enabled {
            bg
        } else {
            colors(ui).edge
        },
    );
    let icon_space = if glyph.is_empty() { 0. } else { 25. };
    let galley = fitted(ui, label, r.width() - icon_space - 12., 15., fg);
    let res = if galley.elided {
        res.on_hover_text(label)
    } else {
        res
    };
    let x = r.center().x - (galley.size().x + icon_space) / 2.;
    if icon_space > 0. {
        let at = pos2(x + 9., r.center().y);
        if glyph == icon::RECORD {
            ui.painter().circle_filled(
                at,
                6.,
                if enabled {
                    colors(ui).red
                } else {
                    colors(ui).muted
                },
            );
        } else {
            text(ui, at, Align2::CENTER_CENTER, glyph, 20., fg);
        }
    }
    ui.painter().galley(
        pos2(x + icon_space, r.center().y - galley.size().y / 2.),
        galley,
        fg,
    );
    res
}

/// Equal-width actions for the short choices which belong together.
/// The keyboard/focus identity is independent of the displayed translation.
pub fn segments(
    ui: &mut Ui,
    rect: Rect,
    id: &str,
    labels: &[&str],
    selected: Option<usize>,
) -> Option<usize> {
    let c = colors(ui);
    let gap = 5.;
    let pitch = (rect.width() + gap) / labels.len().max(1) as f32;
    let mut clicked = None;
    for (i, &label) in labels.iter().enumerate() {
        let r = area(
            rect.left() + pitch * i as f32,
            rect.top(),
            pitch - gap,
            rect.height(),
        );
        let active = selected == Some(i);
        let res = hit(ui, r, (id, i), ui.is_enabled());
        paint(
            ui,
            r,
            7,
            if active {
                c.select
            } else if res.hovered() {
                c.hover
            } else {
                c.field
            },
            if active {
                c.mint
            } else if res.hovered() {
                c.muted
            } else {
                c.edge
            },
        );
        centered_title(
            ui,
            r.shrink2(vec2(4., 0.)),
            label,
            14.,
            if active { c.mint } else { c.ink },
        );
        if res.on_hover_text(label).clicked() {
            clicked = Some(i);
        }
    }
    clicked
}

pub fn search_box(ui: &mut Ui, rect: Rect, id: &str, value: &mut String, hint: &str) {
    let c = colors(ui);
    let field_id = ui.make_persistent_id(id);
    let focused = ui.memory(|m| m.has_focus(field_id));
    paint(ui, rect, 8, c.field, if focused { c.mint } else { c.edge });
    text(
        ui,
        rect.left_center() + vec2(18., 0.),
        Align2::CENTER_CENTER,
        icon::MAGNIFYING_GLASS,
        17.,
        c.soft,
    );
    let input = area(
        rect.left() + 32.,
        rect.top() + 1.,
        rect.width() - 67.,
        rect.height() - 2.,
    );
    ui.put(
        input,
        TextEdit::singleline(value)
            .id(field_id)
            .hint_text(hint)
            .char_limit(180)
            .frame(false)
            .desired_width(input.width())
            .margin(Margin::symmetric(0, 6)),
    );
    if !value.is_empty() {
        let clear = area(rect.right() - 32., rect.center().y - 14., 28., 28.);
        let res = hit(ui, clear, (id, "clear"), true);
        text(
            ui,
            clear.center(),
            Align2::CENTER_CENTER,
            icon::X,
            16.,
            if res.hovered() { c.ink } else { c.muted },
        );
        if res.on_hover_text(tr("Clear")).clicked() {
            value.clear();
            ui.memory_mut(|m| m.request_focus(field_id));
        }
    }
}

pub fn icon_btn(ui: &mut Ui, r: Rect, tip: &str, glyph: &str, color: Color32) -> bool {
    icon_action(ui, r, tip, glyph, color, true)
}

pub fn icon_action(
    ui: &mut Ui,
    r: Rect,
    tip: &str,
    glyph: &str,
    color: Color32,
    enabled: bool,
) -> bool {
    let res = hit(ui, r, tip, enabled);
    let color = if enabled { color } else { colors(ui).muted };
    if res.hovered() && enabled {
        ui.painter().rect_filled(r, 7, colors(ui).hover);
    }
    text(ui, r.center(), Align2::CENTER_CENTER, glyph, 20., color);
    res.on_hover_text(tip).clicked()
}

pub fn field(ui: &mut Ui, r: Rect, id: &str, glyph: &str, value: &str, selected: bool) -> bool {
    let res = hit(ui, r, id, true);
    paint(
        ui,
        r,
        8,
        if res.hovered() {
            colors(ui).hover
        } else {
            colors(ui).field
        },
        if res.hovered() {
            colors(ui).muted
        } else {
            colors(ui).edge
        },
    );
    text(
        ui,
        r.left_center() + vec2(21., 0.),
        Align2::CENTER_CENTER,
        glyph,
        20.,
        if selected {
            colors(ui).mint
        } else {
            colors(ui).soft
        },
    );
    clipped(
        ui,
        r.shrink2(vec2(36., 0.)),
        value,
        14.5,
        if selected {
            colors(ui).ink
        } else {
            colors(ui).soft
        },
    );
    text(
        ui,
        r.right_center() - vec2(17., 0.),
        Align2::CENTER_CENTER,
        icon::CARET_DOWN,
        14.,
        colors(ui).soft,
    );
    res.on_hover_text(value).clicked()
}

pub fn toggle(ui: &mut Ui, r: Rect, id: &str, on: bool, enabled: bool) -> bool {
    let res = hit(ui, r.expand2(vec2(4., 7.)), id, enabled);
    ui.painter().rect_filled(
        r,
        r.height() / 2.,
        if on {
            colors(ui).mint
        } else if res.hovered() && enabled {
            colors(ui).muted
        } else {
            colors(ui).edge
        },
    );
    let radius = r.height() / 2.;
    let x = if on {
        r.right() - radius
    } else {
        r.left() + radius
    };
    ui.painter().circle_filled(
        pos2(x, r.center().y),
        radius - 3.,
        if on { colors(ui).bg } else { colors(ui).ink },
    );
    res.clicked()
}

pub fn time_label(seconds: u64) -> String {
    format!(
        "{:02}:{:02}:{:02}",
        seconds / 3600,
        seconds / 60 % 60,
        seconds % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn translated_headings_respect_their_neighbors() {
        let ctx = Context::default();
        setup(&ctx);
        let _ = ctx.run(RawInput::default(), |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                let long = fitted(ui, &"x".repeat(300), 40., 15., DARK.ink);
                assert!(long.elided && long.size().x <= 41.);
                for language in 0..labels::LANGUAGES.len() {
                    labels::set_language(language);
                    for (label, width) in [
                        ("Quick Record", 111.),
                        ("Editor", 70.),
                        ("Record", 83.),
                        ("Go live", 93.),
                    ] {
                        let g = fitted(ui, tr(label), width, 15., DARK.ink);
                        assert!(!g.elided, "{} omitted at language {language}", tr(label));
                    }
                    for (name, width) in [
                        ("Starting soon", 94.),
                        ("Record", 76.),
                        ("Screen or window", 138.),
                        ("Expand tracks", 99.),
                    ] {
                        let label = tr(name);
                        let g = fitted(ui, label, width, 15., DARK.ink);
                        assert!(
                            g.size().x <= width + 1.,
                            "{label} was too wide {}",
                            g.size().x
                        );
                    }
                }
                labels::set_language(0);
            });
        });
    }
}
