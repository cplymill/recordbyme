use crate::{
    app::Studio,
    art::{Design, LIBRARY, SIZE},
    avatar_sheet::{self, Picture},
    capture::CameraDevice,
    dialogs::note,
    live_face::{Features, Layout},
    picker::{self, Media},
    scene::AvatarBackground,
    style::*,
    tracking::Pose,
};
use eframe::egui::*;
use egui_phosphor::regular as icon;
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use tiny_skia::Pixmap;

mod background;
mod placement;

#[derive(Default)]
pub struct AvatarOptions {
    pub index: usize,
    pub live: bool,
    pub background: AvatarBackground,
    pub(crate) background_open: bool,
    background_images: [Option<TextureHandle>; 2],
    layouts: [Option<Layout>; LIBRARY.len()],
    fit: Option<placement::Fit>,
    camera: Option<CameraDevice>,
    query: String,
    thumbnails: [Option<TextureHandle>; LIBRARY.len()],
    preview: Option<TextureHandle>,
    preview_time: Option<f64>,
    preview_mode: usize,
    editing: bool,
    custom: Option<Arc<Picture>>,
    // Independent import defaults for Illustrated and Live face.
    original: [Option<Layout>; 2],
    paused_motion: Option<Layout>,
    poses: [Option<TextureHandle>; 4],
    saved: Vec<PathBuf>,
    feedback: Option<Result<&'static str, &'static str>>,
}

fn texture(ctx: &Context, image: &Pixmap) -> TextureHandle {
    let size = [image.width() as usize, image.height() as usize];
    ctx.load_texture(
        "avatar",
        ColorImage::from_rgba_premultiplied(size, image.data()),
        TextureOptions::LINEAR,
    )
}

fn draw_thumbnail(ui: &Ui, handle: &TextureHandle, center: Pos2, side: f32) {
    ui.painter().image(
        handle.id(),
        Rect::from_center_size(center, Vec2::splat(side)),
        area(0., 0., 1., 1.),
        Color32::WHITE,
    );
}

impl AvatarOptions {
    pub fn header(&mut self, ui: &mut Ui, r: Rect, error: Option<&str>, can_browse: bool) {
        let c = colors(ui);
        let button = hit(ui, area(r.left(), r.top(), 30., 30.), "avatar help", true);
        if button.hovered() {
            ui.painter().rect_filled(button.rect, 6, c.hover);
        }
        text(
            ui,
            button.rect.center(),
            Align2::CENTER_CENTER,
            icon::QUESTION,
            20.,
            c.soft,
        );
        let button = button.on_hover_text(tr("Avatar format"));
        let mut guide = false;
        Popup::menu(&button).show(|ui| {
            ui.set_width(360.);
            ui.spacing_mut().item_spacing.y = 8.;
            ui.strong("RES Producer Avatar v1");
            note(ui, tr("Choose a PNG or JPEG up to 4096 × 4096 and 16 MB."));
            note(
                ui,
                tr("An .rbm.png avatar must be a 1024 × 1024 PNG with four 512 × 512 poses."),
            );
            let (grid, _) = ui.allocate_exact_size(vec2(ui.available_width(), 78.), Sense::hover());
            for (i, label) in [
                tr("Rest"),
                tr("Speaking"),
                tr("Blink"),
                tr("Speaking + blink"),
            ]
            .into_iter()
            .enumerate()
            {
                let rect = area(
                    grid.left() + 182. * (i % 2) as f32,
                    grid.top() + 41. * (i / 2) as f32,
                    178.,
                    36.,
                );
                paint(ui, rect, 6, c.field, c.edge);
                centered_title(ui, rect.shrink(3.), label, 14., c.ink);
            }
            note(
                ui,
                tr("Choose a pose to replace it. Only Rest is required."),
            );
            note(ui, tr("Live face shows your real eyes and mouth."));
            ui.separator();
            ui.strong(format!("{}  →  {}", tr("Use as template"), tr("Save as…")));
            note(ui, tr("Save a shareable .rbm.png file."));
            ui.separator();
            guide = ui
                .add_enabled(
                    can_browse,
                    Button::new(tr("Save creator guide (PDF, English)…")),
                )
                .clicked();
        });
        if guide && can_browse && !cfg!(any(test, feature = "screenshots")) {
            self.feedback = match picker::save(Path::new("RES-Producer-Avatar-Guide.pdf")) {
                Ok(Some(path)) => Some(save_guide(&path)),
                Ok(None) => None,
                Err(e) => Some(Err(e)),
            };
        }
        let r = Rect::from_min_max(r.min + vec2(40., 0.), r.max);
        let (label, color) = if let Some(message) = error {
            (message, c.gold)
        } else if let Some(result) = self.feedback {
            match result {
                Ok(msg) => (msg, c.mint),
                Err(msg) => (msg, c.gold),
            }
        } else if !can_browse {
            (
                "Switch to Be right back before opening a file picker.",
                c.gold,
            )
        } else if self.background_open {
            ("Drop a PNG or JPEG for the background.", c.soft)
        } else if self.fit.is_some() {
            (
                if self.live {
                    "Live face shows your real eyes and mouth."
                } else {
                    "Softens speech and turns on aligned portraits."
                },
                c.soft,
            )
        } else {
            (
                "Drop a PNG, JPEG or .rbm.png here.",
                if ui.input(|i| !i.raw.hovered_files.is_empty()) {
                    c.mint
                } else {
                    c.soft
                },
            )
        };
        title_in(ui, r, Align2::RIGHT_CENTER, tr(label), 13.5, color);
    }

    pub fn open(&mut self, background: &AvatarBackground, active_camera: Option<&CameraDevice>) {
        self.camera = active_camera.cloned();
        self.background = background.clone();
        self.background_open = false;
        self.background_images = Default::default();
        self.fit = None;
        self.feedback = None;
        self.query.clear();
        self.preview_mode = 0;
        self.preview_time = None;
        self.refresh_saved();
    }
    fn refresh_saved(&mut self) {
        self.saved = crate::library::local()
            .map(|root| avatar_sheet::saved(&root.join("Avatars")))
            .unwrap_or_default();
    }
    pub fn refresh(&mut self, devices: &[CameraDevice]) {
        // Discovery never constitutes consent. Keep only the chosen source.
        self.camera = self
            .camera
            .as_ref()
            .and_then(|chosen| devices.iter().find(|device| *device == chosen))
            .cloned();
    }

    pub fn design(&self) -> Design {
        if self.editing
            && let Some(custom) = &self.custom
        {
            return Design::Picture(custom.clone());
        }
        Design::Character(&LIBRARY[self.index])
    }
    fn edit(&mut self, art: Picture) {
        self.poses = Default::default();
        self.original = [art.portrait.or(art.layout), art.layout.or(art.portrait)];
        self.paused_motion = None;
        self.custom = Some(Arc::new(art));
        self.editing = true;
        self.feedback = None;
        self.preview_time = None;
    }
    pub fn layout(&self) -> Layout {
        if self.editing
            && let Some(pic) = &self.custom
        {
            return if self.live {
                pic.layout.or(pic.portrait)
            } else {
                pic.portrait.or(pic.layout)
            }
            .unwrap_or(Layout::STANDARD);
        }
        self.layouts[self.index].unwrap_or(LIBRARY[self.index].layout)
    }
    pub fn template(&mut self) {
        let mut template = Picture::template(&LIBRARY[self.index]);
        template.layout = self.layouts[self.index].or(template.layout);
        self.edit(template);
    }
    fn import(&mut self, path: &Path) -> Result<(), &'static str> {
        let art = Picture::load(path)?;
        self.edit(art);
        Ok(())
    }

    /// The preview exercises the same renderer as the compositor. Never
    /// open a camera, start a mic or replace an on-air source to audition art.
    fn audition(&mut self, ui: &Ui, r: Rect) {
        let c = colors(ui);
        paint(ui, r, 12, c.field, c.edge);
        let now = ui.input(|i| i.time);
        let design = self.design();
        if self
            .preview_time
            .is_none_or(|last| self.preview_mode == 0 && now - last >= 0.049)
        {
            let pix = if self.preview_mode != 0 && !self.live {
                let speaking = matches!(self.preview_mode, 2 | 4);
                let blinking = matches!(self.preview_mode, 3 | 4);
                match &design {
                    Design::Picture(art) => art.frame(speaking, blinking).clone(),
                    Design::Character(c) => c.expression(speaking, blinking),
                }
            } else {
                let t = if cfg!(any(test, feature = "screenshots")) {
                    0.
                } else {
                    (now % 3600.) as f32
                };
                let pose = Pose {
                    yaw: 0.48 * (t * 1.6).sin(),
                    pitch: 0.22 * (t * 1.8).sin(),
                    roll: 0.10 * (t * 1.26).sin(),
                    ..Default::default()
                };
                if self.live {
                    design.render_live(pose, t, self.layout(), &Features::demo(t))
                } else {
                    let voice = (t * 2.1).sin().max(0.) * (t * 11.).sin().abs();
                    design.render(pose, t, voice)
                }
            };
            if let Some(texture) = &mut self.preview {
                texture.set(
                    ColorImage::from_rgba_premultiplied([SIZE as usize; 2], pix.data()),
                    TextureOptions::LINEAR,
                );
            } else {
                self.preview = Some(texture(ui.ctx(), &pix));
            }
            self.preview_time = Some(now);
        }
        if self.preview_mode == 0 {
            ui.ctx().request_repaint_after(Duration::from_millis(50));
        }
        let side = (r.height() - 34.).min(r.width() - 8.);
        let center = r.center() - vec2(0., 12.);
        self.backdrop(ui, Rect::from_center_size(center, Vec2::splat(side)), false);
        if let Some(handle) = &self.preview {
            draw_thumbnail(ui, handle, center, side);
        }
        let name = if self.live {
            format!("{}  ·  {}", tr("Demo"), design.name())
        } else {
            design.name().to_owned()
        };
        centered_title(
            ui,
            area(r.left() + 6., r.bottom() - 33., r.width() - 12., 25.),
            &name,
            17.,
            c.ink,
        );
    }

    fn preview_controls(&mut self, ui: &mut Ui, rect: Rect) {
        // The four manual buttons follow the same order as the cells of an avatar sheet.
        let auto = area(rect.left(), rect.top(), 54., rect.height());
        let selected = self.preview_mode;
        let mut next = segments(ui, auto, "auto pose", &[tr("Auto")], Some(selected));
        for (row, id, labels) in [
            (0, "eyes open", [tr("Rest"), tr("Speaking")]),
            (1, "eyes closed", [tr("Blink"), tr("Both")]),
        ] {
            let r = area(
                rect.left() + 60.,
                rect.top() + row as f32 * 35.,
                rect.width() - 60.,
                30.,
            );
            let first = row * 2 + 1;
            if let Some(i) = segments(ui, r, id, &labels, selected.checked_sub(first)) {
                next = Some(i + first);
            }
        }
        if let Some(mode) = next {
            self.preview_mode = mode;
            self.preview_time = None;
        }
    }

    fn gallery(&mut self, ui: &mut Ui, grid: Rect) {
        let query = self.query.trim().to_lowercase();
        let c = colors(ui);
        let gap = 7.;
        let pitch = (grid.size() + Vec2::splat(gap)) / vec2(5., 4.);
        let mut count = 0;
        for (i, item) in LIBRARY.iter().enumerate() {
            if !query.is_empty()
                && !item.name.to_lowercase().contains(&query)
                && !tr(item.kind).to_lowercase().contains(&query)
                && !item.kind.contains(&query)
            {
                continue;
            }
            let offset = vec2((count % 5) as f32, (count / 5) as f32) * pitch;
            let rect = Rect::from_min_size(grid.min + offset, pitch - Vec2::splat(gap));
            count += 1;
            let res = hit(ui, rect, ("character", i), true);
            let selected = i == self.index;
            let bg = if selected {
                c.select
            } else if res.hovered() {
                c.hover
            } else {
                c.field
            };
            paint(
                ui,
                rect,
                10,
                bg,
                if selected {
                    c.mint
                } else if res.hovered() {
                    c.muted
                } else {
                    c.edge
                },
            );
            let thumbnail = self.thumbnails[i].get_or_insert_with(|| {
                let pix = Design::Character(item).render(Pose::default(), 0., 0.);
                let rgba = image::RgbaImage::from_raw(SIZE, SIZE, pix.take()).unwrap();
                let preview = image::imageops::thumbnail(&rgba, 144, 144);
                ui.ctx().load_texture(
                    item.name,
                    ColorImage::from_rgba_premultiplied([144; 2], preview.as_raw()),
                    TextureOptions::LINEAR,
                )
            });
            draw_thumbnail(
                ui,
                thumbnail,
                rect.center() - vec2(0., 10.),
                (rect.height() - 21.).min(rect.width() - 2.),
            );
            centered_title(
                ui,
                area(
                    rect.left() + 3.,
                    rect.bottom() - 24.,
                    rect.width() - 6.,
                    20.,
                ),
                item.name,
                14.,
                if selected { c.mint } else { c.ink },
            );
            if selected {
                ui.painter()
                    .circle_filled(rect.right_top() + vec2(-12., 12.), 8., c.mint);
                text(
                    ui,
                    rect.right_top() + vec2(-12., 12.),
                    Align2::CENTER_CENTER,
                    icon::CHECK,
                    12.,
                    c.bg,
                );
            }
            if res
                .on_hover_text(format!("{}  ·  {}", item.name, tr(item.kind)))
                .clicked()
            {
                self.index = i;
                self.preview_time = None;
            }
        }
        if count == 0 {
            centered_title(ui, grid, tr("No matching avatars."), 15., c.soft);
        }
    }
    fn edit_poses(&mut self, ui: &mut Ui, r: Rect, can_browse: bool) -> Result<(), &'static str> {
        let c = colors(ui);
        let Some(custom) = &mut self.custom else {
            return Ok(());
        };
        let art = Arc::make_mut(custom);
        let label_w = 119.;
        title_in(
            ui,
            area(r.left(), r.top(), label_w - 8., 34.),
            Align2::LEFT_CENTER,
            tr("Avatar name"),
            14.,
            c.ink,
        );
        if ui
            .put(
                area(r.left() + label_w, r.top(), r.width() - label_w, 34.),
                TextEdit::singleline(&mut art.name)
                    .hint_text(tr("Avatar name"))
                    .char_limit(40)
                    .margin(Margin::symmetric(10, 7)),
            )
            .changed()
        {
            self.feedback = None;
        }
        let space = Rect::from_min_max(r.min + vec2(0., 44.), r.max - vec2(0., 41.));
        let size = (space.size() - Vec2::splat(8.)) * 0.5;
        let labels = [
            tr("Rest"),
            tr("Speaking"),
            tr("Blink"),
            tr("Speaking + blink"),
        ];
        for (i, label) in labels.into_iter().enumerate() {
            let offset = vec2((i % 2) as f32, (i / 2) as f32) * (size + Vec2::splat(8.));
            let rect = Rect::from_min_size(space.min + offset, size);
            let removable = i > 0 && art.pose(i).is_some();
            let target = if removable {
                Rect::from_min_max(rect.min, rect.max - vec2(33., 0.))
            } else {
                rect
            };
            let res = hit(ui, target, ("pose", i), can_browse);
            paint(
                ui,
                rect,
                9,
                if res.hovered() && can_browse {
                    c.hover
                } else {
                    c.field
                },
                c.edge,
            );
            let center = rect.center() - vec2(0., 9.);
            if let Some(frame) = art.pose(i) {
                let handle = self.poses[i].get_or_insert_with(|| texture(ui.ctx(), frame));
                draw_thumbnail(
                    ui,
                    handle,
                    center,
                    (rect.height() - 29.).min(rect.width() - 50.),
                );
            } else {
                text(ui, center, Align2::CENTER_CENTER, icon::PLUS, 27., c.soft);
            }
            centered_title(
                ui,
                area(
                    rect.left() + 10.,
                    rect.bottom() - 28.,
                    rect.width() - 20.,
                    22.,
                ),
                label,
                14.,
                c.ink,
            );
            if removable
                && icon_btn(
                    ui,
                    area(rect.right() - 32., rect.top() + 2., 30., 30.),
                    &format!("{} · {label}", tr("Remove")),
                    icon::X,
                    c.soft,
                )
            {
                art.set_pose(i, None);
                self.poses[i] = None;
                self.feedback = None;
                self.preview_time = None;
            }
            if res
                .on_hover_text(format!("{label}  ·  PNG / JPEG"))
                .clicked()
                && can_browse
                && !cfg!(any(test, feature = "screenshots"))
                && let Some(path) = picker::choose(Media::Avatar)?
            {
                art.set_pose(i, Some(avatar_sheet::read_pose(&path)?));
                self.poses[i] = None;
                self.feedback = None;
                self.preview_time = None;
            }
        }
        if self.live {
            centered_title(
                ui,
                area(r.left(), r.bottom() - 36., r.width(), 32.),
                tr("Live face uses the Rest pose."),
                13.,
                c.soft,
            );
        } else {
            let mut smooth = art.portrait.is_some();
            let w = (r.width() * 0.51).floor();
            if ui
                .put(
                    area(r.left(), r.bottom() - 36., w, 32.),
                    Checkbox::new(&mut smooth, tr("Portrait motion")),
                )
                .on_hover_text(tr("Softens speech and turns on aligned portraits."))
                .changed()
            {
                if smooth {
                    art.portrait = Some(
                        self.paused_motion
                            .take()
                            .or(art.layout)
                            .unwrap_or(Layout::STANDARD),
                    );
                } else {
                    self.paused_motion = art.portrait.take();
                }
                self.preview_time = None;
                self.feedback = None;
            }
            if smooth
                && button(
                    ui,
                    area(r.left() + w, r.bottom() - 37., r.width() - w, 34.),
                    tr("Position features"),
                    icon::SLIDERS_HORIZONTAL,
                    c.ink,
                    true,
                )
                .clicked()
            {
                self.start_fit();
            }
            if !smooth {
                title_in(
                    ui,
                    area(r.left() + w, r.bottom() - 36., r.width() - w, 32.),
                    Align2::RIGHT_CENTER,
                    tr("Only Rest is required."),
                    13.,
                    c.soft,
                );
            }
        }
        Ok(())
    }
    fn saved_menu(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        can_browse: bool,
    ) -> Result<(), &'static str> {
        let mut chosen = None;
        ui.scope_builder(
            UiBuilder::new().id_salt("saved avatars").max_rect(rect),
            |ui| {
                ui.spacing_mut().interact_size.y = 34.;
                ui.add_enabled_ui(!self.saved.is_empty(), |ui| {
                    ComboBox::from_id_salt("saved")
                        .selected_text(format!("{}  ({})", tr("My avatars"), self.saved.len()))
                        .width(rect.width() - 43.)
                        .truncate()
                        .height(250.)
                        .show_ui(ui, |ui| {
                            for path in &self.saved {
                                if ui
                                    .selectable_label(false, avatar_sheet::title(path))
                                    .clicked()
                                {
                                    chosen = Some(path.clone());
                                }
                            }
                        });
                });
            },
        );
        if let Some(path) = chosen {
            self.import(&path)?;
        }
        let folder = area(rect.right() - 36., rect.top(), 36., 34.);
        let show = hit(
            ui,
            folder,
            "avatar-folder",
            can_browse && !self.saved.is_empty(),
        );
        let c = colors(ui);
        paint(
            ui,
            folder,
            7,
            if show.hovered() { c.hover } else { c.field },
            c.edge,
        );
        text(
            ui,
            folder.center(),
            Align2::CENTER_CENTER,
            icon::FOLDER_OPEN,
            19.,
            if self.saved.is_empty() {
                c.muted
            } else {
                c.soft
            },
        );
        if show.on_hover_text(tr("Open folder")).clicked()
            && can_browse
            && let Some(root) = crate::library::local()
        {
            crate::library::reveal(&root.join("Avatars"))
                .map_err(|_| "Could not open the avatar folder.")?;
        }
        Ok(())
    }

    fn choose(&mut self, ui: &mut Ui, r: Rect, can_browse: bool) -> Result<(), &'static str> {
        let c = colors(ui);
        let tabs = area(r.left(), r.top(), r.width() * 0.48, 36.);
        let labels = [
            format!("{}  {}", tr("Built-in"), LIBRARY.len()),
            tr("Custom").to_owned(),
        ];
        if let Some(index) = segments(
            ui,
            tabs,
            "avatar tabs",
            &[&labels[0], &labels[1]],
            Some(usize::from(self.editing)),
        ) {
            self.editing = index == 1;
            self.feedback = None;
            self.preview_time = None;
            if self.editing && self.custom.is_none() {
                self.template();
            }
        }
        let tool = Rect::from_min_max(
            tabs.right_top() + vec2(10., 0.),
            pos2(r.right(), tabs.bottom()),
        );
        let grid = Rect::from_min_max(r.min + vec2(0., 46.), r.max - vec2(0., 52.));
        let file_w = if self.editing {
            (r.width() - 16.) / 3.
        } else {
            (r.width() - 8.) * 0.5
        };
        let file_btn = area(r.left(), r.bottom() - 40., file_w, 40.);
        let import = button(
            ui,
            file_btn,
            tr("Import avatar"),
            icon::UPLOAD_SIMPLE,
            c.ink,
            can_browse,
        )
        .on_hover_text(tr("Drop a PNG, JPEG or .rbm.png here."))
        .clicked();
        if self.editing {
            let selection = self.saved_menu(ui, tool, can_browse);
            let poses = self.edit_poses(ui, grid, can_browse);
            let Some(art) = &self.custom else {
                return Ok(());
            };
            let valid = !art.name.trim().is_empty();
            let add = button(
                ui,
                file_btn.translate(vec2(file_w + 8., 0.)),
                tr("Add to library"),
                icon::PLUS,
                c.ink,
                valid,
            )
            .clicked();
            let save = button(
                ui,
                file_btn.translate(vec2(2. * (file_w + 8.), 0.)),
                tr("Save as…"),
                icon::FLOPPY_DISK,
                c.ink,
                valid && can_browse,
            )
            .on_hover_text(tr("Save a shareable .rbm.png file."))
            .clicked();
            selection?;
            poses?;
            if add {
                let root = crate::library::local().ok_or("Could not open the avatar folder.")?;
                art.add(&root.join("Avatars"))?;
                self.refresh_saved();
                self.feedback = Some(Ok("Added to My avatars."));
            } else if save && can_browse && !cfg!(any(test, feature = "screenshots")) {
                let name = format!("{}.rbm.png", avatar_sheet::clean_name(&art.name));
                if let Some(path) = picker::save(Path::new(&name))? {
                    art.export(&path)?;
                    self.feedback = Some(Ok("Avatar sheet saved."));
                    self.refresh_saved();
                }
            }
        } else {
            search_box(
                ui,
                tool,
                "character search",
                &mut self.query,
                tr("Search avatars"),
            );
            self.gallery(ui, grid);
            if button(
                ui,
                file_btn.translate(vec2(file_w + 8., 0.)),
                tr("Use as template"),
                icon::PENCIL_SIMPLE,
                c.ink,
                true,
            )
            .on_hover_text(tr("Edit a copy of this character."))
            .clicked()
            {
                self.template();
            }
        }
        if can_browse {
            if let Some(path) = ui.input(|input| {
                input
                    .raw
                    .dropped_files
                    .iter()
                    .find_map(|file| file.path.clone())
            }) {
                self.import(&path)?;
            } else if import
                && !cfg!(any(test, feature = "screenshots"))
                && let Some(path) = picker::choose(Media::Avatar)?
            {
                self.import(&path)?;
            }
        }
        Ok(())
    }
    fn tracker(
        &mut self,
        ui: &mut Ui,
        cameras: &[CameraDevice],
        scanning: bool,
        changing: bool,
    ) -> bool {
        ui.spacing_mut().item_spacing.y = 6.;
        ui.strong(if self.live {
            tr("Camera · real eyes and mouth")
        } else {
            tr("Face tracking")
        });

        let mut refresh = false;
        ui.add_enabled_ui(!scanning, |ui| {
            ui.spacing_mut().interact_size.y = 34.;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.;
                let label = if scanning {
                    tr("Checking cameras…")
                } else {
                    self.camera.as_ref().map_or(
                        if self.live {
                            tr("Choose camera")
                        } else {
                            tr("No camera  ·  Voice only")
                        },
                        |c| c.name.as_str(),
                    )
                };
                let label = label.to_owned();
                let width = ui.available_width() - 39.;
                ui.allocate_ui(vec2(width, 36.), |ui| {
                    ComboBox::from_id_salt("tracker-camera")
                        .selected_text(&label)
                        .width(width)
                        .truncate()
                        .show_ui(ui, |ui| {
                            if !self.live {
                                ui.selectable_value(
                                    &mut self.camera,
                                    None,
                                    tr("No camera  ·  Voice only"),
                                );
                            }
                            for (i, cam) in cameras.iter().enumerate() {
                                ui.push_id(i, |ui| {
                                    ui.selectable_value(
                                        &mut self.camera,
                                        Some(cam.clone()),
                                        &cam.name,
                                    )
                                });
                            }
                        })
                        .response
                        .on_hover_text(label);
                });
                let (rect, _) = ui.allocate_exact_size(vec2(34., 34.), Sense::hover());
                refresh = icon_action(
                    ui,
                    rect,
                    tr("Refresh cameras"),
                    icon::ARROW_CLOCKWISE,
                    colors(ui).ink,
                    !scanning,
                );
            });
        });
        let hint = if self.live && !scanning && cameras.is_empty() {
            "No camera found. Connect a webcam and refresh."
        } else if changing {
            "Changing the camera switches to a silent break. Pick a scene to resume."
        } else if self.live {
            "Keep one face in view. Lost tracking restores the drawing."
        } else if self.camera.is_some() {
            "Your camera controls head movement on this PC. Only the avatar appears in the video."
        } else {
            "Turn on your microphone in Audio mixer to animate speech."
        };
        note(ui, tr(hint));
        refresh
    }
}

impl Studio {
    pub fn avatar_dialog(&mut self, ui: &mut Ui) {
        let changing = self.engine.active() && self.engine.program.scene.needs_camera();
        let can_browse = !self.engine.active() || self.engine.program.scene.is_card();
        let options = &mut self.avatar_options;
        let scanning = self.camera_scan.is_some();
        let height = (ui.ctx().content_rect().height() - 154.).clamp(400., 592.);
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
        let width = (rect.width() * 0.312).round();
        let left = area(
            rect.left(),
            rect.top(),
            rect.width() - width - 24.,
            rect.height(),
        );
        let right = area(rect.right() - width, rect.top(), width, rect.height());
        let divider = left.right() + 12.;
        line(ui, pos2(divider, rect.top()), pos2(divider, rect.bottom()));
        let mode = area(right.left(), right.top(), right.width(), 36.);
        if let Some(which) = segments(
            ui,
            mode,
            "avatar mode",
            &[tr("Illustrated"), tr("Live face")],
            Some(usize::from(options.live)),
        ) && options.live != (which == 1)
        {
            options.live = which == 1;
            options.fit = None;
            options.preview_mode = 0;
            options.preview_time = None;
            options.feedback = None;
            self.dialog_error = None;
        }
        let last = self.dialog_error;
        let result = if options.background_open {
            options.background_panel(ui, left, can_browse)
        } else if options.fit.is_some() {
            options.position(ui, left);
            Ok(())
        } else {
            options.choose(ui, left, can_browse)
        };
        if let Err(error) = result {
            self.dialog_error = Some(error);
            options.feedback = None;
        } else if ui.input(|i| i.pointer.any_click() || !i.raw.dropped_files.is_empty())
            && last.is_some()
        {
            self.dialog_error = None;
        }
        let preview = area(
            right.left(),
            mode.bottom() + 8.,
            right.width(),
            (height * 0.40 - 75. + if options.live { 24. } else { 0. }).clamp(98., 204.),
        );
        let poses = area(
            right.left(),
            preview.bottom() + 8.,
            right.width(),
            if options.live { 40. } else { 65. },
        );
        if options.live {
            let editing = options.fit.is_some();
            if button(
                ui,
                poses,
                if editing {
                    tr("Back to gallery")
                } else {
                    tr("Position features")
                },
                if editing {
                    icon::ARROW_LEFT
                } else {
                    icon::SLIDERS_HORIZONTAL
                },
                colors(ui).ink,
                true,
            )
            .clicked()
            {
                if editing {
                    options.fit = None
                } else {
                    options.background_open = false;
                    options.start_fit()
                }
            }
        } else {
            options.preview_controls(ui, poses);
        }
        options.audition(ui, preview);
        let background = area(right.left(), poses.bottom() + 8., right.width(), 34.);
        if button(
            ui,
            background,
            if options.background_open {
                tr("Back to gallery")
            } else {
                tr("Background")
            },
            if options.background_open {
                icon::ARROW_LEFT
            } else {
                icon::IMAGE_SQUARE
            },
            colors(ui).ink,
            true,
        )
        .clicked()
        {
            options.fit = None;
            options.background_open = !options.background_open;
            options.feedback = None;
            self.dialog_error = None;
        }
        let apply = area(right.left(), right.bottom() - 40., right.width(), 40.);
        let info = Rect::from_min_max(
            background.left_bottom() + vec2(0., 8.),
            apply.right_top() - vec2(0., 8.),
        );
        let mut refresh = false;
        ui.scope_builder(
            UiBuilder::new().id_salt("avatar tracking").max_rect(info),
            |ui| {
                ui.set_clip_rect(info.intersect(ui.clip_rect()));
                ScrollArea::vertical()
                    .id_salt("avatar notes")
                    .max_height(info.height())
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        refresh = options.tracker(ui, &self.cameras, scanning, changing);
                    });
            },
        );
        if refresh && !scanning && !cfg!(any(test, feature = "screenshots")) {
            self.camera_scan = Some(std::thread::spawn(CameraDevice::enumerate));
        }
        let camera = options.camera.clone();
        let label = if options.live {
            tr("Start live face")
        } else if camera.is_some() {
            tr("Start camera tracking")
        } else {
            tr("Use avatar")
        };
        let enabled = (!scanning || camera.is_none())
            && (!options.live || camera.is_some())
            && !options.design().name().trim().is_empty();
        let action = button(
            ui,
            apply,
            label,
            if options.live {
                icon::VIDEO_CAMERA
            } else {
                icon::SMILEY
            },
            colors(ui).mint,
            enabled,
        );
        let action = if options.live {
            action.on_hover_text(tr("Shows your real eyes and mouth. A camera is required."))
        } else {
            action
        };
        if action.clicked() {
            match self.change_camera(camera, true) {
                Ok(()) => self.dialog = None,
                Err(msg) => self.dialog_error = Some(msg),
            }
        }
    }
}

/// The save picker requests overwrite confirmation for the exact filename.
/// Never append an extension after the user has made that choice.
fn save_guide(path: &Path) -> Result<&'static str, &'static str> {
    const PDF: &[u8] = include_bytes!("../../docs/RES-Producer-Avatar-Guide.pdf");
    if !path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("pdf"))
    {
        return Err("Keep the .pdf ending when saving the guide.");
    }
    crate::edit::project::save_bytes(path, PDF)
        .map_err(|_| "Could not save the guide. Choose a writable folder.")?;
    Ok("Avatar guide saved.")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn camera_rescan_never_picks_a_replacement_or_activates_a_new_device() {
        let a = CameraDevice::test_device("usb-a");
        let b = CameraDevice::test_device("usb-b");
        let devices = [a.clone(), b.clone()];
        let mut options = AvatarOptions::default();
        options.refresh(&devices);
        assert!(options.camera.is_none());
        options.open(&AvatarBackground::Transparent, Some(&b));
        options.refresh(&devices);
        assert_eq!(options.camera.as_ref(), Some(&b));
        options.refresh(std::slice::from_ref(&a));
        assert!(options.camera.is_none());
        options.refresh(&devices);
        assert!(options.camera.is_none());
        options.camera = Some(a);
        options.open(&AvatarBackground::Transparent, None);
        assert!(options.camera.is_none(), "discard a canceled camera choice");
    }

    #[test]
    fn exported_guide_includes_the_current_portable_sample() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Avatar.PDF");
        save_guide(&path).unwrap();
        let data = std::fs::read(path).unwrap();
        assert!(data.starts_with(b"%PDF-"));
        // This guide embeds the attachment uncompressed so its exact bytes
        // can be verified without a PDF library or external program.
        let sheet = include_bytes!("../../docs/media/Miso.rbm.png");
        assert!(
            data.windows(sheet.len()).any(|w| w == sheet),
            "update the guide's Miso attachment"
        );
        for name in ["sample.rbm.png", "no-extension"] {
            let wrong = dir.path().join(name);
            std::fs::write(&wrong, b"original").unwrap();
            assert!(save_guide(&wrong).is_err());
            assert_eq!(std::fs::read(wrong).unwrap(), b"original");
        }
    }
}
