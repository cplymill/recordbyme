use super::{
    Result,
    media::{self, Decoder, Info, extension_is, local_path, read_small},
    model::Edit,
    motion::Rect,
    paint,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use std::{
    io::Cursor,
    path::{Path, PathBuf},
};
use tiny_skia::{Color, IntSize, Pixmap, PixmapRef};

fn wallpapers_dir() -> PathBuf {
    let folder = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|p| p.join("resources/wallpapers")))
        .unwrap_or_default();
    #[cfg(any(test, feature = "screenshots", debug_assertions))]
    if !folder.is_dir() {
        return recordbyme::workspace_root().join("studio/assets/wallpapers");
    }
    folder
}
pub fn backgrounds() -> Vec<String> {
    let mut names: Vec<_> = std::fs::read_dir(wallpapers_dir())
        .into_iter()
        .flatten()
        .flatten()
        .filter(|f| extension_is(&f.path(), media::IMAGES) || extension_is(&f.path(), media::VIDEO))
        .map(|f| format!("/wallpapers/{}", f.file_name().to_string_lossy()))
        .collect();
    names.sort_by_key(|path| {
        let file = path.rsplit('/').next().unwrap_or("");
        (
            recordbyme::wallpapers::COLLECTION
                .iter()
                .position(|(_, current)| *current == file)
                .unwrap_or(usize::MAX),
            file.to_owned(),
        )
    });
    names
}

pub(super) fn background_path(name: &str) -> Result<PathBuf> {
    if let Some(file) = name.strip_prefix("/wallpapers/") {
        if file.is_empty() || file.contains(['/', '\\', ':']) || file.starts_with('.') {
            return Err("Invalid built-in wallpaper.".into());
        }
        return Ok(wallpapers_dir().join(recordbyme::wallpapers::filename(file)));
    }
    local_path(name, Path::new(""))
}

pub fn read_image(name: &str) -> Result<image::DynamicImage> {
    let data = if name.starts_with("data:image/") {
        let (header, data) = name.split_once(',').ok_or("Invalid image.")?;
        // Limit the encoded string as well as the decoded image allocation.
        if !header.ends_with(";base64") || data.len() > 48 * 1024 * 1024 {
            return Err("Unsupported image encoding or size.".into());
        }
        STANDARD.decode(data).map_err(|_| "Invalid image data.")?
    } else {
        let path = background_path(name)?;
        if !extension_is(&path, media::IMAGES) {
            return Err("Choose a PNG, JPEG, BMP, GIF or WebP image.".into());
        }
        read_small(&path, 48 * 1024 * 1024)?
    };
    let mut reader = image::ImageReader::new(Cursor::new(data))
        .with_guessed_format()
        .map_err(|e| e.to_string())?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(16384);
    limits.max_image_height = Some(16384);
    limits.max_alloc = Some(192 * 1024 * 1024);
    reader.limits(limits);
    reader.decode().map_err(|e| e.to_string())
}
pub fn decode_image(name: &str) -> Result<Pixmap> {
    let image = read_image(name)?;
    let size = IntSize::from_wh(image.width(), image.height()).ok_or("Invalid image size.")?;
    let mut data = image.into_rgba8().into_raw();
    for px in data.as_chunks_mut::<4>().0 {
        let a = u16::from(px[3]);
        if a != 255 {
            for c in &mut px[..3] {
                *c = ((u16::from(*c) * a + 127) / 255) as u8
            }
        }
    }
    Pixmap::from_vec(data, size).ok_or("Invalid image pixels.".into())
}

pub fn sample_size(info: &Info, needed: [u32; 2]) -> [u32; 2] {
    let s = (needed[0] as f64 / info.width.max(1) as f64)
        .max(needed[1] as f64 / info.height.max(1) as f64)
        .min(1.);
    [
        (s * info.width as f64).round().max(1.) as u32,
        (s * info.height as f64).round().max(1.) as u32,
    ]
}

pub struct MovingImage {
    decoder: Decoder,
    pub size: [u32; 2],
    duration: f64,
}
impl MovingImage {
    pub fn open(file: &Path, needed: [u32; 2]) -> Result<Self> {
        let info = Info::probe(file)?;
        if info.width == 0 || info.height == 0 {
            return Err("This file has no video.".into());
        }
        let size = sample_size(&info, needed);
        Ok(Self {
            decoder: Decoder::new(file, size, &info),
            size,
            duration: info.duration,
        })
    }
    pub fn frame(&mut self, ms: f64, repeat: bool) -> Result<PixmapRef<'_>> {
        let t = if repeat {
            ms.rem_euclid(self.duration)
        } else {
            ms.clamp(0., (self.duration - 1.).max(0.))
        };
        PixmapRef::from_bytes(self.decoder.frame(t)?, self.size[0], self.size[1])
            .ok_or("Invalid video frame.".into())
    }
}

fn cover(canvas: &mut Pixmap, src: PixmapRef<'_>) {
    let bounds = Rect::canvas([canvas.width(), canvas.height()]);
    paint::image(
        canvas,
        src,
        bounds.fit(src.width() as f32 / src.height() as f32, true),
    );
}

fn gradient(canvas: &mut Pixmap, name: &str) {
    use tiny_skia::{
        GradientStop, LinearGradient, Paint, Point, RadialGradient, SpreadMode, Transform,
    };
    let colors: Vec<_> = name
        .split('#')
        .skip(1)
        .map(|part| {
            let value: String = part.chars().take_while(char::is_ascii_hexdigit).collect();
            paint::color(&format!("#{value}"))
        })
        .take(16)
        .collect();
    if colors.len() < 2 {
        canvas.fill(colors.first().copied().unwrap_or(Color::BLACK));
        return;
    }
    let stops = colors
        .iter()
        .enumerate()
        .map(|(i, &c)| GradientStop::new(i as f32 / (colors.len() - 1) as f32, c))
        .collect();
    let w = canvas.width() as f32;
    let h = canvas.height() as f32;
    let mid = Point::from_xy(w * 0.5, h * 0.5);
    let shader = if name.starts_with("radial") {
        RadialGradient::new(
            mid,
            0.,
            mid,
            w.hypot(h) * 0.5,
            stops,
            SpreadMode::Pad,
            Transform::identity(),
        )
    } else {
        let angle = name
            .split_once('(')
            .and_then(|(_, n)| n.split_once("deg"))
            .and_then(|(v, _)| v.trim().parse::<f32>().ok())
            .unwrap_or(135.)
            .to_radians();
        let (x, y) = (angle.sin(), -angle.cos());
        let d = (w * x.abs() + h * y.abs()) * 0.5;
        LinearGradient::new(
            Point::from_xy(mid.x - d * x, mid.y - d * y),
            Point::from_xy(mid.x + d * x, mid.y + d * y),
            stops,
            SpreadMode::Pad,
            Transform::identity(),
        )
    };
    if let Some(shader) = shader {
        canvas.fill_rect(
            tiny_skia::Rect::from_xywh(0., 0., w, h).unwrap(),
            &Paint {
                shader,
                ..Default::default()
            },
            Transform::identity(),
            None,
        )
    }
}

#[derive(Clone, Copy, PartialEq)]
pub struct Shadow {
    pub target: Rect,
    pub radius: f32,
    pub strength: f32,
}
pub struct Background {
    still: Pixmap,
    shaded: Option<(Shadow, Pixmap)>,
    video: Option<MovingImage>,
    blur: f32,
}
impl Background {
    pub fn new(edit: &Edit, size: [u32; 2]) -> Result<Self> {
        let name = edit.wallpaper.trim();
        let mut still = Pixmap::new(size[0], size[1]).ok_or("Canvas is too large.")?;
        let blur = edit.background_blur.clamp(0., 8.) * size[0] as f32 / 400.;
        let mut video = None;
        if name.starts_with('#') || name.starts_with("rgb") {
            still.fill(paint::color(name))
        } else if name.starts_with("linear-gradient(") || name.starts_with("radial-gradient(") {
            gradient(&mut still, name)
        } else if name.is_empty() || name == "transparent" {
            still.fill(Color::BLACK)
        } else if !name.starts_with("data:") && extension_is(Path::new(name), media::VIDEO) {
            video = Some(MovingImage::open(&background_path(name)?, size)?);
        } else {
            cover(&mut still, decode_image(name)?.as_ref());
            paint::blur(&mut still, Rect::canvas(size), blur);
        }
        Ok(Self {
            still,
            video,
            blur,
            shaded: None,
        })
    }
    pub fn frame(&mut self, ms: f64, shadow: Option<Shadow>) -> Result<Pixmap> {
        // Keep one version of the shadow. For a moving background the still
        // is transparent, so the same cache can be drawn over each new frame.
        if let Some(shadow) = shadow.filter(|s| s.strength > 0.) {
            if self.shaded.as_ref().is_none_or(|(key, _)| *key != shadow) {
                let mut layer = self.still.clone();
                paint::shadow(&mut layer, shadow.target, shadow.radius, shadow.strength);
                self.shaded = Some((shadow, layer));
            }
        } else {
            self.shaded = None;
        }
        let Some(video) = &mut self.video else {
            let base = self.shaded.as_ref().map_or(&self.still, |(_, layer)| layer);
            return Ok(base.clone());
        };
        let mut canvas = self.still.clone();
        let bounds = Rect::canvas([canvas.width(), canvas.height()]);
        cover(&mut canvas, video.frame(ms, true)?);
        paint::blur(&mut canvas, bounds, self.blur);
        if let Some((_, layer)) = &self.shaded {
            canvas.draw_pixmap(
                0,
                0,
                layer.as_ref(),
                &Default::default(),
                tiny_skia::Transform::identity(),
                None,
            );
        }
        Ok(canvas)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn previous_wallpapers_resolve_to_decodable_stills_and_a_silent_loop() -> Result<()> {
        for &(old, new) in recordbyme::wallpapers::COLLECTION {
            let reference = format!("/wallpapers/{old}");
            let path = background_path(&reference)?;
            assert_eq!(path, wallpapers_dir().join(new));
            if extension_is(&path, media::IMAGES) {
                let picture = read_image(&reference)?;
                assert!(picture.width() >= 1280 && picture.height() >= 720, "{new}");
                continue;
            }
            let info = Info::probe(&path)?;
            assert_eq!((info.width, info.height, info.audio_count), (1920, 1080, 0));
            assert!((info.duration - 8000.).abs() < 2., "{}", info.duration);
            let mut movie = MovingImage::open(&path, [320, 180])?;
            let first = movie.frame(0., true)?.data().to_vec();
            assert!(movie.frame(2000., true)?.data() != first);
            assert!(movie.frame(info.duration, true)?.data() == first);
        }
        Ok(())
    }
    #[test]
    fn assets_reject_traversal_load_builtin_and_gradients() {
        assert!(background_path("/wallpapers/../my.png").is_err());
        let mut e = Edit::default();
        assert!(backgrounds().contains(&e.wallpaper));
        let mut bg = Background::new(&e, [320, 180]).unwrap();
        assert_eq!(
            bg.frame(0., None).unwrap().pixel(20, 50).unwrap().alpha(),
            255
        );
        e.wallpaper = "linear-gradient(90deg, #ff0000, #0000ff)".into();
        let pix = Background::new(&e, [200, 50])
            .unwrap()
            .frame(0., None)
            .unwrap();
        assert!(pix.pixel(3, 4).unwrap().red() > 240);
        assert!(pix.pixel(194, 4).unwrap().blue() > 240);
    }
}
