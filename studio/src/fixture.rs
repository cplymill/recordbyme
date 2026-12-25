//! Local screen fixture for the video rehearsal and UI screenshots only.
use crate::capture::Pixels;

// Static synthetic landscape with both smooth gradients and high contrast edges.
pub fn backdrop() -> Pixels {
    let mut bgra = Vec::with_capacity(1920 * 1080 * 4);
    for y in 0..1080 {
        let v = y as f32 / 1080.;
        for x in 0..1920 {
            let u = x as f32 / 1920.;
            let radius = (u - 0.62).hypot((v - 0.42) / 1.778);
            let t = (v * 1.38 + 0.20 - radius).clamp(0., 1.);
            let mut rgb = [26. + 222. * t, 32. + 102. * t, 86. + 55. * t];
            if radius < 0.088 {
                rgb = [255., 228. - 80. * v, 154. - 84. * v];
            }
            if v > 0.57 + 0.067 * (u * 11.).sin() + 0.025 * (u * 39.).sin() {
                rgb = [107., 72., 142.];
            }
            if v > 0.62 + 0.071 * (u * 14. + 2.).sin() + 0.014 * (u * 38.).sin() {
                rgb = [65., 52., 112.];
            }
            if v > 0.72 + 0.040 * (u * 18. - 1.).sin() {
                rgb = [38., 34., 83.];
            }
            if v > 0.82 + 0.044 * (u * 13.).sin() {
                rgb = [22., 24., 57.];
            }
            bgra.extend_from_slice(&[rgb[2] as u8, rgb[1] as u8, rgb[0] as u8, 255]);
        }
    }
    Pixels {
        width: 1920,
        height: 1080,
        bgra,
    }
}
