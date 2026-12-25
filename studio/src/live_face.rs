//! Live face uses three small, mirrored camera samples. Artwork can change
//! only their destination geometry. It cannot control what the camera reads.
use crate::{
    capture::Pixels,
    tracking::{Detection, Pose},
};
use tiny_skia::{FilterQuality, Pixmap, PixmapPaint, Transform};

mod demo;
#[cfg(test)]
mod tests;

/// Screen-left eye, screen-right eye, mouth. Each box stores center x, center y,
/// width and height, in the same 512-pixel coordinate space as one pose.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Layout(pub [[u16; 4]; 3]);

impl Layout {
    pub const STANDARD: Self = Self::centered([68, 219, 106, 74], [313, 151, 81]);

    pub const fn centered([gap, y, w, h]: [u16; 4], [my, mw, mh]: [u16; 3]) -> Self {
        Self([
            [256 - gap, y, w, h],
            [256 + gap, y, w, h],
            [256, my, mw, mh],
        ])
    }

    pub fn constrain(&mut self) {
        for [x, y, w, h] in &mut self.0 {
            *w = (*w).clamp(24, 256);
            *h = (*h).clamp(14, 180);
            *x = (*x).clamp(w.div_ceil(2), 512 - w.div_ceil(2));
            *y = (*y).clamp(h.div_ceil(2), 512 - h.div_ceil(2));
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        if text.len() > 192 {
            return None;
        }
        let layout = Self(serde_json::from_str(text).ok()?);
        let mut limited = layout;
        limited.constrain();
        (layout == limited).then_some(layout)
    }
}

pub struct Features([Pixmap; 3]);

// The source ellipse is expressed relative to the eye separation, never to
// the size of the destination. A rejected face contributes no pixels.
#[derive(Clone, Copy)]
struct Ellipse {
    center: [f32; 2],
    radii: [f32; 2],
}
impl Features {
    pub fn extract(frame: &Pixels, face: Detection) -> Option<Self> {
        if (frame.width, frame.height, frame.bgra.len()) != (1280, 720, 1280 * 720 * 4)
            || face.multiple
            || !(0.80..=1.).contains(&face.confidence)
            || !face.points.iter().all(|p| p.is_finite())
        {
            return None;
        }
        let [lx, ly, rx, ry, nx, ny, ax, ay, bx, by] = face.points;
        let gap = (rx - lx).hypot(ry - ly);
        if !(32.0..=440.).contains(&gap) || rx - lx < 0.79 * gap {
            return None;
        }
        // Undo roll in camera space. Test the mouth and nose in this basis
        // before sampling: sideways, occluded and off-screen faces can give
        // plausible confidence scores but unusable landmark geometry.
        let (c, s) = ((rx - lx) / gap, (ry - ly) / gap);
        let (ex, ey) = ((lx + rx) * 0.5, (ly + ry) * 0.5);
        let (mx, my) = ((ax + bx) * 0.5, (ay + by) * 0.5);
        let across = |x: f32, y: f32| (x * c + y * s) / gap;
        let down = |x: f32, y: f32| (y * c - x * s) / gap;
        let width = across(bx - ax, by - ay);
        let height = down(mx - ex, my - ey);
        let nose = down(nx - ex, ny - ey);
        if !(0.36..=1.27).contains(&width)
            || !(0.64..=1.75).contains(&height)
            || !(0.18..=0.86).contains(&(nose / height))
            || down(bx - ax, by - ay).abs() > 0.27
            || across(mx - ex, my - ey).abs() > 0.46
            || across(nx - ex, ny - ey).abs() > 0.53
        {
            return None;
        }
        let eye = |x, y| Ellipse {
            center: [x, y],
            radii: [0.328 * gap, 0.185 * gap],
        };
        let mouth = Ellipse {
            center: [mx - s * gap * 0.054, my + c * gap * 0.054],
            radii: [
                gap * (width * 0.72).clamp(0.445, 0.63),
                gap * (height * 0.33).clamp(0.245, 0.37),
            ],
        };
        let read = |region: Ellipse, w, h| {
            let [cx, cy] = region.center;
            let [a, b] = region.radii;
            let dx = (a * c).hypot(b * s);
            let dy = (a * s).hypot(b * c);
            // One extra pixel is needed by the bilinear filter.
            if !(cx >= dx + 1. && cy >= dy + 1. && cx + dx < 1278. && cy + dy < 718.) {
                return None;
            }
            Some(masked(w, h, |u, v| {
                let x = cx - a * u * c - b * v * s;
                let y = cy - a * u * s + b * v * c;
                let i = (y as usize * 1280 + x as usize) * 4;
                let (fx, fy) = (x.fract(), y.fract());
                let source = &frame.bgra;
                std::array::from_fn(|k| {
                    let j = i + (2 - k);
                    let top = source[j] as f32 * (1. - fx) + source[j + 4] as f32 * fx;
                    let bottom = source[j + 5120] as f32 * (1. - fx) + source[j + 5124] as f32 * fx;
                    (top + (bottom - top) * fy + 0.5) as u8
                })
            }))
        };
        // Mirror both the order and the samples to match Pose.
        Some(Self([
            read(eye(rx, ry), 128, 80)?,
            read(eye(lx, ly), 128, 80)?,
            read(mouth, 192, 120)?,
        ]))
    }

    pub fn paint(&self, target: &mut Pixmap, layout: Layout, head: Transform, turn: Pose) {
        let paint = PixmapPaint {
            quality: FilterQuality::Bilinear,
            ..Default::default()
        };
        for (i, (image, slot)) in self.0.iter().zip(layout.0).enumerate() {
            let [cx, cy, width, height] = slot.map(f32::from);
            let side = [-1., 1., 0.][i];
            let w = width * (1. - 0.11 * (side * turn.yaw).max(0.));
            let x = cx + turn.yaw * 24. - 0.06 * (cx - 256.) * turn.yaw.abs();
            let y = cy + turn.pitch * 17.;
            let local = Transform::from_row(
                w / image.width() as f32,
                0.,
                0.,
                height / image.height() as f32,
                x - w * 0.5,
                y - height * 0.5,
            );
            target.draw_pixmap(0, 0, image.as_ref(), &paint, head.pre_concat(local), None);
        }
    }
}

/// Transparent outside the ellipse, smoothly feathered just inside. Sampling
/// happens only for visible pixels. The result is premultiplied RGBA.
fn masked(w: u32, h: u32, sample: impl Fn(f32, f32) -> [u8; 3]) -> Pixmap {
    let mut out = Pixmap::new(w, h).unwrap();
    for (i, p) in out.data_mut().as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let x = (i as u32 % w) as f32;
        let y = (i as u32 / w) as f32;
        let (u, v) = ((x * 2. + 1.) / w as f32 - 1., (y * 2. + 1.) / h as f32 - 1.);
        let d = u * u + v * v;
        if d >= 1. {
            continue;
        }
        let fade = ((1. - d) / 0.42).min(1.);
        let alpha = (fade * fade * (3. - 2. * fade) * 255. + 0.5) as u16;
        let [r, g, b] = sample(u, v).map(|c| ((c as u16 * alpha + 127) / 255) as u8);
        *p = [r, g, b, alpha as u8];
    }
    out
}
