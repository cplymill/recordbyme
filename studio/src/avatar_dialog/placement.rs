use super::*;

#[derive(Default)]
pub(super) struct Fit {
    selected: usize,
    texture: Option<TextureHandle>,
    drag: Option<(Pos2, [u16; 4], bool)>,
}

impl AvatarOptions {
    pub(crate) fn start_fit(&mut self) {
        self.fit = Some(Fit::default());
        self.feedback = None;
        self.preview_mode = 0;
        self.preview_time = None;
    }

    fn store_layout(&mut self, layout: Layout) {
        if self.editing
            && let Some(art) = &mut self.custom
        {
            let art = Arc::make_mut(art);
            if self.live {
                art.layout = Some(layout)
            } else {
                art.portrait = Some(layout)
            }
        } else {
            self.layouts[self.index] = Some(layout);
        }
        self.preview_time = None;
        self.feedback = None;
    }

    pub(super) fn position(&mut self, ui: &mut Ui, r: Rect) {
        let c = colors(ui);
        let design = self.design();
        let initial = self.layout();
        let mut layout = initial;
        let reset = match &design {
            Design::Character(item) => item.layout,
            Design::Picture(_) => self.original[usize::from(self.live)].unwrap_or(Layout::STANDARD),
        };
        let fit = self.fit.as_mut().unwrap();
        let image = fit
            .texture
            .get_or_insert_with(|| texture(ui.ctx(), &design.rest()));
        let heading = if self.live {
            tr("Position features")
        } else {
            tr("Portrait motion")
        };
        title_in(
            ui,
            area(r.left(), r.top(), r.width() - 241., 36.),
            Align2::LEFT_CENTER,
            heading,
            17.,
            c.ink,
        );
        if button(
            ui,
            area(r.right() - 235., r.top(), 130., 36.),
            tr("Reset"),
            icon::ARROW_COUNTER_CLOCKWISE,
            c.ink,
            true,
        )
        .clicked()
        {
            layout = reset;
        }
        let done = button(
            ui,
            area(r.right() - 97., r.top(), 97., 36.),
            tr("Done"),
            icon::CHECK,
            c.mint,
            true,
        )
        .clicked();
        let panel = Rect::from_min_max(r.min + vec2(0., 44.), r.max - vec2(0., 111.));
        paint(ui, panel, 10, c.field, c.edge);
        let side = (panel.width() - 10.).min(panel.height() - 8.);
        let square = Rect::from_center_size(panel.center(), Vec2::splat(side));
        let scale = side / 512.;
        let boxes = |layout: Layout| {
            layout.0.map(|[x, y, w, h]| {
                Rect::from_center_size(
                    square.min + vec2(x as f32, y as f32) * scale,
                    vec2(w as f32, h as f32) * scale,
                )
            })
        };
        draw_thumbnail(ui, image, square.center(), side);
        let region = ui.interact(
            square,
            ui.make_persistent_id("fit face"),
            Sense::click_and_drag(),
        );
        let handle = |rect: Rect| Rect::from_center_size(rect.right_bottom(), Vec2::splat(24.));
        let before = boxes(layout);
        if let Some(pt) = region.interact_pointer_pos() {
            let origin = ui.input(|i| i.pointer.press_origin()).unwrap_or(pt);
            if region.drag_started() || region.clicked() {
                let resize = handle(before[fit.selected]).contains(origin);
                if !resize
                    && let Some((which, _)) = before
                        .iter()
                        .enumerate()
                        .filter(|(_, area)| area.expand(6.).contains(origin))
                        .min_by(|(_, a), (_, b)| {
                            a.center()
                                .distance_sq(origin)
                                .total_cmp(&b.center().distance_sq(origin))
                        })
                {
                    fit.selected = which;
                }
                fit.drag = Some((origin, layout.0[fit.selected], resize));
            }
            if (region.dragged() || region.drag_stopped())
                && let Some((start, original, resize)) = fit.drag
            {
                // egui clears press_origin on release. Preserve the start
                // so the last event cannot undo the drag.
                let delta = (pt - start) / scale;
                let slot = &mut layout.0[fit.selected];
                let offset = if resize { 2 } else { 0 };
                let delta = if resize { delta * 2. } else { delta };
                slot[offset] = (original[offset] as f32 + delta.x).round() as u16;
                slot[offset + 1] = (original[offset + 1] as f32 + delta.y).round() as u16;
                layout.constrain();
            }
        }
        if region.drag_stopped() {
            fit.drag = None;
        }
        if fit.drag.is_none() && !ui.ctx().wants_keyboard_input() {
            let slot = &mut layout.0[fit.selected];
            for (key, axis, delta) in [
                (Key::ArrowLeft, 0, -1),
                (Key::ArrowRight, 0, 1),
                (Key::ArrowUp, 1, -1),
                (Key::ArrowDown, 1, 1),
            ] {
                if ui.input_mut(|i| i.consume_key(Modifiers::NONE, key)) {
                    slot[axis] = slot[axis].saturating_add_signed(delta);
                }
            }
            layout.constrain();
        }
        let resize = ui
            .input(|i| i.pointer.hover_pos())
            .is_some_and(|pos| handle(before[fit.selected]).contains(pos));
        region.on_hover_cursor(if resize {
            CursorIcon::ResizeNwSe
        } else {
            CursorIcon::Grab
        });
        for (n, b) in boxes(layout).into_iter().enumerate() {
            let active = n == fit.selected;
            let color = if active { c.mint } else { Color32::WHITE };
            for (size, ink) in [
                (3.5_f32, Color32::from_black_alpha(145)),
                (if active { 2. } else { 1.2 }, color),
            ] {
                ui.painter().add(Shape::ellipse_stroke(
                    b.center(),
                    b.size() / 2.,
                    Stroke::new(size, ink),
                ));
            }
            if active {
                ui.painter().rect_stroke(
                    b.expand(1.),
                    4,
                    Stroke::new(1_f32, c.mint.gamma_multiply(0.7)),
                    StrokeKind::Outside,
                );
                ui.painter().circle(
                    b.right_bottom(),
                    5.5,
                    c.mint,
                    Stroke::new(1.5_f32, Color32::BLACK),
                );
            }
        }
        let bottom = r.bottom();
        centered_title(
            ui,
            area(r.left(), bottom - 110., r.width(), 26.),
            tr("Drag or use arrows to move. Drag the corner to resize."),
            13.,
            c.soft,
        );
        if let Some(n) = segments(
            ui,
            area(r.left(), bottom - 80., r.width(), 34.),
            "select feature",
            &[tr("Left eye"), tr("Right eye"), tr("Mouth")],
            Some(fit.selected),
        ) {
            fit.selected = n;
        }
        let pitch = r.width() / 4.;
        for (i, (label, value)) in ["X", "Y", tr("Width"), tr("Height")]
            .into_iter()
            .zip(&mut layout.0[fit.selected])
            .enumerate()
        {
            let x = r.left() + i as f32 * pitch;
            let w = if i < 2 { pitch - 23. } else { pitch - 4. };
            let ox = if i < 2 { 0. } else { -18. };
            let width = if i < 2 { w - 23. } else { w * 0.50 };
            let a = area(x + ox, bottom - 36., w - width - 7., 36.);
            title_in(ui, a, Align2::LEFT_CENTER, label, 13., c.soft);
            let range = match i {
                2 => 24..=256,
                3 => 14..=180,
                _ => 0..=512,
            };
            ui.put(
                area(a.right() + 4., bottom - 36., width, 36.),
                DragValue::new(value).range(range),
            );
        }
        layout.constrain();
        if layout != initial {
            self.store_layout(layout);
        }
        if done {
            self.fit = None;
        }
    }
}
