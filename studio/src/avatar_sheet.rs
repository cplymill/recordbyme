//! RES Producer Avatar v1. A single 1024² PNG named <name>.rbm.png.
//! Row = open / closed eyes, column = resting / speaking. No sidecars,
//! executable content, path references, or required editor software.
use crate::{
    art::SIZE,
    edit::{media::read_small, project::save_bytes},
    live_face::Layout,
};
use image::{DynamicImage, ImageDecoder, ImageFormat, RgbaImage, imageops};
use std::{
    fs,
    io::{Cursor, Write},
    path::{Path, PathBuf},
    sync::Arc,
};
use tiny_skia::{IntSize, Pixmap};

const SHEET: u32 = SIZE * 2;
const SUFFIX: &str = ".rbm.png";
const IMAGE_ERROR: &str = "Choose a PNG or JPEG up to 4096 × 4096 and 16 MB.";
const SHEET_ERROR: &str = "An .rbm.png avatar must be a 1024 × 1024 PNG with four 512 × 512 poses.";
const EMPTY: &str = "That pose is empty. Choose a visible image.";
const WRITE_ERROR: &str = "Could not save the avatar. Choose a writable folder.";

#[derive(Clone)]
pub struct Picture {
    pub name: String,
    pub layout: Option<Layout>,
    pub portrait: Option<Layout>,
    rest: Arc<Pixmap>,
    extra: [Option<Arc<Pixmap>>; 3],
}

pub fn is_sheet(path: &Path) -> bool {
    path.file_name()
        .is_some_and(|n| n.to_string_lossy().to_ascii_lowercase().ends_with(SUFFIX))
}

pub fn title(path: &Path) -> String {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let label = if is_sheet(path) {
        stem.get(..stem.len().saturating_sub(4)).unwrap_or_default()
    } else {
        &stem
    };
    clean_name(label)
}

pub fn clean_name(name: &str) -> String {
    let label: String = name
        .trim()
        .chars()
        .filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '(' | ')'))
        .take(40)
        .collect();
    let label = label.trim();
    let upper = label.to_ascii_uppercase();
    let numbered_device = ["COM", "LPT"].iter().any(|prefix| {
        upper.strip_prefix(prefix).is_some_and(|n| {
            matches!(
                n,
                "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        })
    });
    if label.is_empty() {
        "Avatar".into()
    } else if numbered_device || matches!(upper.as_str(), "CON" | "PRN" | "AUX" | "NUL") {
        format!("{label} avatar")
    } else {
        label.into()
    }
}

const FACE_TAG: &str = "rbm.face.v1";
const MOTION_TAG: &str = "rbm.motion.v1";

/// Read only bounded, pre-image, uncompressed text. Unknown metadata is
/// discarded. Neither key can request camera use or supply a source crop.
fn settings(data: &[u8]) -> (Option<Layout>, Option<Layout>) {
    let mut decoder = png::Decoder::new(Cursor::new(data));
    decoder.set_limits(png::Limits { bytes: 1024 * 1024 });
    decoder.set_ignore_iccp_chunk(true);
    let Ok(reader) = decoder.read_info() else {
        return (None, None);
    };
    let fields = &reader.info().uncompressed_latin1_text;
    let unique = |name: &str| {
        let mut values = fields.iter().filter(|item| item.keyword == name);
        let value = values.next()?.text.as_str();
        values.next().is_none().then_some(value)
    };
    let layout = unique(FACE_TAG).and_then(Layout::parse);
    let motion = match unique(MOTION_TAG) {
        Some("portrait") => layout,
        Some(json) => Layout::parse(json),
        None => None,
    };
    (layout, motion)
}

fn image_bytes(path: &Path) -> Result<Vec<u8>, &'static str> {
    if !path.is_file() {
        return Err(IMAGE_ERROR);
    }
    read_small(path, 16 * 1024 * 1024).map_err(|_| IMAGE_ERROR)
}

fn decode(data: &[u8], sheet: bool) -> Result<RgbaImage, &'static str> {
    let mut reader = image::ImageReader::new(Cursor::new(data))
        .with_guessed_format()
        .map_err(|_| IMAGE_ERROR)?;
    if sheet && reader.format() != Some(ImageFormat::Png) {
        return Err(SHEET_ERROR);
    }
    if !matches!(reader.format(), Some(ImageFormat::Png | ImageFormat::Jpeg)) {
        return Err(IMAGE_ERROR);
    }
    let max = if sheet { SHEET } else { 4096 };
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(max);
    limits.max_image_height = Some(max);
    limits.max_alloc = Some(128 * 1024 * 1024);
    let error = if sheet { SHEET_ERROR } else { IMAGE_ERROR };
    reader.limits(limits.clone());
    let mut decoder = reader.into_decoder().map_err(|_| error)?;
    if sheet && decoder.dimensions() != (SHEET, SHEET) {
        return Err(SHEET_ERROR);
    }
    // Keep ImageReader::decode's allocation budget when reading orientation.
    limits.reserve(decoder.total_bytes()).map_err(|_| error)?;
    decoder.set_limits(limits).map_err(|_| error)?;
    // A phone photo may need to be rotated or mirrored. Sheet cells and
    // their coordinates always refer to the encoded grid.
    let orientation = if sheet {
        None
    } else {
        decoder.orientation().ok()
    };
    let mut image = DynamicImage::from_decoder(decoder).map_err(|_| error)?;
    if let Some(orientation) = orientation {
        image.apply_orientation(orientation);
    }
    // Resize premultiplied pixels so hidden RGB doesn't bleed through a soft edge.
    let mut data = image.into_rgba8();
    for px in data.pixels_mut() {
        let a = u16::from(px[3]);
        for c in &mut px.0[..3] {
            *c = ((u16::from(*c) * a + 127) / 255) as u8;
        }
    }
    Ok(data)
}

fn frame_image(image: RgbaImage) -> Option<Arc<Pixmap>> {
    if !image.pixels().any(|px| px[3] != 0) {
        return None;
    }
    Pixmap::from_vec(image.into_raw(), IntSize::from_wh(SIZE, SIZE)?).map(Arc::new)
}

/// Only decode a still picture. Never read animation tags or reuse a pose
/// sheet as a background by mistake.
pub fn read_background(path: &Path) -> Result<crate::scene::BackgroundImage, &'static str> {
    if is_sheet(path) {
        return Err("Choose a regular PNG or JPEG for the background.");
    }
    let mut data = decode(&image_bytes(path)?, false)?;
    if !data.pixels().any(|p| p[3] > 0) {
        return Err("Choose a visible background image.");
    }
    for p in data.pixels_mut() {
        p.0.swap(0, 2);
    }
    crate::scene::BackgroundImage::new(&crate::capture::Pixels {
        width: data.width(),
        height: data.height(),
        bgra: data.into_raw(),
    })
    .ok_or(IMAGE_ERROR)
}

pub fn read_pose(path: &Path) -> Result<Arc<Pixmap>, &'static str> {
    if is_sheet(path) {
        return Err("Use Import avatar to load a complete .rbm.png file.");
    }
    let image = DynamicImage::ImageRgba8(decode(&image_bytes(path)?, false)?)
        .resize(SIZE, SIZE, imageops::FilterType::Triangle)
        .into_rgba8();
    let mut square = RgbaImage::new(SIZE, SIZE);
    let x = (SIZE - image.width()) / 2;
    let y = (SIZE - image.height()) / 2;
    imageops::replace(&mut square, &image, i64::from(x), i64::from(y));
    frame_image(square).ok_or(EMPTY)
}

impl Picture {
    pub fn template(character: &'static crate::art::Character) -> Self {
        let pose = |speaking, blink| Arc::new(character.expression(speaking, blink));
        Self {
            name: character.name.into(),
            layout: Some(character.layout),
            portrait: None,
            rest: pose(false, false),
            extra: [
                Some(pose(true, false)),
                Some(pose(false, true)),
                Some(pose(true, true)),
            ],
        }
    }
    pub fn load(path: &Path) -> Result<Self, &'static str> {
        let name = title(path);
        if !is_sheet(path) {
            return Ok(Self {
                name,
                rest: read_pose(path)?,
                layout: None,
                portrait: None,
                extra: Default::default(),
            });
        }
        Self::from_sheet(name, &image_bytes(path)?)
    }
    fn from_sheet(name: String, data: &[u8]) -> Result<Self, &'static str> {
        let image = decode(data, true)?;
        let (layout, portrait) = settings(data);
        let cell = |i: u32| {
            frame_image(
                imageops::crop_imm(&image, i % 2 * SIZE, i / 2 * SIZE, SIZE, SIZE).to_image(),
            )
        };
        Ok(Self {
            name,
            rest: cell(0).ok_or(EMPTY)?,
            layout,
            portrait,
            extra: [cell(1), cell(2), cell(3)],
        })
    }
    pub fn pose(&self, index: usize) -> Option<&Pixmap> {
        if index == 0 {
            Some(&self.rest)
        } else {
            self.extra.get(index - 1)?.as_deref()
        }
    }
    pub fn set_pose(&mut self, index: usize, image: Option<Arc<Pixmap>>) {
        if index == 0 {
            if let Some(image) = image {
                self.rest = image;
            }
        } else if let Some(slot) = self.extra.get_mut(index - 1) {
            *slot = image;
        }
    }
    pub fn frame(&self, speaking: bool, blink: bool) -> &Pixmap {
        if blink {
            if speaking && let Some(image) = &self.extra[2] {
                return image;
            }
            if let Some(image) = &self.extra[1] {
                return image;
            }
        }
        if speaking && let Some(image) = &self.extra[0] {
            return image;
        }
        &self.rest
    }
    fn encode(&self) -> Result<Vec<u8>, &'static str> {
        let mut image = RgbaImage::new(SHEET, SHEET);
        for i in 0..4 {
            let Some(frame) = self.pose(i) else { continue };
            let i = i as u32;
            let (x0, y0) = (i % 2 * SIZE, i / 2 * SIZE);
            for (n, px) in frame.pixels().iter().enumerate() {
                let p = px.demultiply();
                let n = n as u32;
                image.put_pixel(
                    x0 + n % SIZE,
                    y0 + n / SIZE,
                    image::Rgba([p.red(), p.green(), p.blue(), p.alpha()]),
                );
            }
        }
        let mut png = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut png, SHEET, SHEET);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            if let Some(layout) = self.layout {
                let fields = serde_json::to_string(&layout.0).map_err(|_| WRITE_ERROR)?;
                encoder
                    .add_text_chunk(FACE_TAG.into(), fields)
                    .map_err(|_| WRITE_ERROR)?;
            }
            if let Some(portrait) = self.portrait {
                let data = if self.layout == Some(portrait) {
                    "portrait".into()
                } else {
                    serde_json::to_string(&portrait.0).map_err(|_| WRITE_ERROR)?
                };
                encoder
                    .add_text_chunk(MOTION_TAG.into(), data)
                    .map_err(|_| WRITE_ERROR)?;
            }
            let mut writer = encoder.write_header().map_err(|_| WRITE_ERROR)?;
            writer
                .write_image_data(image.as_raw())
                .map_err(|_| WRITE_ERROR)?;
            writer.finish().map_err(|_| WRITE_ERROR)?;
        }
        Ok(png)
    }
    /// The native save dialog already checked this exact filename for overwrite.
    pub fn export(&self, path: &Path) -> Result<(), &'static str> {
        if !is_sheet(path) {
            return Err("Keep the .rbm.png ending when saving an avatar.");
        }
        save_bytes(path, &self.encode()?).map_err(|_| WRITE_ERROR)
    }
    /// Store a new local copy only after an explicit Add action. Never persist
    /// the path to the artist's original or replace a previously saved entry.
    pub fn add(&self, folder: &Path) -> Result<PathBuf, &'static str> {
        fs::create_dir_all(folder).map_err(|_| WRITE_ERROR)?;
        let mut temp = tempfile::NamedTempFile::new_in(folder).map_err(|_| WRITE_ERROR)?;
        let data = self.encode()?;
        temp.write_all(&data)
            .and_then(|_| temp.as_file().sync_all())
            .map_err(|_| WRITE_ERROR)?;
        let label = clean_name(&self.name);
        let path = folder.join(format!("{label}{SUFFIX}"));
        temp.persist_noclobber(&path).map_err(|err| {
            if err.error.kind() == std::io::ErrorKind::AlreadyExists {
                "That avatar name is taken. Choose another name."
            } else {
                WRITE_ERROR
            }
        })?;
        Ok(path)
    }
}

pub fn saved(folder: &Path) -> Vec<PathBuf> {
    let mut paths: Vec<_> = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|t| t.is_file()))
        .map(|e| e.path())
        .filter(|path| is_sheet(path))
        .collect();
    paths.sort_by_cached_key(|path| title(path).to_lowercase());
    paths
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::art::{Design, LIBRARY};

    fn sheet(path: &Path, colors: [u8; 4]) {
        RgbaImage::from_fn(SHEET, SHEET, |x, y| {
            let n = (x / SIZE + 2 * (y / SIZE)) as usize;
            image::Rgba([colors[n], 11, 122, if colors[n] == 0 { 0 } else { 255 }])
        })
        .save(path)
        .unwrap();
    }

    #[test]
    fn poses_follow_the_documented_order_and_transparent_cells_remain_optional() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Sparrow.RBM.PNG");
        sheet(&path, [10, 20, 30, 40]);
        let art = Picture::load(&path).unwrap();
        assert_eq!(art.name, "Sparrow");
        let design = Design::Picture(Arc::new(art));
        for (t, voice, want) in [(0., 0., 10), (0., 0.8, 20), (3.75, 0., 30), (3.75, 0.8, 40)] {
            let pix = design.render(Default::default(), t, voice);
            assert_eq!(pix.data()[(256 * 512 + 256) * 4], want);
        }
        sheet(&path, [10, 20, 30, 0]);
        let mut art = Picture::load(&path).unwrap();
        assert_eq!(art.frame(true, true).data()[0], 30);
        assert!(art.pose(3).is_none());
        art.set_pose(2, None);
        assert_eq!(art.frame(false, true).data()[0], 10);
        assert_eq!(art.frame(true, true).data()[0], 20);
        let exported = dir.path().join("Bird.rbm.png");
        art.export(&exported).unwrap();
        let reopened = Picture::load(&exported).unwrap();
        assert!(reopened.pose(2).is_none() && reopened.pose(3).is_none());
        assert_eq!(reopened.frame(true, true).data()[0], 20);
        assert!(art.export(&dir.path().join("Bird.png")).is_err());
    }

    #[test]
    fn avatar_markers_round_trip_separately_without_enabling_camera_access() {
        let mut art = Picture::template(&LIBRARY[4]);
        let initial = art.layout.unwrap();
        for (live, motion) in [
            (Some(initial), Some(initial)),
            (Some(initial), Some(Layout::STANDARD)),
            (None, Some(initial)),
            (None, None),
        ] {
            art.layout = live;
            art.portrait = motion;
            let bytes = art.encode().unwrap();
            let reopened = Picture::from_sheet("test".into(), &bytes).unwrap();
            assert_eq!((reopened.layout, reopened.portrait), (live, motion));
            assert_eq!(reopened.pose(0).unwrap().pixel(0, 0).unwrap().alpha(), 0);
        }
    }

    #[test]
    fn invalid_repeated_or_unknown_text_never_picks_a_camera_or_a_crop() {
        let fields = serde_json::to_string(&Layout::STANDARD.0).unwrap();
        let encode = |tags: Vec<(&str, &str)>| {
            let mut bytes = Vec::new();
            let mut enc = png::Encoder::new(&mut bytes, 1, 1);
            for (k, v) in tags {
                enc.add_text_chunk(k.to_owned(), v.to_owned()).unwrap();
            }
            let mut out = enc.write_header().unwrap();
            out.write_image_data(&[127]).unwrap();
            out.finish().unwrap();
            settings(&bytes)
        };
        assert_eq!(
            encode(vec![(FACE_TAG, &fields), (MOTION_TAG, "portrait")]),
            (Some(Layout::STANDARD), Some(Layout::STANDARD))
        );
        for input in [
            vec![(FACE_TAG, "[]"), (MOTION_TAG, "portrait")],
            vec![
                (FACE_TAG, &fields),
                (FACE_TAG, &fields),
                (MOTION_TAG, "portrait"),
            ],
            vec![("camera", "on"), ("rbm.source.v1", &fields)],
            vec![(MOTION_TAG, &fields), (MOTION_TAG, "portrait")],
            vec![(MOTION_TAG, "portrait")],
        ] {
            assert_eq!(encode(input), (None, None));
        }
        assert_eq!(settings(&[]), (None, None));
    }

    #[test]
    fn phone_photos_follow_exif_orientation_but_sheet_cells_keep_their_positions() {
        use image::{
            ImageEncoder,
            codecs::{jpeg::JpegEncoder, png::PngEncoder},
        };
        // TIFF orientation 6 (90 degrees clockwise).
        let exif = b"II\x2A\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0";
        let rgb = image::RgbImage::from_fn(32, 16, |x, _| {
            image::Rgb(if x < 16 { [255, 0, 0] } else { [0, 0, 255] })
        });
        let mut jpeg = Vec::new();
        let mut encoder = JpegEncoder::new(&mut jpeg);
        encoder.set_exif_metadata(exif.to_vec()).unwrap();
        encoder.encode_image(&rgb).unwrap();
        let portrait = decode(&jpeg, false).unwrap();
        assert_eq!(portrait.dimensions(), (16, 32));
        assert!(portrait[(8, 4)][0] > 240 && portrait[(8, 26)][2] > 240);
        let mut image = RgbaImage::new(SHEET, SHEET);
        image.put_pixel(2, 1, image::Rgba([10, 20, 30, 255]));
        let mut png = Vec::new();
        let mut encoder = PngEncoder::new(&mut png);
        encoder.set_exif_metadata(exif.to_vec()).unwrap();
        encoder
            .write_image(&image, SHEET, SHEET, image::ExtendedColorType::Rgba8)
            .unwrap();
        assert_eq!(decode(&png, false).unwrap()[(SHEET - 2, 2)][3], 255);
        assert_eq!(decode(&png, true).unwrap()[(2, 1)][3], 255);
    }

    #[test]
    fn background_loader_accepts_bounded_pictures_without_reusing_avatar_sheets() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("backdrop.png");
        let opaque = |value| {
            RgbaImage::from_pixel(4, 4, image::Rgba(value))
                .save(&file)
                .unwrap()
        };
        opaque([85, 55, 20, 255]);
        let bg = read_background(&file).unwrap();
        assert_eq!(&bg.wide.bgra[..4], &[20, 55, 85, 255]);
        assert_eq!(&bg.square.bgra[..4], &[20, 55, 85, 255]);
        opaque([85, 55, 20, 0]);
        assert!(read_background(&file).is_err());
        let sheet = dir.path().join("sheet.rbm.png");
        Picture::template(&LIBRARY[2]).export(&sheet).unwrap();
        assert!(read_background(&sheet).is_err());
    }

    #[test]
    fn translucent_pixels_keep_straight_alpha_when_saved_and_reopened() {
        let dir = tempfile::tempdir().unwrap();
        let original = dir.path().join("Glass.png");
        let rgba = [255, 100, 10, 128];
        RgbaImage::from_pixel(96, 48, image::Rgba(rgba))
            .save(&original)
            .unwrap();
        let design = Picture::load(&original).unwrap();
        let path = design.add(dir.path()).unwrap();
        let sheet = image::open(&path).unwrap().into_rgba8();
        assert_eq!(sheet.dimensions(), (1024, 1024));
        assert!(
            sheet
                .get_pixel(256, 256)
                .0
                .iter()
                .zip(rgba)
                .all(|(a, b)| a.abs_diff(b) <= 1)
        );
        for (x, y) in [(256, 0), (256, 511), (768, 256), (256, 768), (768, 768)] {
            assert_eq!(sheet.get_pixel(x, y)[3], 0);
        }
        let loaded = Picture::load(&path).unwrap();
        assert_eq!(
            loaded.frame(true, true).data(),
            design.frame(false, false).data()
        );
        assert!(loaded.extra.iter().all(Option::is_none));
    }

    #[test]
    fn templates_round_trip_all_four_expressions_with_transparency() {
        let dir = tempfile::tempdir().unwrap();
        for (i, item) in LIBRARY.iter().enumerate() {
            let art = Picture::template(item);
            let path = art.add(dir.path()).unwrap();
            let loaded = Picture::load(&path).unwrap();
            assert_eq!(loaded.name, item.name);
            assert_eq!(loaded.layout, Some(item.layout));
            assert!(loaded.portrait.is_none());
            for n in 0..4 {
                let pix = loaded.pose(n).unwrap();
                assert_eq!(pix.width(), 512);
                assert_eq!(pix.height(), 512);
                assert_eq!(pix.data()[3], 0);
                assert!(
                    pix.data()
                        .iter()
                        .zip(art.pose(n).unwrap().data())
                        .all(|(a, b)| a.abs_diff(*b) <= 1)
                );
                for earlier in 0..n {
                    let other = loaded.pose(earlier).unwrap();
                    assert!(
                        pix.data()
                            .iter()
                            .zip(other.data())
                            .filter(|(a, b)| a != b)
                            .count()
                            > 100,
                        "{} does not animate {n}/{earlier}",
                        item.name
                    );
                }
            }
            if i == 0 {
                assert!(
                    art.add(dir.path()).is_err(),
                    "library add cannot overwrite an entry"
                );
            }
        }
        assert_eq!(saved(dir.path()).len(), 20);
    }

    #[test]
    fn rejects_malformed_oversize_and_blank_files_and_confines_library_names() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("Bad.rbm.png");
        fs::write(&file, b"not an image").unwrap();
        assert!(Picture::load(&file).is_err());
        RgbaImage::new(1024, 512).save(&file).unwrap();
        assert!(matches!(Picture::load(&file), Err(SHEET_ERROR)));
        sheet(&file, [0, 10, 20, 30]);
        assert!(matches!(Picture::load(&file), Err(EMPTY)));
        let jpeg = dir.path().join("ordinary.jpg");
        image::RgbImage::from_pixel(200, 100, image::Rgb([192, 28, 87]))
            .save(&jpeg)
            .unwrap();
        let mut imported = Picture::load(&jpeg).unwrap();
        assert_eq!(imported.frame(false, false).data()[3], 0);
        assert_eq!(
            imported.frame(false, false).data()[(256 * 512 + 256) * 4 + 3],
            255
        );
        imported.name = r"..\../Poppy: v1?".into();
        let saved = imported.add(dir.path()).unwrap();
        assert_eq!(saved.parent(), Some(dir.path()));
        assert_eq!(title(&saved), "Poppy v1");
        assert_ne!(clean_name("NUL"), "NUL");
        assert_eq!(clean_name(&"凛".repeat(41)), "凛".repeat(40));
        assert_eq!(clean_name("Olé 夕暮れ"), "Olé 夕暮れ");
        assert_eq!(
            clean_name(&format!("  {}", "凛".repeat(40))),
            "凛".repeat(40)
        );
        assert_eq!(clean_name(" ... "), "Avatar");
        assert_eq!(clean_name(" COM1. "), "COM1 avatar");
        assert_eq!(clean_name("hello\tworld. "), "helloworld");
        fs::copy(&jpeg, &file).unwrap();
        assert!(matches!(Picture::load(&file), Err(SHEET_ERROR)));
        let large = dir.path().join("large.png");
        RgbaImage::new(4097, 12).save(&large).unwrap();
        assert!(Picture::load(&large).is_err());
        fs::File::create(&large)
            .unwrap()
            .set_len(16 * 1024 * 1024 + 1)
            .unwrap();
        assert!(Picture::load(&large).is_err());
        assert!(Picture::load(dir.path()).is_err());
        let single = dir.path().join("normal.png");
        sheet(&single, [50, 70, 90, 110]);
        assert!(Picture::load(&single).unwrap().pose(1).is_none());
    }

    #[test]
    fn published_sample_matches_the_four_miso_expressions() {
        let sheet = recordbyme::workspace_root().join("docs/media/Miso.rbm.png");
        let actual = Picture::load(&sheet).expect("the example in the guide must import");
        assert_eq!(actual.name, "Miso");
        let miso = LIBRARY.iter().find(|item| item.name == "Miso").unwrap();
        let expected = Picture::template(miso);
        assert_eq!(
            actual.layout,
            Some(miso.layout),
            "regenerate Miso with its current live face layout"
        );
        assert!(actual.portrait.is_none());
        for i in 0..4 {
            let frame = actual.pose(i).expect("missing sample pose");
            let source = expected.pose(i).expect("missing Miso template pose");
            assert_eq!(frame.data().len(), source.data().len());
            // Straight alpha conversion can change an edge channel by one.
            let difference: u64 = frame
                .data()
                .iter()
                .zip(source.data())
                .map(|(a, b)| u64::from(a.abs_diff(*b).saturating_sub(1)))
                .sum();
            // Allow minor antialiasing differences between CPU implementations.
            assert!(
                difference < 4096,
                "regenerate the Miso sample, cell {i} changed by {difference}"
            );
        }
    }

    #[test]
    #[ignore = "Generate the documentation sample in the workspace scratch directory"]
    fn export_documentation_avatar() {
        let out = recordbyme::workspace_root().join(".tmp/avatar-v1");
        fs::create_dir_all(&out).unwrap();
        let sample = LIBRARY.iter().find(|item| item.name == "Miso").unwrap();
        let path = out.join("Miso.rbm.png");
        Picture::template(sample).export(&path).unwrap();
        assert_eq!(Picture::load(&path).unwrap().name, "Miso");
    }
}
