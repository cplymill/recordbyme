use crate::{
    audio::Channel,
    capture::{Feed, Pixels},
    cards::{Animation, Cards},
    clip::Clip,
};
use fast_image_resize::{
    FilterType, PixelType, ResizeAlg, ResizeOptions, Resizer,
    images::{Image, ImageRef},
};
use std::sync::{Arc, Weak};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Scene {
    #[default]
    Screen,
    Together,
    Camera,
    Break,
    Starting,
    Ending,
}
impl Scene {
    pub const ALL: [Self; 6] = [
        Self::Screen,
        Self::Together,
        Self::Camera,
        Self::Break,
        Self::Starting,
        Self::Ending,
    ];
    pub fn title(self) -> &'static str {
        match self {
            Self::Screen => "Screen",
            Self::Together => "Screen + cam",
            Self::Camera => "Camera",
            Self::Break => "Be right back",
            Self::Starting => "Starting soon",
            Self::Ending => "Ending",
        }
    }
    pub fn is_card(self) -> bool {
        matches!(self, Self::Starting | Self::Break | Self::Ending)
    }
    pub fn needs_screen(self) -> bool {
        matches!(self, Self::Screen | Self::Together)
    }
    pub fn needs_camera(self) -> bool {
        matches!(self, Self::Camera | Self::Together)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
    #[default]
    BottomRight,
}
impl Corner {
    pub const ALL: [Self; 4] = [
        Self::TopLeft,
        Self::TopRight,
        Self::BottomLeft,
        Self::BottomRight,
    ];
    pub fn right(self) -> bool {
        matches!(self, Self::TopRight | Self::BottomRight)
    }
    pub fn bottom(self) -> bool {
        matches!(self, Self::BottomLeft | Self::BottomRight)
    }
}

/// Position is a fraction of the available travel on each axis. This keeps
/// placement stable when the preview resizes or the output switches to 1080p.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Placement {
    pub x: f32,
    pub y: f32,
    pub size: f32,
}
impl Default for Placement {
    fn default() -> Self {
        Self {
            x: 0.97,
            y: 0.95,
            size: 0.25,
        }
    }
}
impl Placement {
    pub fn snap(&mut self, corner: Corner) {
        self.x = if corner.right() { 0.97 } else { 0.03 };
        self.y = if corner.bottom() { 0.95 } else { 0.05 };
    }

    pub fn bounds(self, w: u32, h: u32, source: &Pixels) -> [u32; 4] {
        let size = self.size.clamp(0.08, 1.);
        let (cw, ch) = fit(
            source.width,
            source.height,
            (w as f32 * size).round() as u32,
            (h as f32 * size).round() as u32,
        );
        [
            (self.x.clamp(0., 1.) * (w - cw) as f32).round() as u32,
            (self.y.clamp(0., 1.) * (h - ch) as f32).round() as u32,
            cw,
            ch,
        ]
    }

    pub fn drag(&mut self, [dx, dy]: [f32; 2], [cw, ch]: [f32; 2], resize: bool) {
        let (mut x, mut y) = (self.x * (1. - cw), self.y * (1. - ch));
        let mut ratio = 1.;
        if resize {
            let scale = if (dx / cw).abs() > (dy / ch).abs() {
                dx / cw
            } else {
                dy / ch
            };
            let size = (self.size * (1. + scale)).clamp(0.08, 1.);
            ratio = size / self.size;
            self.size = size;
        } else {
            x += dx;
            y += dy;
        }
        self.x = (x / (1. - cw * ratio).max(0.0001)).clamp(0., 1.);
        self.y = (y / (1. - ch * ratio).max(0.0001)).clamp(0., 1.);
    }
}

/// Session-only. Changing the scene behind an avatar never edits its sheet.
/// No path or image is serialized with Studio preferences.
#[derive(Clone, Default)]
pub enum AvatarBackground {
    #[default]
    Transparent,
    Color([u8; 3]),
    Picture(Arc<BackgroundImage>),
}

pub const AVATAR_CANVAS: [u8; 3] = [17, 27, 45];

pub struct BackgroundImage {
    pub wide: Pixels,
    pub square: Pixels,
    translucent: bool,
}

impl BackgroundImage {
    // Precompute both center crops once, outside the recording loop. The
    // largest Studio output is 1080p. Never enlarge a full panorama to crop it.
    pub fn new(source: &Pixels) -> Option<Self> {
        let src = ImageRef::new(source.width, source.height, &source.bgra, PixelType::U8x4).ok()?;
        let opts = ResizeOptions::new()
            .resize_alg(ResizeAlg::Convolution(FilterType::Bilinear))
            .fit_into_destination(None)
            .use_alpha(false);
        let mut resizer = Resizer::new();
        let mut cover = |width| {
            let mut dest = Image::new(width, 1080, PixelType::U8x4);
            resizer.resize(&src, &mut dest, Some(&opts)).ok()?;
            Some(Pixels {
                width,
                height: 1080,
                bgra: dest.into_vec(),
            })
        };
        Some(Self {
            wide: cover(1920)?,
            square: cover(1080)?,
            translucent: source.bgra.as_chunks::<4>().0.iter().any(|px| px[3] != 255),
        })
    }
}

#[derive(Clone, Default)]
pub struct Program {
    pub scene: Scene,
    pub screen: Feed,
    pub camera: Feed,
    /// The avatar feed contains a premultiplied drawing with optional feature crops.
    pub avatar: bool,
    pub background: AvatarBackground,
    pub placement: Placement,
    pub channels: [Channel; 2],
    pub cards: Arc<Cards>,
    /// Carry the UI's language into the encoder without saving a translated
    /// placeholder in the user's custom text.
    pub ending_message: &'static str,
    pub clip: Option<Clip>,
}

impl Program {
    pub fn active_clip(&self) -> Option<&Clip> {
        self.clip
            .as_ref()
            .filter(|c| c.scene == self.scene && self.scene.is_card())
    }
    pub fn clip_gain(&self) -> f32 {
        self.cards.get(self.scene).gain()
    }
    pub fn card_sound(&self) -> &'static str {
        if let Some(clip) = self.active_clip() {
            if clip.picture().is_none() {
                return "Loading clip…";
            }
            if clip.has_audio() {
                return if self.clip_gain() > 0. {
                    "Clip audio only"
                } else {
                    "Clip muted"
                };
            }
        }
        "All audio muted"
    }
    pub fn title(&self, scene: Scene) -> &'static str {
        match (self.avatar, scene) {
            (true, Scene::Together) => "Screen + avatar",
            (true, Scene::Camera) => "Avatar",
            _ => scene.title(),
        }
    }
    pub fn ready(&self, scene: Scene) -> bool {
        (!scene.needs_screen() || self.screen.get().is_some())
            && (!scene.needs_camera() || self.camera.get().is_some())
    }
    pub fn flush_audio(&self) {
        for ch in &self.channels {
            ch.flush();
        }
    }
}

// Keep one resized still per compositor. Its identity is weak so changing
// the picture can release the original and never match a recycled address.
struct Backdrop {
    source: Weak<BackgroundImage>,
    solo: bool,
    pixels: Pixels,
}

// Reuse a completed frame only while every input is identical. The feeds
// are still read on each tick so expiry, disconnection and scene changes win.
struct Inputs {
    base: Weak<Pixels>,
    overlay: Option<Weak<Pixels>>,
    placement: Placement,
    avatar: bool,
    background: AvatarBackground,
}
impl Inputs {
    fn same(&self, other: &Self) -> bool {
        self.base.ptr_eq(&other.base)
            && match (&self.overlay, &other.overlay) {
                (None, None) => true,
                (Some(a), Some(b)) => a.ptr_eq(b) && self.placement == other.placement,
                _ => false,
            }
            && self.avatar == other.avatar
            && match (&self.background, &other.background) {
                (AvatarBackground::Transparent, AvatarBackground::Transparent) => true,
                (AvatarBackground::Color(a), AvatarBackground::Color(b)) => a == b,
                (AvatarBackground::Picture(a), AvatarBackground::Picture(b)) => Arc::ptr_eq(a, b),
                _ => false,
            }
    }
}

#[derive(Default)]
pub struct Compositor {
    last: Option<Inputs>,
    backdrop: Option<Backdrop>,
    resizer: Resizer,
    slate: Option<Animation>,
    buffers: [Option<Arc<Pixels>>; 2],
    layer_pixels: Vec<u8>,
}
impl Compositor {
    pub fn render(&mut self, program: &Program, w: u32, h: u32) -> Option<Arc<Pixels>> {
        let previous = self.last.take();
        if !program.avatar
            || !program.scene.needs_camera()
            || !matches!(program.background, AvatarBackground::Picture(_))
        {
            self.backdrop = None;
        }
        let base = match program.scene {
            Scene::Screen | Scene::Together => program.screen.get()?,
            Scene::Camera => program.camera.get()?,
            Scene::Break | Scene::Starting | Scene::Ending => {
                if let Some(image) = program.active_clip().and_then(Clip::picture) {
                    image
                } else {
                    let card = program.cards.get(program.scene);
                    let default_title = if program.scene == Scene::Ending {
                        if program.ending_message.is_empty() {
                            "Thanks for watching!"
                        } else {
                            program.ending_message
                        }
                    } else {
                        program.scene.title()
                    };
                    if self
                        .slate
                        .as_ref()
                        .is_none_or(|slate| !slate.matches(program.scene, card, default_title))
                    {
                        self.slate = Some(Animation::new(program.scene, card, default_title));
                    }
                    self.slate.as_ref().unwrap().render()
                }
            }
        };
        let solo_avatar = program.avatar && program.scene == Scene::Camera;
        if !solo_avatar && program.scene != Scene::Together && base.width == w && base.height == h {
            return Some(base);
        }
        let overlay = if program.scene == Scene::Together {
            Some(program.camera.get()?)
        } else {
            None
        };
        let avatar = program.avatar && program.scene.needs_camera();
        let inputs = Inputs {
            base: Arc::downgrade(&base),
            overlay: overlay.as_ref().map(Arc::downgrade),
            placement: program.placement,
            avatar,
            background: if avatar {
                program.background.clone()
            } else {
                AvatarBackground::Transparent
            },
        };
        if let Some(last) = &self.buffers[0]
            && (last.width, last.height) == (w, h)
            && previous.as_ref().is_some_and(|p| p.same(&inputs))
        {
            self.last = previous;
            return Some(last.clone());
        }
        // The preview normally holds the previous frame. Reclaim the one
        // before that only if no reader is still using it.
        self.buffers.swap(0, 1);
        let mut frame = self.buffers[0]
            .take()
            .and_then(Arc::into_inner)
            .unwrap_or_else(|| Pixels {
                width: w,
                height: h,
                bgra: Vec::new(),
            });
        frame.width = w;
        frame.height = h;
        frame.bgra.resize((w * h * 4) as usize, 0);
        let (vw, vh) = fit(base.width, base.height, w, h);
        if solo_avatar {
            self.avatar_background(&mut frame, &program.background, [0, 0, w, h], true)?;
        } else if vw != w || vh != h {
            frame.bgra.fill(0);
        }
        self.layer(
            &mut frame,
            &base,
            [(w - vw) / 2, (h - vh) / 2, vw, vh],
            solo_avatar,
        )?;
        if let Some(camera) = overlay {
            let bounds = program.placement.bounds(w, h, &camera);
            if program.avatar {
                self.avatar_background(&mut frame, &program.background, bounds, false)?;
            }
            self.layer(&mut frame, &camera, bounds, program.avatar)?;
        }
        let result = Arc::new(frame);
        self.buffers[0] = Some(result.clone());
        self.last = Some(inputs);
        Some(result)
    }

    fn avatar_background(
        &mut self,
        out: &mut Pixels,
        setting: &AvatarBackground,
        [x, y, w, h]: [u32; 4],
        solo: bool,
    ) -> Option<()> {
        let color = match setting {
            AvatarBackground::Color(rgb) => Some(*rgb),
            AvatarBackground::Picture(image) if !image.translucent => None,
            _ => solo.then_some(AVATAR_CANVAS),
        };
        if let Some([r, g, b]) = color {
            for row in y..y + h {
                let start = ((row * out.width + x) * 4) as usize;
                for px in out.bgra[start..start + (w * 4) as usize]
                    .as_chunks_mut::<4>()
                    .0
                {
                    *px = [b, g, r, 255];
                }
            }
        }
        if let AvatarBackground::Picture(image) = setting {
            let photo = if solo { &image.wide } else { &image.square };
            if (photo.width, photo.height) == (w, h) {
                self.backdrop = None;
                return self.layer(out, photo, [x, y, w, h], image.translucent);
            }
            // Position is deliberately excluded. Dragging an overlay should
            // only move it. Cache the uncomposited picture, never a face,
            // screen pixel or the result of a previous alpha blend.
            let source = Arc::downgrade(image);
            if self.backdrop.as_ref().is_none_or(|cache| {
                !cache.source.ptr_eq(&source)
                    || cache.solo != solo
                    || (cache.pixels.width, cache.pixels.height) != (w, h)
            }) {
                let mut bgra = self
                    .backdrop
                    .take()
                    .map(|cache| cache.pixels.bgra)
                    .unwrap_or_default();
                bgra.resize((w * h * 4) as usize, 0);
                let mut pixels = Pixels {
                    width: w,
                    height: h,
                    bgra,
                };
                self.layer(&mut pixels, photo, [0, 0, w, h], false)?;
                self.backdrop = Some(Backdrop {
                    source,
                    solo,
                    pixels,
                });
            }
            let cached = &self.backdrop.as_ref()?.pixels;
            Self::blit(out, &cached.bgra, [x, y, w, h], image.translucent);
        }
        Some(())
    }

    fn layer(
        &mut self,
        out: &mut Pixels,
        src: &Pixels,
        [x, y, w, h]: [u32; 4],
        blend: bool,
    ) -> Option<()> {
        if (w, h) == (src.width, src.height) {
            Self::blit(
                out,
                src.bgra.get(..(w * h * 4) as usize)?,
                [x, y, w, h],
                blend,
            );
            return Some(());
        }
        let source = ImageRef::new(src.width, src.height, &src.bgra, PixelType::U8x4).ok()?;
        let opts = ResizeOptions::new()
            .resize_alg(ResizeAlg::Convolution(FilterType::Bilinear))
            .use_alpha(false);
        if !blend && out.width == w && out.height == h {
            let mut dst = Image::from_slice_u8(w, h, &mut out.bgra, PixelType::U8x4).ok()?;
            self.resizer.resize(&source, &mut dst, Some(&opts)).ok()?;
        } else {
            self.layer_pixels.resize((w * h * 4) as usize, 0);
            let mut dst =
                Image::from_slice_u8(w, h, &mut self.layer_pixels, PixelType::U8x4).ok()?;
            self.resizer.resize(&source, &mut dst, Some(&opts)).ok()?;
            Self::blit(out, dst.buffer(), [x, y, w, h], blend);
        }
        Some(())
    }

    fn blit(out: &mut Pixels, source: &[u8], [x, y, w, h]: [u32; 4], blend: bool) {
        if !blend && out.width == w && out.height == h {
            out.bgra.copy_from_slice(source);
            return;
        }
        for (i, row) in source.chunks_exact((w * 4) as usize).enumerate() {
            let start = (((y + i as u32) * out.width + x) * 4) as usize;
            let target = &mut out.bgra[start..start + row.len()];
            if !blend {
                target.copy_from_slice(row);
                continue;
            }
            // Most of an avatar row is fully transparent or opaque. Work
            // four pixels at a time and blend only edges and the tail.
            const ALPHAS: u128 = 0xff00_0000_ff00_0000_ff00_0000_ff00_0000;
            let (groups, tail) = row.as_chunks::<16>();
            let (dest, end) = target.as_chunks_mut::<16>();
            for (fg, bg) in groups.iter().zip(dest) {
                match u128::from_le_bytes(*fg) & ALPHAS {
                    0 => {}
                    ALPHAS => *bg = *fg,
                    _ => Self::blend_edges(fg, bg),
                }
            }
            Self::blend_edges(tail, end);
        }
    }

    #[inline]
    fn blend_edges(source: &[u8], target: &mut [u8]) {
        for (fg, bg) in source
            .as_chunks::<4>()
            .0
            .iter()
            .zip(target.as_chunks_mut::<4>().0)
        {
            // tiny-skia stores premultiplied colour, including after resizing.
            match fg[3] {
                0 => continue,
                255 => {
                    *bg = *fg;
                    continue;
                }
                _ => {}
            }
            let inv = 255 - u16::from(fg[3]);
            for i in 0..3 {
                bg[i] = fg[i].saturating_add(((u16::from(bg[i]) * inv + 127) / 255) as u8);
            }
            bg[3] = 255;
        }
    }
}

pub(crate) fn fit(width: u32, height: u32, w: u32, h: u32) -> (u32, u32) {
    let scale = (w as f64 / width as f64).min(h as f64 / height as f64);
    (
        (width as f64 * scale).round().max(1.) as u32,
        (height as f64 * scale).round().max(1.) as u32,
    )
}

pub fn windows_font(file: &str) -> Option<Vec<u8>> {
    let windows = std::env::var_os("WINDIR")?;
    std::fs::read(std::path::Path::new(&windows).join("Fonts").join(file)).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn color(pixel: [u8; 4]) -> Pixels {
        Pixels {
            width: 160,
            height: 90,
            bgra: pixel.repeat(160 * 90),
        }
    }
    #[test]
    fn moving_the_camera_changes_only_its_corner_and_missing_sources_never_show_stale_pictures() {
        let mut compositor = Compositor::default();
        let mut p = Program {
            scene: Scene::Together,
            ..Default::default()
        };
        p.screen.set(color([255, 0, 0, 255]));
        assert!(compositor.render(&p, 320, 180).is_none());
        p.camera.set(color([0, 0, 255, 255]));
        for corner in Corner::ALL {
            p.placement.snap(corner);
            let frame = compositor.render(&p, 320, 180).unwrap();
            let at = |x: usize, y: usize| frame.bgra[(y * 320 + x) * 4 + 2];
            assert_eq!(
                at(
                    if corner.right() { 280 } else { 40 },
                    if corner.bottom() { 150 } else { 30 }
                ),
                255
            );
            assert_eq!(at(160, 90), 0);
        }
        p.scene = Scene::Break;
        let slate = compositor.render(&p, 320, 180).unwrap();
        assert_ne!(slate.bgra[0], 255);
        assert!(slate.bgra.iter().step_by(4).any(|v| *v > 160));
    }
    #[test]
    fn overlay_moves_freely_and_stays_inside_the_output_at_both_resolutions() {
        let mut overlay = Placement::default();
        let source = color([255; 4]);
        overlay.drag([1., 1.], [0.25, 0.25], false);
        assert_eq!(overlay.bounds(1280, 720, &source), [960, 540, 320, 180]);
        overlay.drag([-0.375, -0.375], [0.25, 0.25], false);
        assert_eq!(overlay.bounds(1280, 720, &source), [480, 270, 320, 180]);
        assert_eq!(overlay.bounds(1920, 1080, &source), [720, 405, 480, 270]);
        overlay.drag([0.25, 0.25], [0.25, 0.25], true);
        assert_eq!(overlay.bounds(1280, 720, &source), [480, 270, 640, 360]);
        overlay.drag([-99., -99.], [0.5, 0.5], false);
        assert_eq!(overlay.bounds(1280, 720, &source), [0, 0, 640, 360]);
        overlay.drag([99., 99.], [0.5, 0.5], true);
        assert_eq!(overlay.bounds(1280, 720, &source), [0, 0, 1280, 720]);
    }

    #[test]
    fn grouped_blit_matches_per_pixel_blending_at_every_alpha_and_row_remainder() {
        for width in 1usize..=37 {
            let stride = width + 3;
            let mut dst = Pixels {
                width: stride as u32,
                height: 18,
                bgra: [7, 157, 233, 122].repeat(stride * 18),
            };
            let mut expected = dst.bgra.clone();
            let mut src = Vec::new();
            for i in 0..width * 16 {
                let alpha = match i / width {
                    0 => 0,
                    1 => 255,
                    _ => i as u8,
                };
                let fg = [alpha / 4, alpha / 3, alpha, alpha];
                src.extend_from_slice(&fg);
                let offset = ((i / width + 1) * stride + i % width + 2) * 4;
                if alpha > 0 {
                    for channel in 0..3 {
                        let px = &mut expected[offset + channel];
                        let scaled = f64::from(*px) * (1. - f64::from(alpha) / 255.);
                        *px = fg[channel] + scaled.round() as u8;
                    }
                    expected[offset + 3] = 255;
                }
            }
            Compositor::blit(&mut dst, &src, [2, 1, width as u32, 16], true);
            assert_eq!(dst.bgra, expected, "width {width}");
        }
    }

    #[test]
    fn transparent_avatar_pixels_preserve_the_screen_and_soft_edges() {
        let mut p = Program {
            scene: Scene::Together,
            avatar: true,
            ..Default::default()
        };
        p.placement.size = 1.;
        p.screen.set(color([255, 0, 0, 255]));
        let mut overlay = color([0, 0, 128, 128]);
        overlay.bgra[..4].fill(0);
        p.camera.set(overlay);
        let mut compositor = Compositor::default();
        let frame = compositor.render(&p, 160, 90).unwrap();
        assert_eq!(&frame.bgra[..8], &[255, 0, 0, 255, 127, 0, 128, 255]);
        p.scene = Scene::Camera;
        let solo = compositor.render(&p, 160, 90).unwrap();
        assert_eq!(&solo.bgra[..4], &[45, 27, 17, 255]);
    }

    #[test]
    fn backdrop_applies_to_the_avatar_area_and_never_to_an_ordinary_camera() {
        let mut p = Program {
            scene: Scene::Together,
            avatar: true,
            background: AvatarBackground::Color([31, 45, 56]),
            ..Default::default()
        };
        p.placement = Placement {
            x: 1.,
            y: 1.,
            size: 0.5,
        };
        p.screen.set(color([150, 31, 24, 255]));
        let blank = || Pixels {
            width: 128,
            height: 128,
            bgra: vec![0; 128 * 128 * 4],
        };
        let mut camera = blank();
        camera.bgra[0..4].copy_from_slice(&[1, 1, 127, 128]);
        p.camera.set(camera);
        let mut mixer = Compositor::default();
        let together = mixer.render(&p, 160, 90).unwrap();
        let pixel = |x: usize, y: usize| {
            let at = (y * 160 + x) * 4;
            &together.bgra[at..at + 4]
        };
        assert_eq!(pixel(159, 89), [56, 45, 31, 255]);
        assert_eq!(pixel(114, 89), [150, 31, 24, 255]);
        assert_eq!(pixel(159, 44), [150, 31, 24, 255]);
        p.scene = Scene::Camera;
        let solo = mixer.render(&p, 160, 90).unwrap();
        assert_eq!(&solo.bgra[..4], [56, 45, 31, 255]);
        p.avatar = false;
        p.camera.set(color([40, 50, 60, 255]));
        let raw = mixer.render(&p, 160, 90).unwrap();
        assert_eq!(&raw.bgra[..4], [40, 50, 60, 255]);
        p.avatar = true;
        p.scene = Scene::Screen;
        assert_eq!(
            &mixer.render(&p, 160, 90).unwrap().bgra[..4],
            [150, 31, 24, 255]
        );
    }

    #[test]
    fn picture_backdrop_center_crops_both_views_and_preserves_alpha() {
        let mut image = color([239, 211, 43, 255]);
        for row in image.bgra.as_chunks_mut::<{ 160 * 4 }>().0 {
            row[..4 * 28].fill(0);
            row[4 * 132..].fill(0);
            row[4 * 75..4 * 85].copy_from_slice(&[0, 0, 128, 128].repeat(10));
        }
        let picture = BackgroundImage::new(&image).unwrap();
        assert!(picture.translucent);
        let mut p = Program {
            scene: Scene::Camera,
            avatar: true,
            background: AvatarBackground::Picture(Arc::new(picture)),
            placement: Placement {
                x: 0.,
                y: 0.,
                size: 1.,
            },
            ..Default::default()
        };
        p.screen.set(color([180, 0, 0, 255]));
        p.camera.set(Pixels {
            width: 100,
            height: 100,
            bgra: vec![0; 100 * 100 * 4],
        });
        let mut mixer = Compositor::default();
        let solo = mixer.render(&p, 160, 90).unwrap();
        assert_eq!(&solo.bgra[..4], [45, 27, 17, 255]);
        assert_eq!(&solo.bgra[4 * 43..4 * 44], [239, 211, 43, 255]);
        p.scene = Scene::Together;
        let together = mixer.render(&p, 160, 90).unwrap();
        assert_eq!(&together.bgra[..4], [239, 211, 43, 255]);
        assert_eq!(&together.bgra[4 * 45..4 * 46], [90, 0, 128, 255]);
        assert_eq!(&together.bgra[4 * 90..4 * 91], [180, 0, 0, 255]);
        p.background = AvatarBackground::Transparent;
        let clear = mixer.render(&p, 160, 90).unwrap();
        assert_eq!(clear.bgra, p.screen.get().unwrap().bgra);
    }

    #[test]
    fn only_unchanged_inputs_can_reuse_a_composite() {
        let mut mixer = Compositor::default();
        let mut p = Program {
            scene: Scene::Together,
            avatar: true,
            background: AvatarBackground::Color([103, 40, 88]),
            ..Default::default()
        };
        p.screen.set(color([7, 31, 42, 255]));
        p.camera.set(color([0, 0, 0, 0]));
        let first = mixer.render(&p, 320, 180).unwrap();
        let same = mixer.render(&p, 320, 180).unwrap();
        assert!(Arc::ptr_eq(&first, &same));
        p.placement.snap(Corner::TopLeft);
        let moved = mixer.render(&p, 320, 180).unwrap();
        assert!(moved.bgra != first.bgra);
        p.background = AvatarBackground::Color([0, 0, 254]);
        let changed = mixer.render(&p, 320, 180).unwrap();
        assert!(changed.bgra != moved.bgra);
        p.camera.set(color([123, 50, 60, 255]));
        let next = mixer.render(&p, 320, 180).unwrap();
        assert!(next.bgra != changed.bgra);
        p.screen.set(color([32, 33, 34, 255]));
        let new_screen = mixer.render(&p, 320, 180).unwrap();
        assert!(new_screen.bgra != next.bgra);
        assert_eq!(mixer.render(&p, 640, 360).unwrap().width, 640);
        p.scene = Scene::Camera;
        assert!(mixer.render(&p, 320, 180).unwrap().bgra != new_screen.bgra);
        p.camera = Feed::default();
        assert!(mixer.render(&p, 320, 180).is_none());
    }

    #[test]
    fn picture_cache_tracks_size_and_source_but_never_bakes_in_the_screen() {
        let mut mixer = Compositor::default();
        let mut p = Program {
            scene: Scene::Together,
            avatar: true,
            placement: Placement {
                x: 0.,
                y: 0.,
                size: 0.5,
            },
            ..Default::default()
        };
        let bg = |pixel| {
            AvatarBackground::Picture(Arc::new(BackgroundImage::new(&color(pixel)).unwrap()))
        };
        p.background = bg([0, 0, 128, 128]);
        p.camera.set(color([0, 0, 0, 0]));
        p.screen.set(color([180, 0, 0, 255]));
        let first = mixer.render(&p, 160, 90).unwrap();
        assert_eq!(&first.bgra[..4], [90, 0, 128, 255]);
        p.screen.set(color([0, 80, 0, 255]));
        let next = mixer.render(&p, 160, 90).unwrap();
        assert_eq!(&next.bgra[..4], [0, 40, 128, 255]);
        p.background = bg([105, 27, 12, 255]);
        let opaque = mixer.render(&p, 160, 90).unwrap();
        assert_eq!(&opaque.bgra[..4], [105, 27, 12, 255]);
        p.placement.size = 0.25;
        let small = mixer.render(&p, 160, 90).unwrap();
        assert_eq!(&small.bgra[4 * 60..4 * 61], [0, 80, 0, 255]);
        p.background = AvatarBackground::Transparent;
        assert!(mixer.render(&p, 160, 90).unwrap().bgra == p.screen.get().unwrap().bgra);
        assert!(mixer.backdrop.is_none());
    }

    #[test]
    fn ultrawide_and_vertical_sources_fit_without_stretching() {
        assert_eq!(fit(3440, 1440, 1920, 1080), (1920, 804));
        assert_eq!(fit(1080, 1920, 1280, 720), (405, 720));
    }
}
