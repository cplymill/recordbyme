//! Optional portrait rig for aligned, four-expression custom artwork.
//! Project a rounded, textured head above a stable chest. Roll pivots near
//! the neck. A short weighted transition joins the jaw to the shoulders.
use crate::tracking::Pose;
use std::borrow::Cow;
use tiny_skia::Pixmap;

const N: usize = 512;
type Slots = [[u16; 4]; 3];

#[inline]
fn smooth(f: f32) -> f32 {
    let f = f.clamp(0., 1.);
    f * f * (3. - 2. * f)
}

// Draw the lower lip as the jaw opens. The independent eyelids cover the iris
// from above, leaving the rims of glasses and other static details in place.
pub(super) fn expression(
    frames: [&Pixmap; 4],
    slots: Slots,
    open: f32,
    speech: f32,
) -> Cow<'_, Pixmap> {
    let [idle, talk, blink, both] = frames;
    let mut texture = Cow::Borrowed(idle);
    let speech = speech.clamp(0., 1.);
    if speech == 0. && open >= 1. {
        return texture;
    }
    for (part, [x, y, w, h]) in slots.into_iter().enumerate() {
        let (cx, cy, w, h) = (x as usize, y as usize, w as usize, h as usize);
        let (lo, hi) = (cx.saturating_sub(w / 2), (cx + w.div_ceil(2)).min(N));
        let bottom = (cy + h.div_ceil(2)).min(N);
        let top = cy.saturating_sub(h / 2);
        let mouth = part == 2;
        // A missing optional cell falls back to the original pose. Sampling
        // it as a talking texture would stretch the closed lips. If Both is
        // missing, animate the eyelids and mouth independently.
        let target = if mouth {
            if speech == 0. {
                continue;
            }
            if open < 0.25 && !std::ptr::eq(both, blink) {
                both
            } else {
                talk
            }
        } else {
            if open >= 1. {
                continue;
            }
            if speech > 0.12 && !std::ptr::eq(both, talk) {
                both
            } else {
                blink
            }
        };
        if std::ptr::eq(idle, target) {
            continue;
        }
        let texture = texture.to_mut();
        // Pin both corners. A smile opens most in the middle. Moving the
        // entire rectangle would pull the cheeks and beard into the lips.
        for col in lo..hi {
            let u = (col as f32 - cx as f32) / (w as f32 * 0.34);
            let center = 1. - u * u;
            let corner = smooth((1.04 - u.abs()) * 4.8);
            if mouth && corner == 0. {
                continue;
            }
            let anchor = cy as f32 - h as f32 * (0.055 + 0.078 * u * u);
            let ratio = 0.15 + speech * 0.85;
            for row in top..bottom {
                let v = (row as f32 - cy as f32) / h as f32;
                let (src_y, weight) = if mouth {
                    let y = row as f32;
                    let src = y + (y - anchor).max(0.) * (1. / ratio - 1.);
                    let lower =
                        (anchor + h as f32 * (0.49 * center.max(0.) + 0.11)).min(bottom as f32);
                    let gate = smooth((lower - src) / 7.) * smooth((y - anchor + 5.) / 4.);
                    (src, gate * corner * smooth(speech * 5.5))
                } else {
                    let edge = smooth(
                        (col - lo)
                            .min(hi - col - 1)
                            .min(row - top)
                            .min(bottom - row - 1) as f32
                            * 0.23,
                    );
                    (
                        row as f32,
                        edge * smooth(((1. - open) * 1.35 - 0.51 - v) * 6.),
                    )
                };
                if weight <= 0. {
                    continue;
                }
                let offset = (row * N + col) * 4;
                // Area sample a closing lip. One sample skips its dark outline.
                let samples = if mouth && row as f32 >= anchor {
                    (1. / ratio).ceil() as usize
                } else {
                    1
                };
                let mut channels = [0.; 4];
                for k in 0..samples {
                    let shift = (k as f32 + 0.5) / samples as f32 - 0.5;
                    let at = (src_y + shift / ratio).clamp(top as f32, (bottom - 1) as f32);
                    let first = (at as usize * N + col) * 4;
                    let next = if at as usize + 1 < bottom {
                        first + N * 4
                    } else {
                        first
                    };
                    for (i, sum) in channels.iter_mut().enumerate() {
                        let a = target.data()[first + i] as f32;
                        *sum += a + (target.data()[next + i] as f32 - a) * at.fract();
                    }
                }
                for (i, p) in texture.data_mut()[offset..offset + 4]
                    .iter_mut()
                    .enumerate()
                {
                    *p = (*p as f32 + weight * (channels[i] / samples as f32 - *p as f32) + 0.5)
                        as u8;
                }
            }
        }
    }
    texture
}

#[derive(Clone, Copy, Default)]
struct Vertex {
    x: f32,
    y: f32,
    u: f32,
    v: f32,
}

/// The grid is regular in UV space. The depth profile makes the nose, cheek
/// and jaw travel at different speeds as the head turns.
pub(super) fn project(
    texture: &Pixmap,
    slots: Slots,
    pose: Pose,
    seconds: f32,
    voice: f32,
) -> Pixmap {
    const STEPS: usize = 32;
    let [left, right, mouth] = slots;
    let eye_x = (left[0] as f32 + right[0] as f32) * 0.5;
    let eye_y = (left[1] as f32 + right[1] as f32) * 0.5;
    let gap = (right[0] as f32 - left[0] as f32).abs().clamp(62., 155.);
    let nose_y = eye_y + (mouth[1] as f32 - eye_y).clamp(42., 160.) * 0.55;
    let neck = (mouth[1] as f32 + gap * 0.86).clamp(262., 448.);
    let (sy, cy) = (pose.yaw * 0.34).sin_cos();
    let (sp, cp) = (pose.pitch * 0.23).sin_cos();
    let (sr, cr) = (pose.roll * 0.65).sin_cos();
    let scale = 0.808 + pose.zoom * 0.25;
    let breath = (seconds * super::BREATH_RATE).sin();
    let mut out = Pixmap::new(512, 512).unwrap();
    let mut grid = [[Vertex::default(); STEPS + 1]; STEPS + 1];
    for (row, current) in grid.iter_mut().enumerate() {
        let v = row as f32 * (N / STEPS) as f32;
        let head = smooth((neck + gap * 0.60 - v) / (gap * 1.08));
        for (col, vertex) in current.iter_mut().enumerate() {
            let u = col as f32 * (N / STEPS) as f32;
            let (dx, dy) = ((u - eye_x) / gap, (v - nose_y) / gap);
            let relief = (-0.34 * dx * dx - 0.19 * dy * dy).exp();
            let nose = (-6. * (dx * dx + dy * dy)).exp();
            let z = gap * (0.88 * relief + 0.14 * nose);
            let jaw = smooth((v - mouth[1] as f32) / 36.) * relief;
            let cheek = (-6. * ((dx.abs() - 0.77).powi(2) + dy * dy)).exp();
            let x = u - eye_x;
            let y = v - nose_y + voice * (jaw * 7. - cheek * 3.);
            let tx = x * cy + z * sy;
            let tz = z * cy - x * sy;
            let ty = y * cp + tz * sp;
            let rx = eye_x + cr * tx - sr * (ty + nose_y - neck);
            let ry = neck + sr * tx + cr * (ty + nose_y - neck);
            *vertex = Vertex {
                x: 256. + (u - 256. + (rx - u) * head) * scale + pose.x * (10. + 10. * head),
                y: 256.
                    + (v - 256. + (ry - v) * head) * scale
                    + pose.y * (6. + 10. * head)
                    + breath * (2. + 1.6 * head),
                u,
                v,
            };
        }
    }
    // One bit per 16 × 16 cell. Empty corners of a cutout do not need a
    // raster pass. Measure the finished texture so a blink, custom feature
    // or far-away detail can never be culled by the resting silhouette.
    const CELL: usize = N / STEPS;
    let mut occupied = [0u32; STEPS];
    for (y, row) in texture.pixels().as_chunks::<N>().0.iter().enumerate() {
        let line = &mut occupied[y / CELL];
        for (x, part) in row.as_chunks::<CELL>().0.iter().enumerate() {
            if *line & (1 << x) == 0 && part.iter().any(|p| p.alpha() != 0) {
                *line |= 1 << x;
            }
        }
    }
    // At large tilts the crown can leave the canvas. Fit only the occupied
    // cells. Counting transparent corners would make the shoulders slide
    // around unnecessarily every time the head moved.
    let outside = |p: &Vertex| p.x < 2. || p.y < 2. || p.x > 510. || p.y > 510.;
    if grid.iter().flatten().any(outside) {
        let (mut left, mut top, mut right, mut bottom) = (512f32, 512f32, 0f32, 0f32);
        for (y, &row) in occupied.iter().enumerate() {
            for x in 0..STEPS {
                if row & (1 << x) == 0 {
                    continue;
                }
                for v in [
                    grid[y][x],
                    grid[y][x + 1],
                    grid[y + 1][x],
                    grid[y + 1][x + 1],
                ] {
                    left = left.min(v.x);
                    top = top.min(v.y);
                    right = right.max(v.x);
                    bottom = bottom.max(v.y);
                }
            }
        }
        let ratio = 508. / (right - left).max(bottom - top).max(508.);
        let shift = |lo: f32, hi: f32| (2. - lo * ratio).max(0.).min(510. - hi * ratio);
        let (x, y) = (shift(left, right), shift(top, bottom));
        for v in grid.iter_mut().flatten() {
            v.x = v.x * ratio + x;
            v.y = v.y * ratio + y;
        }
    }
    for (y, rows) in grid.windows(2).enumerate() {
        // A bilinear tap can reach one texel across any boundary, even a
        // diagonal. Keep the neighboring cells to preserve antialiased edges.
        let band = occupied[y] | occupied[y.saturating_sub(1)] | occupied[(y + 1).min(STEPS - 1)];
        let visible = band | (band << 1) | (band >> 1);
        for col in 0..STEPS {
            if visible & (1 << col) == 0 {
                continue;
            }
            let (a, b, c, d) = (
                rows[0][col],
                rows[0][col + 1],
                rows[1][col],
                rows[1][col + 1],
            );
            triangle(&mut out, texture, a, b, c);
            triangle(&mut out, texture, d, c, b);
        }
    }
    out
}

fn triangle(out: &mut Pixmap, texture: &Pixmap, a: Vertex, b: Vertex, c: Vertex) {
    let (bx, by, cx, cy) = (b.x - a.x, b.y - a.y, c.x - a.x, c.y - a.y);
    let det = bx * cy - by * cx;
    if det < 0.01 {
        return;
    }
    let (x0, x1) = (
        a.x.min(b.x).min(c.x).floor() as usize,
        (a.x.max(b.x).max(c.x).ceil() as usize).min(N),
    );
    let (y0, y1) = (
        a.y.min(b.y).min(c.y).floor() as usize,
        (a.y.max(b.y).max(c.y).ceil() as usize).min(N),
    );
    let src = texture.data().as_chunks::<4>().0;
    let dst = out.data_mut().as_chunks_mut::<4>().0;
    for y in y0..y1 {
        let dy = y as f32 + 0.5 - a.y;
        for x in x0..x1 {
            let dx = x as f32 + 0.5 - a.x;
            let p = (dx * cy - dy * cx) / det;
            let q = (dy * bx - dx * by) / det;
            if p < -0.0001 || q < -0.0001 || p + q > 1.0001 {
                continue;
            }
            let u = (a.u + p * (b.u - a.u) + q * (c.u - a.u) - 0.5).clamp(0., 510.99997);
            let v = (a.v + p * (b.v - a.v) + q * (c.v - a.v) - 0.5).clamp(0., 510.99997);
            let (sx, sy) = (u as usize, v as usize);
            let (fx, fy) = (u - sx as f32, v - sy as f32);
            let i = sy * N + sx;
            let (tl, tr) = (src[i], src[i + 1]);
            let (bl, br) = (src[i + N], src[i + N + 1]);
            dst[y * N + x] = std::array::from_fn(|k| {
                let up = tl[k] as f32 * (1. - fx) + tr[k] as f32 * fx;
                let down = bl[k] as f32 * (1. - fx) + br[k] as f32 * fx;
                (up * (1. - fy) + down * fy + 0.5) as u8
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::live_face::Layout;
    fn solid(red: u8) -> Pixmap {
        let mut image = Pixmap::new(512, 512).unwrap();
        image.fill(tiny_skia::Color::from_rgba8(red, 65, 40, 255));
        image
    }
    #[test]
    fn speech_does_not_move_corners_or_stretch_a_missing_pose() {
        let mut idle = solid(49);
        for (n, px) in idle
            .data_mut()
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .enumerate()
        {
            px[1] = (n / 512) as u8;
        }
        let speak = solid(221);
        let blink = solid(174);
        let positions = Layout::STANDARD.0;
        let [x, y, w, _] = positions[2].map(u32::from);
        for level in [0., 0.05, 0.15, 0.35, 0.7, 1.] {
            let still = expression([&idle; 4], positions, 0., level);
            assert!(still.data() == idle.data());
            let talking = expression([&idle, &speak, &blink, &blink], positions, 0., level);
            assert_eq!(talking.pixel(188, 219).unwrap().red(), 174);
            for corner in [x - w * 2 / 5, x + w * 2 / 5] {
                assert_eq!(talking.pixel(corner, y), idle.pixel(corner, y));
            }
            if level > 0.3 {
                assert!(talking.pixel(x, y).unwrap().red() > 170);
            }
        }
    }
    #[test]
    fn idle_borrows_the_texture_and_combined_poses_animate_both_features() {
        let idle = solid(42);
        let talk = solid(131);
        let blink = solid(170);
        let both = solid(220);
        let slots = Layout::STANDARD.0;
        let poses = [&idle, &talk, &blink, &both];
        assert!(matches!(expression(poses, slots, 1., 0.), Cow::Borrowed(_)));
        let closed = expression(poses, slots, 0., 1.);
        for [x, y, ..] in slots {
            assert_eq!(closed.pixel(x.into(), y.into()).unwrap().red(), 220);
        }
        assert_eq!(idle.pixel(188, 219).unwrap().red(), 42);
    }

    #[test]
    fn projection_keeps_isolated_details_on_cell_boundaries() {
        let mut sparse = Pixmap::new(512, 512).unwrap();
        // A 2 by 2 dot straddling each edge, including diagonal neighbors.
        for x in [16, 128, 256, 496] {
            for y in [16, 256, 496] {
                for i in [x - 1, x] {
                    for j in [y - 1, y] {
                        sparse.data_mut()[(j * N + i) * 4..][..4]
                            .copy_from_slice(&[188, 32, 0, 255]);
                    }
                }
            }
        }
        let projected = project(&sparse, Layout::STANDARD.0, Pose::default(), 0., 0.);
        for x in [16., 128., 256., 496.] {
            for y in [16., 256., 496.] {
                let at = |v: f32| (256. + (v - 256.) * 0.808).floor() as u32;
                assert!(projected.pixel(at(x), at(y)).unwrap().alpha() > 0);
            }
        }
    }

    #[test]
    fn a_rotated_portrait_is_continuous_through_the_neck_at_tracking_limits() {
        let tex = solid(94);
        for tilt in [-1., 0., 1.] {
            for turn in [-1., 1.] {
                let pose = Pose {
                    x: turn,
                    y: -tilt,
                    yaw: turn,
                    pitch: -turn,
                    roll: tilt * 0.56,
                    zoom: 0.25,
                };
                let out = project(&tex, Layout::STANDARD.0, pose, 0.92, 1.);
                // A rotated square has sloped edges. Check the interior of
                // each scan line for cracks and all four borders for clipping.
                for (y, line) in out.pixels().as_chunks::<N>().0.iter().enumerate() {
                    let Some(first) = line.iter().position(|p| p.alpha() > 0) else {
                        continue;
                    };
                    let last = line.iter().rposition(|p| p.alpha() > 0).unwrap();
                    assert!(
                        first > 0 && last < 511 && y > 0 && y < 511,
                        "clipped at {y}, {pose:?}"
                    );
                    if (200..400).contains(&y) {
                        assert!(
                            line[first..=last].iter().all(|p| p.alpha() == 255),
                            "gap in row {y}, {pose:?}"
                        );
                    }
                }
                assert_eq!(out.pixel(256, 256).unwrap().alpha(), 255);
            }
        }
    }
}
