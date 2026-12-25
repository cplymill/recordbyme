//! A pointer's hotspot, not the center of its bitmap, follows the recorded point.
use super::{
    assets, media,
    model::{CursorPoint, Edit, Pointer},
    motion::{Rect, clicking, cursor_at},
    paint,
};
use std::{collections::HashMap, path::Path};
use tiny_skia::{Color, PathBuilder, Pixmap, PixmapPaint, Transform};

struct Sprite {
    pix: Pixmap,
    hot: [f32; 2],
}

#[cfg(test)]
use tiny_skia::IntRect;

#[cfg(test)]
fn trim(pix: Pixmap, hot: [f32; 2]) -> Option<Sprite> {
    let (w, h) = (pix.width(), pix.height());
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
    for (i, p) in pix.pixels().iter().enumerate() {
        if p.alpha() == 0 {
            continue;
        }
        let (x, y) = (i as u32 % w, i as u32 / w);
        x0 = x0.min(x);
        y0 = y0.min(y);
        x1 = x1.max(x + 1);
        y1 = y1.max(y + 1);
    }
    let rect = IntRect::from_ltrb(x0 as i32, y0 as i32, x1 as i32, y1 as i32)?;
    let pix = pix.clone_rect(rect)?;
    let hot = [
        ((hot[0] * w as f32 - x0 as f32) / pix.width() as f32).clamp(0., 1.),
        ((hot[1] * h as f32 - y0 as f32) / pix.height() as f32).clamp(0., 1.),
    ];
    Some(Sprite { pix, hot })
}

// Legacy style IDs are part of the saved project format. Artwork, palettes
// and pointer tips below use a shared 64-unit grid. The fill has a contrasting
// outer rim so the pointer stays legible over both light and dark footage.
fn bundled(style: &str, kind: &str) -> Option<Sprite> {
    let (body, rim, detail, arrow) = match style {
        "macos" => (
            "#142039",
            "#fbfcff",
            "#83d9ff",
            "M6 4L54 38 34 40 41 56 29 61 22 43 7 56Z",
        ),
        "tahoe" => (
            "#52edc2",
            "#081a31",
            "#073d44",
            "M5 4L55 33Q57 35 54 36L32 41 18 59Q16 61 15 58Z",
        ),
        "tahoe-inverted" => ("#ff695f", "#2c1230", "#fff3de", "M5 4L56 31 33 37 27 60Z"),
        "figma" => ("#ffffff", "#17203b", "#ffffff", "M5 4L56 33 26 36 14 60Z"),
        _ => (
            "#f9fcff",
            "#101b33",
            "#0c9085",
            "M5 4L53 37Q55 39 52 39H34L42 55 29 61 21 43 7 55Z",
        ),
    };
    let (shape, accent, tip) = match kind {
        "pointer" => (
            "M18 33V10a5 5 0 0 1 10 0v13a5 5 0 0 1 10 0v3a5 5 0 0 1 10 0v4q10-4 10 7v5q0 9-8 17H24L7 37q-4-10 6-8Z",
            "M28 23V32M38 26V33M48 30V35",
            [23., 3.],
        ),
        "open-hand" => (
            "M14 35V17a5 5 0 0 1 10 0v8V10a5 5 0 0 1 10 0v15V12a5 5 0 0 1 10 0v15l2-8q3-8 10-3 2 2 1 8l-3 20q-1 8-7 15H22L6 37q-3-9 6-5Z",
            "M24 26V31M34 25V30M44 27V32",
            [32., 32.],
        ),
        "closed-hand" => (
            "M11 30v-8a6 6 0 0 1 12-3q1-10 11-5 2 1 2 5 7-7 12 3 10-3 10 8v8L48 54H22L7 39q-5-9 4-9Z",
            "M12 30H26Q31 35 21 39M23 20V25M36 20V26M48 23V29",
            [32., 32.],
        ),
        "text" => (
            "M14 5H50V15H38V49H50V59H14V49H26V15H14Z",
            "M26 32H38",
            [32., 32.],
        ),
        "not-allowed" => (
            "M58 32a26 26 0 1 1-52 0 26 26 0 1 1 52 0M16 28A16.5 16.5 0 0 0 36 48ZM28 16A16.5 16.5 0 0 1 48 36Z",
            "M18 18L46 46",
            [32., 32.],
        ),
        "resize-ew" | "resize-ns" => (
            "M4 32L22 14V26H42V14L60 32 42 50V38H22V50Z",
            "M26 32H38",
            [32., 32.],
        ),
        "crosshair" => (
            "M27 5H37V22H27ZM27 42H37V59H27ZM5 27H22V37H5ZM42 27H59V37H42Z",
            "M31 32H33",
            [32., 32.],
        ),
        _ => (
            arrow,
            match style {
                "macos" => "M15 22V36L23 32",
                "tahoe" => "M16 20L22 39 30 33",
                "tahoe-inverted" => "M17 17L28 34",
                "figma" => "",
                _ => "M15 22V36L24 31",
            },
            [3., 2.],
        ),
    };
    let rotate = if kind == "resize-ns" { 90 } else { 0 };
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64">
        <g transform="rotate({rotate} 32 32)" stroke-linejoin="round" stroke-linecap="round">
          <path d="{shape}" fill="{body}" fill-rule="evenodd" stroke="{rim}" stroke-width="4.4"/>
          <path d="{accent}" stroke="{detail}" stroke-width="3.2" fill="none"/>
        </g>
    </svg>"#
    );
    let tree = resvg::usvg::Tree::from_str(&svg, &resvg::usvg::Options::default()).ok()?;
    let mut pix = Pixmap::new(512, 512)?;
    resvg::render(&tree, Transform::from_scale(8., 8.), &mut pix.as_mut());
    Some(Sprite {
        pix,
        hot: tip.map(|coord| coord / 64.),
    })
}

fn custom(style: &str) -> bool {
    style.starts_with("data:image/") || media::extension_is(Path::new(style), media::IMAGES)
}

fn sprite(style: &str, kind: &str) -> Option<Sprite> {
    if custom(style) {
        return Some(Sprite {
            pix: assets::decode_image(style).ok()?,
            hot: [0.1, 0.1],
        });
    }
    if style != "dot" {
        return bundled(style, kind);
    }
    let mut pix = Pixmap::new(112, 112)?;
    let path = PathBuilder::from_circle(56., 56., 26.)?;
    paint::fill(&mut pix, &path, Color::WHITE);
    paint::stroke(
        &mut pix,
        &path,
        paint::alpha(paint::color("#0f172a"), 0.88),
        10.,
    );
    Some(Sprite {
        pix,
        hot: [0.5, 0.5],
    })
}

// All pointers use the same grid. Cropping alone must not enlarge the cursor.
fn pointer_height(size: f32, width: f32, zoom: f32) -> f32 {
    (28. * size.clamp(0.5, 10.) * (width / 1920.) * zoom).max(1.)
}

fn click_effect(canvas: &mut Pixmap, p: &Pointer, center: (f32, f32), size: f32, age: f64) {
    let t = (age - p.cursor_click_bounce_duration.clamp(10., 3000.) * 0.5)
        / p.cursor_click_effect_duration_ms.clamp(10., 4000.);
    if !(0.0..1.0).contains(&t) || p.cursor_click_effect == "none" {
        return;
    }
    let (x, y) = center;
    let t = t as f32;
    let scale = p.cursor_click_effect_scale.clamp(0.1, 5.);
    let color = paint::alpha(
        paint::color(&p.cursor_click_effect_color),
        p.cursor_click_effect_opacity.clamp(0., 1.),
    );
    let mut ring = |radius: f32, alpha: f32, width: f32| {
        if let Some(path) = PathBuilder::from_circle(x, y, radius) {
            paint::stroke(canvas, &path, paint::alpha(color, alpha), width);
        }
    };
    let base = (size * 0.55 * scale).max(12.);
    let line = (size * 0.08).max(2.);
    let alpha = 1. - t;
    match p.cursor_click_effect.as_str() {
        "ripple" => {
            let fade = alpha.powi(3);
            ring(
                ((1. - fade) * size * 1.95 * scale).max(0.5),
                fade * 0.6,
                (2. * fade).max(1.),
            );
        }
        "spotlight" => {
            let radius = base + t * size * scale;
            ring(radius, alpha * 0.28, (line * 0.68).max(1.25));
            ring(
                (base * 0.72).max(radius * 0.76),
                alpha * 0.5,
                (line * 0.75).max(1.5),
            );
        }
        "echo" => {
            let radius = base + t * size * 1.22 * scale;
            ring(radius, alpha * 0.72, line);
            ring(
                (base * 0.58).max(radius * 0.62),
                alpha * 0.42,
                (line * 0.72).max(1.4),
            );
            if let Some(path) = PathBuilder::from_circle(x, y, (base * 0.18).max(3.)) {
                paint::fill(canvas, &path, paint::alpha(color, alpha * 0.14));
            }
        }
        _ => {}
    }
}

const KINDS: [&str; 9] = [
    "arrow",
    "pointer",
    "text",
    "resize-ew",
    "resize-ns",
    "open-hand",
    "closed-hand",
    "not-allowed",
    "crosshair",
];

pub(super) fn verify_assets() -> super::Result<()> {
    for style in ["windows11", "macos", "tahoe", "tahoe-inverted", "figma"] {
        let kinds = if style == "figma" {
            &KINDS[..1]
        } else {
            &KINDS[..]
        };
        for &kind in kinds {
            if !bundled(style, kind)
                .is_some_and(|sprite| sprite.pix.pixels().iter().any(|p| p.alpha() > 100))
            {
                return Err(format!("Could not render the {style} {kind} cursor."));
            }
        }
    }
    Ok(())
}

#[derive(Default)]
pub struct Cursors {
    style: String,
    images: HashMap<String, Sprite>,
}
impl Cursors {
    pub fn draw(
        &mut self,
        canvas: &mut Pixmap,
        points: &[CursorPoint],
        ms: f64,
        edit: &Edit,
        source: Rect,
        target: Rect,
    ) {
        let p = &edit.pointer;
        if !p.show_cursor || points.is_empty() {
            return;
        }
        if self.style != p.cursor_style {
            self.images.clear();
            self.style = p.cursor_style.clone();
        }
        let last = points.last().unwrap().time_ms;
        let ms = if p.loop_cursor && last > 0. && ms > last {
            ms % last
        } else {
            ms
        };
        let i = points
            .partition_point(|v| v.time_ms <= ms)
            .saturating_sub(1);
        let point = &points[i];
        let project = |cx: f32, cy: f32| {
            (
                target.x + (cx - source.x) * target.w / source.w,
                target.y + (cy - source.y) * target.h / source.h,
            )
        };
        let Some(at) = cursor_at(points, ms, p) else {
            return;
        };
        let (x, y) = project(at.cx, at.cy);
        if x < target.x || x > target.x + target.w || y < target.y || y > target.y + target.h {
            return;
        }
        let zoom = edit.crop_region.width / source.w;
        let size = pointer_height(p.cursor_size, target.w, zoom);
        let mut diameter = size;
        if let Some(click) = points[..=i]
            .iter()
            .rev()
            .take_while(|pt| ms - pt.time_ms <= 5500.)
            .find(|pt| clicking(pt))
        {
            let ago = (ms - click.time_ms).max(0.);
            let bounce =
                (ago / p.cursor_click_bounce_duration.clamp(10., 3000.)).clamp(0., 1.) as f32;
            diameter *= (1.
                - (bounce * std::f32::consts::PI).sin()
                    * p.cursor_click_bounce.clamp(0., 6.)
                    * 0.08)
                .max(0.72);
            let (cx, cy) = project(click.cx, click.cy);
            if (target.x..=target.x + target.w).contains(&cx)
                && (target.y..=target.y + target.h).contains(&cy)
            {
                click_effect(canvas, p, (cx, cy), size, ago);
            }
        }
        let uploaded = custom(&self.style);
        let kind = if !uploaded
            && !matches!(self.style.as_str(), "dot" | "figma")
            && KINDS.contains(&point.cursor_type.as_str())
        {
            point.cursor_type.as_str()
        } else {
            "arrow"
        };
        if !self.images.contains_key(kind)
            && let Some(img) = sprite(&self.style, kind).or_else(|| bundled("tahoe", "arrow"))
        {
            self.images.insert(kind.into(), img);
        }
        let Some(img) = self.images.get(kind) else {
            return;
        };
        let (w, h) = (img.pix.width() as f32, img.pix.height() as f32);
        let factor = diameter / if uploaded { w.max(h) } else { h };
        let prev = cursor_at(points, (ms - 15.).max(0.), p).unwrap_or(at);
        let (px, py) = project(prev.cx, prev.cy);
        let angle = ((x - px) * p.cursor_sway.clamp(0., 2.) * 0.35).clamp(-20., 20.);
        let blur = p.cursor_motion_blur.clamp(0., 2.) * 0.45;
        let count = if (x - px).hypot(y - py) * blur > 1.5 {
            4
        } else {
            1
        };
        for j in (0..count).rev() {
            let a = j as f32 / count as f32 * blur;
            let transform = Transform::from_translate(-img.hot[0] * w, -img.hot[1] * h)
                .post_scale(factor, factor)
                .post_rotate(angle)
                .post_translate(x + (px - x) * a, y + (py - y) * a);
            canvas.draw_pixmap(
                0,
                0,
                img.pix.as_ref(),
                &PixmapPaint {
                    opacity: if j == 0 { 0.95 } else { 0.11 },
                    quality: tiny_skia::FilterQuality::Bilinear,
                    ..Default::default()
                },
                transform,
                None,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pointer_hotspots_and_clicks_follow_recorded_coordinates() {
        for (kind, hot) in [
            ("arrow", [3., 2.]),
            ("pointer", [23., 3.]),
            ("resize-ew", [32., 32.]),
            ("resize-ns", [32., 32.]),
            ("not-allowed", [32., 32.]),
            ("text", [32., 32.]),
        ] {
            assert_eq!(
                bundled("windows11", kind).unwrap().hot.map(|v| v * 64.),
                hot
            );
        }
        let mut e = Edit::default();
        e.pointer.cursor_style = "windows11".into();
        let mut cursors = Cursors::default();
        let target = Rect::new(20., 0., 640., 360.);
        for (crop, zoom) in [(1., 1.), (0.5, 1.), (0.5, 2.)] {
            e.crop_region.width = crop;
            e.crop_region.height = crop;
            let width = crop / zoom;
            let region = Rect::new(0.5 - width * 0.5, 0.5 - width * 0.5, width, width);
            // Click at 25% of the visible video width and at half its height.
            let point = CursorPoint {
                cx: 0.5 - width * 0.25,
                cy: 0.5,
                interaction_type: "click".to_owned(),
                ..Default::default()
            };
            let mut canvas = Pixmap::new(680, 360).unwrap();
            cursors.draw(&mut canvas, &[point], 0., &e, region, target);
            let first = canvas.pixels().iter().position(|p| p.alpha() > 70).unwrap();
            let visible = trim(canvas, [0., 0.]).unwrap();
            let expected = 28. * zoom;
            assert!(
                (visible.pix.height() as f32 - expected).abs() <= 2.,
                "crop {crop} zoom {zoom} height {}",
                visible.pix.height()
            );
            let (x, y) = (first % 680, first / 680);
            assert!(
                (180..=185).contains(&x) && (180..=184).contains(&y),
                "tip at {x}/{y}"
            );
        }
    }

    #[test]
    fn single_pointers_and_click_animation() {
        let minimal = bundled("figma", "arrow").unwrap();
        assert!(minimal.hot[0] < 0.2 && minimal.hot[1] < 0.2);
        let dot = sprite("dot", "arrow").unwrap();
        assert_eq!(dot.pix.pixel(56, 56).unwrap().red(), 255);
        assert_eq!(dot.hot, [0.5, 0.5]);
        for effect in ["spotlight", "ripple", "echo"] {
            let p = Pointer {
                cursor_click_effect: effect.into(),
                cursor_click_bounce_duration: 350.,
                cursor_click_effect_duration_ms: 600.,
                ..Default::default()
            };
            let at = |ms| {
                let mut canvas = Pixmap::new(320, 320).unwrap();
                click_effect(&mut canvas, &p, (160., 160.), 48., ms);
                canvas.pixels().iter().any(|p| p.alpha() > 0)
            };
            assert!(!at(150.));
            assert!(at(350.));
            assert!(!at(775.));
        }
    }

    #[test]
    fn real_pointer_assets_render() {
        verify_assets().unwrap();
    }
}
