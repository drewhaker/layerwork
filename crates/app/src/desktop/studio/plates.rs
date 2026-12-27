//! Select source plates in project order. A printer override changes the fit
//! report and the generated file, leaving every project scene untouched.
use super::*;

const STACKED_MIN_HEIGHT: f32 = 192.;

impl Handoff {
    pub(super) fn plate_list(&mut self, ui: &mut Ui, scale: f32, height: f32) {
        let available = self.design.nonempty_plates();
        let mut selected = self.selected.clone();
        let heading = row(ui, 66. * scale);
        let right = heading.right() - 5.;
        let action_w = 101. * scale;
        let title_rect = heading.with_max_x(right - action_w - 29.);
        let size = (34. * scale).min((title_rect.width() / 5.85).max(19.));
        let label_w = caption(ui, title_rect, "Build plates", bold(size), INK);
        if available.len() > 1 {
            let list_menu = hit(
                ui,
                title_rect.with_max_x(title_rect.left() + label_w + 27.),
                "plate-menu",
                "Plate selection options",
            )
            .on_hover_text("Select the active plate or clear the selection");
            paint_icon(
                ui,
                pos2(title_rect.left() + label_w + 13., heading.center().y),
                "chevron-down",
                20.,
                MUTED,
            );
            let active = self.design.plate();
            menu(ui, &list_menu, |ui| {
                if ui
                    .add_enabled(
                        available.contains(&active),
                        egui::Button::new(format!("Only plate {active}")),
                    )
                    .clicked()
                {
                    selected = BTreeSet::from([active]);
                }
                if ui.button("Clear selection").clicked() {
                    selected.clear();
                }
            });
            if available.len() <= self.slicer().max_plates() {
                let link = heading.with_min_x(right - action_w);
                let r = hit(ui, link, "all", "Select all nonempty plates")
                    .on_hover_text("Select all nonempty plates in project order");
                let text = ui.painter().text(
                    pos2(right, link.center().y),
                    Align2::RIGHT_CENTER,
                    "Select all",
                    regular(22. * scale),
                    ACTION,
                );
                ui.painter().hline(
                    text.x_range(),
                    text.bottom(),
                    Stroke::new(
                        if r.hovered() || r.has_focus() {
                            2.
                        } else {
                            0.8
                        },
                        ACTION,
                    ),
                );
                if r.clicked() {
                    selected = available.iter().copied().collect();
                }
            }
        }
        if available.len() > self.slicer().max_plates() {
            ui.label(format!(
                "Select up to {} plates in project order.",
                self.slicer().max_plates()
            ));
        }
        if available.is_empty() {
            ui.add_space(12.);
            ui.label("All plates are empty. Add a model or choose another checkpoint.");
            return;
        }
        ui.add_space(19. * scale);
        let w = ui.available_width();
        let gap = 21. * scale;
        let narrow = w < 445.;
        let card_h = if narrow {
            // Leave room for the title and fit of the first plate before
            // scrolling on very short displays.
            (w * 0.55 + 68.)
                .clamp(STACKED_MIN_HEIGHT, 286.)
                .min((height - 90. * scale).max(144.))
        } else if available.len() == 1 {
            (w * 0.44)
                .clamp(206., 360.)
                .min((height - 90. * scale).max(176.))
        } else {
            ((height - 134. * scale) * 0.5)
                .min(w * 0.413)
                .clamp(151., 292.)
        };
        for (index, scene) in self.design.plates().enumerate() {
            let n = index + 1;
            if index > 0 {
                ui.add_space(gap);
            }
            if scene.parts.is_empty() {
                let r = row(ui, 44.);
                caption(
                    ui,
                    r,
                    &format!("Plate {n} · Empty"),
                    regular(20. * scale),
                    MUTED,
                );
                continue;
            }
            let fit = &self.fit[index][self.index()];
            let name = if scene.parts.len() == 1 {
                scene.parts[0].name.clone()
            } else if scene.parts.iter().all(|p| p.name.starts_with("End clip ")) {
                "End clips".to_owned()
            } else {
                let kind = if scene.parts.iter().all(|p| matches!(p.shape, Shape::Pin(_))) {
                    "pins"
                } else if scene
                    .parts
                    .iter()
                    .all(|p| matches!(p.shape, Shape::Clip { .. }))
                {
                    "clips"
                } else {
                    "parts"
                };
                if kind == "pins" && scene.parts.len() == 5 {
                    "Five pins".to_owned()
                } else {
                    format!("{} {kind}", scene.parts.len())
                }
            };
            let title = format!("Plate {n} · {name}");
            let rect = row(ui, card_h);
            let response = hit(ui, rect, ("select", n), &title);
            if response.clicked() && !selected.remove(&n) {
                selected.insert(n);
            }
            let checked = selected.contains(&n);
            if ui.is_rect_visible(rect) {
                self.card(ui, &response, index, &title, checked, scale);
            }
            if checked {
                if scene.printer != self.printer {
                    ui.add_space(6.);
                    ui.label(format!(
                        "Plate {n} was saved for {}. The printer change applies only to this 3MF.",
                        printer_name(&scene.printer)
                    ));
                }
                for error in &fit.errors {
                    ui.add_space(6.);
                    ui.colored_label(ui.visuals().error_fg_color, format!("Plate {n} · {error}"));
                }
            }
        }
        self.select_plates(selected);
    }

    fn card(
        &self,
        ui: &Ui,
        response: &Response,
        index: usize,
        title: &str,
        selected: bool,
        scale: f32,
    ) {
        let rect = response.rect;
        let compact = rect.width() < 445. && rect.height() < STACKED_MIN_HEIGHT;
        let stacked = rect.width() < 445. && !compact;
        let (fill, stroke) = if selected {
            (INSET, Color32::TRANSPARENT)
        } else {
            (PAPER, LINE)
        };
        outline(ui, response, fill, stroke);
        let small = rect.width() < 670.;
        let bed_fraction = if compact {
            0.46
        } else if small {
            0.56
        } else {
            0.648
        };
        let split = rect.left() + rect.width() * bed_fraction;
        let (bed, text) = if stacked {
            (
                rect.shrink2(vec2(12., 10.)).with_max_y(rect.bottom() - 68.),
                rect.shrink2(vec2(14., 5.)).with_min_y(rect.bottom() - 63.),
            )
        } else {
            let inset = if small { 27. } else { 53. } * scale;
            let bed = Rect::from_min_max(
                rect.min + vec2(inset, 16. * scale),
                pos2(split, rect.bottom() - 17. * scale),
            );
            ui.painter().vline(
                split,
                rect.shrink2(vec2(0., rect.height() * 0.20)).y_range(),
                Stroke::new(1., LINE),
            );
            let text = Rect::from_min_max(
                pos2(split + if small { 14. } else { 23. } * scale, rect.top()),
                rect.max - vec2(11., 0.),
            );
            (bed, text)
        };
        crate::viewport::plate_thumbnail(ui, bed, &self.previews[index]);
        let box_size = 34. * scale;
        let checkbox =
            Rect::from_min_size(rect.min + vec2(14., 18.) * scale, vec2(box_size, box_size));
        if selected {
            ui.painter().rect_filled(checkbox, 6, ACTION);
            paint_icon(
                ui,
                checkbox.center(),
                "check",
                box_size * 0.82,
                Color32::WHITE,
            );
        } else {
            ui.painter().rect(
                checkbox,
                6,
                PAPER,
                Stroke::new(1.6, MUTED),
                StrokeKind::Inside,
            );
        }
        let center = text.center().y - if stacked { 0. } else { 11. * scale };
        let spacing = if stacked { 14. } else { 22. * scale };
        let title_rect = text.translate(vec2(0., center - text.center().y - spacing));
        let size = if stacked {
            20.
        } else {
            (27. * scale).min(text.width() / 7.8).max(17.)
        };
        let natural = ui
            .painter()
            .layout_no_wrap(title.into(), bold(size), INK)
            .size()
            .x;
        let adjusted = (size * (text.width() - 10.) / natural).clamp(17., size);
        let width = caption(ui, title_rect, title, bold(adjusted), INK);
        if width >= text.width() - 2. {
            response.clone().on_hover_text(title);
        }
        if !stacked && (response.hovered() || response.has_focus()) {
            let fit = &self.fit[index][self.index()];
            let [x, y, z] = std::array::from_fn(|k| fit.max[k] - fit.min[k]);
            let dims = format!("{x:.1} × {y:.1} × {z:.1} mm");
            caption(
                ui,
                text.translate(vec2(0., spacing + 29. * scale)),
                &dims,
                regular((16. * scale).max(13.)),
                MUTED,
            );
        }
        let fits = self.fit[index][self.index()].errors.is_empty();
        let (symbol, description, color) = if fits {
            ("check", "Fits", ACTION)
        } else {
            (
                "triangle-alert",
                "Check fit on",
                ui.visuals().error_fg_color,
            )
        };
        let status = format!("{description} {}", printer_name(&self.printer));
        let y = center + spacing;
        paint_icon(
            ui,
            pos2(text.left() + 12. * scale, y),
            symbol,
            26. * scale,
            color,
        );
        caption(
            ui,
            text.with_min_x(text.left() + 33. * scale)
                .translate(vec2(0., y - text.center().y)),
            &status,
            regular(if stacked {
                17.
            } else {
                (24. * scale).min(text.width() / 8.6).max(15.)
            }),
            color,
        );
    }
}
