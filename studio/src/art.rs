//! Original Studio characters. Paths use a 512 x 512 local coordinate system.
//! The head rotates about the neck, while eyes and muzzle respond to turns.
use crate::{
    live_face::{Features, Layout},
    tracking::Pose,
};
use std::sync::Arc;
use tiny_skia::{
    Color, FillRule, FilterQuality, GradientStop, LineCap, LinearGradient, Paint, Path,
    PathBuilder, Pixmap, PixmapPaint, Point, Rect, Shader, SpreadMode, Stroke, Transform,
};

pub const SIZE: u32 = 512;
/// Angular speed of the idle breathing motion in radians per second.
pub(crate) const BREATH_RATE: f32 = 2.4;

mod brush;
mod fantasy;
mod forest;
mod objects;
mod ocean;
mod people;
mod portrait;

#[derive(Clone)]
pub enum Design {
    Character(&'static Character),
    Picture(Arc<crate::avatar_sheet::Picture>),
}

impl Default for Design {
    fn default() -> Self {
        Self::Character(&LIBRARY[0])
    }
}

pub struct Character {
    pub name: &'static str,
    pub kind: &'static str,
    pub layout: Layout,
    draw: fn(&mut Canvas, Pose, f32, f32),
}

impl Character {
    const fn new(
        name: &'static str,
        kind: &'static str,
        draw: fn(&mut Canvas, Pose, f32, f32),
        layout: Layout,
    ) -> Self {
        Self {
            name,
            kind,
            draw,
            layout,
        }
    }

    /// All four template cells share an exact anchor and phase. Do not
    /// bake breathing, tracking or elapsed time into a blink or mouth swap.
    pub fn expression(&self, speaking: bool, blink: bool) -> Pixmap {
        let mut canvas = Canvas::new(0.);
        (self.draw)(
            &mut canvas,
            Pose::default(),
            if blink { 0. } else { 1. },
            if speaking { 0.8 } else { 0. },
        );
        canvas.image
    }
}

pub static LIBRARY: [Character; 20] = [
    Character::new(
        "Orbit",
        "robot",
        Canvas::orbit,
        Layout::centered([67, 257, 86, 82], [301, 103, 49]),
    ),
    Character::new(
        "Nova",
        "cat",
        Canvas::nova,
        Layout::centered([74, 249, 94, 92], [301, 110, 65]),
    ),
    Character::new(
        "Pip",
        "red panda",
        Canvas::pip,
        Layout::centered([73, 260, 90, 76], [308, 113, 62]),
    ),
    Character::new(
        "Moss",
        "frog prince",
        Canvas::moss,
        Layout::centered([91, 209, 100, 100], [306, 138, 73]),
    ),
    Character::new(
        "Miso",
        "axolotl",
        Canvas::miso,
        Layout::centered([72, 274, 92, 76], [303, 101, 55]),
    ),
    Character::new(
        "Lune",
        "bunny rabbit",
        Canvas::lune,
        Layout::centered([67, 284, 85, 72], [330, 94, 49]),
    ),
    Character::new(
        "Dash",
        "fox gamer",
        Canvas::dash,
        Layout::centered([70, 254, 85, 75], [306, 108, 61]),
    ),
    Character::new(
        "Clover",
        "mushroom",
        Canvas::clover,
        Layout::centered([53, 307, 68, 58], [340, 76, 43]),
    ),
    Character::new(
        "Ink",
        "octopus sailor",
        Canvas::ink,
        Layout::centered([66, 250, 92, 76], [289, 105, 77]),
    ),
    Character::new(
        "Pebble",
        "penguin",
        Canvas::pebble,
        Layout::centered([56, 280, 76, 62], [314, 98, 50]),
    ),
    Character::new(
        "Taro",
        "dragon",
        Canvas::taro,
        Layout::centered([72, 254, 96, 82], [334, 131, 64]),
    ),
    Character::new(
        "Echo",
        "owl",
        Canvas::echo,
        Layout::centered([71, 240, 111, 117], [307, 91, 56]),
    ),
    Character::new(
        "Byte",
        "retro computer",
        Canvas::byte,
        Layout::centered([65, 226, 88, 74], [259, 108, 46]),
    ),
    Character::new(
        "Fig",
        "cactus",
        Canvas::fig,
        Layout::centered([47, 234, 64, 61], [268, 79, 42]),
    ),
    Character::new(
        "Nimbus",
        "storm cloud",
        Canvas::nimbus,
        Layout::centered([74, 266, 90, 70], [304, 98, 53]),
    ),
    Character::new(
        "Rune",
        "moon wizard",
        Canvas::rune,
        Layout::centered([55, 297, 72, 69], [324, 76, 41]),
    ),
    Character::new(
        "Sunny",
        "sunflower",
        Canvas::sunny,
        Layout::centered([53, 242, 78, 67], [283, 90, 48]),
    ),
    Character::new(
        "Boba",
        "bubble tea",
        Canvas::boba,
        Layout::centered([58, 256, 74, 68], [290, 84, 48]),
    ),
    Character::new(
        "Kira",
        "headphones",
        Canvas::kira,
        Layout::centered([57, 262, 83, 76], [326, 98, 53]),
    ),
    Character::new(
        "Rio",
        "skater",
        Canvas::rio,
        Layout::centered([56, 272, 82, 68], [336, 100, 52]),
    ),
];

fn color(hex: u32) -> Color {
    Color::from_rgba8((hex >> 16) as u8, (hex >> 8) as u8, hex as u8, 255)
}

fn oval(x: f32, y: f32, rx: f32, ry: f32) -> Path {
    PathBuilder::from_oval(Rect::from_xywh(x - rx, y - ry, rx * 2., ry * 2.).unwrap()).unwrap()
}

fn rounded([x, y, w, h]: [f32; 4], r: f32) -> Path {
    let mut path = PathBuilder::new();
    path.move_to(x + r, y);
    path.line_to(x + w - r, y);
    path.quad_to(x + w, y, x + w, y + r);
    path.line_to(x + w, y + h - r);
    path.quad_to(x + w, y + h, x + w - r, y + h);
    path.line_to(x + r, y + h);
    path.quad_to(x, y + h, x, y + h - r);
    path.line_to(x, y + r);
    path.quad_to(x, y, x + r, y);
    path.close();
    path.finish().unwrap()
}

struct Canvas {
    image: Pixmap,
    transform: Transform,
    seconds: f32,
    live: bool,
}

impl Canvas {
    fn new(seconds: f32) -> Self {
        Self {
            image: Pixmap::new(SIZE, SIZE).unwrap(),
            transform: Transform::identity(),
            seconds,
            live: false,
        }
    }
    fn draw(&mut self, path: &Path, shader: Shader<'_>) {
        let paint = Paint {
            shader,
            ..Default::default()
        };
        self.image
            .fill_path(path, &paint, FillRule::Winding, self.transform, None);
    }

    fn fill(&mut self, path: &Path, hex: u32) {
        self.draw(path, Shader::SolidColor(color(hex)));
    }

    fn shade(&mut self, path: &Path, top: u32, bottom: u32) {
        let b = path.bounds();
        let shader = LinearGradient::new(
            Point::from_xy(b.left(), b.top()),
            Point::from_xy((b.left() + b.right()) * 0.5, b.bottom()),
            vec![
                GradientStop::new(0., color(top)),
                GradientStop::new(1., color(bottom)),
            ],
            SpreadMode::Pad,
            Transform::identity(),
        )
        .unwrap();
        self.draw(path, shader);
    }

    fn line(&mut self, [x, y, cx, cy, x2, y2]: [f32; 6], width: f32, hex: u32) {
        let mut p = PathBuilder::new();
        p.move_to(x, y);
        p.quad_to(cx, cy, x2, y2);
        let stroke = Stroke {
            width,
            line_cap: LineCap::Round,
            ..Default::default()
        };
        let mut paint = Paint::default();
        paint.set_color(color(hex));
        self.image
            .stroke_path(&p.finish().unwrap(), &paint, &stroke, self.transform, None);
    }

    /// The docking ring stays level while the head tilts.
    fn dock(&mut self, p: Pose) {
        let transform = self.transform;
        self.transform = Transform::identity();
        let x = 256. + p.x * 14.;
        let y = 408. + p.y * 14. + (self.seconds * BREATH_RATE).sin() * 2.;
        self.fill(&oval(x, y, 90., 36.), 0x182344);
        self.shade(&oval(x, y - 3., 82., 31.), 0x79edff, 0x5566db);
        self.fill(&oval(x, y + 3., 13., 13.), 0xb9fff9);
        self.transform = transform;
    }

    fn orbit(&mut self, p: Pose, open: f32, voice: f32) {
        self.dock(p);
        let dark = 0x182344;
        let mint = 0x61ffdc;
        let x = 256. + p.yaw * 30.;
        let y = 263. + p.pitch * 27.;
        // Antenna and the outer headset.
        let tip = 278. + p.yaw * 26.;
        self.line([256., 137., 255., 82., tip, 68.], 14., dark);
        self.fill(&oval(tip, 66., 28., 28.), dark);
        self.shade(&oval(tip, 66., 22., 22.), 0xffb994, 0xff4364);
        self.fill(&oval(tip - 7., 58., 6., 5.), 0xfff6eb);
        for side in [-1., 1.] {
            let cx = 256. + side * 175.;
            self.fill(&rounded([cx - 34., 206., 68., 114.], 32.), dark);
            self.shade(
                &rounded([cx - 27., 214., 54., 98.], 24.),
                0xffb499,
                0xfc4966,
            );
            self.line(
                [
                    cx + 18. * side,
                    250.,
                    cx + 19. * side,
                    263.,
                    cx + 18. * side,
                    276.,
                ],
                6.,
                0xffdde4,
            );
        }
        self.fill(&rounded([72., 110., 368., 292.], 125.), dark);
        self.shade(&rounded([80., 118., 352., 276.], 117.), 0xffffff, 0x9cb4e6);
        self.shade(&rounded([87., 121., 338., 252.], 110.), 0xffffff, 0xdce9ff);
        self.fill(&rounded([x - 143., y - 95., 286., 187.], 83.), 0x8394c1);
        self.shade(
            &rounded([x - 143., y - 89., 286., 178.], 80.),
            0x304574,
            0x0b162f,
        );
        self.line(
            [x - 106., y - 51., x - 93., y - 66., x - 67., y - 69.],
            6.,
            0x627aa5,
        );
        if self.live {
            return;
        }
        for s in [-1., 1.] {
            let cx = x + 67. * s + p.yaw * 10.;
            let cy = y - 6. + p.pitch * 6.;
            let h = 7. + 54. * open;
            self.shade(
                &rounded([cx - 16., cy - h / 2., 32., h], 16_f32.min(h / 2.)),
                0xe9fffa,
                mint,
            );
            self.line(
                [cx - 11., cy + 43., cx, cy + 46., cx + 11., cy + 43.],
                6.,
                0xff879b,
            );
        }
        let cy = y + 28.;
        if voice > 0.12 {
            for i in -2_i32..=2 {
                let h = 5. + voice * (33. - 10. * i.abs() as f32);
                let a = x + i as f32 * 11.;
                self.line([a, cy - h / 2., a, cy, a, cy + h / 2.], 6., mint);
            }
        } else {
            self.line([x - 20., cy, x, cy + 22., x + 20., cy], 8., mint);
        }
    }

    fn nova(&mut self, p: Pose, open: f32, voice: f32) {
        self.dock(p);
        let ink = 0x331f45;
        let x = 256. + p.yaw * 43.;
        let y = 263. + p.pitch * 31.;
        let ear = |s: f32, k: f32| {
            let mut path = PathBuilder::new();
            let cx = 256. + s * 104.;
            path.move_to(cx - s * 75. * k, 174.);
            path.quad_to(
                cx + s * 35. * k,
                174. - 134. * k,
                cx + s * 57. * k,
                174. - 111. * k,
            );
            path.quad_to(
                cx + s * 72. * k,
                174. - 86. * k,
                cx + s * 64. * k,
                174. + 62. * k,
            );
            path.close();
            path.finish().unwrap()
        };
        for s in [-1., 1.] {
            self.fill(&ear(s, 1.), ink);
            self.fill(&ear(s, 0.86), 0xffab68);
            self.fill(&ear(s, 0.62), 0xe65f79);
        }
        self.fill(&oval(256., 260., 184., 151.), ink);
        self.shade(&oval(256., 259., 176., 143.), 0xffc273, 0xeb724b);
        for s in [-1., 1.] {
            self.fill(&oval(256. + s * 92., 316., 75., 61.), 0xffe4bd);
        }
        self.fill(&oval(256., 332., 118., 70.), 0xffe4bd);
        // Forehead stripes, cheeks, whiskers and bright eyes.
        for s in [-1., 1.] {
            let ex = x + 74. * s;
            let ey = y - 14.;
            self.line(
                [x + s * 40., 138., x + s * 38., 152., x + s * 29., 162.],
                12.,
                0xc34f42,
            );
            self.line(
                [
                    256. + s * 126.,
                    302.,
                    256. + s * 162.,
                    291.,
                    256. + s * 202.,
                    292.,
                ],
                6.,
                ink,
            );
            self.line(
                [
                    256. + s * 129.,
                    318.,
                    256. + s * 161.,
                    319.,
                    256. + s * 196.,
                    331.,
                ],
                6.,
                ink,
            );
            self.fill(&oval(ex + s * 11., ey + 45., 26., 11.), 0xff8b80);
            self.line(
                [ex - 14., ey - 56., ex, ey - 66., ex + 14., ey - 56.],
                7.,
                ink,
            );
            if self.live {
                continue;
            }
            self.fill(&oval(ex, ey, 24., 3.5 + 31. * open), ink);
            if open > 0.35 {
                self.fill(
                    &oval(ex + p.yaw * 5., ey + 6. * open, 17., 19. * open),
                    0x248784,
                );
                self.fill(&oval(ex + p.yaw * 6., ey, 12., 20. * open), 0x17122b);
                self.fill(&oval(ex - 6., ey - 15. * open, 8., 8. * open), 0xffffff);
                self.fill(&oval(ex + 9., ey + 4. * open, 3., 3. * open), 0xbffff2);
            }
        }
        self.line([x, 130., x, 145., x, 167.], 14., 0xc34f42);
        if self.live {
            return;
        }
        let cy = y + 37.;
        if voice > 0.1 {
            self.fill(&oval(x, cy + 15., 24., 9. + voice * 23.), ink);
            self.fill(
                &oval(x, cy + 18. + voice * 14., 14., 4. + voice * 5.),
                0xff94aa,
            );
        }
        for s in [-1., 1.] {
            self.fill(&oval(x + 21. * s, cy - 6., 31., 23.), 0xfff3dc);
            self.line(
                [x, cy - 4., x + 16. * s, cy + 16., x + 31. * s, cy + 3.],
                5.,
                ink,
            );
        }
        self.fill(&oval(x, cy - 16., 14., 10.), ink);
    }
}

impl Design {
    pub fn name(&self) -> &str {
        match self {
            Self::Character(character) => character.name,
            Self::Picture(picture) => &picture.name,
        }
    }

    pub fn smooth(&self) -> bool {
        matches!(self, Self::Picture(art) if art.portrait.is_some())
    }
    pub fn render(&self, pose: Pose, seconds: f32, voice: f32) -> Pixmap {
        self.draw(pose, seconds, voice, None)
    }
    pub fn render_live(
        &self,
        pose: Pose,
        seconds: f32,
        layout: Layout,
        features: &Features,
    ) -> Pixmap {
        self.draw(pose, seconds, 0., Some((layout, features)))
    }
    pub fn rest(&self) -> Pixmap {
        match self {
            Self::Picture(art) => art.frame(false, false).clone(),
            Self::Character(c) => c.expression(false, false),
        }
    }
    fn draw(
        &self,
        pose: Pose,
        seconds: f32,
        voice: f32,
        live: Option<(Layout, &Features)>,
    ) -> Pixmap {
        let voice = if voice.is_finite() {
            voice.clamp(0., 1.)
        } else {
            0.
        };
        let drift = 4. * (seconds * BREATH_RATE).sin() - voice * 5.;
        let cycle = (seconds + 0.25) % 3.9;
        let open = ((cycle - 0.1).abs() * 12.).min(1.);
        if let Self::Picture(art) = self
            && let Some(layout) = art.portrait
        {
            let rest = art.frame(false, false);
            let mut tex = if live.is_some() {
                std::borrow::Cow::Borrowed(rest)
            } else {
                portrait::expression(
                    [
                        rest,
                        art.frame(true, false),
                        art.frame(false, true),
                        art.frame(true, true),
                    ],
                    layout.0,
                    open,
                    voice,
                )
            };
            if let Some((placement, features)) = live {
                // The projection below already turns the entire textured head.
                features.paint(
                    tex.to_mut(),
                    placement,
                    Transform::identity(),
                    Pose::default(),
                );
            }
            return portrait::project(&tex, layout.0, pose, seconds, voice);
        }
        let scale = 1. + pose.zoom * 0.47;
        let (s, c) = pose.roll.sin_cos();
        let dx = 256. + pose.x * 25.;
        let dy = 256. + pose.y * 21. + drift;
        let mut canvas = Canvas::new(seconds);
        let character = match self {
            Self::Character(c) => c,
            Self::Picture(art) => {
                let image = if live.is_some() {
                    art.frame(false, false)
                } else {
                    art.frame(voice > 0.12, open < 0.45)
                };
                let w = image.width() as f32;
                let h = image.height() as f32;
                let scale = (scale * 398. / SIZE as f32)
                    .min(430. / (c.abs() * w + s.abs() * h).max(c.abs() * h + s.abs() * w));
                let transform = Transform::from_row(
                    c * scale,
                    s * scale,
                    -s * scale,
                    c * scale,
                    dx + pose.yaw * 10. - (w * c - h * s) * scale / 2.,
                    dy + pose.pitch * 8. - (w * s + h * c) * scale / 2.,
                );
                let paint = PixmapPaint {
                    quality: FilterQuality::Bilinear,
                    ..Default::default()
                };
                canvas
                    .image
                    .draw_pixmap(0, 0, image.as_ref(), &paint, transform, None);
                if let Some((layout, features)) = live {
                    features.paint(&mut canvas.image, layout, transform, Pose::default());
                }
                return canvas.image;
            }
        };
        // Reserve the full bobbing range so speech alone cannot change
        // head scale. Ears and hat tips sweep further out as the head turns.
        let margin = (pose.x.abs() * 25.).max(pose.y.abs() * 21. + 9.);
        let extent = 228. + 87. * s.abs();
        let scale = scale.min((254. - margin) / extent);
        canvas.transform = Transform::from_row(
            c * scale,
            s * scale,
            -s * scale,
            c * scale,
            dx - (c - s) * 256. * scale,
            dy - (s + c) * 256. * scale,
        );
        canvas.live = live.is_some();
        (character.draw)(&mut canvas, pose, open, voice);
        if let Some((layout, features)) = live {
            features.paint(&mut canvas.image, layout, canvas.transform, pose);
        }
        canvas.image
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_silhouettes_are_distinct_and_visible_at_tracking_limits() {
        let mut contours = Vec::new();
        for c in &LIBRARY {
            let design = Design::Character(c);
            let icon = c.expression(false, false);
            let mask: Vec<u8> = icon.pixels().iter().map(|p| p.alpha()).collect();
            assert!(!contours.contains(&mask), "duplicate silhouette {}", c.name);
            contours.push(mask);
            for roll in [-0.56_f32, -0.4, -0.25, -0.1, 0., 0.1, 0.25, 0.4, 0.56] {
                for (dx, dy, seconds) in [
                    (-1., -1., 2.),
                    (1., -1., 1.9),
                    (-1., 1., 1.),
                    (1., 1., 0.7),
                    (0., 0., 0.),
                ] {
                    let pose = Pose {
                        x: dx,
                        y: dy,
                        yaw: dx,
                        pitch: dy,
                        roll,
                        zoom: 0.25,
                    };
                    let image = design.render(pose, seconds, if dy < 0. { 1. } else { 0. });
                    let pixels = image.pixels();
                    let n = SIZE as usize;
                    let touches = (0..n).any(|i| {
                        [i, n * (n - 1) + i, i * n, i * n + n - 1]
                            .into_iter()
                            .any(|at| pixels[at].alpha() > 0)
                    });
                    assert!(!touches, "{} reached frame at {dx}, roll {roll}", c.name);
                }
            }
        }
    }
}
