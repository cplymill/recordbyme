use crate::{
    app::Studio,
    cards::{Card, Cards, Theme},
    dialogs::{action, note},
    picker::{self, Media},
    scene::{Program, Scene},
    style::*,
};
use eframe::egui::*;
use egui_phosphor::regular as icon;

#[derive(Default)]
pub struct ClipOptions {
    pub scene: Scene,
    pub draft: Cards,
}

impl ClipOptions {
    pub fn new(program: &Program) -> Self {
        Self {
            scene: if program.scene == Scene::Break {
                Scene::Break
            } else {
                Scene::Starting
            },
            draft: (*program.cards).clone(),
        }
    }
}

impl Studio {
    pub fn clip_dialog(&mut self, ui: &mut Ui) {
        let options = &mut self.clip_options;
        let (tabs, _) = ui.allocate_exact_size(vec2(ui.available_width(), 38.), Sense::hover());
        for (i, scene) in [Scene::Starting, Scene::Break].into_iter().enumerate() {
            let w = (tabs.width() - 8.) / 2.;
            let zone = area(tabs.left() + i as f32 * (w + 8.), tabs.top(), w, 38.);
            if button(
                ui,
                zone,
                tr(scene.title()),
                if i == 0 {
                    icon::BROADCAST
                } else {
                    icon::PAUSE_CIRCLE
                },
                if options.scene == scene {
                    colors(ui).mint
                } else {
                    colors(ui).ink
                },
                true,
            )
            .clicked()
            {
                options.scene = scene;
                self.dialog_error = None;
            }
        }
        let scene = options.scene;
        let card = options.draft.get_mut(scene);
        let file = card.file.is_some();
        if action(
            ui,
            if file {
                tr("Replace video or image")
            } else {
                tr("Choose video or image")
            },
            icon::FOLDER_OPEN,
            colors(ui).ink,
            true,
        ) {
            match picker::choose(Media::Scene) {
                Ok(Some(path)) => {
                    card.file = Some(path);
                    card.muted = false;
                    card.volume = 100;
                    self.dialog_error = None;
                }
                Ok(None) => {}
                Err(e) => self.dialog_error = Some(e),
            }
        }
        if let Some(file) = &card.file {
            let name = file.file_name().unwrap_or_default().to_string_lossy();
            ui.add(Label::new(RichText::new(name).color(colors(ui).mint)).truncate())
                .on_hover_text(file.display().to_string());
            if crate::clip::is_image(file) {
                note(
                    ui,
                    tr("The image fills the scene without stretching. Audio stays off."),
                );
            } else {
                note(
                    ui,
                    tr(
                        "The video loops with its own sound. Your desktop and microphone stay muted.",
                    ),
                );
                ui.checkbox(&mut card.muted, tr("Mute clip audio"));
                ui.horizontal(|ui| {
                    ui.label(tr("Volume"));
                    ui.spacing_mut().slider_width = 230.;
                    ui.add_enabled(
                        !card.muted,
                        Slider::new(&mut card.volume, 0..=100)
                            .suffix("%")
                            .trailing_fill(true),
                    );
                });
            }
            if action(
                ui,
                tr("Use built-in animation"),
                icon::ARROW_COUNTER_CLOCKWISE,
                colors(ui).ink,
                true,
            ) {
                card.file = None;
            }
            note(
                ui,
                tr(
                    "Studio remembers the file location on this PC. Keep the file there for your next stream.",
                ),
            );
        } else {
            note(
                ui,
                tr(
                    "Use a looping video, a still image, or customize the built-in animation below.",
                ),
            );
            ui.add(
                TextEdit::singleline(&mut card.title)
                    .hint_text(tr(scene.title()))
                    .char_limit(48)
                    .desired_width(f32::INFINITY)
                    .margin(Margin::same(9)),
            );
            ui.add(
                TextEdit::singleline(&mut card.subtitle)
                    .hint_text(tr("Optional subtitle or channel name"))
                    .char_limit(72)
                    .desired_width(f32::INFINITY)
                    .margin(Margin::same(9)),
            );
            ui.horizontal(|ui| {
                for (theme, label) in
                    Theme::ALL
                        .into_iter()
                        .zip([tr("Mint"), tr("Violet"), tr("Sunset")])
                {
                    let [r, g, b] = theme.rgb();
                    let label =
                        RichText::new(format!("●  {label}")).color(Color32::from_rgb(r, g, b));
                    ui.selectable_value(&mut card.theme, theme, label);
                }
            });
            if ui.link(tr("Reset this scene")).clicked() {
                *card = Card::for_scene(scene);
            }
        }
        ui.separator();
        if action(
            ui,
            tr("Save and preview"),
            icon::PLAY,
            colors(ui).mint,
            !self.engine.active(),
        ) {
            self.engine.program.cards = options.draft.clone().into();
            self.engine.notice = None;
            self.choose_scene(scene);
            self.dialog = None;
        }
    }
}
