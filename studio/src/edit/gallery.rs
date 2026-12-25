//! Remember custom background choices independently of project history.
//! The gallery may remove a reference. It never deletes a source file.
use super::{Result, assets, media, project};
use crate::{library, style::*};
use eframe::egui::*;
use egui_phosphor::regular as icon;
use std::{
    collections::HashMap,
    path::Path,
    sync::{Arc, mpsc},
    thread,
};

const MAX_CUSTOM: usize = 48;
const MAX_BYTES: usize = 48 * 1024 * 1024;

fn legacy() -> Vec<String> {
    let Some(root) = library::legacy() else {
        return vec![];
    };
    let Ok(app) = project::read_json(&root.join("app-settings.json")) else {
        return vec![];
    };
    let paths = &app["recordly.editor.preferences"]["customWallpapers"];
    paths
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|p| p.as_str().map(str::to_owned))
        .collect()
}
fn normalize(items: Vec<String>) -> Vec<String> {
    let mut output = vec![];
    let mut size = 0;
    for mut path in items {
        if output.len() >= MAX_CUSTOM {
            break;
        }
        if path.is_empty() || size + path.len() > MAX_BYTES {
            continue;
        }
        if path.starts_with("data:image/") {
            if !path
                .split_once(',')
                .is_some_and(|(kind, data)| kind.ends_with(";base64") && !data.is_empty())
            {
                continue;
            }
        } else {
            let Ok(local) = media::local_path(&path, Path::new("")) else {
                continue;
            };
            if !(media::extension_is(&local, media::IMAGES)
                || media::extension_is(&local, media::VIDEO))
                || !local.is_file()
            {
                continue;
            }
            path = local.to_string_lossy().into_owned();
        }
        if !output.contains(&path) {
            size += path.len();
            output.push(path);
        }
    }
    output
}

#[derive(Clone)]
struct Item {
    id: Id,
    path: Arc<str>,
    custom: bool,
}
impl Item {
    fn thumbnail(&self) -> Result<ColorImage> {
        // Sample only packaged video. Opening a gallery should not start
        // decoding every movie a user previously added.
        if !self.custom && media::extension_is(Path::new(self.path.as_ref()), media::VIDEO) {
            let file = assets::background_path(&self.path)?;
            let mut movie = assets::MovingImage::open(&file, [112, 63])?;
            let frame = movie.frame(0., false)?;
            return Ok(ColorImage::from_rgba_premultiplied(
                [frame.width() as usize, frame.height() as usize],
                frame.data(),
            ));
        }
        let thumb = assets::read_image(&self.path)?
            .thumbnail(112, 72)
            .into_rgba8();
        Ok(ColorImage::from_rgba_unmultiplied(
            [thumb.width() as usize, thumb.height() as usize],
            &thumb,
        ))
    }
    fn new(path: String, custom: bool) -> Self {
        Self {
            id: Id::new(&path),
            path: path.into(),
            custom,
        }
    }
}
pub struct Gallery {
    images: HashMap<Id, TextureHandle>,
    items: Vec<Item>,
    tx: mpsc::Sender<Item>,
    rx: mpsc::Receiver<(Id, ColorImage)>,
    pub aspect: String,
    expanded: bool,
}
impl Gallery {
    pub fn new(ctx: &Context) -> Self {
        let (tx, queue) = mpsc::channel::<Item>();
        let (out, rx) = mpsc::channel();
        let names = assets::backgrounds();
        let saved = library::load::<Option<Vec<String>>>("wallpapers.json").unwrap_or_else(legacy);
        let items: Vec<_> = normalize(saved)
            .into_iter()
            .map(|n| Item::new(n, true))
            .chain(names.into_iter().map(|n| Item::new(n, false)))
            .collect();
        let ctx = ctx.clone();
        if !cfg!(test) {
            for item in &items {
                let _ = tx.send(item.clone());
            }
            thread::spawn(move || {
                for item in queue {
                    let Ok(img) = item.thumbnail() else {
                        continue;
                    };
                    if out.send((item.id, img)).is_err() {
                        break;
                    }
                    ctx.request_repaint();
                }
            });
        }
        Self {
            items,
            images: HashMap::new(),
            tx,
            rx,
            aspect: "16:9".into(),
            expanded: false,
        }
    }
    fn save(&self) -> Result<()> {
        let paths: Vec<&str> = self
            .items
            .iter()
            .filter(|p| p.custom)
            .map(|item| item.path.as_ref())
            .collect();
        library::store("wallpapers.json", &paths)
    }
    pub fn remember(&mut self, path: &str) -> Result<()> {
        if self.items.iter().any(|i| i.path.as_ref() == path) {
            return Ok(());
        }
        let used: usize = self
            .items
            .iter()
            .filter(|i| i.custom)
            .map(|i| i.path.len())
            .sum();
        if self.items.iter().filter(|i| i.custom).count() >= MAX_CUSTOM
            || used + path.len() > MAX_BYTES
        {
            return Err(
                "This background is applied. Remove a gallery item before saving more.".into(),
            );
        }
        let item = Item::new(path.to_owned(), true);
        let _ = self.tx.send(item.clone());
        self.items.insert(0, item);
        self.save()
    }
    pub fn draw(&mut self, ui: &mut Ui, current: &mut String) -> Result<()> {
        for (id, thumb) in self.rx.try_iter() {
            if !self.items.iter().any(|p| p.id == id) {
                continue;
            }
            self.images.insert(
                id,
                ui.ctx()
                    .load_texture("Wallpaper thumbnail", thumb, TextureOptions::LINEAR),
            );
        }
        let width = ui.available_width();
        let cols = if width < 250. { 5 } else { 6 };
        let size = (width - 5. * (cols - 1) as f32) / cols as f32;
        let count = if self.expanded {
            self.items.len()
        } else {
            cols * 2
        };
        let (r, _) = ui.allocate_exact_size(
            vec2(
                width,
                (count.min(self.items.len()).div_ceil(cols)) as f32 * (size * 0.72 + 5.),
            ),
            Sense::hover(),
        );
        for (i, item) in self.items.iter().take(count).enumerate() {
            let b = area(
                r.left() + (i % cols) as f32 * (size + 5.),
                r.top() + (i / cols) as f32 * (size * 0.72 + 5.),
                size,
                size * 0.72,
            );
            let name = item.path.as_ref();
            let label = if name.starts_with("data:") {
                tr("Custom wallpaper")
            } else {
                name.rsplit(['/', '\\']).next().unwrap_or_default()
            };
            let response = hit(ui, b, item.id, true).on_hover_text(label);
            paint(ui, b, 6, colors(ui).field, colors(ui).edge);
            let video = media::extension_is(Path::new(label), media::VIDEO);
            if let Some(tex) = self.images.get(&item.id) {
                ui.painter().add(Shape::from(
                    epaint::RectShape::filled(b, 6, Color32::WHITE)
                        .with_texture(tex.id(), area(0., 0., 1., 1.)),
                ));
                if video {
                    ui.painter()
                        .circle_filled(b.center(), 8., Color32::from_black_alpha(150));
                    text(
                        ui,
                        b.center(),
                        Align2::CENTER_CENTER,
                        icon::PLAY,
                        11.,
                        Color32::WHITE,
                    );
                }
            } else {
                text(
                    ui,
                    b.center(),
                    Align2::CENTER_CENTER,
                    if video {
                        icon::PLAY
                    } else {
                        icon::IMAGE_SQUARE
                    },
                    15.,
                    colors(ui).muted,
                );
            }
            if current == name
                || response.hovered()
                || (!item.custom
                    && current.strip_prefix("/wallpapers/").is_some_and(|file| {
                        name.strip_prefix("/wallpapers/")
                            == Some(recordbyme::wallpapers::filename(file))
                    }))
            {
                ui.painter().rect_stroke(
                    b.expand(1.),
                    6,
                    Stroke::new(1.7_f32, colors(ui).mint),
                    StrokeKind::Outside,
                );
            }
            if response.clicked() {
                *current = name.to_owned();
            }
        }
        if ui
            .add_sized(
                [ui.available_width(), 29.],
                Button::new(if self.expanded {
                    tr("Fewer wallpapers")
                } else {
                    tr("All wallpapers")
                }),
            )
            .clicked()
        {
            self.expanded = !self.expanded
        }
        if self
            .items
            .iter()
            .any(|item| item.custom && item.path.as_ref() == current)
            && ui.small_button(tr("Remove from gallery")).clicked()
        {
            self.images.remove(&Id::new(&*current));
            self.items
                .retain(|item| !item.custom || item.path.as_ref() != current);
            self.save()?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::{Engine, engine::general_purpose::STANDARD};
    #[test]
    fn moving_background_gets_a_preview() {
        let video = Item::new("/wallpapers/northern-current.mp4".into(), false);
        let frame = video.thumbnail().unwrap();
        assert_eq!(frame.size, [112, 63]);
        assert!(frame.pixels.iter().any(|p| *p != frame.pixels[0]));
    }
    #[test]
    fn gallery_restores_embedded_images_and_local_files_only_once() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("custom photo.png");
        let png = tiny_skia::Pixmap::new(22, 13)
            .unwrap()
            .encode_png()
            .unwrap();
        std::fs::write(&file, &png).unwrap();
        let inline = format!("data:image/png;base64,{}", STANDARD.encode(png));
        let file = file.to_string_lossy().into_owned();
        let valid = normalize(vec![
            inline.clone(),
            "https://example.org/a.png".into(),
            file.clone(),
            "data:text/plain;base64,AAA".into(),
            file.clone(),
            "data:image/png;base64,".into(),
            inline.clone(),
        ]);
        assert_eq!(valid, [inline, file.clone()]);
        for path in valid {
            assert_eq!(assets::read_image(&path).unwrap().width(), 22);
        }
        let mut gallery = Gallery::new(&Context::default());
        gallery.remember(&file).unwrap();
        gallery.remember(&file).unwrap();
        assert_eq!(gallery.items.iter().filter(|i| i.custom).count(), 1);
        assert!(Path::new(&file).exists());
    }
}
