//! Premultiplied RGBA drawing primitives shared by playback and export.
use super::motion::Rect;
use tiny_skia::{
    Color, FillRule, FilterQuality, LineCap, LineJoin, Mask, Paint, Path, PathBuilder, Pixmap,
    PixmapPaint, PixmapRef, Stroke, Transform,
};

pub fn color(value: &str) -> Color {
    let v = value.trim();
    if v.starts_with("rgb")
        && let Some((_, tail)) = v.split_once('(')
    {
        let mut parts = tail
            .trim_end_matches(')')
            .split(',')
            .map(|s| s.trim().parse::<f32>().unwrap_or_default());
        return Color::from_rgba8(
            parts.next().unwrap_or_default() as u8,
            parts.next().unwrap_or_default() as u8,
            parts.next().unwrap_or_default() as u8,
            (parts.next().unwrap_or(1.) * 255.) as u8,
        );
    }
    let Some(s) = v.strip_prefix('#').filter(|s| s.is_ascii()) else {
        return Color::TRANSPARENT;
    };
    let Ok(n) = u32::from_str_radix(s, 16) else {
        return Color::TRANSPARENT;
    };
    let [a, b, c, d] = n.to_be_bytes();
    match s.len() {
        3 => Color::from_rgba8(c * 17, (d >> 4) * 17, (d & 15) * 17, 255),
        4 => Color::from_rgba8((c >> 4) * 17, (c & 15) * 17, (d >> 4) * 17, (d & 15) * 17),
        6 => Color::from_rgba8(b, c, d, 255),
        8 => Color::from_rgba8(a, b, c, d),
        _ => Color::TRANSPARENT,
    }
}

pub fn alpha(mut c: Color, opacity: f32) -> Color {
    c.set_alpha((c.alpha() * opacity).clamp(0., 1.));
    c
}
pub fn rounded(r: Rect, radius: f32) -> Option<Path> {
    let a = radius.max(0.).min(r.w.min(r.h) * 0.5);
    let (x, y, right, bottom) = (r.x, r.y, r.x + r.w, r.y + r.h);
    if a < 0.1 {
        return Some(PathBuilder::from_rect(tiny_skia::Rect::from_xywh(
            x, y, r.w, r.h,
        )?));
    }
    let b = 0.44771525 * a;
    let mut p = PathBuilder::new();
    p.move_to(x + a, y);
    p.line_to(right - a, y);
    p.cubic_to(right - b, y, right, y + b, right, y + a);
    p.line_to(right, bottom - a);
    p.cubic_to(right, bottom - b, right - b, bottom, right - a, bottom);
    p.line_to(x + a, bottom);
    p.cubic_to(x + b, bottom, x, bottom - b, x, bottom - a);
    p.line_to(x, y + a);
    p.cubic_to(x, y + b, x + b, y, x + a, y);
    p.close();
    p.finish()
}
pub fn fill(canvas: &mut Pixmap, path: &Path, c: Color) {
    if c.alpha() <= 0. {
        return;
    }
    let mut paint = Paint::default();
    paint.set_color(c);
    canvas.fill_path(path, &paint, FillRule::Winding, Transform::identity(), None);
}
pub fn panel(canvas: &mut Pixmap, r: Rect, radius: f32, c: Color) {
    if let Some(path) = rounded(r, radius) {
        fill(canvas, &path, c)
    }
}
pub fn stroke(canvas: &mut Pixmap, path: &Path, c: Color, width: f32) {
    let mut paint = Paint::default();
    paint.set_color(c);
    canvas.stroke_path(
        path,
        &paint,
        &Stroke {
            width: width.max(0.4),
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            ..Default::default()
        },
        Transform::identity(),
        None,
    )
}

pub fn shadow(canvas: &mut Pixmap, r: Rect, radius: f32, strength: f32) {
    if strength <= 0. {
        return;
    }
    let spread = (canvas.width().min(canvas.height()) as f32 * 0.035).max(1.);
    for n in (1..=10).rev() {
        let f = n as f32 / 10.;
        let amount = spread * f * f;
        let clip = Rect::new(
            r.x - amount,
            r.y - amount + spread * 0.35,
            r.w + amount * 2.,
            r.h + amount * 2.,
        );
        panel(
            canvas,
            clip,
            radius + amount,
            alpha(Color::BLACK, 0.15 * strength.min(1.) * (1.1 - f)),
        );
    }
}
pub fn mask(size: [u32; 2], r: Rect, radius: f32) -> Option<Mask> {
    let mut value = Mask::new(size[0], size[1])?;
    value.fill_path(
        &rounded(r, radius)?,
        FillRule::Winding,
        true,
        Transform::identity(),
    );
    Some(value)
}

/// Map a source rectangle measured in pixels to an output rectangle. A
/// negative horizontal scale mirrors the image around the destination center.
pub fn blit(
    canvas: &mut Pixmap,
    src: PixmapRef<'_>,
    from: Rect,
    to: Rect,
    clip: Option<&Mask>,
    mirror: bool,
) {
    if from.w <= 0. || from.h <= 0. || to.w <= 0. || to.h <= 0. {
        return;
    }
    let sx = to.w / from.w * if mirror { -1. } else { 1. };
    let sy = to.h / from.h;
    let x = to.x + if mirror { to.w } else { 0. } - from.x * sx;
    let y = to.y - from.y * sy;
    let transform = Transform::from_row(sx, 0., 0., sy, x, y);
    canvas.draw_pixmap(
        0,
        0,
        src,
        &PixmapPaint {
            quality: FilterQuality::Bilinear,
            ..Default::default()
        },
        transform,
        clip,
    );
}
pub fn image(canvas: &mut Pixmap, src: PixmapRef<'_>, to: Rect) {
    let from = Rect::canvas([src.width(), src.height()]);
    blit(canvas, src, from, to, None, false);
}

pub fn blur(pixels: &mut Pixmap, rect: Rect, radius: f32) {
    let (w, h) = (pixels.width(), pixels.height());
    let x = (rect.x.floor() as u32).min(w);
    let y = (rect.y.floor() as u32).min(h);
    let right = ((rect.x + rect.w).ceil() as u32).min(w);
    let bottom = ((rect.y + rect.h).ceil() as u32).min(h);
    if x >= right || y >= bottom || radius <= 0. {
        return;
    }
    let width = (right - x) as usize * 4;
    let stride = w as usize * 4;
    let mut patch = image::RgbaImage::new(right - x, bottom - y);
    let start = (y as usize * stride) + (x as usize * 4);
    for (from, to) in pixels.data()[start..]
        .chunks(stride)
        .zip(patch.as_mut().chunks_exact_mut(width))
    {
        to.copy_from_slice(&from[..width]);
    }
    let patch = image::imageops::fast_blur(&patch, radius.clamp(0.5, 128.));
    for (to, from) in pixels.data_mut()[start..]
        .chunks_mut(stride)
        .zip(patch.as_raw().chunks_exact(width))
    {
        to[..width].copy_from_slice(from);
    }
}

pub fn arrow(canvas: &mut Pixmap, rect: Rect, direction: &str, width: f32, c: Color) {
    let (cx, cy) = rect.center();
    let dx = if direction.contains("left") {
        -1.
    } else if direction.contains("right") {
        1.
    } else {
        0.
    };
    let dy = if direction.contains("up") {
        -1.
    } else if direction.contains("down") {
        1.
    } else {
        0.
    };
    let len = (dx * rect.w).hypot(dy * rect.h);
    if len < 1. {
        return;
    }
    let (u, v) = (dx * rect.w / len, dy * rect.h / len);
    let (x, y) = (cx + u * len * 0.43, cy + v * len * 0.43);
    let head = (width * 4.5).min(len * 0.4).max(len * 0.12);
    let mut path = PathBuilder::new();
    path.move_to(cx - u * len * 0.43, cy - v * len * 0.43);
    path.line_to(x, y);
    path.move_to(x - (u + v * 0.8) * head, y - (v - u * 0.8) * head);
    path.line_to(x, y);
    path.line_to(x - (u - v * 0.8) * head, y - (v + u * 0.8) * head);
    if let Some(p) = path.finish() {
        stroke(canvas, &p, c, width)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn clips_blur_on_last_row_and_mirrors_crop() {
        let mut src = Pixmap::new(4, 2).unwrap();
        src.fill(Color::WHITE);
        panel(&mut src, Rect::new(0., 0., 2., 2.), 0., Color::BLACK);
        let mut out = Pixmap::new(4, 2).unwrap();
        let r = Rect::canvas([4, 2]);
        blit(&mut out, src.as_ref(), r, r, None, true);
        assert_eq!(out.pixel(0, 1).unwrap().red(), 255);
        assert_eq!(out.pixel(3, 1).unwrap().red(), 0);
        let mut flipped = Pixmap::new(2, 2).unwrap();
        blit(
            &mut flipped,
            src.as_ref(),
            Rect::new(1., 0., 2., 2.),
            Rect::canvas([2, 2]),
            None,
            true,
        );
        assert_eq!(flipped.pixel(0, 0).unwrap().red(), 255);
        assert_eq!(flipped.pixel(1, 0).unwrap().red(), 0);
        blur(&mut out, Rect::new(1., 0., 8., 4.), 2.);
        assert_eq!(out.pixel(0, 0).unwrap().red(), 255);
        assert!(out.pixel(2, 1).unwrap().red() > 0);
        assert_eq!(color("#f42"), color("#FF4422"));
        assert_eq!(color("#⚡"), Color::TRANSPARENT);
    }
}
