use super::{
    Result,
    assets::{self, Background, MovingImage, Shadow},
    cursor::Cursors,
    letters::Fonts,
    media::Decoder,
    model::*,
    motion::{self, Rect},
    paint,
    project::Source,
    scale::Screen,
    timeline::Time,
};
use std::{collections::HashMap, path::Path};
use tiny_skia::{Mask, Pixmap, PixmapRef};

struct Stencil {
    target: Rect,
    radius: f32,
    mask: Mask,
}
impl Stencil {
    fn get(slot: &mut Option<Self>, size: [u32; 2], target: Rect, radius: f32) -> Result<&Mask> {
        if slot
            .as_ref()
            .is_none_or(|s| s.target != target || s.radius != radius)
        {
            let mask =
                paint::mask(size, target, radius).ok_or("Could not clip the video frame.")?;
            *slot = Some(Self {
                target,
                radius,
                mask,
            });
        }
        Ok(&slot.as_ref().unwrap().mask)
    }
}

pub struct Renderer {
    source: Source,
    size: [u32; 2],
    decoder: Decoder,
    screen: Screen,
    decoded: [u32; 2],
    webcam: Option<(String, MovingImage)>,
    background: Option<(String, f32, Background)>,
    images: HashMap<String, (String, Pixmap)>,
    layers: HashMap<usize, (String, MovingImage)>,
    screen_mask: Option<Stencil>,
    webcam_mask: Option<Stencil>,
    fonts: Fonts,
    cursor: Cursors,
}

impl Renderer {
    pub fn new(source: &Source, size: [u32; 2]) -> Self {
        let decoded = assets::sample_size(
            &source.info,
            [size[0].saturating_mul(2), size[1].saturating_mul(2)],
        );
        Self {
            source: source.clone(),
            size,
            decoded,
            decoder: Decoder::new(&source.video, decoded, &source.info),
            screen: Screen::default(),
            webcam: None,
            background: None,
            images: HashMap::new(),
            layers: HashMap::new(),
            screen_mask: None,
            webcam_mask: None,
            fonts: Fonts::default(),
            cursor: Cursors::default(),
        }
    }
    fn backdrop(&mut self, edit: &Edit, ms: f64, shadow: Shadow) -> Result<Pixmap> {
        if self
            .background
            .as_ref()
            .is_none_or(|(key, blur, _)| key != &edit.wallpaper || *blur != edit.background_blur)
        {
            let bg = Background::new(edit, self.size)?;
            self.background = Some((edit.wallpaper.clone(), edit.background_blur, bg));
        }
        self.background.as_mut().unwrap().2.frame(ms, Some(shadow))
    }
    fn camera_overlay(
        &mut self,
        canvas: &mut Pixmap,
        cam: &Webcam,
        ms: f64,
        scale: f32,
    ) -> Result<()> {
        if !cam.enabled || cam.source_path.is_none() {
            self.webcam = None;
            return Ok(());
        }
        let name = cam.source_path.as_ref().unwrap();
        if self.webcam.as_ref().is_none_or(|(n, _)| n != name) {
            self.webcam = Some((name.clone(), MovingImage::open(Path::new(name), self.size)?));
        }
        let (src, clip) = (&mut self.webcam.as_mut().unwrap().1, &mut self.webcam_mask);
        let target = cam.placement(self.size, scale);
        let radius = target.w.min(target.h) * 0.5 * (cam.roundness.clamp(0., 100.) / 100.).sqrt();
        let region = Rect::canvas(src.size)
            .sub(&cam.crop_region)
            .fit(target.w / target.h, false);
        paint::shadow(canvas, target, radius, cam.shadow);
        let mask = Stencil::get(clip, self.size, target, radius)?;
        paint::blit(
            canvas,
            src.frame(ms - cam.time_offset_ms, false)?,
            region,
            target,
            Some(mask),
            cam.mirror,
        );
        Ok(())
    }
    fn annotations(&mut self, canvas: &mut Pixmap, edit: &Edit, t: f64) -> Result<()> {
        let mut visible: Vec<_> = edit
            .annotation_regions
            .iter()
            .filter(|a| a.span.contains(t))
            .collect();
        visible.sort_by_key(|a| a.z_index);
        let scale = self.size[0] as f32 / 1920.;
        self.images
            .retain(|id, _| visible.iter().any(|a| a.span.id == *id));
        for note in visible {
            let to = note.placement(self.size);
            match note.kind.as_str() {
                "blur" => {
                    paint::blur(canvas, to, note.blur_intensity.clamp(1., 100.) * scale);
                    paint::panel(
                        canvas,
                        to,
                        0.,
                        paint::alpha(paint::color(&note.blur_color), 0.2),
                    );
                }
                "image" if !note.value().is_empty() => {
                    if self
                        .images
                        .get(&note.span.id)
                        .is_none_or(|(key, _)| key != note.value())
                    {
                        let pix = assets::decode_image(note.value())?;
                        let memory: usize = self.images.values().map(|(_, p)| p.data().len()).sum();
                        if memory.saturating_add(pix.data().len()) > 512 * 1024 * 1024 {
                            return Err("Reduce the size of overlapping images.".into());
                        }
                        self.images
                            .insert(note.span.id.clone(), (note.value().into(), pix));
                    }
                    let pix = &self.images[&note.span.id].1;
                    paint::image(
                        canvas,
                        pix.as_ref(),
                        to.fit(pix.width() as f32 / pix.height() as f32, false),
                    );
                }
                "figure" => {
                    let f = &note.figure_data;
                    paint::arrow(
                        canvas,
                        to,
                        &f.arrow_direction,
                        scale * f.stroke_width.clamp(1., 128.),
                        paint::color(&f.color),
                    );
                }
                "text" => self.fonts.annotation(canvas, note, to),
                _ => {}
            }
        }
        Ok(())
    }

    fn primary(&mut self, edit: &Edit, time: Time, index: usize) -> Result<Pixmap> {
        let target = edit.layout(self.size, &self.source.info);
        let radius = edit.border_radius.clamp(0., 50.) * target.w.min(target.h) / 100.;
        let mut canvas = self.backdrop(
            edit,
            time.output,
            Shadow {
                target,
                radius,
                strength: edit.shadow_intensity,
            },
        )?;
        let source = &self.source;
        let clip = Stencil::get(&mut self.screen_mask, self.size, target, radius)?;
        let ms = time.source.min((source.info.duration - 0.1).max(0.));
        let pixels =
            PixmapRef::from_bytes(self.decoder.frame(ms)?, self.decoded[0], self.decoded[1])
                .ok_or("Invalid decoded frame.")?;
        let crop = Rect::new(0., 0., 1., 1.).sub(&edit.crop_region);
        let current = &edit.clip_regions[index];
        let at = |offset: f64| {
            let t = (time.timeline + offset).clamp(current.span.start_ms, current.span.end_ms);
            motion::camera(edit, &source.cursor, t, current.source_at(t))
        };
        let camera = at(0.);
        let region = crop.sub(&camera.region());
        let m = &edit.motion;
        let samples = m
            .zoom_motion_blur_sample_count
            .unwrap_or(3)
            .clamp(1, Motion::MAX_SAMPLES as u32);
        let shutter = if samples > 1 && !edit.zoom_regions.is_empty() {
            let fps = f64::from(edit.output.frame_rate());
            let half = 500. / fps;
            // Thresholds use output pixels, even when previewing at a
            // reduced scale. Never sample across a cut into a different clip.
            let full = edit.layout(edit.dimensions(&source.info, None), &source.info);
            m.shutter_ms(at(-half), at(half), full, fps)
        } else {
            0.
        };
        let mut regions = [region; Motion::MAX_SAMPLES];
        let count = if shutter > 0. { samples as usize } else { 1 };
        if count > 1 {
            for (n, sample) in regions[..count].iter_mut().enumerate() {
                let offset = (n as f64 / (count - 1) as f64 - 0.5) * shutter;
                *sample = crop.sub(&at(offset).region());
            }
        }
        self.screen.draw(
            &mut canvas,
            pixels,
            &regions[..count],
            target,
            clip,
            m.zoom_temporal_motion_blur,
        )?;
        self.cursor
            .draw(&mut canvas, &source.cursor, ms, edit, region, target);
        self.camera_overlay(&mut canvas, &edit.webcam, ms, camera.scale)?;
        Ok(canvas)
    }

    pub fn frame(&mut self, edit: &Edit, time: Time) -> Result<Pixmap> {
        let mut canvas = if let Some(i) = time.clip {
            self.primary(edit, time, i)?
        } else {
            // An independent tail must never inherit a frozen camera, cursor
            // or last frame of the main recording.
            let mut p = Pixmap::new(self.size[0], self.size[1]).ok_or("Invalid frame size.")?;
            p.fill(tiny_skia::Color::BLACK);
            p
        };
        if !edit.video_layers.is_empty() || !self.layers.is_empty() {
            let t = edit.frame_time(time.timeline);
            self.layers.retain(|row, (name, _)| {
                edit.video_layers
                    .iter()
                    .any(|v| v.track_index == *row && v.span.contains(t) && *name == v.video_path)
            });
            for layer in edit.video_layers.iter().filter(|v| v.span.contains(t)) {
                if self.layers.len() >= 8 && !self.layers.contains_key(&layer.track_index) {
                    return Err("Reduce the number of overlapping video layers.".into());
                }
                let movie = match self.layers.entry(layer.track_index) {
                    std::collections::hash_map::Entry::Occupied(entry) => entry.into_mut(),
                    std::collections::hash_map::Entry::Vacant(entry) => {
                        let src = MovingImage::open(Path::new(&layer.video_path), self.size)?;
                        entry.insert((layer.video_path.clone(), src))
                    }
                };
                let image = movie.1.frame(layer.source_at(t), false)?;
                paint::image(&mut canvas, image, layer.placement(self.size));
            }
        }
        self.annotations(&mut canvas, edit, time.timeline)?;
        if edit.auto_caption_settings.enabled
            && edit.output.burn_captions
            && let Some(cue) = edit
                .auto_captions
                .iter()
                .find(|c| c.span.contains(time.timeline))
        {
            self.fonts
                .captions(&mut canvas, cue, &edit.auto_caption_settings, time.timeline);
        }
        Ok(canvas)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::{project::Document, tests::sample, timeline::Map};
    #[test]
    fn static_shadow_updates_without_accumulating_and_video_keeps_moving() {
        let tmp = tempfile::tempdir().unwrap();

        let video = sample(tmp.path());
        let mut doc = Document::open(&video, None).unwrap();
        let e = &mut doc.project.editor;
        let size = [480, 270];
        let mut renderer = Renderer::new(&doc.source, size);
        let map = Map::new(e);
        let at = map.at_output(0.);
        e.wallpaper = "#8099aa".into();
        e.shadow_intensity = 1.;
        let first = renderer.frame(e, at).unwrap();
        assert!(first.data() == renderer.frame(e, at).unwrap().data());
        let mut previous = first;
        for change in 0..5 {
            match change {
                0 => e.padding.top = 85.,
                1 => e.border_radius = 46.,
                2 => e.shadow_intensity = 0.,
                3 => e.wallpaper = "#a8b1d3".into(),
                _ => e.shadow_intensity = 0.5,
            }
            let next = renderer.frame(e, at).unwrap();
            assert!(next.data() != previous.data(), "change {change}");
            assert!(
                next.data()
                    == Renderer::new(&doc.source, size)
                        .frame(e, at)
                        .unwrap()
                        .data()
            );
            previous = next;
        }
        e.wallpaper = video.to_string_lossy().into_owned();
        let start = renderer.frame(e, at).unwrap();
        let later = renderer.frame(e, map.at_output(1000.)).unwrap();
        let strip = 4 * size[0] as usize * 20;
        assert!(start.data()[..strip] != later.data()[..strip]);
        assert!(start.data() == renderer.frame(e, at).unwrap().data());
        assert!(start.pixels().iter().all(|p| p.alpha() == 255));
    }
    #[test]
    fn zoom_exposure_uses_the_saved_profile_and_respects_cuts() {
        let tmp = tempfile::tempdir().unwrap();

        let mut doc = Document::open(&sample(tmp.path()), None).unwrap();
        let e = &mut doc.project.editor;
        e.add_zoom(300., false, Focus::default()).unwrap();
        e.motion.zoom_temporal_motion_blur = 0.;
        e.motion.zoom_motion_blur = 1.8;
        e.motion.zoom_motion_blur_sample_count = Some(6);
        e.motion.zoom_motion_blur_shutter_fraction = Some(0.95);
        let map = Map::new(e);
        let at = map.at_output(410.);
        let mut renderer = Renderer::new(&doc.source, [320, 180]);
        let blurred = renderer.frame(e, at).unwrap();
        e.motion.zoom_motion_blur_tuning.max_radial_blur_strength = 0.;
        let sharp = renderer.frame(e, at).unwrap();
        assert!(blurred.data() != sharp.data());
        e.motion.zoom_motion_blur_tuning.max_radial_blur_strength = 1.;
        renderer.frame(e, map.at_output(1400.)).unwrap();
        assert!(renderer.frame(e, at).unwrap().data() == blurred.data());
        e.split(super::super::timeline::Item::Video(0), 410.)
            .unwrap();
        e.delete(super::super::timeline::Item::Video(0)).unwrap();
        let start = Map::new(e).at_output(0.);
        let after = renderer.frame(e, start).unwrap();
        assert!(after.data() != blurred.data());
    }
    #[test]
    fn composites_the_same_frame_after_a_seek() {
        let tmp = tempfile::tempdir().unwrap();

        let video = sample(tmp.path());
        let mut doc = Document::open(&video, None).unwrap();
        doc.source.cursor = std::sync::Arc::new(vec![CursorPoint {
            time_ms: 600.,
            cx: 0.25,
            cy: 0.6,
            interaction_type: "click".into(),
            ..Default::default()
        }]);
        let e = &mut doc.project.editor;
        let size = [640, 360];
        let mut renderer = Renderer::new(&doc.source, size);
        let map = Map::new(e);
        let at = map.at_output(750.);
        let original = renderer.frame(e, at).unwrap();
        e.add_note(0., "text", "Native edit".into()).unwrap();
        e.add_note(0., "figure", "".into()).unwrap();
        e.add_note(0., "blur", "".into()).unwrap();
        e.annotation_regions[2].position = Position { x: 30., y: 17. };
        e.annotation_regions[1].position = Position { x: 76., y: 25. };
        e.add_cue(0., "Watch this".into()).unwrap();
        e.webcam.enabled = true;
        e.webcam.source_path = Some(video.to_string_lossy().into_owned());
        e.pointer.cursor_click_effect = "ripple".into();
        e.add_zoom(0., true, Focus::default()).unwrap();
        let composed = renderer.frame(e, at).unwrap();
        assert_ne!(original.data(), composed.data());
        renderer.frame(e, map.at_output(1620.)).unwrap();
        let repeated = renderer.frame(e, at).unwrap();
        assert!(
            repeated.data() == composed.data(),
            "same media time must render identically after seeking"
        );
        assert!(repeated.pixels().iter().all(|p| p.alpha() == 255));
    }
}
