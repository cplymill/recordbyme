use super::{brush::*, *};

impl Canvas {
    pub(super) fn clover(&mut self, p: Pose, open: f32, v: f32) {
        let (x, y) = face(p, 307.);
        for s in [-1., 1.] {
            let leaf = shape(
                [256., 418.],
                &[
                    [256. + 39. * s, 347., 256. + 141. * s, 370.],
                    [256. + 124. * s, 466., 256., 426.],
                ],
            );
            self.form(&leaf, 0xaaf580, 0x169c77);
            self.line(
                [
                    256. + 23. * s,
                    417.,
                    256. + 64. * s,
                    391.,
                    256. + 99. * s,
                    387.,
                ],
                6.,
                0x178268,
            );
        }
        self.form(&oval(256., 235., 202., 72.), 0x873743, 0xe67d45);
        self.form(&rounded([124., 183., 264., 240.], 105.), 0xf1ac6b, 0xffefbf);
        self.fill(&oval(256., 350., 98., 57.), 0xffedc2);
        for s in [-1., 1.] {
            self.eye(x + 53. * s, y, 17., open, 0x966049);
        }
        self.blush(x, y + 32., 75., 0xf4917e);
        self.smile(x, y + 24., 19., v);
        let cap = shape(
            [256., 64.],
            &[
                [379., 61., 450., 186.],
                [493., 288., 370., 249.],
                [256., 216., 142., 249.],
                [19., 288., 62., 186.],
                [133., 61., 256., 64.],
            ],
        );
        self.form(&cap, 0xff9870, 0xdd3041);
        for (cx, cy, r) in [
            (129., 185., 27.),
            (193., 124., 20.),
            (280., 159., 44.),
            (382., 196., 29.),
            (194., 204., 10.),
        ] {
            self.fill(&oval(cx, cy, r, r * 0.91), PEARL);
        }
        self.line([120., 143., 135., 125., 153., 119.], 9., 0xffb68c);
        let k = 9. * (2.5 * self.seconds).sin();
        self.form(
            &shape(
                [302., 78.],
                &[[314., 22., 384. + k, 52.], [371. + k, 106., 302., 78.]],
            ),
            0xd1ff6c,
            0x34b77c,
        );
        self.line([303., 81., 325., 63., 355. + k, 59.], 5., 0x1c695e);
        self.dot(256., 414., 10., INK);
        self.dot(256., 414., 6., 0xf6a82b);
    }

    pub(super) fn taro(&mut self, p: Pose, open: f32, v: f32) {
        let (x, y) = face(p, 254.);
        self.bandana(0xffda79, 0xe46c4a);
        for s in [-1., 1.] {
            let u = 256. + 105. * s;
            self.form(
                &shape(
                    [u - 52. * s, 156.],
                    &[
                        [u - 32. * s, 117., u - 49. * s, 49.],
                        [u + 18. * s, 53., u + 28. * s, 164.],
                    ],
                ),
                0xfffcbb,
                0xde8940,
            );
            self.line(
                [u - 28. * s, 105., u - 10. * s, 103., u + 7. * s, 92.],
                5.,
                0xe69241,
            );
            self.form(
                &shape(
                    [u, 190.],
                    &[
                        [u + 45. * s, 134., u + 113. * s, 144.],
                        [u + 81. * s, 198., u + 103. * s, 225.],
                        [u + 69. * s, 262., u + 91. * s, 290.],
                        [u + 44. * s, 310., u + 18. * s, 311.],
                    ],
                ),
                0xffbf60,
                0xff5866,
            );
            self.line(
                [u + 26. * s, 240., u + 43. * s, 211., u + 82. * s, 171.],
                6.,
                0xbd495b,
            );
            self.line(
                [u + 27. * s, 264., u + 59. * s, 235., u + 84. * s, 226.],
                6.,
                0xbd495b,
            );
        }
        self.form(&rounded([103., 111., 306., 286.], 123.), 0x66f0c5, 0x118e9b);
        self.form(
            &shape(
                [223., 138.],
                &[
                    [226., 81., 269., 53.],
                    [291., 106., 284., 141.],
                    [256., 151., 223., 138.],
                ],
            ),
            0xffc65d,
            0xfd5b55,
        );
        self.fill(
            &polygon(&[
                [x, y - 101.],
                [x + 19., y - 78.],
                [x, y - 60.],
                [x - 19., y - 78.],
            ]),
            0x177880,
        );
        for s in [-1., 1.] {
            let u = x + s * 72.;
            self.eye(u, y, 25., open, 0xffc03a);
            self.line(
                [u - 24. * s, y - 35., u, y - 55., u + 18. * s, y - 53.],
                8.,
                0x1c6268,
            );
            for i in 0..3 {
                self.dot(
                    u + (25. + 13. * i as f32) * s,
                    y + 34. - (i % 2) as f32 * 11.,
                    5.,
                    0x96f7bd,
                );
            }
        }
        self.form(&oval(x, y + 74., 99., 61.), 0xfffcb9, 0xfcb46b);
        for s in [-1., 1.] {
            self.fill(&oval(x + s * 23., y + 43., 7., 10.), 0xac5a40);
        }
        self.smile(x, y + 70., 32., v);
        for s in [-1., 1.] {
            self.fill(
                &polygon(&[
                    [x + 18. * s, y + 69.],
                    [x + 29. * s, y + 66.],
                    [x + 24. * s, y + 81.],
                ]),
                0xffffff,
            );
        }
    }

    pub(super) fn nimbus(&mut self, p: Pose, open: f32, v: f32) {
        let (x, y) = face(p, 266.);
        let spark = 0xffcf40;
        let bolt = polygon(&[
            [237., 351.],
            [312., 351.],
            [275., 401.],
            [311., 401.],
            [222., 473.],
            [240., 414.],
            [199., 414.],
        ]);
        self.form(&bolt, 0xfff28a, 0xff9832);
        for s in [-1., 1.] {
            let u = 256. + s * 105.;
            let h = 404. + 8. * (self.seconds * 3. + s).sin();
            self.form(
                &shape(
                    [u, h - 24.],
                    &[
                        [u + 39., h + 17., u, h + 23.],
                        [u - 39., h + 17., u, h - 24.],
                    ],
                ),
                0xb8ffff,
                0x4e76e5,
            );
            self.dot(u - 4., h + 4., 5., 0xffffff);
        }
        let cloud = shape(
            [95., 346.],
            &[
                [1., 295., 80., 217.],
                [74., 130., 163., 155.],
                [201., 41., 315., 96.],
                [344., 108., 361., 151.],
                [435., 135., 436., 221.],
                [515., 293., 419., 351.],
                [371., 378., 316., 361.],
                [253., 391., 196., 361.],
                [139., 376., 95., 346.],
            ],
        );
        self.form(&cloud, 0xfffff8, 0x98b6ff);
        self.line([178., 160., 204., 99., 260., 108.], 14., 0xffffff);
        self.line([107., 211., 111., 172., 144., 179.], 9., 0xffffff);
        for s in [-1., 1.] {
            let u = x + 74. * s;
            self.eye(u, y, 21., open, 0x417bf3);
            self.line(
                [u - 17., y - 44., u - 5., y - 56., u + 17., y - 45.],
                7.,
                0x556cbb,
            );
        }
        self.blush(x, y + 33., 110., 0xf881b3);
        self.smile(x, y + 28., 23., v);
        self.form(&star(361., 163., 38.), 0xfff692, spark);
        self.sparkle(410., 105., 23., spark);
        self.sparkle(108., 113., 18., spark);
    }

    pub(super) fn rune(&mut self, p: Pose, open: f32, v: f32) {
        let (x, y) = face(p, 297.);
        self.bandana(0xbd6eda, 0x424597);
        self.form(&rounded([122., 175., 268., 239.], 110.), 0x302b62, 0x272143);
        if !self.live {
            for s in [-1., 1.] {
                let u = x + s * 55.;
                let h = 5. + 20. * open;
                self.shade(&oval(u, y, 13., h), 0xffffdf, 0xffb32e);
                self.fill(&oval(u - 3., y - h * 0.45, 6., h * 0.23), 0xfffdff);
                self.line(
                    [
                        u + s * 14.,
                        y + 34.,
                        u + s * 24.,
                        y + 39.,
                        u + s * 33.,
                        y + 32.,
                    ],
                    5.,
                    0xc07096,
                );
            }
            self.fill(&oval(x, y + 22., 11. + 4. * v, 4. + 17. * v), 0xffc76c);
        }
        self.form(&oval(256., 413., 25., 24.), 0xffef94, 0xd77821);
        self.dot(256., 413., 13., 0x793dc6);
        self.sparkle(255., 409., 10., 0xf4d5ff);
        let tip = 395. + (self.seconds * 2.2).sin() * 7.;
        self.form(
            &shape(
                [103., 219.],
                &[
                    [193., 91., 277., 48.],
                    [344., 24., tip, 107.],
                    [349., 91., 327., 102.],
                    [331., 125., 393., 204.],
                    [286., 252., 103., 219.],
                ],
            ),
            0x9e72ea,
            0x402b90,
        );
        self.form(
            &shape(
                [132., 178.],
                &[
                    [235., 138., 357., 147.],
                    [371., 172., 388., 193.],
                    [204., 186., 113., 224.],
                ],
            ),
            0xff895d,
            0xe5466a,
        );
        self.form(
            &shape(
                [53., 241.],
                &[
                    [129., 172., 309., 173.],
                    [444., 173., 463., 211.],
                    [445., 248., 278., 248.],
                    [4., 286., 53., 241.],
                ],
            ),
            0xa890ee,
            0x523b9b,
        );
        self.fill(&star(289., 108., 25.), 0xffec9b);
        self.sparkle(229., 132., 13., 0xffca5b);
        self.sparkle(172., 228., 14., 0xfedb87);
        self.sparkle(383., 208., 10., 0xffddb4);
        self.line([tip - 1., 103., tip + 12., 123., tip + 13., 151.], 5., INK);
        self.form(&star(tip + 15., 155., 27.), 0xfff89a, 0xfd9739);
    }
}
