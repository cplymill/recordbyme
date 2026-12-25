//! Woodland cast. Ear silhouettes, masks, and accessories are specific
//! to each character, with the expression anchored to tracked landmarks.
use super::{brush::*, *};

impl Canvas {
    pub(super) fn pip(&mut self, p: Pose, open: f32, v: f32) {
        let (x, y) = face(p, 260.);
        self.bandana(0x67ead1, 0x087f91);
        for s in [-1., 1.] {
            let u = 256. + s * 125.;
            self.form(&oval(u, 148., 65., 77.), 0xfff2cf, 0xe7804c);
            self.shade(&oval(u, 148., 45., 57.), 0x623044, 0xb44c3f);
        }
        let head = shape(
            [256., 102.],
            &[
                [413., 98., 434., 229.],
                [434., 253., 458., 267.],
                [449., 273., 439., 275.],
                [454., 306., 452., 314.],
                [445., 315., 432., 315.],
                [432., 396., 256., 406.],
                [80., 396., 80., 315.],
                [67., 315., 60., 314.],
                [58., 306., 73., 275.],
                [63., 273., 54., 267.],
                [78., 253., 78., 229.],
                [99., 98., 256., 102.],
            ],
        );
        self.form(&head, 0xff9a48, 0xd93c27);
        for s in [-1., 1.] {
            let u = x + s * 73.;
            self.fill(
                &shape(
                    [u - 34. * s, y - 13.],
                    &[
                        [u + 17. * s, y - 69., u + 68. * s, y - 36.],
                        [u + 109. * s, y + 37., u + 60. * s, y + 83.],
                        [u + 1. * s, y + 45., u - 34. * s, y - 13.],
                    ],
                ),
                0x75333a,
            );
            self.fill(
                &shape(
                    [u + 26. * s, y - 25.],
                    &[
                        [u + 56. * s, y - 57., u + 77. * s, y - 29.],
                        [u + 88. * s, y + 31., u + 44. * s, y + 60.],
                        [u + 56. * s, y + 25., u + 26. * s, y - 25.],
                    ],
                ),
                PEARL,
            );
            self.fill(&oval(u - 14. * s, y - 64., 28., 16.), PEARL);
            self.eye(u, y, 23., open, 0xffaa43);
            self.line(
                [
                    u + 12. * s,
                    y + 41.,
                    u + 21. * s,
                    y + 46.,
                    u + 32. * s,
                    y + 40.,
                ],
                6.,
                0xff8f78,
            );
        }
        self.muzzle(x, y + 48., v);
        self.form(&oval(256., 419., 20., 20.), 0xffefac, 0xffae31);
        self.dot(256., 419., 7., 0x713447);
    }

    pub(super) fn moss(&mut self, p: Pose, open: f32, v: f32) {
        let (x, y) = face(p, 234.);
        self.bandana(0x92e7ff, 0x3267cd);
        let top = 65. + (self.seconds * 2.).sin() * 4.;
        self.form(
            &polygon(&[
                [205., 166.],
                [191., top + 17.],
                [234., top + 50.],
                [256., top],
                [278., top + 50.],
                [321., top + 17.],
                [307., 166.],
            ]),
            0xfff798,
            0xffa523,
        );
        for (cx, h) in [(191., 17.), (256., 0.), (321., 17.)] {
            self.dot(cx, top + h, 11., INK);
            self.dot(cx, top + h, 6., 0xffdb52);
        }
        self.dot(256., top + 52., 11., 0xf2726a);
        self.form(
            &shape(
                [256., 171.],
                &[
                    [288., 120., 346., 120.],
                    [433., 120., 423., 229.],
                    [478., 285., 436., 348.],
                    [401., 404., 256., 406.],
                    [111., 404., 76., 348.],
                    [34., 285., 89., 229.],
                    [79., 120., 166., 120.],
                    [224., 120., 256., 171.],
                ],
            ),
            0xb3f376,
            0x32b898,
        );
        self.fill(&oval(256., 336., 139., 57.), 0xe7f7bb);
        for s in [-1., 1.] {
            let u = 256. + s * 91.;
            self.fill(&oval(u, 213., 61., 62.), 0x309971);
            self.fill(&oval(u, 207., 60., 59.), PEARL);
            self.eye(u + p.yaw * 12., 209. + p.pitch * 12., 31., open, 0x79da8d);
            self.dot(x + s * 13., y + 20., 5., 0x257565);
        }
        self.blush(x, y + 51., 113., 0xfe8d8c);
        self.smile(x, y + 65., 37., v);
    }

    pub(super) fn lune(&mut self, p: Pose, open: f32, v: f32) {
        let (x, y) = face(p, 284.);
        for s in [-1., 1.] {
            let u = 256. + s * 85.;
            let sway = 9. * (self.seconds * 2. + s).sin();
            self.form(
                &shape(
                    [u - 42. * s, 198.],
                    &[
                        [u - 61. * s, 36., u + 38. * s + sway, 36.],
                        [u + 97. * s + sway, 37., u + 46. * s, 208.],
                        [u, 227., u - 42. * s, 198.],
                    ],
                ),
                0xfffaff,
                0xc1aff1,
            );
            self.shade(
                &shape(
                    [u - 17. * s, 180.],
                    &[
                        [u - 21. * s, 67., u + 31. * s + sway, 64.],
                        [u + 67. * s + sway, 67., u + 27. * s, 184.],
                        [u, 200., u - 17. * s, 180.],
                    ],
                ),
                0xff9cba,
                0xffcfdd,
            );
        }
        for s in [-1., 1.] {
            self.form(
                &shape(
                    [256., 414.],
                    &[
                        [256. + 126. * s, 346., 256. + 93. * s, 441.],
                        [256. + 86. * s, 468., 256., 420.],
                    ],
                ),
                0xf883c1,
                0x8a57ca,
            );
        }
        self.form(&rounded([87., 148., 338., 262.], 125.), 0xfffbff, 0xd7d1ff);
        self.fill(&oval(256., 331., 112., 64.), 0xfffbff);
        for s in [-1., 1.] {
            let u = x + s * 67.;
            self.eye(u, y, 21., open, 0xb86ae9);
            if !self.live && open > 0.5 {
                self.line(
                    [
                        u + s * 13.,
                        y - 10.,
                        u + s * 23.,
                        y - 10.,
                        u + s * 28.,
                        y - 22.,
                    ],
                    4.,
                    INK,
                );
            }
        }
        self.blush(x, y + 37., 97., 0xff9db0);
        self.smile(x, y + 40., 17., v);
        self.fill(&oval(x, y + 23., 10., 6.), 0xe66c89);
        self.form(&star(256., 418., 25.), 0xfff6b3, 0xffad30);
        self.fill(&oval(357., 184., 39., 39.), INK);
        self.dot(357., 184., 34., 0xffcb46);
        self.dot(371., 173., 30., 0xeee8ff);
        self.sparkle(375., 163., 22., 0xe49520);
    }

    pub(super) fn dash(&mut self, p: Pose, open: f32, v: f32) {
        let (x, y) = face(p, 254.);
        self.bandana(0x363856, 0x1d1f3d);
        for s in [-1., 1.] {
            let u = 256. + s * 127.;
            self.form(
                &shape(
                    [u - 93. * s, 149.],
                    &[
                        [u - 28. * s, 56., u + 44. * s, 52.],
                        [u + 72. * s, 109., u + 41. * s, 250.],
                        [u - 4. * s, 185., u - 93. * s, 149.],
                    ],
                ),
                0x433653,
                0xff6a20,
            );
            self.fill(
                &polygon(&[[u - 43. * s, 151.], [u + 28. * s, 99.], [u + 19. * s, 196.]]),
                0xffbaa3,
            );
        }
        let head = shape(
            [256., 107.],
            &[
                [399., 111., 421., 232.],
                [434., 269., 456., 281.],
                [387., 343., 299., 390.],
                [256., 420., 213., 390.],
                [125., 343., 56., 281.],
                [78., 269., 91., 232.],
                [113., 111., 256., 107.],
            ],
        );
        self.form(&head, 0xffb739, 0xf14c18);
        self.fill(
            &shape(
                [x, 317. + p.pitch * 10.],
                &[
                    [x + 75., 248., 433., 269.],
                    [397., 320., 295., 387.],
                    [256., 412., 217., 387.],
                    [115., 320., 79., 269.],
                    [x - 75., 248., x, 317. + p.pitch * 10.],
                ],
            ),
            0xfff6de,
        );
        for s in [-1., 1.] {
            let u = x + s * 70.;
            self.eye(u, y, 22., open, 0x21bdc2);
            self.line(
                [
                    u - 18. * s,
                    y - 39.,
                    u - 7. * s,
                    y - 48.,
                    u + 20. * s,
                    y - 49.,
                ],
                7.,
                0x853b32,
            );
            let ear = 256. + s * 172.;
            self.form(
                &rounded([ear - 32., 206., 64., 109.], 28.),
                0x3b4663,
                0x251d39,
            );
            self.shade(
                &rounded([ear - 17., 216., 34., 84.], 16.),
                0x70f8f0,
                0x2482c2,
            );
            self.line(
                [ear - 6., 235., ear - 7., 251., ear - 4., 261.],
                5.,
                0xe5ffff,
            );
        }
        self.muzzle(x, y + 52., v);
        self.line([429., 292., 411., 361., 337., 356.], 10., INK);
        self.form(&rounded([305., 339., 62., 30.], 15.), 0x576980, 0x21253c);
        self.dot(323., 353., 6., 0x7bffe2);
    }

    pub(super) fn echo(&mut self, p: Pose, open: f32, v: f32) {
        let (x, y) = face(p, 240.);
        self.form(
            &shape(
                [256., 104.],
                &[
                    [386., 54., 433., 74.],
                    [437., 125., 408., 169.],
                    [478., 377., 256., 435.],
                    [34., 377., 104., 169.],
                    [75., 125., 79., 74.],
                    [126., 54., 256., 104.],
                ],
            ),
            0x5963a0,
            0x283353,
        );
        self.fill(
            &shape(
                [x, 170.],
                &[
                    [x + 140., 70., x + 146., 232.],
                    [x + 146., 314., x, 370.],
                    [x - 146., 314., x - 146., 232.],
                    [x - 140., 70., x, 170.],
                ],
            ),
            0xffdfae,
        );
        for s in [-1., 1.] {
            let u = x + s * 71.;
            self.dot(u, y, 62., PEARL);
            self.eye(u, y, 36., open, 0xf3b338);
            self.outline(&oval(u, y, 63., 63.), 10., INK);
            self.outline(&oval(u, y, 64., 64.), 4., 0xe8a75a);
            self.line(
                [u - 34., y - 42., u - 27., y - 49., u - 13., y - 52.],
                6.,
                0xffffff,
            );
            self.line(
                [u - 34. * s, y - 71., u, y - 109., u + 48. * s, y - 97.],
                11.,
                PEARL,
            );
            self.line(
                [
                    256. + 32. * s,
                    371.,
                    256. + 43. * s,
                    386.,
                    256. + 56. * s,
                    364.,
                ],
                7.,
                0x8d97cc,
            );
        }
        self.line([x - 8., y, x, y - 5., x + 8., y], 8., INK);
        if self.live {
            return;
        }
        self.form(
            &polygon(&[
                [x - 20., y + 53.],
                [x + 20., y + 53.],
                [x, y + 77. + 32. * v],
            ]),
            0xffbc44,
            0xef6a2d,
        );
        if v > 0.1 {
            self.fill(&oval(x, y + 65., 9., v * 13.), INK);
        }
        self.form(
            &polygon(&[
                [x - 23., y + 54.],
                [x, y + 35.],
                [x + 23., y + 54.],
                [x, y + 66.],
            ]),
            0xffed73,
            0xff9b2b,
        );
    }
}
