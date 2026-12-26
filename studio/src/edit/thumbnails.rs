//! Small previews live near the start of native project JSON. Inspect just
//! that prefix, or the older adjacent PNG. Never open project media to browse.
use super::media;
use base64::{Engine, engine::general_purpose::STANDARD};
use eframe::egui::{ColorImage, Context, TextureHandle, TextureOptions};
use image::{DynamicImage, ImageFormat, ImageReader, Rgba, RgbaImage};
use std::{
    collections::HashMap,
    fs,
    io::{BufRead, BufReader, Cursor, Read},
    path::{Path, PathBuf},
    sync::mpsc,
    thread,
};

const LIMIT: u64 = 160 * 1024;
const KEYS: [&str; 2] = ["\"resProducerPreview\"", "\"recordByMePreview\""];
pub fn encode(image: &ColorImage) -> Option<String> {
    let [w, h] = image.size;
    if w == 0 || h == 0 {
        return None;
    }
    let pixels = RgbaImage::from_fn(w as u32, h as u32, |x, y| {
        Rgba(image[(x as usize, y as usize)].to_srgba_unmultiplied())
    });
    let small = DynamicImage::ImageRgba8(pixels).thumbnail(192, 108);
    let mut data = Cursor::new(Vec::new());
    small.write_to(&mut data, ImageFormat::Png).ok()?;
    let png = STANDARD.encode(data.get_ref());
    (png.len() < LIMIT as usize - 1024).then_some(png)
}
fn embedded(project: &Path) -> Option<Vec<u8>> {
    // encode() writes this as the second field of a pretty-printed document.
    // A document formatted differently can still be opened normally.
    let prefix = BufReader::new(fs::File::open(project).ok()?.take(LIMIT));
    for line in prefix.lines().take(5) {
        let line = line.ok()?;
        if let Some(value) = KEYS
            .iter()
            .find_map(|key| line.trim_start().strip_prefix(key))
        {
            let value = value
                .trim_start()
                .strip_prefix(':')?
                .trim()
                .trim_end_matches(',');
            let encoded: &str = serde_json::from_str(value).ok()?;
            return STANDARD.decode(encoded).ok();
        }
    }
    None
}
fn read(project: &Path) -> Option<ColorImage> {
    let data = embedded(project).or_else(|| {
        let mut path = project.as_os_str().to_owned();
        path.push(".preview.png");
        let path = Path::new(&path);
        if !fs::symlink_metadata(path).ok()?.is_file() {
            return None;
        }
        media::read_small(path, 4 * 1024 * 1024).ok()
    })?;
    let mut reader = ImageReader::with_format(Cursor::new(data), ImageFormat::Png);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(32 * 1024 * 1024);
    reader.limits(limits);
    let frame = reader.decode().ok()?.thumbnail(192, 108).into_rgba8();
    Some(ColorImage::from_rgba_unmultiplied(
        [frame.width() as usize, frame.height() as usize],
        &frame,
    ))
}

pub struct Thumbnails {
    textures: HashMap<PathBuf, TextureHandle>,
    ready: mpsc::Receiver<(PathBuf, Option<ColorImage>)>,
}
impl Thumbnails {
    pub fn load(paths: &[PathBuf]) -> Self {
        let (tx, ready) = mpsc::channel();
        let projects = paths
            .iter()
            .filter(|p| media::extension_is(p, media::PROJECT))
            .cloned()
            .collect::<Vec<_>>();
        if !projects.is_empty() {
            thread::spawn(move || {
                for project in projects {
                    // Even a miss checks that the library is still open.
                    let img = read(&project);
                    if tx.send((project, img)).is_err() {
                        break;
                    }
                }
            });
        }
        Self {
            textures: HashMap::new(),
            ready,
        }
    }
    pub fn refresh(&mut self, ctx: &Context) {
        loop {
            match self.ready.try_recv() {
                Ok((_, None)) => continue,
                Ok((path, Some(img))) => {
                    self.textures.insert(
                        path,
                        ctx.load_texture("Project preview", img, TextureOptions::LINEAR),
                    );
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(std::time::Duration::from_millis(45));
                    break;
                }
                Err(mpsc::TryRecvError::Disconnected) => break,
            }
        }
    }
    pub fn get(&self, path: &Path) -> Option<&TextureHandle> {
        self.textures.get(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::model::Project;
    #[test]
    fn imported_preview_carries_over_under_the_native_key() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("first.import");
        let image = ColorImage::filled([160, 90], eframe::egui::Color32::BLUE);
        let png = encode(&image).unwrap();
        let data = serde_json::json!({
            "recordByMePreview":png, "videoPath":"clip.mp4","version":2,"editor":{}
        });
        fs::write(&file, serde_json::to_vec_pretty(&data).unwrap()).unwrap();
        assert_eq!(read(&file).unwrap().pixels[0], eframe::egui::Color32::BLUE);
        let mut project = Project::decode(data).unwrap();
        project.editor.initialize(2000.).unwrap();
        let saved = project.encode(2000.).unwrap();
        let fields: serde_json::Value = serde_json::from_slice(&saved).unwrap();
        assert_eq!(fields["resProducerPreview"], png);
        assert!(fields.get("recordByMePreview").is_none());
        let new = file.with_extension(media::PROJECT_EXT);
        fs::write(&new, saved).unwrap();
        assert_eq!(read(&new).unwrap().pixels[0], eframe::egui::Color32::BLUE);
    }

    #[test]
    fn new_previews_stay_in_the_project_and_old_adjacent_pngs_are_read_only() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("A.resproj");
        let red = ColorImage::filled([640, 360], eframe::egui::Color32::RED);
        let data = encode(&red).unwrap();
        let adjacent = dir.path().join("A.resproj.preview.png");
        let old = STANDARD.decode(&data).unwrap();
        fs::write(&file, b"{}").unwrap();
        fs::write(&adjacent, &old).unwrap();
        assert_eq!(read(&file).unwrap().size, [192, 108]);
        let blue = ColorImage::filled([300, 450], eframe::egui::Color32::BLUE);
        let mut project = Project {
            res_producer_preview: encode(&blue),
            ..Default::default()
        };
        project.editor.initialize(2000.).unwrap();
        project
            .extra
            .insert("more".into(), serde_json::json!("x".repeat(512 * 1024)));
        let bytes = project.encode(2000.).unwrap();
        fs::write(&file, bytes).unwrap();
        let preview = read(&file).unwrap();
        assert_eq!(preview.size, [72, 108]);
        assert_eq!(preview.pixels[0], eframe::egui::Color32::BLUE);
        assert_eq!(fs::read(&adjacent).unwrap(), old);
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
        fs::write(&file, b"{}").unwrap();
        fs::write(&adjacent, b"corrupt").unwrap();
        assert!(read(&file).is_none());
    }
}
