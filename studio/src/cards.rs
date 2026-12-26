//! Scene settings and the offline opening, break and sign-off animations.
use crate::{
    capture::Pixels,
    scene::{Scene, windows_font},
};
use ab_glyph::{Font, FontArc, ScaleFont, point};
use serde::{Deserialize, Serialize};
use std::{path::PathBuf, sync::Arc, time::Instant};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Theme {
    #[default]
    Mint,
    Violet,
    Sunset,
}
impl Theme {
    pub const ALL: [Self; 3] = [Self::Mint, Self::Violet, Self::Sunset];
    pub fn rgb(self) -> [u8; 3] {
        match self {
            Self::Mint => [86, 242, 194],
            Self::Violet => [183, 153, 255],
            Self::Sunset => [255, 157, 119],
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Card {
    pub title: String,
    pub subtitle: String,
    pub theme: Theme,
    pub file: Option<PathBuf>,
    pub volume: u8,
    pub muted: bool,
}
impl Default for Card {
    fn default() -> Self {
        Self {
            title: String::new(),
            subtitle: String::new(),
            theme: Theme::Mint,
            file: None,
            volume: 100,
            muted: false,
        }
    }
}
impl Card {
    pub fn gain(&self) -> f32 {
        if self.muted {
            0.
        } else {
            f32::from(self.volume.min(100)) / 100.
        }
    }
    pub fn for_scene(scene: Scene) -> Self {
        Self {
            theme: match scene {
                Scene::Starting => Theme::Violet,
                Scene::Ending => Theme::Sunset,
                _ => Theme::Mint,
            },
            ..Self::default()
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Cards {
    pub starting: Card,
    pub away: Card,
    pub ending: Card,
    pub ending_seconds: u16,
    pub fade_to_ending: bool,
    pub stop_recording: bool,
}
impl Default for Cards {
    fn default() -> Self {
        Self {
            starting: Card::for_scene(Scene::Starting),
            away: Card::for_scene(Scene::Break),
            ending: Card::for_scene(Scene::Ending),
            ending_seconds: 10,
            fade_to_ending: true,
            stop_recording: false,
        }
    }
}
impl Cards {
    pub fn get(&self, scene: Scene) -> &Card {
        match scene {
            Scene::Starting => &self.starting,
            Scene::Ending => &self.ending,
            _ => &self.away,
        }
    }
    pub fn get_mut(&mut self, scene: Scene) -> &mut Card {
        match scene {
            Scene::Starting => &mut self.starting,
            Scene::Ending => &mut self.ending,
            _ => &mut self.away,
        }
    }

    pub fn duration(&self) -> u16 {
        self.ending_seconds.clamp(1, 120)
    }

    pub fn ending_video(&self) -> bool {
        self.ending
            .file
            .as_deref()
            .is_some_and(|p| !crate::clip::is_image(p))
    }
}

const W: usize = 1280;
const H: usize = 720;
const WHITE: [u8; 3] = [246, 249, 255];

fn ink(data: &mut [u8], x: i32, y: i32, rgb: [u8; 3], alpha: f32) {
    if !(0..W as i32).contains(&x) || !(0..H as i32).contains(&y) {
        return;
    }
    let start = (y as usize * W + x as usize) * 4;
    for (dst, col) in data[start..start + 3].iter_mut().zip(rgb.into_iter().rev()) {
        *dst = (*dst as f32 + (col as f32 - *dst as f32) * alpha) as u8;
    }
}

// Load a Windows fallback only when a caption needs a different alphabet.
// This runs once when the card changes, never in the animation frame loop.
fn caption_font(primary: &FontArc, text: &str) -> FontArc {
    let covers = |font: &FontArc| text.chars().all(|ch| font.glyph_id(ch).0 != 0);
    if covers(primary) {
        return primary.clone();
    }
    ["malgun.ttf", "msyh.ttc", "msjh.ttc", "seguisym.ttf"]
        .into_iter()
        .filter_map(|name| FontArc::try_from_vec(windows_font(name)?).ok())
        .find(covers)
        .unwrap_or_else(|| primary.clone())
}

fn lettering(
    data: &mut [u8],
    font: &FontArc,
    caption: &str,
    baseline: f32,
    size: f32,
    rgb: [u8; 3],
) {
    let font = caption_font(font, caption);
    let measure = |size| {
        let scaled = font.as_scaled(size);
        caption
            .chars()
            .map(|c| scaled.h_advance(scaled.glyph_id(c)))
            .sum::<f32>()
    };
    let size = size * (1080. / measure(size).max(1.)).min(1.);
    let scaled = font.as_scaled(size);
    let mut x = (W as f32 - measure(size)) / 2.;
    for ch in caption.chars() {
        let mut glyph = scaled.scaled_glyph(ch);
        glyph.position = point(x, baseline);
        x += scaled.h_advance(glyph.id);
        if let Some(outline) = scaled.outline_glyph(glyph) {
            let offset = outline.px_bounds().min;
            outline.draw(|i, j, a| {
                ink(
                    data,
                    i as i32 + offset.x as i32,
                    j as i32 + offset.y as i32,
                    rgb,
                    a,
                )
            });
        }
    }
}

fn dot(data: &mut [u8], x: f32, y: f32, r: f32, rgb: [u8; 3], opacity: f32) {
    for j in (y - r - 1.) as i32..=(y + r + 1.) as i32 {
        for i in (x - r - 1.) as i32..=(x + r + 1.) as i32 {
            let d = ((x - i as f32).powi(2) + (y - j as f32).powi(2)).sqrt();
            let coverage = (r + 0.5 - d).clamp(0., 1.);
            if coverage > 0. {
                ink(data, i, j, rgb, coverage * opacity);
            }
        }
    }
}

pub struct Animation {
    scene: Scene,
    card: Card,
    default_title: &'static str,
    background: Vec<u8>,
    start: Instant,
}
impl Animation {
    pub fn matches(&self, scene: Scene, card: &Card, default_title: &'static str) -> bool {
        self.scene == scene && self.card == *card && self.default_title == default_title
    }
    pub fn new(scene: Scene, card: &Card, default_title: &'static str) -> Self {
        let accent = card.theme.rgb();
        let mut background = Vec::with_capacity(W * H * 4);
        for y in 0..H {
            let v = y as f32 / H as f32;
            for x in 0..W {
                let u = x as f32 / W as f32;
                let radius = (((u - 0.5) * 16. / 9.).powi(2) + (v - 0.5).powi(2)).sqrt();
                let ring = (1. - ((radius * 13.).fract() - 0.5).abs() * 140.).max(0.)
                    * (radius - 0.38).clamp(0., 0.36);
                let halo = (1. - ((u - 0.32).powi(2) + v.powi(2)) * 2.).max(0.).powi(3);
                let dusk = (1. - ((u - 0.8).powi(2) + (v - 1.1).powi(2)) * 1.7)
                    .max(0.)
                    .powi(4);
                let t = 0.19 * halo + 0.46 * ring + 0.13 * (1. - radius * 1.5).max(0.).powi(2);
                background.extend_from_slice(&[
                    (34. + accent[2] as f32 * t + 74. * dusk) as u8,
                    (17. + accent[1] as f32 * t + 20. * dusk) as u8,
                    (8. + accent[0] as f32 * t + 32. * dusk) as u8,
                    255,
                ]);
            }
        }
        if let Some(font) = windows_font("seguisb.ttf")
            .or_else(|| windows_font("segoeui.ttf"))
            .and_then(|v| FontArc::try_from_vec(v).ok())
        {
            let title = card.title.trim();
            lettering(
                &mut background,
                &font,
                if title.is_empty() {
                    default_title
                } else {
                    title
                },
                401.,
                114.,
                WHITE,
            );
            lettering(
                &mut background,
                &font,
                card.subtitle.trim(),
                466.,
                41.,
                [197, 212, 233],
            );
        }
        Self {
            scene,
            card: card.clone(),
            default_title,
            background,
            start: Instant::now(),
        }
    }

    pub fn render(&self) -> Arc<Pixels> {
        self.at(self.start.elapsed().as_secs_f32())
    }

    pub fn at(&self, seconds: f32) -> Arc<Pixels> {
        let mut bgra = self.background.clone();
        let rgb = self.card.theme.rgb();
        let seconds = seconds % 6.;
        let phase = std::f32::consts::TAU * seconds / 6.;
        // The signal grows and fades in concentric waves, the pause symbol
        // stays still, and a small constellation moves around the outside.
        for i in 0..3 {
            let t = (seconds * 0.5 + i as f32 / 3.).fract();
            let radius = 29. + t * 51.;
            for a in 0..450 {
                let angle = std::f32::consts::TAU * a as f32 / 450.;
                dot(
                    &mut bgra,
                    640. + angle.cos() * radius,
                    244. + angle.sin() * radius,
                    1.,
                    rgb,
                    0.25 * (1. - t),
                );
            }
        }
        if self.scene == Scene::Starting {
            dot(
                &mut bgra,
                640.,
                244.,
                13. + 2. * (phase * 3.).sin(),
                rgb,
                1.,
            );
        } else if self.scene == Scene::Ending {
            // A small heart beats inside the rings.
            let size = 1.52 + 0.10 * (phase * 5.).sin();
            for i in 0..240 {
                let a = i as f32 * std::f32::consts::TAU / 240.;
                let x = 16. * a.sin().powi(3);
                let y = 13. * a.cos() - 5. * (2. * a).cos() - 2. * (3. * a).cos() - (4. * a).cos();
                dot(&mut bgra, 640. + x * size, 241. - y * size, 2., rgb, 1.);
            }
        } else {
            for x in [630., 650.] {
                for y in 229..=259 {
                    dot(&mut bgra, x, y as f32, 5.7, rgb, 1.);
                }
            }
        }
        let line_y = if self.card.subtitle.trim().is_empty() {
            484.
        } else {
            535.
        };
        for i in 0..5 {
            let k = i as f32 - 2.;
            let wave = (phase * 3. - k * 0.84).cos() * 0.5 + 0.5;
            dot(
                &mut bgra,
                640. + k * 22.,
                line_y - wave * 6.,
                3.3 + 1.8 * wave,
                rgb,
                0.3 + wave * 0.7,
            );
        }
        for n in 0..24 {
            let a = n as f32 * 2.39996;
            let radius = 370. + (n % 4) as f32 * 52.;
            let t = (phase + a).sin();
            dot(
                &mut bgra,
                640. + a.cos() * radius,
                360. + a.sin() * radius + t * 9.,
                2. + t,
                rgb,
                0.5 + 0.31 * t,
            );
        }
        Arc::new(Pixels {
            width: W as u32,
            height: H as u32,
            bgra,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_animations_move_and_loop_exactly_every_six_seconds() {
        for scene in [Scene::Starting, Scene::Break, Scene::Ending] {
            let mut card = Card::for_scene(scene);
            let animation = Animation::new(scene, &card, scene.title());
            let first = animation.at(0.);
            assert!(first.bgra != animation.at(0.5).bgra);
            assert!(first.bgra == animation.at(6.).bgra);
            card.title = "Welcome!".into();
            card.subtitle = "Grab a coffee".into();
            assert!(!animation.matches(scene, &card, scene.title()));
            assert!(first.bgra != Animation::new(scene, &card, scene.title()).at(0.).bgra);
        }
    }
}
