use super::{brush::*, *};

impl Canvas {
    pub(super) fn byte(&mut self, p: Pose, open: f32, v: f32) {
        let (x, y) = face(p, 234.);
        for s in [-1., 1.] {
            self.form(
                &rounded([224. + s * 112., 365., 64., 57.], 16.),
                0x595477,
                0x383558,
            );
            let tip = 256. + s * 76.;
            self.line([256., 146., 256. + 37. * s, 97., tip, 66.], 8., INK);
            self.dot(tip, 66., 18., INK);
            self.dot(tip, 66., 12., 0xff6857);
        }
        self.form(&rounded([56., 117., 400., 281.], 62.), 0xfff0bf, 0xda8250);
        self.fill(&rounded([70., 125., 372., 252.], 51.), 0xffc56c);
        self.form(&rounded([83., 143., 347., 193.], 45.), 0x434e62, 0x251e3b);
        self.shade(&rounded([96., 153., 321., 165.], 42.), 0x325970, 0x112337);
        for i in 0..12 {
            let cy = 173. + i as f32 * 11.5;
            self.line([120., cy, 256., cy + 8., 393., cy], 2., 0x305368);
        }
        if !self.live {
            for s in [-1., 1.] {
                let u = x + 65. * s;
                for row in -2_i32..=2 {
                    if row.abs() as f32 > open * 2. + 0.22 {
                        continue;
                    }
                    for col in -1_i32..=1 {
                        if row.abs() == 2 && col != 0 {
                            continue;
                        }
                        self.fill(
                            &rounded(
                                [
                                    u + col as f32 * 11. - 5.,
                                    y + row as f32 * 11. - 13.,
                                    10.,
                                    10.,
                                ],
                                2.,
                            ),
                            0x87ff9e,
                        );
                    }
                }
            }
            for i in -3_i32..=3 {
                let k = i as f32;
                let h = 7. + v * (13. + 10. * (self.seconds * 22. + k).sin());
                self.fill(
                    &rounded(
                        [x - 4. + k * 11., y + 27. - k * k * 0.78 - h / 2., 9., h],
                        2.,
                    ),
                    0x81ffd2,
                );
            }
        }
        self.line([116., 185., 124., 168., 159., 168.], 6., 0x6a99a6);
        for (u, color) in [(122., 0xf15b5c), (160., 0x4cc8c2)] {
            self.form(&oval(u, 356., 14., 14.), PEARL, color);
        }
        for i in 0..7 {
            let u = 305. + i as f32 * 12.;
            self.line([u, 351., u - 2., 357., u - 5., 363.], 6., 0x78434a);
        }
    }
    pub(super) fn fig(&mut self, p: Pose, open: f32, v: f32) {
        let (x, y) = face(p, 234.);
        for s in [-1., 1.] {
            let u = 256. + s * 165.;
            let high = 199. + s * 27. + 8. * (self.seconds * 2.).sin();
            self.form(
                &shape(
                    [u - 84. * s, 255.],
                    &[
                        [u - 27. * s, 272., u - 31. * s, high],
                        [u - 27. * s, high - 63., u + 35. * s, high - 33.],
                        [u + 72. * s, 322., u - 75. * s, 333.],
                    ],
                ),
                0x89ed89,
                0x067c75,
            );
            self.line(
                [
                    u + 10. * s,
                    high,
                    u + 22. * s,
                    high - 16.,
                    u + 25. * s,
                    high - 32.,
                ],
                5.,
                0x358965,
            );
            self.line(
                [
                    u,
                    high - 27.,
                    u - 7. * s,
                    high - 46.,
                    u - 8. * s,
                    high - 55.,
                ],
                5.,
                INK,
            );
        }
        self.form(&rounded([135., 82., 242., 315.], 117.), 0x94f886, 0x169771);
        for d in [-85., -35., 35., 85.] {
            self.line(
                [256. + d * 0.38, 111., 256. + d * 1.45, 145., 256. + d, 344.],
                7.,
                0x4bbe75,
            );
        }
        for s in [-1., 1.] {
            let u = x + 47. * s;
            self.eye(u, y, 18., open, 0x569856);
            for (offset, h) in [(83., 160.), (105., 201.), (94., 305.)] {
                self.line(
                    [
                        256. + offset * s,
                        h,
                        256. + (offset + 7.) * s,
                        h - 6.,
                        256. + (offset + 8.) * s,
                        h - 14.,
                    ],
                    5.,
                    0xeaffae,
                );
            }
        }
        self.blush(x, y + 39., 60., 0xff958e);
        self.smile(x, y + 26., 17., v);
        self.form(
            &shape(
                [139., 357.],
                &[
                    [139., 344., 374., 357.],
                    [366., 443., 343., 449.],
                    [250., 461., 169., 449.],
                    [149., 445., 139., 357.],
                ],
            ),
            0xffb975,
            0xc9613d,
        );
        self.form(&rounded([114., 330., 283., 56.], 21.), 0xffda9a, 0xe58052);
        for i in -3..=3 {
            let u = 256. + i as f32 * 24.;
            self.fill(
                &polygon(&[[u, 405.], [u + 9., 415.], [u, 425.], [u - 9., 415.]]),
                0xffde9b,
            );
        }
        for i in 0..5 {
            let a = i as f32 * std::f32::consts::TAU / 5.;
            self.form(
                &oval(307. + 30. * a.cos(), 103. + 30. * a.sin(), 24., 24.),
                0xffc3ce,
                0xf4478b,
            );
        }
        self.form(&oval(307., 103., 21., 21.), 0xfff887, 0xffaf40);
    }
    pub(super) fn sunny(&mut self, p: Pose, open: f32, v: f32) {
        let (x, y) = face(p, 242.);
        for s in [-1., 1.] {
            self.form(
                &shape(
                    [256., 415.],
                    &[
                        [256. + 24. * s, 365., 256. + 140. * s, 367.],
                        [256. + 130. * s, 467., 256., 429.],
                    ],
                ),
                0xb8ee64,
                0x16857e,
            );
            self.line(
                [
                    256. + 33. * s,
                    421.,
                    256. + 55. * s,
                    413.,
                    256. + 108. * s,
                    392.,
                ],
                6.,
                0x397d5e,
            );
        }
        let phase = self.seconds.sin() * 0.04;
        for i in 0..12 {
            let angle = i as f32 * std::f32::consts::TAU / 12. + phase;
            let at = |r: f32, d: f32| [256. + r * (angle + d).cos(), 240. + r * (angle + d).sin()];
            let [a, b] = at(232., -0.32);
            let [c, d] = at(201., 0.);
            let [e, f] = at(232., 0.32);
            let [g, h] = at(106., 0.25);
            let path = shape(at(106., -0.25), &[[a, b, c, d], [e, f, g, h]]);
            self.form(
                &path,
                if i % 2 == 0 { 0xfff689 } else { 0xffd33d },
                0xf58225,
            );
        }
        self.form(&oval(256., 240., 128., 128.), 0xffe4a8, 0xf9a556);
        self.line([167., 184., 179., 163., 206., 153.], 9., 0xfff0ba);
        for s in [-1., 1.] {
            let u = x + 53. * s;
            self.eye(u, y, 20., open, 0x9c4a28);
            for i in 0..3 {
                self.dot(
                    u + (i as f32 - 1.) * 11.,
                    y + 33. - (i % 2) as f32 * 6.,
                    3.,
                    0xbb6343,
                );
            }
        }
        self.smile(x, y + 33., 24., v);
        self.sparkle(400., 137., 25., 0xffffff);
        self.sparkle(128., 351., 15., 0xffffff);
    }
    pub(super) fn boba(&mut self, p: Pose, open: f32, v: f32) {
        let (x, y) = face(p, 248.);
        let straw = shape(
            [263., 150.],
            &[
                [311., 44., 342., 43.],
                [367., 41., 379., 66.],
                [317., 143., 307., 164.],
            ],
        );
        self.form(&straw, 0xff97b8, 0xd34071);
        self.line([304., 96., 319., 93., 341., 111.], 10., PEARL);
        let cup = shape(
            [103., 175.],
            &[
                [111., 156., 407., 175.],
                [377., 423., 363., 430.],
                [350., 454., 256., 451.],
                [162., 454., 149., 430.],
                [135., 423., 103., 175.],
            ],
        );
        self.form(&cup, 0xfff1be, 0xd88856);
        self.fill(
            &shape(
                [126., 223.],
                &[
                    [220., 203., 256., 221.],
                    [294., 242., 386., 211.],
                    [373., 370., 352., 419.],
                    [274., 448., 160., 419.],
                    [140., 383., 126., 223.],
                ],
            ),
            0xf4b670,
        );
        for (u, h, r) in [
            (191., 397., 25.),
            (232., 369., 21.),
            (267., 411., 22.),
            (333., 389., 27.),
            (173., 346., 18.),
            (302., 343., 17.),
        ] {
            let h = h + 4. * (self.seconds * 3. + r).cos();
            self.form(&oval(u, h, r, r), 0x815270, 0x472a43);
            self.dot(u - r * 0.3, h - r * 0.4, r * 0.19, 0xc9949d);
        }
        self.line([133., 190., 136., 233., 142., 258.], 9., 0xfffcdf);
        for s in [-1., 1.] {
            self.eye(x + s * 58., y + 8., 20., open, 0xbd7c53);
        }
        self.blush(x, y + 45., 70., 0xf57b70);
        self.smile(x, y + 35., 20., v);
        self.form(&rounded([80., 129., 352., 58.], 24.), 0xa9f8dc, 0x3fbaa9);
        self.line([116., 148., 160., 142., 221., 144.], 8., 0xe9ffef);
        self.form(&star(165., 136., 35.), 0xffff81, 0xff9d31);
    }
}
