use super::{
    motion,
    session::{Command, Drag, Move, Session, Tab},
    settings::Settings,
    subtitles::clock,
    timeline::Item,
    workspace::{Event, Workspace},
};
use crate::{picker, style::*};
use eframe::egui::*;
use egui_phosphor::regular as icon;

pub fn within(ui: &mut Ui, id: impl std::hash::Hash, r: Rect, f: impl FnOnce(&mut Ui)) {
    ui.scope_builder(
        UiBuilder::new()
            .id_salt(id)
            .max_rect(r)
            .layout(Layout::top_down(Align::Min)),
        |ui| {
            ui.set_clip_rect(r.intersect(ui.clip_rect()));
            f(ui);
        },
    );
}
pub fn action(ui: &mut Ui, glyph: &str, label: &str) -> bool {
    ui.button(RichText::new(format!("{glyph}  {label}")).size(14.))
        .clicked()
}
pub fn primary(ui: &mut Ui, label: &str) -> bool {
    ui.add_sized(
        [ui.available_width(), 35.],
        Button::new(RichText::new(label).color(colors(ui).bg).strong())
            .fill(colors(ui).mint)
            .corner_radius(7),
    )
    .clicked()
}
pub fn section(ui: &mut Ui, label: &str) {
    ui.add_space(4.);
    ui.label(
        RichText::new(label)
            .font(heading(14.))
            .color(colors(ui).ink),
    );
    ui.add_space(1.);
}
pub fn hint(ui: &mut Ui, s: &str) {
    ui.label(RichText::new(s).size(12.5).color(colors(ui).soft));
}
pub fn choose(ui: &mut Ui, id: &str, value: &mut String, choices: &[(&str, &str)]) {
    let selected = choices
        .iter()
        .find(|(k, _)| *k == value)
        .map_or(value.as_str(), |p| p.1)
        .to_owned();
    ComboBox::from_id_salt(id)
        .width(ui.available_width())
        .truncate()
        .selected_text(selected.as_str())
        .show_ui(ui, |ui| {
            for &(v, label) in choices {
                ui.selectable_value(value, v.into(), label);
            }
        })
        .response
        .on_hover_text(selected);
}

impl Workspace {
    pub fn surface(&mut self, ui: &mut Ui) {
        let r = ui.max_rect();
        let (w, h) = (r.width(), r.height());
        let top = 58.;
        ui.painter()
            .rect_filled(area(0., 0., w, top), 0, colors(ui).panel);
        ui.painter().image(
            self.logo.id(),
            area(16., 12., 34., 34.),
            area(0., 0., 1., 1.),
            Color32::WHITE,
        );
        title(
            ui,
            pos2(60., top * 0.5),
            Align2::LEFT_CENTER,
            "RES Producer",
            19.,
            colors(ui).ink,
        );
        line(ui, pos2(0., top), pos2(w, top));
        let Some(s) = &mut self.session else {
            self.home(ui, r);
            return;
        };
        let tool = |ui: &mut Ui, x, tip: &str, glyph| {
            icon_btn(ui, area(x, 11., 36., 36.), tip, glyph, colors(ui).soft)
        };
        if tool(ui, 201., tr("Projects and recordings"), icon::STACK_SIMPLE) {
            self.event = Some(Event::Library)
        }
        if tool(
            ui,
            241.,
            &format!("{}  ·  Ctrl+O", tr("Open")),
            icon::FOLDER_OPEN,
        ) {
            self.event = Some(Event::Open(None))
        }
        if tool(
            ui,
            281.,
            &format!("{}  ·  Ctrl+S", tr("Save")),
            icon::FLOPPY_DISK,
        ) {
            self.event = Some(Event::Save(false))
        }
        line(ui, pos2(327., 18.), pos2(327., 40.));
        for (x, name, key, glyph, command, enabled) in [
            (
                337.,
                tr("Undo"),
                "Ctrl+Z",
                icon::ARROW_U_UP_LEFT,
                Command::Undo,
                s.history.can_undo(),
            ),
            (
                375.,
                tr("Redo"),
                "Ctrl+Y",
                icon::ARROW_U_UP_RIGHT,
                Command::Redo,
                s.history.can_redo(),
            ),
        ] {
            if icon_action(
                ui,
                area(x, 11., 36., 36.),
                &format!("{name}  ·  {key}"),
                glyph,
                colors(ui).soft,
                enabled && !s.occupied(),
            ) {
                s.run(command);
            }
        }
        let name = s.display_name();
        let notice =
            (w >= 1160. && self.updates.available()).then(|| area(w - 572., 12., 186., 34.));
        let file = area(432., 10., w - 828. - notice.map_or(0., |_| 196.), 38.);
        let c = colors(ui);
        let g = fitted(ui, &name, file.width() - 16., 14., c.ink);
        let pos = Align2::CENTER_CENTER
            .align_size_within_rect(g.size(), file)
            .min;
        if s.history.dirty() {
            ui.painter()
                .circle_filled(pos2(pos.x - 9., file.center().y), 3.5, c.mint);
        }
        ui.painter().galley(pos, g, c.ink);
        ui.interact(file, ui.id().with("project name"), Sense::hover())
            .on_hover_text(name);
        if self.updates.settings_button(
            ui,
            area(w - 376., 11., 36., 36.),
            tr("Keyboard shortcuts and settings"),
            notice,
        ) {
            self.event = Some(Event::Settings)
        }
        if tool(
            ui,
            w - 338.,
            &format!("{}  ·  F1", tr("Help")),
            icon::QUESTION,
        ) {
            self.event = Some(Event::Help)
        }
        if button(
            ui,
            area(w - 295., 11., 140., 36.),
            tr("Presets"),
            icon::BOOKMARK_SIMPLE,
            colors(ui).ink,
            !s.occupied(),
        )
        .clicked()
        {
            self.event = Some(Event::Presets)
        }
        if button(
            ui,
            area(w - 145., 10., 130., 38.),
            tr("Export"),
            icon::EXPORT,
            colors(ui).mint,
            !s.occupied(),
        )
        .on_hover_text(format!("{}  ·  Ctrl+E", tr("Export")))
        .clicked()
        {
            self.event = Some(Event::Export)
        }
        let timeline_h = if s.focus {
            0.
        } else if s.expanded {
            h * 0.47
        } else {
            (h * 0.27).clamp(188., 290.)
        };
        let bottom = h - timeline_h;
        let panel_h = bottom - top - 24.;
        let rail = if panel_h >= 416. && w >= 1060. {
            78.
        } else {
            48.
        };
        let inspector_x = 18. + rail;
        let left = if s.focus {
            0.
        } else {
            inspector_x + (w * 0.23).clamp(248., 316.)
        };
        if !s.focus {
            s.tabs(ui, area(10., top + 12., rail, panel_h));
            let inspector = area(inspector_x, top + 12., left - inspector_x, panel_h);
            paint(ui, inspector, 13, colors(ui).panel, colors(ui).edge);
            within(ui, "inspector", inspector.shrink(12.), |ui| {
                if s.occupied() {
                    ui.disable()
                }
                ui.spacing_mut().item_spacing = vec2(7., 8.);
                ui.spacing_mut().slider_width = (ui.available_width() - 64.).max(100.);
                ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .id_salt(s.tab as u8)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        s.inspector(ui, &mut self.settings, &mut self.event);
                        ui.add_space(15.);
                    });
            });
        }
        let stage = area(left + 14., top + 12., w - left - 28., bottom - top - 24.);
        s.stage(ui, stage, &self.settings);
        if !s.focus {
            s.tracks(
                ui,
                area(0., bottom, w, timeline_h),
                &self.settings,
                &mut self.event,
            );
        }
    }

    fn home(&mut self, ui: &mut Ui, screen: Rect) {
        let w = screen.width();
        if icon_btn(
            ui,
            area(w - 104., 11., 36., 36.),
            tr("Help"),
            icon::QUESTION,
            colors(ui).soft,
        ) {
            self.event = Some(Event::Help)
        }
        if self.updates.settings_button(
            ui,
            area(w - 58., 11., 36., 36.),
            tr("Settings"),
            Some(area(w - 300., 12., 186., 34.)),
        ) {
            self.event = Some(Event::Settings)
        }
        let width = (w - 88.).min(1050.);
        let x = (w - width) / 2.;
        let y = if screen.height() < 660. { 85. } else { 107. };
        title_in(
            ui,
            area(x, y - 11., width - 175., 42.),
            Align2::LEFT_CENTER,
            tr("Projects & recordings"),
            29.,
            colors(ui).ink,
        );
        clipped(
            ui,
            area(x, y + 35., width - 175., 26.),
            tr("Open a project, drop a video here, or start a new recording."),
            15.,
            colors(ui).soft,
        );
        if button(
            ui,
            area(x + width - 157., y, 157., 43.),
            tr("Open file"),
            icon::FOLDER_OPEN,
            colors(ui).mint,
            true,
        )
        .clicked()
        {
            self.event = Some(Event::Open(None))
        }
        let gap = 12.;
        let card_w = (width - 2. * gap) / 3.;
        for (n, (glyph, name, detail, color)) in [
            (
                icon::BROADCAST,
                "Studio",
                tr("Record or go live"),
                colors(ui).mint,
            ),
            (
                icon::MONITOR_PLAY,
                tr("Quick record"),
                tr("Capture a screen or window"),
                colors(ui).purple,
            ),
            (
                icon::FILM_SLATE,
                tr("Open project"),
                tr("Continue a saved edit"),
                colors(ui).gold,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let r = area(x + n as f32 * (card_w + gap), y + 79., card_w, 92.);
            let response = hit(ui, r, name, true);
            paint(
                ui,
                r,
                13,
                if response.hovered() {
                    colors(ui).field
                } else {
                    colors(ui).panel
                },
                if response.hovered() {
                    color
                } else {
                    colors(ui).edge
                },
            );
            let p = r.left_center();
            let badge = area(p.x + 13., p.y - 22., 44., 44.);
            ui.painter()
                .rect_filled(badge, 11, colors(ui).panel.lerp_to_gamma(color, 0.12));
            text(ui, badge.center(), Align2::CENTER_CENTER, glyph, 27., color);
            title_in(
                ui,
                area(p.x + 70., p.y - 25., card_w - 82., 26.),
                Align2::LEFT_CENTER,
                name,
                17.,
                colors(ui).ink,
            );
            clipped(
                ui,
                area(p.x + 70., p.y + 2., card_w - 82., 23.),
                detail,
                13.,
                colors(ui).soft,
            );
            if response.on_hover_text(detail).clicked() {
                match n {
                    0 => self.event = Some(Event::Studio),
                    1 => self.event = Some(Event::Quick),
                    _ => match picker::choose(picker::Media::Project) {
                        Ok(Some(p)) => self.event = Some(Event::Open(Some(p))),
                        Err(e) => self.notice = Some(e.into()),
                        _ => {}
                    },
                }
            }
        }
        let top = y + 196.;
        title(
            ui,
            pos2(x, top + 16.),
            Align2::LEFT_CENTER,
            tr("Recent"),
            17.,
            colors(ui).ink,
        );
        search_box(
            ui,
            area(x + width - 320., top - 2., 320., 36.),
            "recent search",
            &mut self.search,
            tr("Search recent files"),
        );
        let list = area(x, top + 46., width, screen.bottom() - top - 80.);
        self.thumbnails.refresh(ui.ctx());
        let query = self.search.trim().to_lowercase();
        within(ui, "library", list, |ui| {
            ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                let mut rows = 0;
                for (dir, detail) in &self.interrupted {
                    if !query.is_empty()
                        && !tr("Interrupted recording").to_lowercase().contains(&query)
                        && !detail.to_lowercase().contains(&query)
                    {
                        continue;
                    }
                    rows += 1;
                    let (r, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 60.), Sense::hover());
                    if !ui.is_rect_visible(r) {
                        continue;
                    }
                    paint(ui, r, 9, colors(ui).panel, colors(ui).gold);

                    clipped(
                        ui,
                        area(r.left() + 18., r.top() + 7., r.width() - 235., 21.),
                        tr("Interrupted recording"),
                        15.,
                        colors(ui).gold,
                    );
                    clipped(
                        ui,
                        area(r.left() + 18., r.top() + 29., r.width() - 235., 22.),
                        detail,
                        12.,
                        colors(ui).soft,
                    );
                    ui.push_id(dir, |ui| {
                        if button(
                            ui,
                            area(r.right() - 194., r.top() + 12., 142., 35.),
                            tr("Recover copy"),
                            icon::ARROW_CLOCKWISE,
                            colors(ui).mint,
                            true,
                        )
                        .clicked()
                        {
                            self.event = Some(Event::Recover(dir.clone()));
                        }
                        if icon_btn(
                            ui,
                            area(r.right() - 44., r.top() + 12., 34., 34.),
                            tr("Show in folder"),
                            icon::FOLDER_OPEN,
                            colors(ui).soft,
                        ) {
                            self.event = Some(Event::Reveal(dir.clone()))
                        }
                    });
                }
                for path in &self.recent {
                    let label = path.file_name().unwrap_or_default().to_string_lossy();
                    if !label.to_lowercase().contains(&query) {
                        continue;
                    }
                    rows += 1;
                    let (r, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 60.), Sense::hover());
                    if !ui.is_rect_visible(r) {
                        continue;
                    }
                    let project = super::media::extension_is(path, super::media::PROJECT);
                    let response = hit(
                        ui,
                        r.shrink2(vec2(54., 0.)).translate(vec2(-54., 0.)),
                        path,
                        true,
                    );
                    paint(
                        ui,
                        r,
                        9,
                        if response.hovered() {
                            colors(ui).field
                        } else {
                            colors(ui).panel
                        },
                        colors(ui).edge,
                    );
                    let offset = if let Some(tex) = self.thumbnails.get(path) {
                        let size = tex.size_vec2();
                        let bounds = Rect::from_center_size(
                            r.left_center() + vec2(50., 0.),
                            size * (80. / size.x).min(46. / size.y),
                        );
                        ui.painter().add(Shape::from(
                            epaint::RectShape::filled(bounds, 5, Color32::WHITE)
                                .with_texture(tex.id(), area(0., 0., 1., 1.)),
                        ));
                        103.
                    } else {
                        text(
                            ui,
                            r.left_center() + vec2(27., 0.),
                            Align2::CENTER_CENTER,
                            if project {
                                icon::STACK_SIMPLE
                            } else {
                                icon::FILM_STRIP
                            },
                            21.,
                            if project {
                                colors(ui).mint
                            } else {
                                colors(ui).purple
                            },
                        );
                        52.
                    };
                    clipped(
                        ui,
                        area(
                            r.left() + offset,
                            r.top() + 7.,
                            r.width() - offset - 123.,
                            21.,
                        ),
                        &label,
                        15.,
                        colors(ui).ink,
                    );
                    clipped(
                        ui,
                        area(
                            r.left() + offset,
                            r.top() + 29.,
                            r.width() - offset - 123.,
                            22.,
                        ),
                        &path.parent().unwrap_or(path).to_string_lossy(),
                        12.,
                        colors(ui).muted,
                    );
                    if response.clicked() {
                        self.event = Some(Event::Open(Some(path.clone())))
                    }
                    ui.push_id(path, |ui| {
                        if icon_btn(
                            ui,
                            area(r.right() - 85., r.top() + 12., 34., 34.),
                            tr("Show in folder"),
                            icon::FOLDER_OPEN,
                            colors(ui).soft,
                        ) {
                            self.event = Some(Event::Reveal(path.clone()))
                        }
                        if icon_btn(
                            ui,
                            area(r.right() - 44., r.top() + 12., 34., 34.),
                            tr("Remove from recent list"),
                            icon::X,
                            colors(ui).muted,
                        ) {
                            self.event = Some(Event::Forget(path.clone()))
                        }
                    });
                }
                if rows == 0 {
                    let empty = area(
                        list.left(),
                        list.top(),
                        list.width(),
                        list.height().min(166.),
                    );
                    let hover = if query.is_empty() {
                        let open =
                            hit(ui, empty, "empty library", true).on_hover_text(tr("Open file"));
                        if open.clicked() {
                            self.event = Some(Event::Open(None));
                        }
                        open.hovered()
                    } else {
                        false
                    };
                    paint(
                        ui,
                        empty,
                        12,
                        colors(ui).panel,
                        if hover {
                            colors(ui).mint
                        } else {
                            colors(ui).edge
                        },
                    );
                    text(
                        ui,
                        empty.center() - vec2(0., 18.),
                        Align2::CENTER_CENTER,
                        icon::FILM_STRIP,
                        29.,
                        colors(ui).muted,
                    );
                    text(
                        ui,
                        empty.center() + vec2(0., 18.),
                        Align2::CENTER_CENTER,
                        if query.is_empty() {
                            tr("Your saved projects and recordings will appear here.")
                        } else {
                            tr("No matching files.")
                        },
                        15.,
                        colors(ui).soft,
                    );
                }
            });
        });
        if button(
            ui,
            area(x, screen.bottom() - 47., 196., 34.),
            tr("Recordings folder"),
            icon::FOLDER_OPEN,
            colors(ui).ink,
            true,
        )
        .clicked()
        {
            self.event = Some(Event::Reveal(self.dir.clone()))
        }
        clipped(
            ui,
            area(x + 210., screen.bottom() - 47., width - 330., 34.),
            &crate::library::display_directory(&self.dir),
            13.,
            colors(ui).soft,
        );
        if button(
            ui,
            area(x + width - 105., screen.bottom() - 47., 105., 34.),
            tr("Change"),
            icon::PENCIL_SIMPLE,
            colors(ui).ink,
            true,
        )
        .clicked()
        {
            self.event = Some(Event::Folder)
        }
    }
}

impl Session {
    fn tabs(&mut self, ui: &mut Ui, r: Rect) {
        let entries = [
            (
                Tab::Frame,
                icon::FRAME_CORNERS,
                tr("Canvas"),
                tr("Frame and background"),
            ),
            (
                Tab::Pointer,
                icon::CURSOR_CLICK,
                tr("Pointer"),
                tr("Pointer and motion"),
            ),
            (Tab::Camera, icon::VIDEO_CAMERA, tr("Camera"), tr("Webcam")),
            (
                Tab::Captions,
                icon::SUBTITLES,
                tr("Captions"),
                tr("Captions"),
            ),
            (Tab::Clip, icon::FILM_STRIP, tr("Clip"), tr("Video clip")),
            (
                Tab::Zoom,
                icon::MAGNIFYING_GLASS_PLUS,
                tr("Zoom"),
                tr("Zoom"),
            ),
            (Tab::Note, icon::TEXT_T, tr("Layers"), tr("Annotations")),
            (Tab::Audio, icon::WAVEFORM, tr("Audio"), tr("Audio")),
        ];
        let show_names = r.width() > 60.;
        let pitch = (r.height() / entries.len() as f32).min(if show_names { 65. } else { 49. });
        let c = colors(ui);
        for (i, (tab, glyph, name, tip)) in entries.into_iter().enumerate() {
            let row = area(
                r.left() + 2.,
                r.top() + pitch * i as f32,
                r.width() - 4.,
                pitch - 4.,
            );
            let response = hit(ui, row, ("inspector tab", i), true);
            let selected = tab == self.tab;
            if selected || response.hovered() {
                paint(
                    ui,
                    row,
                    9,
                    if selected { c.select } else { c.field },
                    if selected {
                        c.mint.gamma_multiply(0.42)
                    } else {
                        c.edge
                    },
                );
            }
            let fg = if selected { c.mint } else { c.soft };
            let center = row.center();
            let icon_at = if show_names {
                center - vec2(0., 9.)
            } else {
                center
            };
            text(ui, icon_at, Align2::CENTER_CENTER, glyph, 21., fg);
            if show_names {
                centered_title(
                    ui,
                    area(row.left() + 3., center.y + 2., row.width() - 6., 20.),
                    name,
                    12.5,
                    fg,
                );
            }
            if response.on_hover_text(tip).clicked() {
                self.tab = tab;
                if tab == Tab::Clip {
                    self.selected = self.video_at_cursor()
                }
            }
        }
    }

    fn stage(&mut self, ui: &mut Ui, rect: Rect, settings: &Settings) {
        let toolbar = area(rect.left(), rect.bottom() - 44., rect.width(), 44.);
        let window = area(rect.left(), rect.top(), rect.width(), rect.height() - 53.);
        paint(ui, window, 12, Color32::from_rgb(6, 9, 15), colors(ui).edge);
        let size = self
            .edit()
            .dimensions(&self.doc.source.info, Some([1120, 720]));
        let current = self.map.at_timeline(self.cursor);
        self.preview.show(
            ui.ctx(),
            &self.history.current,
            current,
            size,
            self.history.revision,
        );
        let available = window.shrink(10.);
        let scale = (available.width() / size[0] as f32).min(available.height() / size[1] as f32);
        let target = Rect::from_center_size(
            available.center(),
            vec2(size[0] as f32, size[1] as f32) * scale,
        );
        if let Some(tex) = &self.preview.texture {
            ui.painter()
                .image(tex.id(), target, area(0., 0., 1., 1.), Color32::WHITE);
        } else {
            text(
                ui,
                target.center(),
                Align2::CENTER_CENTER,
                tr("Preparing preview…"),
                15.,
                DARK.soft,
            );
        }
        if let Some(error) = &self.preview.error {
            let r = target.shrink2(vec2(8., (target.height() / 2. - 24.).max(0.)));
            paint(ui, r, 8, colors(ui).field, colors(ui).red);
            clipped(ui, r.shrink(7.), error, 14., colors(ui).ink);
        }
        if !self.occupied() {
            self.overlay_input(ui, target, size);
        }
        self.transport(ui, toolbar, settings)
    }

    fn overlay_input(&mut self, ui: &mut Ui, target: Rect, size: [u32; 2]) {
        let r = ui.interact(
            target,
            ui.id().with("preview-gesture"),
            Sense::click_and_drag(),
        );
        let screen = |rect: motion::Rect| {
            area(
                target.left() + target.width() * rect.x / size[0] as f32,
                target.top() + target.height() * rect.y / size[1] as f32,
                target.width() * rect.w / size[0] as f32,
                target.height() * rect.h / size[1] as f32,
            )
        };
        let outline = |rect: Rect, color| {
            ui.painter()
                .rect_stroke(rect, 4, Stroke::new(1.5_f32, color), StrokeKind::Inside)
        };
        let mut candidate = None;
        let pointer = r.interact_pointer_pos().or_else(|| r.hover_pos());
        let hit = if r.drag_started() {
            ui.input(|i| i.pointer.press_origin()).or(pointer)
        } else {
            pointer
        };
        let time = self.map.at_timeline(self.cursor);
        let visible = self.edit().frame_time(time.timeline);
        let camera = motion::camera(self.edit(), &self.doc.source.cursor, visible, time.source);
        if self.edit().webcam.enabled && time.clip.is_some() {
            let cam = &self.edit().webcam;
            let b = screen(cam.placement(size, camera.scale));
            if self.tab == Tab::Camera {
                outline(b, colors(ui).mint);
            }
            if hit.is_some_and(|p| b.contains(p)) {
                candidate = Some(Move::Camera(cam.position_x, cam.position_y))
            }
        }
        for (i, v) in self
            .edit()
            .video_layers
            .iter()
            .enumerate()
            .filter(|(_, v)| v.span.contains(visible))
        {
            let b = screen(v.placement(size));
            if self.selected == Some(Item::VideoLayer(i)) {
                outline(b, colors(ui).mint);
            }
            if hit.is_some_and(|p| b.contains(p)) {
                candidate = Some(Move::VideoLayer(i, v.position.clone()));
            }
        }
        let mut top = i32::MIN;
        for (i, a) in self
            .edit()
            .annotation_regions
            .iter()
            .enumerate()
            .filter(|(_, a)| a.span.contains(visible))
        {
            let b = screen(a.placement(size));
            if self.selected == Some(Item::Note(i)) {
                outline(b, colors(ui).gold);
            }
            if hit.is_some_and(|p| b.contains(p)) && a.z_index >= top {
                candidate = Some(Move::Note(i, a.position.clone()));
                top = a.z_index
            }
        }
        if candidate.is_some() {
            ui.ctx().set_cursor_icon(CursorIcon::Grab)
        }
        if let Some(p) = pointer {
            if (r.drag_started() || r.clicked())
                && let Some(what) = candidate
            {
                self.playing = None;
                match &what {
                    Move::VideoLayer(i, _) => self.select(Item::VideoLayer(*i)),
                    Move::Note(i, _) => self.select(Item::Note(*i)),
                    Move::Camera(_, _) => self.tab = Tab::Camera,
                    _ => {}
                }
                if r.drag_started() {
                    self.drag = Some(Drag {
                        begin: ui.input(|i| i.pointer.press_origin()).unwrap_or(p),
                        what,
                    });
                }
            } else if r.clicked()
                && self.tab == Tab::Zoom
                && let Some(Item::Zoom(i)) = self.selected
            {
                let view = screen(self.edit().layout(size, &self.doc.source.info));
                let crop = self.edit().crop_region.clone();
                let z = &mut self.model().zoom_regions[i];
                z.mode = "manual".into();
                z.focus.cx =
                    crop.x + crop.width * ((p.x - view.left()) / view.width()).clamp(0., 1.);
                z.focus.cy =
                    crop.y + crop.height * ((p.y - view.top()) / view.height()).clamp(0., 1.);
            }
            if r.dragged()
                && let Some(drag) = &self.drag
            {
                let delta = p - drag.begin;
                match drag.what.clone() {
                    Move::VideoLayer(i, start) => {
                        let Some(v) = self.model().video_layers.get_mut(i) else {
                            return;
                        };
                        let b = screen(v.placement(size));
                        let place = |origin: f32, delta: f32, room: f32| {
                            if room < 1. {
                                origin
                            } else {
                                (origin + delta * 100. / room).clamp(0., 100.)
                            }
                        };
                        v.position.x = place(start.x, delta.x, target.width() - b.width());
                        v.position.y = place(start.y, delta.y, target.height() - b.height());
                    }
                    Move::Note(i, start) => {
                        let note = &mut self.model().annotation_regions[i];
                        note.position.x =
                            (start.x + delta.x / target.width() * 100.).clamp(0., 100.);
                        note.position.y =
                            (start.y + delta.y / target.height() * 100.).clamp(0., 100.);
                    }
                    Move::Camera(x, y) => {
                        let cam = &mut self.model().webcam;
                        let base = screen(cam.placement(size, camera.scale));
                        let m = cam.margin * target.width() / 1920.;
                        cam.position_preset = "custom".into();
                        cam.position_x = (x + delta.x
                            / (target.width() - base.width() - 2. * m).max(1.))
                        .clamp(0., 1.);
                        cam.position_y = (y + delta.y
                            / (target.height() - base.height() - 2. * m).max(1.))
                        .clamp(0., 1.);
                    }
                    _ => {}
                }
            }
        }
        if r.drag_stopped() {
            self.drag = None
        }
    }
    fn transport(&mut self, ui: &mut Ui, r: Rect, settings: &Settings) {
        let y = r.top() + 3.;
        let w = r.width();
        let at = |x| area(r.left() + x, y, 36., 37.);
        let playing = self.playing.is_some();
        if self.recording.is_some() {
            if button(
                ui,
                area(r.left(), y, 168., 37.),
                tr("Stop voice-over"),
                icon::STOP,
                colors(ui).red,
                true,
            )
            .clicked()
            {
                self.run(Command::Record)
            }
            if let Some(rec) = &self.recording {
                let bar = area(r.left() + 186., y + 16., (w - 355.).max(10.), 6.);
                paint(ui, bar, 3, colors(ui).field, colors(ui).field);
                ui.painter().rect_filled(
                    area(bar.left(), bar.top(), bar.width() * rec.level(), 6.),
                    3,
                    colors(ui).mint,
                );
                text(
                    ui,
                    r.right_center(),
                    Align2::RIGHT_CENTER,
                    &clock(self.position() - rec.start),
                    15.,
                    colors(ui).red,
                );
            }
            return;
        }
        if self.take.is_some() {
            if button(
                ui,
                area(r.left(), y, 128., 37.),
                tr("Keep take"),
                icon::CHECK,
                colors(ui).mint,
                true,
            )
            .clicked()
            {
                self.run(Command::Keep)
            }
            if button(
                ui,
                area(r.left() + 137., y, 112., 37.),
                if playing { tr("Stop") } else { tr("Listen") },
                if playing { icon::STOP } else { icon::PLAY },
                colors(ui).ink,
                true,
            )
            .clicked()
            {
                self.run(Command::Play)
            }
            if button(
                ui,
                area(r.left() + 258., y, 94., 37.),
                tr("Redo"),
                icon::RECORD,
                colors(ui).ink,
                true,
            )
            .clicked()
            {
                self.run(Command::RedoTake)
            }
            if button(
                ui,
                area(r.left() + 361., y, 107., 37.),
                tr("Discard"),
                icon::TRASH,
                colors(ui).ink,
                true,
            )
            .clicked()
            {
                self.run(Command::Discard)
            }
            return;
        }
        let c = colors(ui);
        let wide = w >= 840.;
        let width = if wide { 166. } else { 108. };
        if button(
            ui,
            area(r.left(), y, width, 37.),
            if wide {
                tr("Record voice-over")
            } else {
                tr("Narrate")
            },
            icon::RECORD,
            c.ink,
            true,
        )
        .on_hover_text(tr("Record voice-over"))
        .clicked()
        {
            self.run(Command::Record)
        }
        // Keep the play button centered below the picture even on a narrow screen.
        let mid = w * 0.5;
        let time = area(r.left() + width + 9., y, mid - width - 82., 37.);
        let now = clock(self.position());
        let end = clock(self.map.duration);
        let both = format!("{now}   /   {end}");
        if time.width() >= 180. {
            centered_title(ui, time, &both, 13.5, c.soft);
        } else {
            centered_title(
                ui,
                area(time.left(), time.top(), time.width(), 19.),
                &now,
                13.5,
                c.ink,
            );
            centered_title(
                ui,
                area(time.left(), time.top() + 19., time.width(), 18.),
                &end,
                12.,
                c.soft,
            );
        }
        ui.interact(time, ui.id().with("playback clock"), Sense::hover())
            .on_hover_text(both);
        if icon_btn(
            ui,
            at(mid - 62.),
            tr("Previous marker"),
            icon::SKIP_BACK,
            c.soft,
        ) {
            self.run(Command::Previous)
        }
        if button(
            ui,
            area(r.left() + mid - 20., y, 40., 37.),
            "",
            if playing { icon::PAUSE } else { icon::PLAY },
            c.mint,
            true,
        )
        .on_hover_text(settings.shortcut_tip(Command::Play, tr("Play or pause")))
        .clicked()
        {
            self.run(Command::Play)
        }
        if icon_btn(
            ui,
            at(mid + 26.),
            tr("Next marker"),
            icon::SKIP_FORWARD,
            c.soft,
        ) {
            self.run(Command::Next)
        }
        let volume_w = (mid - 212.).clamp(46., 118.);
        let start = w - volume_w - 126.;
        let repeat = at(start);
        if self.looping {
            ui.painter().rect_filled(repeat, 7, c.select);
        }
        if icon_btn(
            ui,
            repeat,
            tr("Loop playback"),
            icon::REPEAT,
            if self.looping { c.mint } else { c.soft },
        ) {
            self.looping = !self.looping;
        }
        if icon_btn(
            ui,
            at(start + 40.),
            if self.muted {
                tr("Unmute")
            } else {
                tr("Mute preview")
            },
            if self.muted {
                icon::SPEAKER_SLASH
            } else {
                icon::SPEAKER_HIGH
            },
            if self.muted { c.gold } else { c.soft },
        ) {
            self.muted = !self.muted;
        }
        within(
            ui,
            "volume",
            area(r.right() - volume_w - 44., y + 3., volume_w, 34.),
            |ui| {
                ui.spacing_mut().slider_width = volume_w - 2.;
                if ui
                    .add(Slider::new(&mut self.volume, 0.0..=1.0).show_value(false))
                    .on_hover_text(tr("Preview volume"))
                    .changed()
                {
                    self.muted = self.volume <= 0.;
                }
            },
        );
        let tip = if self.focus {
            format!("{}  ·  Esc", tr("Exit focus"))
        } else if settings.focus_shortcut_available() {
            format!("{}  ·  F11", tr("Focus preview"))
        } else {
            tr("Focus preview").to_owned()
        };
        if icon_btn(
            ui,
            at(w - 36.),
            &tip,
            if self.focus {
                icon::ARROWS_IN
            } else {
                icon::ARROWS_OUT
            },
            if self.focus { c.mint } else { c.soft },
        ) {
            self.focus = !self.focus;
        }
    }

    pub fn add_menu(&mut self, ui: &mut Ui, event: &mut Option<Event>) {
        if action(ui, icon::FILM_STRIP, tr("Append video")) {
            ui.close();
            *event = Some(Event::AddVideo(None));
        }
        for (glyph, label, cmd) in [
            (icon::MAGNIFYING_GLASS_PLUS, tr("Zoom"), Command::Zoom),
            (icon::MAGIC_WAND, tr("Suggest zooms"), Command::Suggest),
            (icon::TEXT_T, tr("Text"), Command::Text),
            (icon::IMAGE_SQUARE, tr("Image"), Command::Image),
            (icon::ARROW_UP_RIGHT, tr("Arrow"), Command::Arrow),
            (icon::SELECTION_BACKGROUND, tr("Blur"), Command::Blur),
            (icon::SUBTITLES, tr("Caption"), Command::Caption),
            (icon::WAVEFORM, tr("Audio file"), Command::Sound),
            (
                icon::FILM_STRIP,
                tr("Detach recording audio"),
                Command::Detach,
            ),
            (icon::BOOKMARK_SIMPLE, tr("Marker"), Command::Mark),
        ] {
            if action(ui, glyph, label) {
                ui.close();
                self.run(cmd)
            }
        }
    }
}
