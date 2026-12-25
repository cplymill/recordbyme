use super::*;
use crate::scene::AVATAR_CANVAS;

const PRESETS: [[u8; 3]; 7] = [
    [25, 86, 99],
    [43, 65, 136],
    [98, 66, 151],
    [176, 66, 91],
    [232, 149, 82],
    [240, 234, 220],
    AVATAR_CANVAS,
];

impl AvatarOptions {
    fn photo(&mut self, path: &Path) -> Result<(), &'static str> {
        let image = avatar_sheet::read_background(path)?;
        self.background = AvatarBackground::Picture(Arc::new(image));
        self.background_images = Default::default();
        Ok(())
    }

    // Show the actual 16:9 and 1:1 center crops. The checkerboard can only
    // appear in this dialog. It never enters the video or the avatar file.
    pub(super) fn backdrop(&mut self, ui: &Ui, r: Rect, solo: bool) {
        let p = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
        if solo {
            p.rect_filled(
                r,
                0,
                Color32::from_rgb(AVATAR_CANVAS[0], AVATAR_CANVAS[1], AVATAR_CANVAS[2]),
            );
        } else if self.background_open {
            let c = colors(ui);
            p.rect_filled(r, 0, c.field);
            let tile = r.width() / 12.;
            for y in 0..12 {
                for x in (y % 2..12).step_by(2) {
                    p.rect_filled(
                        area(
                            r.left() + x as f32 * tile,
                            r.top() + y as f32 * tile,
                            tile,
                            tile,
                        ),
                        0,
                        c.edge,
                    );
                }
            }
        }
        match &self.background {
            AvatarBackground::Transparent => {}
            AvatarBackground::Color([red, green, blue]) => {
                p.rect_filled(r, 0, Color32::from_rgb(*red, *green, *blue));
            }
            AvatarBackground::Picture(image) => {
                let handle = self.background_images[usize::from(solo)].get_or_insert_with(|| {
                    let src = if solo { &image.wide } else { &image.square };
                    let pixels = src
                        .bgra
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .map(|&[b, g, r, a]| Color32::from_rgba_premultiplied(r, g, b, a))
                        .collect();
                    let photo = ColorImage::new([src.width as usize, src.height as usize], pixels);
                    ui.ctx()
                        .load_texture("avatar background", photo, TextureOptions::LINEAR)
                });
                p.image(handle.id(), r, area(0., 0., 1., 1.), Color32::WHITE);
            }
        }
    }

    pub(super) fn background_panel(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        can_browse: bool,
    ) -> Result<(), &'static str> {
        let c = colors(ui);
        title_in(
            ui,
            area(r.left(), r.top(), r.width() - 120., 36.),
            Align2::LEFT_CENTER,
            tr("Background"),
            17.,
            c.ink,
        );
        if button(
            ui,
            area(r.right() - 108., r.top(), 108., 36.),
            tr("Done"),
            icon::CHECK,
            c.mint,
            true,
        )
        .clicked()
        {
            self.background_open = false;
            return Ok(());
        }
        let mode = match self.background {
            AvatarBackground::Transparent => 0,
            AvatarBackground::Color(_) => 1,
            AvatarBackground::Picture(_) => 2,
        };
        let choice = segments(
            ui,
            area(r.left(), r.top() + 44., r.width(), 36.),
            "avatar backdrop",
            &[tr("Transparent"), tr("Solid color"), tr("Picture")],
            Some(mode),
        );
        if let Some(which) = choice
            && which != mode
            && which < 2
        {
            self.background = if which == 0 {
                AvatarBackground::Transparent
            } else {
                AvatarBackground::Color(PRESETS[0])
            };
            self.background_images = Default::default();
        }
        let panel = Rect::from_min_max(r.min + vec2(0., 90.), r.max - vec2(0., 92.));
        paint(ui, panel, 10, c.field, c.edge);
        let width = (panel.width() - 12.).min((panel.height() - 12.) * 16. / 9.);
        let view = Rect::from_center_size(panel.center(), vec2(width, width * 9. / 16.));
        self.backdrop(ui, view, true);
        if let Some(handle) = &self.preview {
            draw_thumbnail(ui, handle, view.center(), view.height());
        }
        let controls = area(r.left(), r.bottom() - 83., r.width(), 36.);
        if let AvatarBackground::Color(rgb) = &mut self.background {
            for (i, preset) in PRESETS.into_iter().enumerate() {
                let r = area(controls.left() + i as f32 * 40., controls.top(), 36., 36.);
                let swatch = hit(ui, r, ("backdrop color", i), true);
                if swatch.clicked() {
                    *rgb = preset;
                }
                let [red, green, blue] = preset;
                let color = Color32::from_rgb(red, green, blue);
                let edge = if *rgb == preset {
                    c.mint
                } else if swatch.hovered() {
                    c.ink
                } else {
                    c.edge
                };
                paint(ui, r, 8, c.field, edge);
                ui.painter().rect_filled(r.shrink(4.), 5, color);
            }
            let picker = Rect::from_min_max(controls.min + vec2(291., 0.), controls.max);
            ui.scope_builder(
                UiBuilder::new()
                    .max_rect(picker)
                    .layout(eframe::egui::Layout::right_to_left(Align::Center)),
                |ui| {
                    ui.spacing_mut().interact_size = vec2(48., 32.);
                    ui.color_edit_button_srgb(rgb)
                        .on_hover_text(tr("Custom color"));
                    ui.monospace(format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2]));
                },
            );
        } else if matches!(self.background, AvatarBackground::Transparent) {
            centered_title(
                ui,
                controls,
                tr("The screen shows through. Avatar alone uses a dark canvas."),
                14.,
                c.soft,
            );
        }
        let mut browse = choice == Some(2);
        if matches!(self.background, AvatarBackground::Picture(_)) {
            browse |= button(
                ui,
                controls,
                tr("Change picture"),
                icon::IMAGE_SQUARE,
                c.ink,
                can_browse,
            )
            .clicked();
        }
        let note = area(r.left(), r.bottom() - 38., r.width(), 36.);
        centered_title(
            ui,
            note,
            tr("Full scene above. The square preview shows the screen overlay."),
            14.,
            c.soft,
        );
        if can_browse {
            if let Some(path) = ui.input(|input| {
                input
                    .raw
                    .dropped_files
                    .iter()
                    .find_map(|file| file.path.clone())
            }) {
                self.photo(&path)?;
            } else if browse
                && !cfg!(any(test, feature = "screenshots"))
                && let Some(path) = picker::choose(Media::Background)?
            {
                self.photo(&path)?;
            }
        } else if browse {
            return Err("Switch to Be right back before opening a file picker.");
        }
        Ok(())
    }
}
