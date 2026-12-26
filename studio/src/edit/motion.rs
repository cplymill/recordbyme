//! Frame geometry and motion are functions of time, independent of the order
//! in which the user scrubs, the preview refresh rate and the export codec.
use super::{media::Info, model::*, timeline::Map};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}
impl Rect {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }
    pub fn canvas([w, h]: [u32; 2]) -> Self {
        Self::new(0., 0., w as f32, h as f32)
    }
    pub fn center(self) -> (f32, f32) {
        (self.x + self.w * 0.5, self.y + self.h * 0.5)
    }
    pub fn sub(self, c: &Crop) -> Self {
        Self::new(
            self.x + c.x * self.w,
            self.y + c.y * self.h,
            self.w * c.width,
            self.h * c.height,
        )
    }
    pub fn fit(self, ratio: f32, cover: bool) -> Self {
        let (cx, cy) = self.center();
        let w = if cover {
            self.w.max(self.h * ratio)
        } else {
            self.w.min(self.h * ratio)
        };
        let h = w / ratio;
        Self::new(cx - w / 2., cy - h / 2., w, h)
    }
}

pub fn ratio(value: &str) -> Option<f32> {
    let (a, b) = value.split_once(':')?;
    let a = a.parse::<u32>().ok()?;
    let b = b.parse::<u32>().ok()?;
    if a == 0 || b == 0 {
        return None;
    }
    Some((a as f32 / b as f32).clamp(0.01, 100.))
}
fn even(n: f32) -> u32 {
    ((n / 2.).floor() as u32).clamp(1, 8192) * 2
}
impl Edit {
    pub fn dimensions(&self, source: &Info, preview: Option<[u32; 2]>) -> [u32; 2] {
        let (w, h) = (source.width as f32, source.height as f32);
        let (w, h) = if let Some(r) = ratio(&self.aspect_ratio) {
            let (a, b) = (w.max(h), w.min(h));
            let bounds = if r >= 1. {
                Rect::new(0., 0., a, b)
            } else {
                Rect::new(0., 0., b, a)
            };
            let fit = bounds.fit(r, false);
            (fit.w, fit.h)
        } else {
            (w * self.crop_region.width, h * self.crop_region.height)
        };
        let scale = if let Some([pw, ph]) = preview {
            (pw as f32 / w).min(ph as f32 / h).min(1.)
        } else if self.output.export_format == "gif" {
            let max: f32 = match self.output.gif_size_preset.as_str() {
                "original" => 16384.,
                "large" => 1280.,
                _ => 800.,
            };
            (max / w.max(h)).min(1.)
        } else {
            match self.output.export_quality.as_str() {
                "medium" => 0.6,
                "good" => 0.75,
                "high" => 0.9,
                _ => 1.,
            }
        };
        [even(w * scale), even(h * scale)]
    }
    pub fn layout(&self, size: [u32; 2], source: &Info) -> Rect {
        let screen = Rect::canvas(size);
        let crop = &self.crop_region;
        let p = &self.padding;
        let left = p.left.clamp(0., 100.) * 0.002;
        let top = p.top.clamp(0., 100.) * 0.002;
        let inner = Rect::new(
            screen.w * left,
            screen.h * top,
            screen.w * (1. - left - p.right.clamp(0., 100.) * 0.002),
            screen.h * (1. - top - p.bottom.clamp(0., 100.) * 0.002),
        );
        let mut r = inner.fit(
            source.width as f32 * crop.width / (source.height as f32 * crop.height),
            false,
        );
        if !p.linked {
            r.y = (screen.h - r.h) * (0.5 + (p.top - p.bottom).clamp(-250., 250.) / 500.)
        }
        // Use the same whole destination pixels for the screen, the cursor
        // and pointer hit tests. The source crop and zoom remain subpixel.
        let x = r.x.round().clamp(0., screen.w - 1.);
        let y = r.y.round().clamp(0., screen.h - 1.);
        let right = (r.x + r.w).round().clamp(x + 1., screen.w);
        let bottom = (r.y + r.h).round().clamp(y + 1., screen.h);
        Rect::new(x, y, right - x, bottom - y)
    }
}

impl Webcam {
    pub fn placement(&self, size: [u32; 2], zoom: f32) -> Rect {
        let screen = Rect::canvas(size);
        let base = screen.w.min(screen.h);
        let margin = (self.margin.clamp(0., 96.) * screen.w / 1920.).min(base * 0.3);
        let zoom = if self.react_to_zoom { zoom.max(1.) } else { 1. };
        let side = |v: f32| (base * v.clamp(10., 100.) / (100. * zoom)).min(base - 2. * margin);
        let (w, h) = (side(self.width), side(self.height));
        let (x, y) = match self.position_preset.as_str() {
            "top-left" => (0., 0.),
            "top-center" => (0.5, 0.),
            "top-right" => (1., 0.),
            "center-left" => (0., 0.5),
            "center" => (0.5, 0.5),
            "center-right" => (1., 0.5),
            "bottom-left" => (0., 1.),
            "bottom-center" => (0.5, 1.),
            "bottom-right" => (1., 1.),
            _ => (self.position_x.clamp(0., 1.), self.position_y.clamp(0., 1.)),
        };
        Rect::new(
            margin + (screen.w - 2. * margin - w) * x,
            margin + (screen.h - 2. * margin - h) * y,
            w,
            h,
        )
    }
}
impl Annotation {
    pub fn placement(&self, size: [u32; 2]) -> Rect {
        let screen = Rect::canvas(size);
        let w = self.size.width.clamp(0.1, 200.) * screen.w / 100.;
        let h = self.size.height.clamp(0.1, 200.) * screen.h / 100.;
        Rect::new(
            self.position.x.clamp(-100., 200.) * screen.w / 100. - w / 2.,
            self.position.y.clamp(-100., 200.) * screen.h / 100. - h / 2.,
            w,
            h,
        )
    }
}

fn ease(t: f64, curve: &str) -> f32 {
    let x = t.clamp(0., 1.) as f32;
    match curve {
        "linear" => x,
        "smooth" => x * x * (3. - 2. * x),
        "glide" => x * x * x * (10. + x * (-15. + 6. * x)),
        "snappy" => 1. - (1. - x).powi(4),
        _ => {
            if x < 0.5 {
                4. * x * x * x
            } else {
                1. - (-2. * x + 2.).powi(3) / 2.
            }
        }
    }
}
fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}
pub fn clicking(p: &CursorPoint) -> bool {
    matches!(
        p.interaction_type.as_str(),
        "click" | "right-click" | "double-click" | "middle-click"
    )
}

pub fn cursor_at(points: &[CursorPoint], ms: f64, settings: &Pointer) -> Option<Focus> {
    if points.is_empty() {
        return None;
    }
    let last = points.last()?.time_ms;
    let ms = ms.max(0.);
    let now = if settings.loop_cursor && last > 0. && ms > last {
        ms % last
    } else {
        ms
    };
    let i = points
        .partition_point(|p| p.time_ms <= now)
        .saturating_sub(1);
    let current = &points[i];
    if current.cursor_type == "hidden" || now < current.time_ms {
        return None;
    }
    let mut target = Focus {
        cx: current.cx,
        cy: current.cy,
    };
    if let Some(b) = points.get(i + 1)
        && b.cursor_type != "hidden"
    {
        let t =
            ((now - current.time_ms) / (b.time_ms - current.time_ms).max(1.)).clamp(0., 1.) as f32;
        target.cx = mix(target.cx, b.cx, t);
        target.cy = mix(target.cy, b.cy, t);
    }
    let p = settings;
    let softness = p.cursor_smoothing.clamp(0., 1.);
    let radius = softness
        * 100.
        * (p.cursor_spring_mass_multiplier.clamp(0.25, 3.)
            / p.cursor_spring_stiffness_multiplier.clamp(0.25, 3.))
        .sqrt()
        * p.cursor_spring_damping_multiplier.clamp(0.25, 3.);
    if radius < 1. || clicking(current) {
        return Some(target);
    }
    let mut sum = 1.;
    for sample in points[..i].iter().rev().take(48) {
        let ago = (now - sample.time_ms) as f32;
        if ago > radius * 2.5 || sample.cursor_type == "hidden" {
            break;
        }
        let w = (-ago / radius).exp();
        target.cx += sample.cx * w;
        target.cy += sample.cy * w;
        sum += w;
        if clicking(sample) {
            break;
        }
    }
    target.cx /= sum;
    target.cy /= sum;
    Some(target)
}
#[derive(Clone, Copy, Debug)]
pub struct Camera {
    pub scale: f32,
    pub cx: f32,
    pub cy: f32,
}
impl Camera {
    const IDENTITY: Self = Self {
        scale: 1.,
        cx: 0.5,
        cy: 0.5,
    };
    fn blend(self, to: Self, t: f32) -> Self {
        Self {
            scale: mix(self.scale, to.scale, t),
            cx: mix(self.cx, to.cx, t),
            cy: mix(self.cy, to.cy, t),
        }
    }
    pub fn region(self) -> Crop {
        let side = 1. / self.scale;
        Crop {
            x: (self.cx - side / 2.).clamp(0., 1. - side),
            y: (self.cy - side / 2.).clamp(0., 1. - side),
            width: side,
            height: side,
        }
    }
}

impl Motion {
    /// Measure the visible transform over a single frame on the output clock.
    /// A zoom about an off-center subject already includes its translation.
    pub fn shutter_ms(&self, a: Camera, b: Camera, target: Rect, fps: f64) -> f64 {
        let tuning = &self.zoom_motion_blur_tuning;
        let zoom = (b.scale / a.scale).ln().abs() * fps as f32;
        let location = |v: Camera| {
            let r = v.region();
            (
                (0.5 - r.x) * v.scale * target.w,
                (0.5 - r.y) * v.scale * target.h,
            )
        };
        let (x, y) = location(a);
        let (u, v) = location(b);
        let pan = (x - u).hypot(y - v) * fps as f32;
        if zoom == 0. && pan == 0. {
            return 0.;
        }
        let factor = if zoom > tuning.zoom_velocity_threshold.clamp(0., 0.4) {
            tuning.max_radial_blur_strength.clamp(0., 1.5)
        } else if pan > tuning.pan_velocity_threshold.clamp(0., 240.) {
            tuning.max_directional_blur_px.clamp(0., 96.)
                / BlurTuning::default().max_directional_blur_px
        } else {
            0.
        };
        let strength = (self.zoom_motion_blur.clamp(0., 2.) * factor
            + self.zoom_temporal_motion_blur.clamp(0., 2.))
        .min(3.);
        let fraction = self
            .zoom_motion_blur_shutter_fraction
            .unwrap_or(0.5)
            .clamp(0., Self::MAX_SHUTTER);
        f64::from((fraction * strength).min(Self::MAX_SHUTTER)) * 1000. / fps
    }
}

pub fn camera(edit: &Edit, points: &[CursorPoint], timeline: f64, source: f64) -> Camera {
    let m = &edit.motion;
    let t = timeline;
    let at = |z: &Zoom| {
        let scale = [1.25, 1.5, 1.8, 2.2, 3.5, 5.][z.depth.clamp(1, 6) as usize - 1];
        let p = if z.mode == "auto" && !m.zoom_classic_mode {
            let k = m.camera_spring_stiffness_multiplier.clamp(0.25, 3.);
            let damp = m.camera_spring_damping_multiplier.clamp(0.25, 3.);
            let mass = m.camera_spring_mass_multiplier.clamp(0.25, 3.);
            let lag = m.zoom_smoothness.clamp(0., 1.) * 150. * damp * (mass / k).sqrt();
            cursor_at(points, source - lag as f64, &edit.pointer).unwrap_or_else(|| z.focus.clone())
        } else {
            z.focus.clone()
        };
        let crop = &edit.crop_region;
        Camera {
            scale,
            cx: ((p.cx - crop.x) / crop.width).clamp(0., 1.),
            cy: ((p.cy - crop.y) / crop.height).clamp(0., 1.),
        }
    };
    let z = &edit.zoom_regions;
    let next = z.partition_point(|r| r.span.start_ms <= t);
    let before = next.checked_sub(1).map(|i| &z[i]);
    let after = z.get(next);
    let connected = |a: &Zoom, b: &Zoom| {
        m.connect_zooms
            && b.span.start_ms - a.span.end_ms <= m.connected_zoom_gap_ms.clamp(0., 5000.)
    };
    if let (Some(a), Some(b)) = (before, after)
        && connected(a, b)
    {
        let length = m
            .connected_zoom_duration_ms
            .clamp(60., 4000.)
            .min(b.span.start_ms - a.span.start_ms);
        let start = a.span.end_ms.min(b.span.start_ms - length);
        if t >= start {
            return at(a).blend(
                at(b),
                ease(
                    (t - start) / (b.span.start_ms - start).max(1.),
                    &m.connected_zoom_easing,
                ),
            );
        }
    }
    if let Some(a) = before {
        let intro = m
            .zoom_in_duration_ms
            .clamp(1., 4000.)
            .min(a.span.duration());
        let overlap = m.zoom_in_overlap_ms.clamp(0., intro);
        let first = a.span.start_ms - overlap;
        let linked = next >= 2 && connected(&z[next - 2], a);
        if !linked && t < first + intro {
            return Camera::IDENTITY.blend(at(a), ease((t - first) / intro, &m.zoom_in_easing));
        }
        if t < a.span.end_ms {
            return at(a);
        }
        let out = m.zoom_out_duration_ms.clamp(1., 4000.);
        if t < a.span.end_ms + out {
            return at(a).blend(
                Camera::IDENTITY,
                ease((t - a.span.end_ms) / out, &m.zoom_out_easing),
            );
        }
    }
    if let Some(b) = after {
        let intro = m
            .zoom_in_duration_ms
            .clamp(1., 4000.)
            .min(b.span.duration());
        let start = b.span.start_ms - m.zoom_in_overlap_ms.clamp(0., intro);
        if t >= start {
            return Camera::IDENTITY.blend(at(b), ease((t - start) / intro, &m.zoom_in_easing));
        }
    }
    Camera::IDENTITY
}

pub fn suggest(edit: &mut Edit, points: &[CursorPoint]) -> usize {
    let map = Map::new(edit);
    let mut count = 0;
    let mut last = -5000.;
    let mut dwell = None;
    let explicit = points.iter().any(clicking);
    for p in points {
        if p.cursor_type == "hidden" {
            dwell = None;
            continue;
        }
        let trigger = if explicit {
            clicking(p)
        } else {
            let a = dwell.get_or_insert(p);
            if (a.cx - p.cx).hypot(a.cy - p.cy) > 0.02 || p.time_ms - a.time_ms > 2600. {
                dwell = Some(p);
                false
            } else {
                (450.0..=2600.).contains(&(p.time_ms - a.time_ms))
            }
        };
        if !trigger || p.time_ms - last < 2800. {
            continue;
        }
        let t = map.timeline_for_source(p.time_ms, false);
        let time = map.at_timeline(t);
        if time.clip.is_none() || (time.source - p.time_ms).abs() > 1. {
            continue;
        }
        if edit
            .add_zoom((t - 400.).max(0.), true, Focus { cx: p.cx, cy: p.cy })
            .is_ok()
        {
            last = p.time_ms;
            count += 1;
        }
    }
    count
}
