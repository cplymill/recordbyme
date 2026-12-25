use crate::{
    app::{Dialog, Studio},
    destination::Platform,
    encoder::Quality,
    style::*,
};
use eframe::egui::*;
use egui_phosphor::regular as icon;

fn panel(ui: &Ui, r: Rect, name: &str, reserved: f32) {
    paint(ui, r, 13, colors(ui).panel, colors(ui).edge);
    title_in(
        ui,
        area(
            r.left() + 14.,
            r.top() + 7.,
            r.width() - 32. - reserved,
            30.,
        ),
        Align2::LEFT_CENTER,
        name,
        16.5,
        colors(ui).ink,
    );
}

impl Studio {
    pub fn sources(&mut self, ui: &mut Ui, r: Rect) {
        panel(ui, r, tr("Sources"), 138.);
        if button(
            ui,
            area(r.right() - 151., r.top() + 6., 99., 32.),
            tr("Avatar"),
            icon::SMILEY,
            colors(ui).ink,
            true,
        )
        .clicked()
        {
            self.show(Dialog::Avatar);
        }
        if icon_btn(
            ui,
            area(r.right() - 46., r.top() + 6., 32., 32.),
            tr("Camera position"),
            icon::PICTURE_IN_PICTURE,
            colors(ui).soft,
        ) {
            self.show(Dialog::Settings);
        }
        let h = ((r.height() - 64.) / 2.).clamp(34., 57.);
        let gap = (r.height() - 50. - 2. * h) / 2.;
        let x = r.left() + 14.;
        let y = r.top() + 43. + (gap * 0.5).round();
        let w = r.width() - 28.;
        let display = self.screen.as_ref().map_or(
            if w < 292. {
                tr("Screen or window")
            } else {
                tr("Choose a screen or window")
            },
            |(name, _)| name,
        );
        if field(
            ui,
            area(x, y, w, h),
            "display source",
            icon::MONITOR,
            display,
            self.screen.is_some(),
        ) {
            self.show(Dialog::Screen);
        }
        let camera = if let Some(avatar) = &self.avatar {
            let status = avatar.status();
            let state = if self.camera.is_none() && status != crate::avatar::Status::VoiceOnly {
                tr("Tracking unavailable")
            } else {
                tr(status.label())
            };
            format!("{}  ·  {}", avatar.name, state)
        } else {
            self.camera.as_ref().map_or_else(
                || tr("Camera off").to_owned(),
                |(device, _)| device.name.clone(),
            )
        };
        let avatar = self.avatar.is_some();
        if field(
            ui,
            area(x, y + h + gap, w, h),
            "camera source",
            if avatar {
                icon::SMILEY
            } else {
                icon::VIDEO_CAMERA
            },
            &camera,
            self.camera.is_some() || avatar,
        ) {
            self.show(Dialog::Camera);
        }
    }

    pub fn presets_panel(&mut self, ui: &mut Ui, r: Rect) {
        panel(ui, r, tr("Output settings"), 0.);
        self.quality_grid(
            ui,
            Rect::from_min_max(r.min + vec2(14., 40.), r.max - vec2(14., 12.)),
        );
    }

    pub fn quality_grid(&mut self, ui: &mut Ui, r: Rect) {
        let c = colors(ui);
        let e = &mut self.engine;
        let enabled = !e.active();
        let size = (r.size() - Vec2::splat(8.)) * 0.5;
        for (index, q) in Quality::PRESETS.into_iter().enumerate() {
            let offset = vec2((index % 2) as f32, (index / 2) as f32) * (size + Vec2::splat(8.));
            let rect = Rect::from_min_size(r.min + offset, size);
            let res = hit(ui, rect, ("preset", index), enabled);
            let selected = q == e.quality;
            let fg = if selected {
                c.mint
            } else if enabled {
                c.ink
            } else {
                c.muted
            };
            let bg = if selected {
                c.select
            } else if enabled && res.hovered() {
                c.hover
            } else {
                c.field
            };
            paint(ui, rect, 8, bg, if selected { c.mint } else { c.edge });
            let two_lines = rect.height() >= 48.;
            let label = q.label();
            let bitrate = format!("{} kbps", q.kbps);
            let offset = if two_lines { 9. } else { 0. };
            centered_title(
                ui,
                Rect::from_center_size(rect.center() - vec2(0., offset), vec2(size.x - 10., 23.)),
                &label,
                14.5,
                fg,
            );
            if two_lines {
                text(
                    ui,
                    rect.center() + vec2(0., 10.),
                    Align2::CENTER_CENTER,
                    &bitrate,
                    12.5,
                    c.soft,
                );
            }
            let tip = if enabled {
                format!("{label}  ·  {bitrate}")
            } else {
                tr("Stop recording and streaming to change the quality.").into()
            };
            if res.on_hover_text(tip).clicked() && enabled && !selected {
                e.quality = q;
                if e.program.active_clip().is_some() {
                    e.switch(e.program.scene);
                }
            }
        }
    }

    pub fn channel_button(&self, ui: &mut Ui, rect: Rect, index: usize, silent: bool) -> bool {
        let c = colors(ui);
        let track = &self.engine.program.channels[index];
        let name = [tr("Desktop audio"), tr("Microphone")][index];
        // A scene card gates the entire mic/desktop mix. Its mute controls
        // still set the channel state to use when the presenter comes back.
        let on = track.source.is_some() && !track.muted;
        let (glyph, fg) = match (index, on) {
            (0, true) => (icon::SPEAKER_HIGH, c.mint),
            (0, false) => (icon::SPEAKER_SLASH, c.red),
            (_, true) => (icon::MICROPHONE, c.mint),
            (_, false) => (icon::MICROPHONE_SLASH, c.red),
        };
        let enabled = track.source.is_some();
        let tip = if !enabled {
            tr("Choose device")
        } else if track.muted {
            tr("Unmute")
        } else {
            tr("Mute")
        };
        let res = hit(ui, rect, ("channel", index), true);
        paint(
            ui,
            rect,
            7,
            if res.hovered() {
                c.hover
            } else if on && !silent {
                c.select
            } else {
                c.field
            },
            c.edge,
        );
        text(
            ui,
            rect.center(),
            Align2::CENTER_CENTER,
            glyph,
            20.,
            if enabled && !silent { fg } else { c.soft },
        );
        let mut tip = format!("{name}  ·  {tip}");
        if silent {
            tip.push_str(&format!("\n{}", tr("Mic + desktop muted")));
        }
        res.on_hover_text(tip).clicked()
    }

    pub fn mixer(&mut self, ui: &mut Ui, r: Rect) {
        let c = colors(ui);
        let silent = self.engine.program.scene.is_card();
        let warning = if silent { (r.width() - 28.) * 0.55 } else { 0. };
        panel(ui, r, tr("Audio mixer"), warning);
        if silent {
            title_in(
                ui,
                area(r.right() - warning - 14., r.top() + 8., warning, 28.),
                Align2::RIGHT_CENTER,
                tr("Mic + desktop muted"),
                12.5,
                c.gold,
            );
            if let Some(clip) = self.engine.program.active_clip()
                && clip.has_audio()
            {
                let level = clip.monitor.level();
                self.clip_mixer(ui, r, level);
                return;
            }
        }
        let row_h = (r.height() - 44.) * 0.5;
        for i in 0..2 {
            let row = area(
                r.left() + 14.,
                r.top() + 38. + row_h * i as f32,
                r.width() - 28.,
                row_h,
            );
            let t = &self.engine.program.channels[i];
            let name = [tr("Desktop audio"), tr("Microphone")][i];
            let enabled = t.source.is_some();
            let on = t.audible() && !silent;
            let height = (row_h * 0.44).clamp(30., 43.);
            let y = row.top() + row_h * 0.26;
            let action = self.channel_button(
                ui,
                area(row.left(), y - height / 2., 36., height),
                i,
                silent,
            );
            let selector = area(row.left() + 43., y - height / 2., row.width() - 43., height);
            let res = hit(ui, selector, ("audio device", i), true);
            paint(
                ui,
                selector,
                7,
                if res.hovered() { c.hover } else { c.field },
                if res.hovered() { c.muted } else { c.edge },
            );
            let value = if !enabled {
                tr("Off").into()
            } else if t.muted {
                tr("Muted").into()
            } else {
                format!("{:.0}%", t.gain * 100.)
            };
            let label_w = fitted(ui, &value, selector.width() * 0.34, 13., c.soft)
                .size()
                .x
                + 3.;
            let label_x = selector.right() - 28. - label_w;
            let display = self.devices[i].as_ref().map(|(label, _)| label.as_str());
            let detail = display.is_some() && height >= 38.;
            let left = selector.left() + 10.;
            title_in(
                ui,
                area(
                    left,
                    y - if detail { 18. } else { 11. },
                    label_x - left - 5.,
                    21.,
                ),
                Align2::LEFT_CENTER,
                name,
                14.,
                c.ink,
            );
            if detail && let Some(label) = display {
                clipped(
                    ui,
                    area(left, y + 1., label_x - left - 4., 17.),
                    label,
                    12.,
                    c.soft,
                );
            }
            title_in(
                ui,
                area(label_x, y - 12., label_w, 24.),
                Align2::RIGHT_CENTER,
                &value,
                13.,
                if on { c.mint } else { c.soft },
            );
            text(
                ui,
                selector.right_center() - vec2(14., 0.),
                Align2::CENTER_CENTER,
                icon::CARET_DOWN,
                13.,
                c.soft,
            );
            let select = res
                .on_hover_text(display.unwrap_or(tr("Choose device")))
                .clicked();
            let peak = if on {
                t.source.as_ref().map_or(0., |s| s.level()) * t.gain
            } else {
                0.
            };
            let meter = area(
                row.left() + 2.,
                row.top() + row_h * 0.56,
                row.width() - 4.,
                5.,
            );
            let level = (1. + peak.max(0.001).log10() / 3.).clamp(0., 1.);
            let bars = 44;
            let dx = meter.width() / bars as f32;
            for j in 0..bars {
                let v = (j + 1) as f32 / bars as f32;
                let c = if v > level {
                    colors(ui).edge
                } else if v > 0.94 {
                    colors(ui).red
                } else if v > 0.8 {
                    colors(ui).gold
                } else {
                    colors(ui).mint
                };
                ui.painter().rect_filled(
                    area(meter.left() + j as f32 * dx, meter.top(), dx - 1.5, 5.),
                    1,
                    c,
                );
            }
            let slider = area(
                row.left() + 1.,
                row.top() + row_h * 0.81 - 9.,
                row.width() - 2.,
                18.,
            );
            let t = &mut self.engine.program.channels[i];
            ui.scope_builder(
                UiBuilder::new().max_rect(slider).id_salt(("gain", i)),
                |ui| {
                    ui.spacing_mut().slider_width = slider.width();
                    ui.spacing_mut().interact_size.y = 17.;
                    ui.spacing_mut().slider_rail_height = 4.;
                    ui.visuals_mut().selection.bg_fill = if on {
                        colors(ui).mint
                    } else {
                        colors(ui).muted
                    };
                    ui.visuals_mut().widgets.inactive.bg_fill = colors(ui).edge;
                    ui.visuals_mut().widgets.inactive.fg_stroke.color = if enabled {
                        colors(ui).ink
                    } else {
                        colors(ui).muted
                    };
                    ui.add_enabled(
                        enabled,
                        Slider::new(&mut t.gain, 0.0..=1.5)
                            .step_by(0.01)
                            .trailing_fill(true)
                            .show_value(false),
                    )
                    .on_hover_text(format!("{name} · {} · 0–150%", tr("Volume")));
                },
            );
            if action {
                self.toggle_audio(i);
            }
            if select {
                self.show(Dialog::Device(i));
            }
        }
    }

    fn clip_mixer(&mut self, ui: &mut Ui, r: Rect, level: f32) {
        let p = &mut self.engine.program;
        let scene = p.scene;
        let card = p.cards.get(scene);
        let (mut muted, mut volume) = (card.muted, card.volume);
        let x = r.left() + 16.;
        let w = r.width() - 32.;
        let y = r.top() + 38.;
        if icon_btn(
            ui,
            area(x, y, 30., 30.),
            if muted {
                tr("Unmute clip")
            } else {
                tr("Mute clip")
            },
            if muted {
                icon::SPEAKER_SLASH
            } else {
                icon::SPEAKER_HIGH
            },
            if muted {
                colors(ui).red
            } else {
                colors(ui).mint
            },
        ) {
            muted = !muted;
        }
        title(
            ui,
            pos2(x + 36., y + 15.),
            Align2::LEFT_CENTER,
            tr("Clip audio"),
            15.,
            colors(ui).ink,
        );
        let value = if muted {
            tr("Muted").into()
        } else {
            format!("{volume}%")
        };
        text(
            ui,
            pos2(x + w, y + 15.),
            Align2::RIGHT_CENTER,
            &value,
            14.,
            colors(ui).soft,
        );
        let bar = area(x, y + 35., w, 5.);
        ui.painter().rect_filled(bar, 2, colors(ui).edge);
        ui.painter().rect_filled(
            area(x, y + 35., w * level.clamp(0., 1.).sqrt(), 5.),
            2,
            colors(ui).mint,
        );
        ui.scope_builder(
            UiBuilder::new().max_rect(area(x, y + 47., w, r.height() - 89.)),
            |ui| {
                ui.spacing_mut().slider_width = w;
                ui.spacing_mut().interact_size.y = 20.;
                ui.add_enabled(
                    !muted,
                    Slider::new(&mut volume, 0..=100)
                        .show_value(false)
                        .trailing_fill(true),
                )
                .on_hover_text(tr("Volume in recordings and streams"));
                ui.checkbox(&mut self.listen, tr("Listen on this PC"))
                    .on_hover_text(tr("Play through the default Windows output. Viewers hear the clip either way."));
            },
        );
        let bottom = r.bottom() - 24.;
        if r.height() > 194. {
            line(ui, pos2(x, bottom - 24.), pos2(x + w, bottom - 24.));
        }
        if let Some(name) = card.file.as_deref().and_then(|f| f.file_name()) {
            clipped(
                ui,
                area(x, bottom - 12., w - 38., 24.),
                &name.to_string_lossy(),
                14.,
                colors(ui).soft,
            );
        }
        if (muted, volume) != (card.muted, card.volume) {
            let saved = std::sync::Arc::make_mut(&mut p.cards).get_mut(scene);
            saved.muted = muted;
            saved.volume = volume;
        }
        if icon_btn(
            ui,
            area(x + w - 30., bottom - 15., 30., 30.),
            tr("Restart clip"),
            icon::ARROW_COUNTER_CLOCKWISE,
            colors(ui).mint,
        ) {
            self.choose_scene(scene);
        }
    }

    pub fn destinations(&mut self, ui: &mut Ui, r: Rect) {
        panel(ui, r, tr("Destinations"), 0.);
        let row_height = ((r.height() - 46.) / 2.).clamp(39., 90.);
        for (index, service) in Platform::BOTH.iter().copied().enumerate() {
            let d = &self.destinations[index];
            let row = area(
                r.left() + 12.,
                r.top() + 39. + row_height * index as f32,
                r.width() - 24.,
                row_height,
            );
            let y = row.center().y;
            if index > 0 {
                line(ui, row.left_top(), row.right_top());
            }
            let task = self.engine.stream(service);
            let active = task.is_some();
            let streaming = self.engine.streaming();
            let action = hit(
                ui,
                area(
                    row.left(),
                    row.top() + 1.,
                    row.width() - 46.,
                    row.height() - 2.,
                ),
                service.label(),
                !streaming,
            );
            let (glyph, brand) = if service == Platform::YouTube {
                (icon::YOUTUBE_LOGO, colors(ui).red)
            } else {
                (icon::TWITCH_LOGO, colors(ui).purple)
            };
            text(
                ui,
                pos2(row.left() + 17., y),
                Align2::CENTER_CENTER,
                glyph,
                26.,
                brand,
            );
            let status = if let Some(task) = task {
                task.status()
            } else if d.key.is_empty() {
                tr("Set key")
            } else if d.saved {
                tr("Saved")
            } else {
                tr("Ready")
            };
            let c = colors(ui);
            let key_w = (row.width() * 0.36).round().min(112.);
            let key = area(row.right() - key_w - 52., y - 15., key_w, 30.);
            title_in(
                ui,
                area(
                    row.left() + 38.,
                    y - 13.,
                    key.left() - row.left() - 43.,
                    26.,
                ),
                Align2::LEFT_CENTER,
                service.label(),
                15.,
                if action.hovered() && !streaming {
                    c.mint
                } else {
                    c.ink
                },
            );
            let fg = if active || !d.key.is_empty() && !streaming {
                c.mint
            } else {
                c.soft
            };
            if streaming {
                title_in(ui, key, Align2::RIGHT_CENTER, status, 13., fg);
            } else {
                paint(
                    ui,
                    key,
                    7,
                    if action.hovered() { c.hover } else { c.field },
                    c.edge,
                );
                text(
                    ui,
                    key.left_center() + vec2(15., 0.),
                    Align2::CENTER_CENTER,
                    icon::KEY,
                    16.,
                    fg,
                );
                title_in(
                    ui,
                    area(key.left() + 28., key.top(), key.width() - 34., 30.),
                    Align2::LEFT_CENTER,
                    status,
                    13.,
                    fg,
                );
            }
            let on = if streaming { active } else { d.enabled };
            let changed = toggle(
                ui,
                area(row.right() - 39., y - 10., 36., 20.),
                &format!("Enable {}", service.label()),
                on,
                !streaming,
            );
            if !streaming && (action.clicked() || (changed && d.key.is_empty())) {
                self.show(Dialog::Key(service));
            } else if changed && !streaming {
                self.destinations[index].enabled = !on;
            }
        }
    }
}
