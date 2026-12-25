//! Scale the source in Rust, averaging zoom samples before a single masked
//! composite. Applying the mask per sample would darken antialiased edges.
use super::{Result, model::Motion, motion::Rect};
use fast_image_resize::{
    FilterType, PixelType, ResizeAlg, ResizeOptions, Resizer,
    images::{Image, ImageRef},
};
use tiny_skia::{Mask, Pixmap, PixmapRef};

// Normalize the legacy cosine exposure curve to a total of 256. Rounding
// cumulative weights symmetrically keeps constant colors exact, even at
// 61 samples. The largest channel sum is 255 * 256, safely inside u16.
fn weights(count: usize, amount: f32) -> [u16; Motion::MAX_SAMPLES] {
    let mut result = [0; Motion::MAX_SAMPLES];
    if count == 1 {
        result[0] = 256;
        return result;
    }
    let center = (count - 1) as f64 / 2.;
    let power = 1.2 + f64::from(amount.clamp(0., 2.)) * 0.45;
    let weight = |i: usize| {
        let distance = (center - i as f64).abs() / center.max(1.);
        0.22 + 0.78
            * (distance * std::f64::consts::FRAC_PI_2)
                .cos()
                .max(0.)
                .powf(power)
    };
    let total = (0..count).map(weight).sum::<f64>();
    let mut partial = 0.;
    let mut previous = 0;
    for i in 0..count / 2 {
        partial += weight(i);
        let rounded = (partial * 256. / total).round() as u16;
        result[i] = rounded - previous;
        result[count - 1 - i] = result[i];
        previous = rounded;
    }
    if count % 2 == 1 {
        result[count / 2] = 256 - 2 * previous;
    }
    result
}

#[derive(Default)]
pub struct Screen {
    scaler: Resizer,
    scaled: Vec<u8>,
    sum: Vec<u16>,
}

// The screen is always inside the canvas and aligned to pixel boundaries.
// Most of it is fully opaque, so copy those pixels without any resampling.
fn composite(canvas: &mut Pixmap, target: Rect, pixels: &[u8], mask: &Mask) {
    let stride = canvas.width() as usize;
    let left = target.x as usize;
    let top = target.y as usize;
    let w = target.w as usize;
    let start = top * stride + left;
    let rows = canvas.data_mut().as_chunks_mut::<4>().0[start..].chunks_mut(stride);
    let cover = mask.data()[start..].chunks(stride);
    for ((dest, coverage), src) in rows
        .zip(cover)
        .zip(pixels.as_chunks::<4>().0.chunks_exact(w))
    {
        for ((dst, &alpha), &rgba) in dest.iter_mut().zip(coverage).zip(src) {
            if alpha == 255 && rgba[3] == 255 {
                *dst = rgba;
            } else if alpha != 0 {
                // Multiply both the coverage and the premultiplied source
                // alpha before rounding, including the destination alpha.
                const FULL: u32 = 255 * 255;
                let a = u32::from(alpha);
                let inv = FULL - a * u32::from(rgba[3]);
                for (d, s) in dst.iter_mut().zip(rgba) {
                    *d = ((u32::from(s) * a * 255 + u32::from(*d) * inv + FULL / 2) / FULL) as u8;
                }
            }
        }
    }
}

impl Screen {
    pub fn draw(
        &mut self,
        canvas: &mut Pixmap,
        input: PixmapRef<'_>,
        regions: &[Rect],
        target: Rect,
        mask: &Mask,
        amount: f32,
    ) -> Result<()> {
        let w = target.w as u32;
        let h = target.h as u32;

        let count = regions.len();
        if !(1..=Motion::MAX_SAMPLES).contains(&count)
            || w == 0
            || h == 0
            || (target.x as u32).saturating_add(w) > canvas.width()
            || (target.y as u32).saturating_add(h) > canvas.height()
            || mask.width() != canvas.width()
            || mask.height() != canvas.height()
        {
            return Err("Invalid screen geometry.".into());
        }
        if regions == [Rect::new(0., 0., 1., 1.)] && w == input.width() && h == input.height() {
            composite(canvas, target, input.data(), mask);
            return Ok(());
        }
        let src = ImageRef::new(input.width(), input.height(), input.data(), PixelType::U8x4)
            .map_err(|e| e.to_string())?;
        let len = w as usize * h as usize * 4;
        self.scaled.resize(len, 0);
        if count > 1 {
            self.sum.resize(len, 0);
            self.sum.fill(0);
        }
        // Preserve the fractional source position, even for tiny zoom steps.
        let opts = ResizeOptions::new()
            .resize_alg(ResizeAlg::Interpolation(FilterType::Bilinear))
            .use_alpha(false);
        let (iw, ih) = (input.width() as f64, input.height() as f64);
        let mut dst = Image::from_slice_u8(w, h, &mut self.scaled, PixelType::U8x4)
            .map_err(|e| e.to_string())?;
        let weights = weights(count, amount);
        for (r, weight) in regions.iter().zip(weights) {
            let x = iw * r.x.max(0.) as f64;
            let y = ih * r.y.max(0.) as f64;
            let width = (iw * r.w as f64).min(iw - x);
            let height = (ih * r.h as f64).min(ih - y);
            if !width.is_finite() || !height.is_finite() || width <= 0. || height <= 0. {
                return Err("The video crop is empty.".into());
            }
            self.scaler
                .resize(&src, &mut dst, &opts.crop(x, y, width, height))
                .map_err(|e| e.to_string())?;
            if count > 1 {
                for (sum, &sample) in self.sum.iter_mut().zip(dst.buffer()) {
                    *sum += u16::from(sample) * weight;
                }
            }
        }
        if count > 1 {
            for (value, &sum) in dst.buffer_mut().iter_mut().zip(&self.sum) {
                *value = ((sum + 128) >> 8) as u8;
            }
        }
        composite(canvas, target, dst.buffer(), mask);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::paint;

    #[test]
    fn exposure_is_symmetric_and_bounded_for_every_legacy_sample_count() {
        for count in 1..=Motion::MAX_SAMPLES {
            for amount in [0., 0.35, 1., 2.] {
                let w = weights(count, amount);
                assert_eq!(w.iter().sum::<u16>(), 256);
                let sample = &w[..count];
                assert!(sample.iter().eq(sample.iter().rev()));
                assert!(sample.iter().all(|n| *n > 0));
                if count >= 3 {
                    assert!(sample[count / 2] > sample[0]);
                }
            }
        }
    }
    #[test]
    fn empty_crop_and_out_of_bounds_destinations_return_errors() {
        let mut s = Screen::default();
        let input = Pixmap::new(3, 3).unwrap();
        let mut out = input.clone();
        let target = Rect::canvas([3, 3]);
        let mask = paint::mask([3, 3], target, 0.).unwrap();
        let full = Rect::new(0., 0., 1., 1.);
        for (region, dst) in [
            (Rect::new(1., 0., 0., 1.), target),
            (full, Rect::new(2., 2., 3., 3.)),
        ] {
            assert!(
                s.draw(&mut out, input.as_ref(), &[region], dst, &mask, 0.35)
                    .is_err()
            );
        }
    }

    #[test]
    fn masked_copy_agrees_with_source_over_at_canvas_edges() {
        let (w, h) = (181, 101);
        let mut src = Pixmap::new(w - 4, h - 6).unwrap();
        for (i, pixel) in src.data_mut().as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let a = (i % 256) as u8;
            *pixel = [a, a / 2, a / 3, a];
        }
        let r = Rect::new(4., 6., (w - 4) as f32, (h - 6) as f32);
        let mask = paint::mask([w, h], r, 37.8).unwrap();
        let mut canvas = Pixmap::new(w, h).unwrap();
        canvas.fill(tiny_skia::Color::from_rgba8(170, 30, 224, 201));
        let mut expected = canvas.clone();
        expected.draw_pixmap(
            4,
            6,
            src.as_ref(),
            &Default::default(),
            tiny_skia::Transform::identity(),
            Some(&mask),
        );
        composite(&mut canvas, r, src.data(), &mask);
        let worst = expected
            .data()
            .iter()
            .zip(canvas.data())
            .map(|(a, b)| a.abs_diff(*b))
            .max()
            .unwrap();
        assert!(worst <= 2, "largest channel difference {worst}");
    }
    #[test]
    fn rounded_edges_keep_the_same_coverage_for_every_exposure() {
        let mut s = Screen::default();
        let mut input = Pixmap::new(64, 32).unwrap();
        input.fill(tiny_skia::Color::from_rgba8(70, 190, 225, 143));
        let target = Rect::new(7., 11., 64., 32.);
        let mask = paint::mask([83, 49], target, 11.).unwrap();
        let mut draw = |regions: &[Rect]| {
            let mut out = Pixmap::new(83, 49).unwrap();
            out.fill(tiny_skia::Color::WHITE);
            s.draw(&mut out, input.as_ref(), regions, target, &mask, 0.35)
                .unwrap();
            out
        };
        let all = Rect::new(0., 0., 1., 1.);
        let reference = draw(&[all]);
        let zoom = Rect::new(0.49, 0.01, 0.51, 0.51);
        for count in [1, 2, 3, 4, 6, 9, 13, 31, 61] {
            let got = draw(&[zoom; Motion::MAX_SAMPLES][..count]);
            assert!(got.data() == reference.data(), "samples {count}");
        }
        assert_eq!(reference.pixel(7, 11).unwrap().red(), 255);
        assert!(reference.pixel(31, 22).unwrap().red() < 200);
    }

    #[test]
    fn fractional_crops_move_smoothly_and_interpolate_at_pixel_centers() {
        let mut input = Pixmap::new(128, 24).unwrap();
        for (i, p) in input
            .data_mut()
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .enumerate()
        {
            let v = (i % 128) as u8;
            *p = [v * 2, v, 0, 255];
        }
        let target = Rect::new(3., 2., 91., 19.);
        let mask = paint::mask([97, 23], target, 0.).unwrap();
        let mut s = Screen::default();
        let mut out = Pixmap::new(97, 23).unwrap();
        for j in 0..=20 {
            let r = Rect::new(0.17 + j as f32 * 0.001, 0.25, 0.53, 0.5);
            s.draw(&mut out, input.as_ref(), &[r], target, &mask, 0.35)
                .unwrap();
            for i in 0..91 {
                let value = 128. * (r.x + (i as f32 + 0.5) * r.w / 91.) - 0.5;
                let p = out.pixel(i + 3, 8).unwrap();
                assert!((p.red() as f32 - 2. * value).abs() < 1.);
                assert!((p.green() as f32 - value).abs() < 1.);
                assert_eq!(p.alpha(), 255);
            }
        }
        let a = Rect::new(0.1, 0., 0.4, 1.);
        let b = Rect::new(0.5, 0., 0.4, 1.);
        s.draw(&mut out, input.as_ref(), &[a, b], target, &mask, 0.35)
            .unwrap();
        let p = out.pixel(48, 8).unwrap();
        assert!(p.red().abs_diff(127) <= 1);
        assert_eq!(out.pixel(94, 8).unwrap().alpha(), 0);
    }
}
