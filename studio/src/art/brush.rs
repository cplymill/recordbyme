//! Shape vocabulary shared by the original characters. Coordinates are
//! in head space. Face details move independently of the outer contour.
use super::*;

pub(super) const INK: u32 = 0x20203e;
pub(super) const PEARL: u32 = 0xfff5dc;
pub(super) const ROSE: u32 = 0xff8295;

pub(super) fn shape(start: [f32; 2], segments: &[[f32; 4]]) -> Path {
    let mut p = PathBuilder::new();
    p.move_to(start[0], start[1]);
    for &[a, b, x, y] in segments {
        p.quad_to(a, b, x, y);
    }
    p.close();
    p.finish().unwrap()
}

pub(super) fn polygon(points: &[[f32; 2]]) -> Path {
    let mut p = PathBuilder::new();
    p.move_to(points[0][0], points[0][1]);
    for &[x, y] in &points[1..] {
        p.line_to(x, y);
    }
    p.close();
    p.finish().unwrap()
}

pub(super) fn star(x: f32, y: f32, r: f32) -> Path {
    let points: [[f32; 2]; 10] = std::array::from_fn(|i| {
        let angle = std::f32::consts::PI * (i as f32 / 5. - 0.5);
        let d = if i % 2 == 0 { r } else { r * 0.47 };
        [x + d * angle.cos(), y + d * angle.sin()]
    });
    polygon(&points)
}

pub(super) fn face(p: Pose, y: f32) -> (f32, f32) {
    (256. + p.yaw * 24., y + p.pitch * 17.)
}

impl Canvas {
    pub(super) fn outline(&mut self, path: &Path, width: f32, hex: u32) {
        let stroke = Stroke {
            width,
            line_cap: LineCap::Round,
            line_join: tiny_skia::LineJoin::Round,
            ..Default::default()
        };
        let mut paint = Paint::default();
        paint.set_color(color(hex));
        self.image
            .stroke_path(path, &paint, &stroke, self.transform, None);
    }

    pub(super) fn form(&mut self, path: &Path, light: u32, shade: u32) {
        self.shade(path, light, shade);
        self.outline(path, 8., INK);
    }

    pub(super) fn dot(&mut self, x: f32, y: f32, r: f32, hex: u32) {
        self.fill(&oval(x, y, r, r), hex);
    }

    pub(super) fn sparkle(&mut self, x: f32, y: f32, r: f32, hex: u32) {
        let q = r * 0.18;
        self.fill(
            &polygon(&[
                [x, y - r],
                [x + q, y - q],
                [x + r, y],
                [x + q, y + q],
                [x, y + r],
                [x - q, y + q],
                [x - r, y],
                [x - q, y - q],
            ]),
            hex,
        );
    }

    pub(super) fn eye(&mut self, x: f32, y: f32, r: f32, open: f32, iris: u32) {
        if self.live {
            return;
        }
        let height = r * 1.22 * open;
        if open < 0.2 {
            self.line([x - r, y - 3., x, y + r * 0.5, x + r, y - 3.], 6., INK);
            return;
        }
        self.fill(&oval(x, y, r, height), INK);
        self.fill(&oval(x, y + height * 0.35, r * 0.74, height * 0.54), iris);
        self.fill(
            &oval(x, y - height * 0.1, r * 0.62, height * 0.73),
            0x181c39,
        );
        self.fill(
            &oval(x - r * 0.34, y - height * 0.43, r * 0.31, r * 0.31 * open),
            0xffffff,
        );
        self.fill(
            &oval(x + r * 0.4, y + height * 0.36, r * 0.16, r * 0.16 * open),
            0xffffff,
        );
    }

    pub(super) fn blush(&mut self, x: f32, y: f32, half: f32, hex: u32) {
        for s in [-1., 1.] {
            let cx = x + s * half;
            self.fill(&oval(cx, y, 22., 11.), hex);
            for offset in [-6., 4.] {
                self.line(
                    [
                        cx + offset - 1.,
                        y + 3.,
                        cx + offset,
                        y,
                        cx + offset + 3.,
                        y - 3.,
                    ],
                    2.8,
                    0xffcfb2,
                );
            }
        }
    }

    pub(super) fn smile(&mut self, x: f32, y: f32, w: f32, v: f32) {
        if self.live {
            return;
        }
        if v < 0.1 {
            self.line([x - w, y - 3., x, y + w * 0.86, x + w, y - 3.], 6., INK);
        } else {
            let h = w * (0.5 + v * 0.9);
            let mouth = shape(
                [x - w, y - 4.],
                &[
                    [x, y + h * 0.09, x + w, y - 4.],
                    [x + w * 0.82, y + h, x, y + h],
                    [x - w * 0.82, y + h, x - w, y - 4.],
                ],
            );
            self.fill(&mouth, 0x5f2943);
            self.fill(&oval(x, y + 0.68 * h, w * 0.51, 0.25 * h), ROSE);
            self.outline(&mouth, 5., INK);
        }
    }

    pub(super) fn muzzle(&mut self, x: f32, y: f32, v: f32) {
        if self.live {
            return;
        }
        self.fill(&oval(x - 17., y + 2., 32., 23.), PEARL);
        self.fill(&oval(x + 17., y + 2., 32., 23.), PEARL);
        if v > 0.1 {
            self.smile(x, y + 5., 22., v);
        } else {
            for s in [-1., 1.] {
                self.line([x, y, x + 12. * s, y + 17., x + 24. * s, y + 4.], 4.8, INK);
            }
        }
        self.fill(&oval(x, y - 7., 14., 9.), INK);
        self.fill(&oval(x - 4., y - 10., 5., 2.5), 0x82728b);
    }

    pub(super) fn bandana(&mut self, light: u32, shade: u32) {
        self.form(
            &shape(
                [139., 361.],
                &[
                    [147., 415., 198., 435.],
                    [256., 467., 278., 458.],
                    [370., 421., 375., 361.],
                    [245., 337., 139., 361.],
                ],
            ),
            light,
            shade,
        );
        self.line([226., 426., 256., 440., 292., 423.], 6., light);
    }
}
