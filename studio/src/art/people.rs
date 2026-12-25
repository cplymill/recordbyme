use super::{brush::*, *};

impl Canvas {
    pub(super) fn kira(&mut self, p: Pose, open: f32, v: f32) {
        let (x, y) = face(p, 262.);
        for side in [-1., 1.] {
            let u = 256. + side * 141.;
            let sway = 5. * (self.seconds * 2.).sin();
            self.form(
                &shape(
                    [u, 134.],
                    &[
                        [u + 94. * side, 126., u + 71. * side, 274.],
                        [u + 52. * side, 355., u + 72. * side + sway, 405.],
                        [u - 50. * side, 386., u - 21. * side, 226.],
                    ],
                ),
                0x7238cb,
                0xe890ed,
            );
            self.line(
                [
                    u + 55. * side,
                    185.,
                    u + 73. * side,
                    191.,
                    u + 58. * side,
                    267.,
                ],
                7.,
                0xaf79ef,
            );
        }
        self.bandana(0x81fcdb, 0x177d94);
        self.form(&oval(256., 229., 167., 173.), 0x8845ce, 0x362868);
        self.form(&rounded([117., 138., 278., 262.], 125.), 0xd97964, 0xffc095);
        self.shade(&oval(x, 301., 109., 83.), 0xf69a78, 0xffc095);
        for s in [-1., 1.] {
            let u = x + 57. * s;
            self.line(
                [
                    u - 20. * s,
                    y - 35.,
                    u - 4. * s,
                    y - 47.,
                    u + 19. * s,
                    y - 44.,
                ],
                7.,
                0x502647,
            );
            if self.live {
                continue;
            }
            self.eye(u, y, 23., open, 0x21918f);
            self.line(
                [
                    u + 15. * s,
                    y - open * 18.,
                    u + 26. * s,
                    y - open * 15.,
                    u + 31. * s,
                    y - open * 25.,
                ],
                5.,
                INK,
            );
        }
        self.blush(x, y + 39., 82., 0xf97c7d);
        self.smile(x, y + 57., 23., v);
        self.line(
            [x - 2., y + 17., x + 5., y + 19., x + 3., y + 24.],
            4.,
            0xd57360,
        );
        let bangs = shape(
            [103., 220.],
            &[
                [110., 87., 257., 72.],
                [400., 80., 408., 234.],
                [327., 216., 299., 143.],
                [278., 191., 209., 210.],
                [217., 189., 214., 171.],
                [176., 215., 103., 220.],
            ],
        );
        self.form(&bangs, 0xc08afb, 0x602ba9);
        self.line([177., 133., 198., 102., 246., 105.], 13., 0xe4b4ff);
        self.line([147., 167., 155., 152., 161., 151.], 10., 0xd8a5ff);
        for s in [-1., 1.] {
            let u = 256. + s * 155.;
            self.form(
                &rounded([u - 29., 207., 58., 122.], 24.),
                0x47466e,
                0x171c3a,
            );
            self.form(
                &rounded([u + s * 20. - 21., 224., 42., 90.], 18.),
                0x92fff7,
                0x1eafc6,
            );
            self.line(
                [
                    u + s * 20.,
                    241.,
                    u + s * 22.,
                    257.,
                    u + s * 20.,
                    269. + v * 21.,
                ],
                6.,
                0xe0fffc,
            );
        }
        self.form(&star(342., 146., 30.), 0xffffa0, 0xf6942c);
        self.sparkle(381., 174., 13., 0xffdf8b);
        self.line([210., 420., 255., 446., 304., 420.], 7., INK);
        self.fill(&star(256., 431., 17.), 0xffcb65);
    }

    pub(super) fn rio(&mut self, p: Pose, open: f32, v: f32) {
        let (x, y) = face(p, 272.);
        self.bandana(0xff905e, 0xd92c46);
        for s in [-1., 1.] {
            let u = 256. + s * 139.;
            self.form(&oval(u, 286., 34., 42.), 0xc47449, 0x8c4441);
            self.line(
                [u - 7. * s, 280., u + 18. * s, 250., u + 14. * s, 293.],
                6.,
                0x703332,
            );
            self.dot(u + 6. * s, 318., 10., INK);
            self.dot(u + 6. * s, 318., 6., 0xffd55c);
        }
        self.form(&rounded([119., 116., 274., 290.], 119.), 0x854041, 0xd3885c);
        for side in [-1., 1.] {
            let u = x + 56. * side;
            self.eye(u, y, 20., open, 0xfcaf56);
            self.line(
                [
                    u - 21. * side,
                    y - 42.,
                    u + 8. * side,
                    y - 54.,
                    u + 22. * side,
                    y - 46.,
                ],
                10.,
                0x362533,
            );
            for i in 0..3 {
                self.dot(
                    u + (i as f32 * 12. - 2.) * side,
                    y + 37. - (i % 2) as f32 * 6.,
                    3.,
                    0x74353c,
                );
            }
        }
        self.line(
            [x - 6., y + 25., x + 1., y + 31., x + 7., y + 27.],
            5.,
            0x683538,
        );
        self.smile(x, y + 57., 25., v);
        for (u, h, r) in [
            (118., 194., 41.),
            (150., 212., 32.),
            (184., 178., 37.),
            (226., 170., 41.),
            (275., 159., 39.),
            (317., 164., 42.),
            (371., 186., 48.),
            (389., 221., 29.),
        ] {
            self.form(&oval(u, h, r, r), 0x513745, 0x302439);
            self.line(
                [
                    u - r * 0.6,
                    h - r * 0.4,
                    u - r * 0.5,
                    h - r * 0.77,
                    u,
                    h - r * 0.7,
                ],
                4.,
                0x745063,
            );
        }
        self.form(&oval(221., 68., 26., 19.), 0xe5573e, 0x952c46);
        self.form(
            &shape(
                [94., 193.],
                &[
                    [94., 81., 205., 66.],
                    [365., 41., 411., 143.],
                    [306., 114., 94., 193.],
                ],
            ),
            0xff875b,
            0xe83b40,
        );
        self.line([221., 70., 268., 66., 293., 144.], 6., 0xb92f49);
        self.line([131., 135., 145., 103., 182., 97.], 9., 0xffbf89);
        self.form(
            &shape(
                [91., 177.],
                &[
                    [271., 104., 405., 134.],
                    [450., 130., 464., 162.],
                    [382., 151., 236., 174.],
                    [147., 200., 91., 195.],
                ],
            ),
            0xffab65,
            0xf45144,
        );
        self.fill(
            &polygon(&[
                [336., 83.],
                [309., 111.],
                [330., 110.],
                [315., 135.],
                [355., 102.],
                [336., 102.],
            ]),
            PEARL,
        );
        self.form(&rounded([240., 409., 32., 29.], 8.), 0x4fe0d2, 0x2088a8);
    }
}
