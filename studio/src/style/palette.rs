//! These colors apply only to controls. The compositors, recorded media
//! and graphic overlays keep their own independent palettes.
use eframe::egui::{Color32, Context, Ui};
pub struct Palette {
    pub bg: Color32,
    pub panel: Color32,
    pub field: Color32,
    pub hover: Color32,
    pub edge: Color32,
    pub ink: Color32,
    pub soft: Color32,
    pub muted: Color32,
    pub mint: Color32,
    pub select: Color32,
    pub red: Color32,
    pub gold: Color32,
    pub purple: Color32,
    pub video: Color32,
    pub captions: Color32,
}
pub const DARK: Palette = Palette {
    bg: Color32::from_rgb(12, 16, 25),
    panel: Color32::from_rgb(21, 27, 39),
    field: Color32::from_rgb(29, 37, 52),
    hover: Color32::from_rgb(39, 49, 67),
    edge: Color32::from_rgb(44, 54, 72),
    ink: Color32::from_rgb(239, 244, 251),
    soft: Color32::from_rgb(165, 178, 199),
    muted: Color32::from_rgb(130, 145, 168),
    mint: Color32::from_rgb(86, 242, 194),
    select: Color32::from_rgb(23, 56, 55),
    red: Color32::from_rgb(255, 99, 104),
    gold: Color32::from_rgb(255, 200, 102),
    purple: Color32::from_rgb(185, 144, 255),
    video: Color32::from_rgb(102, 169, 252),
    captions: Color32::from_rgb(255, 156, 205),
};

pub const LIGHT: Palette = Palette {
    bg: Color32::from_rgb(244, 247, 251),
    panel: Color32::from_rgb(255, 255, 255),
    field: Color32::from_rgb(235, 240, 246),
    hover: Color32::from_rgb(222, 231, 242),
    edge: Color32::from_rgb(202, 212, 224),
    ink: Color32::from_rgb(23, 35, 52),
    soft: Color32::from_rgb(64, 80, 101),
    muted: Color32::from_rgb(91, 108, 132),
    mint: Color32::from_rgb(0, 107, 84),
    select: Color32::from_rgb(207, 242, 232),
    red: Color32::from_rgb(191, 41, 55),
    gold: Color32::from_rgb(143, 83, 0),
    purple: Color32::from_rgb(108, 62, 178),
    video: Color32::from_rgb(39, 98, 177),
    captions: Color32::from_rgb(166, 49, 113),
};

pub fn colors(ui: &Ui) -> &'static Palette {
    if ui.visuals().dark_mode {
        &DARK
    } else {
        &LIGHT
    }
}

pub fn canvas(ctx: &Context) -> &'static Palette {
    if ctx.style().visuals.dark_mode {
        &DARK
    } else {
        &LIGHT
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn luminance(c: Color32) -> f32 {
        let [r, g, b] = [c.r(), c.g(), c.b()].map(|s| {
            let v = s as f32 / 255.;
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        });
        r * 0.2126 + g * 0.7152 + b * 0.0722
    }
    #[test]
    fn controls_are_readable_in_both_themes() {
        for scheme in [&DARK, &LIGHT] {
            for bg in [scheme.bg, scheme.panel, scheme.field] {
                for fg in [
                    scheme.ink,
                    scheme.soft,
                    scheme.mint,
                    scheme.red,
                    scheme.gold,
                    scheme.purple,
                    scheme.video,
                    scheme.captions,
                    scheme.muted,
                ] {
                    let a = luminance(bg);
                    let b = luminance(fg);
                    assert!(
                        (a.max(b) + 0.05) / (a.min(b) + 0.05) >= 4.5,
                        "{fg:?} on {bg:?}"
                    );
                }
            }
        }
    }
}
