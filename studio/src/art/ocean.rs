use super::{brush::*, *};

impl Canvas {
    pub(super) fn miso(&mut self, p: Pose, open: f32, v: f32) {
        let (x, y) = face(p, 274.);
        self.bandana(0xffc9c7, 0xfa6382);
        // Paired external gills flex independently of the head.
        for s in [-1., 1.] {
            let base = 256. + s * 124.;
            for (i, (out, high)) in [(58., 120.), (87., 211.), (80., 320.)]
                .into_iter()
                .enumerate()
            {
                let u = base + out * s;
                let h = high + 8. * (self.seconds * 3. + i as f32).sin();
                let mid = 230. + i as f32 * 25.;
                let fin = shape(
                    [base, mid - 32.],
                    &[
                        [u - 33. * s, h - 26., u, h - 20.],
                        [u + 30. * s, h + 5., u - 7. * s, h + 35.],
                        [u - 33. * s, mid + 23., base, mid + 32.],
                    ],
                );
                self.form(&fin, 0xff9f9d, 0xe63678);
                self.line(
                    [base, mid, u - 33. * s, (mid + h) * 0.5, u - 5. * s, h + 5.],
                    7.,
                    0xffc1b6,
                );
            }
        }
        self.form(&rounded([92., 130., 328., 269.], 124.), 0xfff3ed, 0xff99b9);
        self.fill(&oval(256., 325., 110., 61.), 0xffdfda);
        for s in [-1., 1.] {
            self.eye(x + s * 72., y, 22., open, 0xa446af);
            for i in 0..3 {
                self.dot(
                    x + s * (33. + 21. * i as f32),
                    y - 56. - (i % 2) as f32 * 15.,
                    7. - i as f32,
                    0xf187ab,
                );
            }
        }
        self.blush(x, y + 36., 97., 0xf47b96);
        self.smile(x, y + 20., 25., v);
        for (u, h, r) in [(129., 93., 11.), (162., 68., 18.), (197., 103., 7.)] {
            let cy = h + 5. * (self.seconds * 2. + r).sin();
            self.form(&oval(u, cy, r, r), 0xecffff, 0x76ddeb);
            self.dot(u - 4., cy - 6., r * 0.22, 0xffffff);
        }
    }

    pub(super) fn ink(&mut self, p: Pose, open: f32, v: f32) {
        let (x, y) = face(p, 250.);
        for s in [-1., 1.] {
            let rise = 12. * (self.seconds * 3. + s * 2.).cos() - v * 14.;
            let tentacle = shape(
                [256. + 78. * s, 282.],
                &[
                    [256. + 134. * s, 259., 256. + 179. * s, 328. + rise],
                    [256. + 209. * s, 298. + rise, 256. + 214. * s, 331. + rise],
                    [256. + 227. * s, 395., 256. + 135. * s, 387.],
                    [256. + 63. * s, 369., 256. + 78. * s, 282.],
                ],
            );
            self.form(&tentacle, 0xdb83ff, 0x8345cf);
            for i in 0..3 {
                self.dot(
                    256. + (142. + 20. * i as f32) * s,
                    368. - (i * i) as f32 * 4. + rise / 4.,
                    7.,
                    0xff9fd8,
                );
            }
            self.form(
                &oval(256. + 90. * s, 375. + rise / 2., 46., 60.),
                0xf399f0,
                0x9746c7,
            );
            self.form(
                &oval(256. + 34. * s, 389. - rise / 3., 39., 58.),
                0xde7bec,
                0x8750c2,
            );
        }
        self.form(&rounded([111., 100., 290., 276.], 130.), 0xed9cfa, 0x9740ce);
        self.line([139., 216., 148., 174., 177., 166.], 10., 0xf8bafa);
        for s in [-1., 1.] {
            self.eye(x + 66. * s, y, 23., open, 0x5be6e5);
            self.fill(&oval(x + s * 86., y + 32., 19., 9.), 0xff93c6);
        }
        if !self.live {
            self.form(&oval(x, y + 39., 31., 24. + v * 15.), 0xffc9b7, 0xfb7187);
            self.fill(&oval(x, y + 39., 14., 7. + v * 16.), 0x4e184a);
        }
        self.form(
            &shape(
                [218., 120.],
                &[
                    [147., 90., 189., 64.],
                    [257., 21., 338., 53.],
                    [408., 82., 331., 127.],
                ],
            ),
            0xffffff,
            0xb6cbfd,
        );
        self.form(&rounded([201., 99., 141., 42.], 16.), 0x4c68a3, 0x202444);
        self.fill(&star(271., 119., 17.), 0xffdf72);
    }

    pub(super) fn pebble(&mut self, p: Pose, open: f32, v: f32) {
        let (x, y) = face(p, 270.);
        let scarf = shape(
            [142., 351.],
            &[
                [253., 328., 375., 369.],
                [424., 420., 310., 428.],
                [297., 449., 261., 447.],
                [149., 445., 127., 409.],
                [109., 377., 142., 351.],
            ],
        );
        self.form(&scarf, 0xffbb44, 0xe55a38);
        self.line([224., 417., 270., 435., 330., 409.], 9., 0xffda68);
        self.form(&rounded([94., 111., 324., 294.], 134.), 0x324a6c, 0x17213d);
        self.fill(
            &shape(
                [x, y - 22.],
                &[
                    [x - 46., y - 123., x - 117., y - 35.],
                    [x - 160., y + 114., 256., 393.],
                    [x + 160., y + 114., x + 117., y - 35.],
                    [x + 46., y - 123., x, y - 22.],
                ],
            ),
            0xfffcf5,
        );
        for s in [-1., 1.] {
            self.eye(x + 56. * s, y + 10., 18., open, 0x308cd9);
        }
        self.blush(x, y + 47., 81., 0xff9997);
        if !self.live {
            self.form(
                &oval(x, y + 43. + v * 10., 27., 14. + v * 12.),
                0xffb238,
                0xef4e24,
            );
            if v > 0.12 {
                self.fill(&oval(x, y + 42. + v * 9., 18., v * 11.), 0x9c3529);
            }
            self.form(
                &shape(
                    [x - 35., y + 40.],
                    &[
                        [x, y - 9., x + 35., y + 40.],
                        [x, y + 49., x - 35., y + 40.],
                    ],
                ),
                0xffdc4b,
                0xff9e23,
            );
        }
        self.form(&oval(274., 67., 35., 35.), 0xffffff, 0xb6eefc);
        self.form(
            &shape(
                [114., 174.],
                &[[123., 84., 269., 80.], [394., 85., 402., 174.]],
            ),
            0x39dbe9,
            0x1678be,
        );
        for i in -2..=2 {
            let d = i as f32 * 37.;
            self.line(
                [
                    256. + d,
                    152.,
                    259. + d * 0.95,
                    120.,
                    270. + d * 0.7,
                    105. + d.abs() * 0.16,
                ],
                8.,
                0x228dbb,
            );
        }
        self.form(&rounded([89., 148., 332., 58.], 24.), 0x69f0e5, 0x1dbfd2);
        self.form(&rounded([287., 153., 68., 46.], 10.), PEARL, 0xffc46b);
        self.fill(&star(321., 176., 16.), 0xdd5e42);
    }
}
