use super::{FIXTURE, Panel, Quick, SIZE};
use crate::{capture::Source, library, style::*};
use eframe::egui::*;
use egui_phosphor::regular as icon;
use std::time::{Duration, Instant};

fn tool(
    ui: &mut Ui,
    r: Rect,
    label: &str,
    glyph: &str,
    color: Color32,
    active: bool,
    tip: &str,
) -> bool {
    let c = colors(ui);
    let res = hit(ui, r, ("quick tool", tip), true);
    if active {
        paint(ui, r, 8, c.select, c.mint.gamma_multiply(0.6));
    } else if res.hovered() {
        ui.painter().rect_filled(r, 8, c.hover);
    }
    text(
        ui,
        r.center() - vec2(0., 9.),
        Align2::CENTER_CENTER,
        glyph,
        21.,
        color,
    );
    centered_title(
        ui,
        area(r.left() + 2., r.center().y + 4., r.width() - 4., 19.),
        label,
        12.5,
        color,
    );
    res.on_hover_text(tip).clicked()
}

impl Quick {
    pub(super) fn toolbar(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let bar = area(0., 0., SIZE[0], SIZE[1]);
        ui.painter().rect_filled(bar, 0, colors(ui).panel);
        if ui
            .interact(
                area(0., 0., 69., SIZE[1]),
                Id::new("move-toolbar"),
                Sense::drag(),
            )
            .on_hover_cursor(CursorIcon::Grab)
            .drag_started()
        {
            ctx.send_viewport_cmd(ViewportCommand::StartDrag);
        }
        text(
            ui,
            pos2(16., 39.),
            Align2::CENTER_CENTER,
            icon::DOTS_SIX_VERTICAL,
            18.,
            colors(ui).muted,
        );
        ui.painter().image(
            self.logo.id(),
            area(29., 21., 36., 36.),
            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
            Color32::WHITE,
        );
        if let Some(r) = self.recorder.as_ref() {
            let ready = r.milliseconds() > 0 && !r.finishing;
            let status = if r.finishing {
                tr("Saving…")
            } else if r.paused {
                tr("Paused")
            } else if !ready {
                tr("Preparing…")
            } else {
                tr("Recording")
            };
            let color = if r.paused {
                colors(ui).gold
            } else if !ready {
                colors(ui).soft
            } else {
                colors(ui).red
            };
            ui.painter().circle_filled(pos2(88., 28.), 5., color);
            title_in(
                ui,
                area(100., 14., 99., 26.),
                Align2::LEFT_CENTER,
                status,
                15.,
                color,
            );
            title(
                ui,
                pos2(82., 50.),
                Align2::LEFT_CENTER,
                &time_label(r.milliseconds() / 1000),
                16.,
                colors(ui).ink,
            );
            if let Some(live) = &self.live {
                for (i, channel) in live.program.channels.iter().enumerate() {
                    let y = 28. + i as f32 * 22.;
                    let color = if channel.audible() {
                        colors(ui).mint
                    } else {
                        colors(ui).muted
                    };
                    text(
                        ui,
                        pos2(211., y),
                        Align2::CENTER_CENTER,
                        [icon::SPEAKER_HIGH, icon::MICROPHONE][i],
                        16.,
                        color,
                    );
                    let volume = channel
                        .source
                        .as_ref()
                        .map_or(0., |s| s.level().sqrt().clamp(0., 1.));
                    ui.painter()
                        .rect_filled(area(227., y - 2.5, 62., 5.), 3, colors(ui).edge);
                    ui.painter()
                        .rect_filled(area(227., y - 2.5, 62. * volume, 5.), 3, color);
                }
            }
            let (name, glyph) = if r.paused {
                (tr("Resume"), icon::PLAY)
            } else {
                (tr("Pause"), icon::PAUSE)
            };
            let pause = button(
                ui,
                area(303., 16., 112., 46.),
                name,
                glyph,
                colors(ui).field,
                ready,
            )
            .on_hover_text(if self.shortcuts_blocked {
                name.to_owned()
            } else {
                format!("{name}  ·  Ctrl+Alt+P")
            })
            .clicked();
            let stop = button(
                ui,
                area(425., 16., 132., 46.),
                tr("Stop & save"),
                icon::STOP,
                colors(ui).red,
                !r.finishing,
            )
            .on_hover_text(if self.shortcuts_blocked {
                tr("Stop and save").to_owned()
            } else {
                format!("{}  ·  Ctrl+Alt+R", tr("Stop and save"))
            })
            .clicked();
            if pause {
                self.recorder.as_mut().unwrap().pause()
            }
            if stop {
                self.stop(false)
            }
            if ready
                && icon_btn(
                    ui,
                    area(565., 19., 39., 40.),
                    tr("Discard or restart this take"),
                    icon::TRASH,
                    colors(ui).soft,
                )
            {
                self.show(Panel::Discard)
            }
            if self.camera.is_some()
                && icon_btn(
                    ui,
                    area(609., 19., 39., 40.),
                    tr("Show or hide the camera preview"),
                    icon::PICTURE_IN_PICTURE,
                    if self.settings.preview {
                        colors(ui).mint
                    } else {
                        colors(ui).soft
                    },
                )
            {
                self.settings.preview = !self.settings.preview;
                self.save_settings(&ctx);
            }
        } else if let Some(live) = &self.live {
            let label = if let Some(deadline) = live.deadline {
                let left = deadline
                    .saturating_duration_since(Instant::now())
                    .as_secs_f64()
                    .ceil();
                format!("{}  {left:.0} s", tr("Start recording after"))
            } else {
                tr("Connecting to your devices…").into()
            };
            title_in(
                ui,
                area(85., 14., 404., 50.),
                Align2::LEFT_CENTER,
                &label,
                19.,
                colors(ui).mint,
            );
            if button(
                ui,
                area(499., 16., 149., 46.),
                tr("Cancel"),
                icon::X,
                colors(ui).field,
                true,
            )
            .clicked()
            {
                self.release()
            }
        } else {
            let (name, glyph) =
                self.source
                    .as_ref()
                    .map_or((tr("Select source"), icon::MONITOR), |(s, n)| {
                        (
                            n.as_str(),
                            if matches!(s, Source::Display(_)) {
                                icon::MONITOR
                            } else {
                                icon::APP_WINDOW
                            },
                        )
                    });
            if field(
                ui,
                area(70., 15., 168., 48.),
                "quick-source",
                glyph,
                name,
                self.source.is_some(),
            ) {
                self.show(Panel::Source)
            }
            let c = colors(ui);
            for (i, (panel, short, label, on, enabled, disabled)) in [
                (
                    Panel::Sound,
                    tr("Sound"),
                    tr("System sound"),
                    self.audio[0].is_some(),
                    icon::SPEAKER_HIGH,
                    icon::SPEAKER_SLASH,
                ),
                (
                    Panel::Microphone,
                    tr("Mic"),
                    tr("Microphone"),
                    self.audio[1].is_some(),
                    icon::MICROPHONE,
                    icon::MICROPHONE_SLASH,
                ),
                (
                    Panel::Camera,
                    tr("Camera"),
                    tr("Camera"),
                    self.camera.is_some(),
                    icon::VIDEO_CAMERA,
                    icon::VIDEO_CAMERA_SLASH,
                ),
            ]
            .into_iter()
            .enumerate()
            {
                let r = area(241. + i as f32 * 51., 11., 50., 56.);
                let tip = format!("{label}  ·  {}", if on { tr("On") } else { tr("Off") });
                if tool(
                    ui,
                    r,
                    short,
                    if on { enabled } else { disabled },
                    if on { c.mint } else { c.soft },
                    self.panel == Some(panel),
                    &tip,
                ) {
                    self.show(panel);
                }
            }
            let delay = format!("{} s", self.settings.delay);
            if tool(
                ui,
                area(394., 11., 43., 56.),
                &delay,
                icon::TIMER,
                c.soft,
                self.panel == Some(Panel::Delay),
                tr("Countdown delay"),
            ) {
                self.show(Panel::Delay)
            }
            line(ui, pos2(441., 18.), pos2(441., 60.));
            if button(
                ui,
                area(449., 15., 108., 48.),
                tr("Record"),
                icon::RECORD,
                colors(ui).mint,
                true,
            )
            .clicked()
            {
                self.begin()
            }
            if (tool(
                ui,
                area(562., 11., 53., 56.),
                "Studio",
                icon::BROADCAST,
                c.mint,
                false,
                &format!("{}  ·  Alt+S", tr("Record or go live")),
            ) || ctx.input_mut(|i| i.consume_key(Modifiers::ALT, Key::S)))
                && !FIXTURE
            {
                self.end_preview();
                if let Err(e) = library::start("--studio", None) {
                    self.message(e)
                } else {
                    ctx.send_viewport_cmd(ViewportCommand::Minimized(true))
                }
            }
            let settings = area(618., 18., 36., 42.);
            if self.panel == Some(Panel::Settings) {
                ui.painter().rect_filled(settings, 8, c.select);
            }
            if self.updates.settings_button(
                ui,
                settings,
                tr("Options, editor and recordings"),
                None,
            ) {
                self.show(Panel::Settings)
            }
        }
        if tool(
            ui,
            area(657., 11., 73., 56.),
            tr("Prompter"),
            icon::SCROLL,
            colors(ui).soft,
            self.prompter.is_open(),
            &crate::prompter::shortcut_hint(),
        ) {
            self.prompter.open();
        }
        if icon_btn(
            ui,
            area(733., 19., 32., 40.),
            tr("Minimize"),
            icon::MINUS,
            colors(ui).soft,
        ) {
            ctx.send_viewport_cmd(ViewportCommand::Minimized(true))
        }
        if icon_btn(
            ui,
            area(766., 19., 33., 40.),
            tr("Close Quick Record"),
            icon::X,
            colors(ui).soft,
        ) {
            self.close(&ctx)
        }
    }

    pub(super) fn floating_camera(&mut self, ctx: &Context) {
        if self
            .last_preview
            .is_none_or(|at| at.elapsed() > Duration::from_millis(44))
        {
            self.last_preview = Some(Instant::now());
            if let Some(frame) = self.preview.as_ref().and_then(|(_, feed)| feed.get()) {
                let image = frame.image();
                if let Some(texture) = &mut self.texture {
                    texture.set(image, TextureOptions::LINEAR)
                } else {
                    self.texture =
                        Some(ctx.load_texture("Camera preview", image, TextureOptions::LINEAR))
                }
            } else {
                self.texture = None;
            }
        }
        let Some(texture) = &self.texture else { return };
        let id = ViewportId::from_hash_of("floating-camera");
        let window = ViewportBuilder::default()
            .with_title("Camera preview")
            .with_inner_size([256., 144.])
            .with_min_inner_size([176., 99.])
            .with_always_on_top()
            .with_decorations(false)
            .with_taskbar(false)
            .with_active(false);
        let hide = ctx.show_viewport_immediate(id, window, |ctx, class| {
            if class == ViewportClass::Embedded {
                return false;
            }
            ctx.send_viewport_cmd(ViewportCommand::ContentProtected(true));
            let mut hide = ctx.input(|i| i.viewport().close_requested());
            CentralPanel::default()
                .frame(Frame::NONE.fill(DARK.bg))
                .show(ctx, |ui| {
                    let r = ui.max_rect();
                    let drag = ui.interact(r, Id::new("move-preview"), Sense::drag());
                    if drag.drag_started() {
                        ctx.send_viewport_cmd(ViewportCommand::StartDrag)
                    }
                    let scale = (r.width() / 16.).min(r.height() / 9.);
                    let picture = Rect::from_center_size(r.center(), vec2(16. * scale, 9. * scale));
                    ui.painter().image(
                        texture.id(),
                        picture,
                        Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
                        Color32::WHITE,
                    );
                    let button = area(r.right() - 34., 4., 30., 30.);
                    ui.painter()
                        .rect_filled(button, 8, Color32::from_black_alpha(165));
                    if icon_btn(ui, button, tr("Hide preview"), icon::X, colors(ui).ink) {
                        hide = true
                    }
                });
            hide
        });
        if hide {
            self.settings.preview = false;
            if self.live.is_none() {
                self.end_preview()
            }
            self.save_settings(ctx)
        }
    }
}
