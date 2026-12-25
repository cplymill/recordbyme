//! Synthetic swatches for placement before the camera is turned on.
//! Neither the picker nor its assets hold any part of a webcam image.
use super::{Features, masked};

impl Features {
    pub fn demo(t: f32) -> Self {
        let gaze = 0.18 * (t * 1.8).sin();
        let open = (((t + 0.6) % 3.1 - 0.11).abs() * 12.).clamp(0.02, 1.);
        let eye = |side: f32| {
            masked(128, 80, |x, y| {
                let arc = (1. - (x / 0.8).powi(2)).max(0.);
                let lid = 0.47 * open * arc;
                let v = y - 0.06 - 0.09 * x * side;
                let edge = (v.abs() - lid).abs();
                if v.abs() < lid {
                    let d = ((x - gaze) * 1.60).hypot(y + 0.03);
                    if ((x - gaze + 0.09) * 1.6).hypot(y + 0.15) < 0.10 {
                        return [255, 255, 255];
                    }
                    if d < 0.22 {
                        return [16, 22, 36];
                    }
                    if d < 0.42 {
                        return [32, (105. + y * 65.) as u8, (119. + y * 75.) as u8];
                    }
                    if d < 0.46 {
                        return [30, 41, 56];
                    }
                    return [248, 246, 240];
                }
                if x.abs() < 0.80 && edge < 0.085 {
                    return [49, 35, 44];
                }
                let shade = (1. - v.abs()).max(0.) * arc;
                [
                    (237. - shade * 47.) as u8,
                    (175. - shade * 67.) as u8,
                    (137. - shade * 62.) as u8,
                ]
            })
        };
        let voice = 0.16 + 0.58 * (5. * t + 0.8).sin().abs();
        let mouth = masked(192, 120, |x, y| {
            let arc = (1. - (x / 0.79).powi(2)).max(0.);
            let v = y + 0.24 * x * x;
            if v > -0.32 * voice * arc && v < voice * arc {
                if v < voice * arc * 0.07 {
                    return [253, 245, 228];
                }
                if v > voice * 0.43 + 0.66 * x * x {
                    return [229, 106, 117];
                }
                return [61, 25, 44];
            }
            if v > -(0.32 * voice + 0.17) * arc && v < (voice + 0.15) * arc {
                return [172, 74, 74];
            }
            let tone = (1. - x * x - y * y).max(0.);
            [
                (239. - tone * 29.) as u8,
                (176. - tone * 66.) as u8,
                (140. - tone * 54.) as u8,
            ]
        });
        Self([eye(-1.), eye(1.), mouth])
    }
}
