use super::*;
use crate::viewport::thumbnail;

fn gallery(ui: &mut Ui, sheet: &Sheet<'_>, selected: &mut usize) -> Option<usize> {
    let bounds = ui.max_rect();
    let compact = bounds.height() < 145.;
    let objects = sheet.objects;
    let pad = if compact { 7. } else { 11. };
    let gap = if compact { 7. } else { 9. };
    let h = (bounds.height() - if compact { 12. } else { 27. }).clamp(75., 161.);
    let w = ((bounds.width() - 2. * pad + gap) / objects.len().max(1) as f32 - gap).clamp(
        if compact { 96. } else { 122. },
        if compact { 136. } else { 193. },
    );
    let mut row = zone(
        ui,
        "cards",
        rect(
            bounds,
            pad,
            if compact { 5. } else { 14. },
            bounds.width() - 2. * pad,
            h + 9.,
        ),
    );
    let mut picked = None;
    egui::ScrollArea::horizontal()
        .id_salt(("parts", sheet.design.plate()))
        .auto_shrink([false, false])
        .show(&mut row, |ui| {
            ui.spacing_mut().item_spacing.x = gap;
            ui.horizontal_top(|ui| {
                for (i, (object, part)) in objects.iter().zip(&sheet.design.scene.parts).enumerate()
                {
                    let (r, response) = ui.allocate_exact_size(vec2(w, h), Sense::click());
                    let active = *selected == i;
                    response.widget_info(|| {
                        egui::WidgetInfo::selected(
                            egui::WidgetType::SelectableLabel,
                            ui.is_enabled(),
                            active,
                            &part.name,
                        )
                    });
                    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
                    if response.clicked() {
                        *selected = i;
                    }
                    if response.double_clicked() {
                        picked = Some(i);
                    }
                    if !ui.is_rect_visible(r) {
                        continue;
                    }
                    let focus = response.hovered() || response.has_focus();
                    let stroke = if object.invalid {
                        ui.visuals().error_fg_color
                    } else if active || focus {
                        ACTION
                    } else {
                        LINE
                    };
                    let bg = if active {
                        SELECTED
                    } else if focus {
                        crate::skin::HOVER
                    } else {
                        PAPER
                    };
                    ui.painter().rect(
                        r,
                        10,
                        bg,
                        Stroke::new(if active { 1.55 } else { 1.25 }, stroke),
                        StrokeKind::Inside,
                    );
                    let caption = if compact { 24. } else { 37. };
                    let extra =
                        if !compact && matches!(part.shape, Shape::Pin(_)) && objects.len() <= 5 {
                            30.
                        } else {
                            0.
                        };
                    let base = h - caption - extra - 6.;
                    let nudge = if is_control(&part.name) && extra > 0. {
                        (w * 0.10).min(17.)
                    } else {
                        0.
                    };
                    let picture = rect(r, 4., 5., w - 8. - nudge * 2., base - 3.);
                    thumbnail(ui, picture, std::slice::from_ref(object));
                    let title = name(&part.name);
                    let label_size = if compact {
                        16.
                    } else if w < 140. {
                        19.
                    } else {
                        21.
                    };
                    text(
                        ui,
                        rect(r, 5., base, w - 10., caption),
                        Align::Center,
                        title,
                        bold(label_size),
                        INK,
                    );
                    if let Shape::Pin(recipe) = part.shape {
                        if extra > 0. {
                            text(
                                ui,
                                rect(r, 2., base + caption - 6., w - 4., extra),
                                Align::Center,
                                &format!("{:.1} mm", recipe.shank_mm * part.placement.scale),
                                regular(18.),
                                MUTED,
                            );
                        }
                    }
                    let badge = if object.invalid {
                        Some(("Check fit", ui.visuals().error_fg_color))
                    } else if is_control(&part.name) && !compact && objects.len() <= 5 {
                        Some(("Control", ACTION))
                    } else {
                        None
                    };
                    if let Some((label, bg)) = badge {
                        let chip = rect(r, w - 69., 8., 61., 26.);
                        ui.painter().rect_filled(chip, 7, bg);
                        text(ui, chip, Align::Center, label, bold(14.5), PAPER);
                    }
                    response.on_hover_text(format!("{} · Double-click to fit", part.name));
                }
            });
        });
    picked
}

fn import_message(ui: &Ui, bounds: Rect, label: &str, compact: bool) -> bool {
    let size = if compact { 16. } else { 20. };
    let measured = ui.fonts(|f| f.layout_no_wrap(label.to_owned(), bold(size), INK).size().x);
    let w = (measured + 175.).min(bounds.width() - 24.);
    let h = if compact { 45. } else { 59. };
    let x = ((bounds.width() - w) * 0.525).max(8.);
    let y = if compact { 104. } else { 86. };
    let toast = rect(bounds, x, y, w, h);
    let shadow = egui::epaint::Shadow {
        offset: [1, 4],
        blur: 15,
        spread: 0,
        color: Color32::from_black_alpha(53),
    };
    ui.painter().add(shadow.as_shape(toast, 18));
    ui.painter().rect(
        toast,
        18,
        SELECTED,
        Stroke::new(1., LINE),
        StrokeKind::Inside,
    );
    let center = toast.left_center() + vec2(if compact { 21. } else { 39. }, 0.);
    ui.painter()
        .circle_filled(center, if compact { 11. } else { 14. }, ACTION);
    paint_icon(ui, center, "check", 20., PAPER);
    let left = if compact { 39. } else { 62. };
    text(
        ui,
        rect(toast, left, 0., w - left - 82., h),
        Align::Min,
        label,
        bold(size),
        INK,
    );
    let undo = hit(
        ui,
        "undo import",
        rect(toast, w - 81., 0., 73., h),
        "Undo import",
    );
    text(ui, undo.rect, Align::Center, "Undo", bold(size), ACTION);
    let base = undo.rect.center() + vec2(0., size * 0.63);
    ui.painter().line_segment(
        [base - vec2(size * 1.23, 0.), base + vec2(size * 1.23, 0.)],
        Stroke::new(1.5, ACTION),
    );
    undo.clicked()
}

fn camera_bar(ui: &Ui, rect: Rect, camera: &mut Camera, selected: Option<&Object>) {
    let w = rect.width() / 4.;
    ui.painter().rect_filled(
        rect.translate(vec2(0., 3.)),
        12,
        Color32::from_black_alpha(13),
    );
    ui.painter()
        .rect(rect, 12, PAPER, Stroke::new(1.15, LINE), StrokeKind::Inside);
    for (i, (icon, label)) in [
        ("orbit", "Orbit"),
        ("move", "Pan"),
        ("scan", "Fit selection · F   /   Fit all parts · Shift+F"),
        ("rotate-ccw", "Reset view · Home"),
    ]
    .into_iter()
    .enumerate()
    {
        let cell = Rect::from_min_size(rect.min + vec2(w * i as f32, 0.), vec2(w, rect.height()));
        let r = hit(ui, icon, cell, label);
        let active = i == 1 && camera.pan_mode();
        if active || r.hovered() || r.has_focus() {
            ui.painter().rect_filled(cell.shrink(3.), 8, SELECTED);
        }
        paint_icon(
            ui,
            cell.center(),
            icon,
            (w * 0.55).min(28.),
            if active { ACTION } else { INK },
        );
        if r.on_hover_text(label).clicked() {
            match i {
                0 => camera.set_pan_mode(false),
                1 => camera.set_pan_mode(true),
                2 if ui.input(|i| i.modifiers.shift) => camera.fit_parts(),
                2 => camera.fit(selected),
                _ => camera.fit(None),
            }
        }
    }
}

impl App {
    /// Navigation acts on the visible version only. A checkpoint stays pinned
    /// and an assistant proposal stays separate from the working draft.
    pub(super) fn select_plate(&mut self, number: usize) {
        if self.busy {
            return;
        }
        if let Some(past) = &self.model_state.past {
            if past.design.plate() != number {
                self.view_checkpoint(past.rev.clone(), number);
            }
        } else if let Some(preview) = self.preview.as_mut() {
            if !preview.assisted || preview.design().plate() == number {
                return;
            }
            if let Err(error) = preview.show_plate(number) {
                self.status = error.to_string();
                self.error = true;
            } else {
                self.selected = super::initial(preview.design());
                self.camera.fit_parts();
            }
        } else if self
            .view
            .as_ref()
            .is_some_and(|v| v.design.plate() != number)
        {
            self.act("Select build plate", move |b| {
                b.design.select(number)?;
                Ok(Notice::default())
            });
        }
    }

    pub(super) fn canvas(&mut self, ui: &mut Ui, v: &View) {
        let bounds = ui.max_rect();
        let past = self.model_state.past.as_ref();
        let sheet = displayed(v, self.preview.as_ref(), past);
        let design = sheet.design;
        let w = bounds.width();
        let compact = w < 607. || bounds.height() < 560.;
        let short_chat = self.panel == Panel::Assistant && bounds.height() < 365.;
        let cards = if sheet.objects.is_empty() || short_chat {
            0.
        } else if compact {
            109.
        } else {
            (bounds.height() * 0.20).clamp(142., 188.)
        };
        let top = if past.is_some() {
            if compact {
                51.
            } else {
                65.
            }
        } else {
            0.
        };
        let floor = rect(bounds, 0., top, w, bounds.height() - top - cards);
        let mut scene = zone(ui, "world", floor);
        self.selected = self.selected.min(sheet.objects.len().saturating_sub(1));
        self.camera
            .follow_selection(sheet.objects.get(self.selected));
        let pin = design
            .scene
            .parts
            .get(self.selected)
            .and_then(|p| match p.shape {
                Shape::Pin(pin) => Some(pin.shank_mm * p.placement.scale),
                _ => None,
            });
        self.camera.draw_workspace(
            &mut scene,
            sheet.objects,
            crate::viewport::Selection {
                index: &mut self.selected,
                accent: if self.panel == Panel::Assistant {
                    AMBER
                } else {
                    crate::skin::ORANGE
                },
            },
            &crate::viewport::Plate {
                printer: design.scene.printer,
                clearance: design.effective_clearance(&design.clearance),
            },
            floor.height(),
            pin,
        );
        let can_edit = past.is_none() && self.preview.is_none() && !v.readonly;
        let mut create = false;
        if cards > 0. {
            let row = rect(bounds, 0., bounds.height() - cards, w, cards);
            rule(ui, row.left_top(), row.right_top());
            let mut gallery_ui = zone(ui, "parts", row);
            if let Some(i) = gallery(&mut gallery_ui, &sheet, &mut self.selected) {
                self.camera.fit(sheet.objects.get(i));
            }
        } else if can_edit && sheet.objects.is_empty() && !short_chat {
            let r = Rect::from_center_size(floor.center(), vec2(w.min(347.), 124.));
            ui.painter().rect_filled(r, 14, PAPER);
            text(
                ui,
                rect(r, 8., 5., r.width() - 16., 45.),
                Align::Center,
                "Start your plate",
                bold(24.),
                INK,
            );
            let mut controls = zone(ui, "empty plate", rect(r, 20., 57., r.width() - 40., 50.));
            create = action(
                &mut controls,
                "Create a part",
                "box",
                r.width() - 40.,
                46.,
                true,
            )
            .clicked();
        }
        let y = if compact { 10. } else { 21. };
        let x = if compact { 9. } else { 15. };
        let choice = rect(floor, x, y, if compact { 98. } else { 110. }, 40.);
        let label = format!("Plate {}", design.plate());
        let picker = hit(ui, "plates", choice, &label);
        surface(ui, &picker, false);
        text(
            ui,
            rect(
                choice,
                if compact { 9. } else { 14. },
                0.,
                choice.width() - 36.,
                40.,
            ),
            Align::Min,
            &label,
            bold(18.5),
            INK,
        );
        paint_icon(
            ui,
            choice.right_center() - vec2(20., 0.),
            "chevron-down",
            21.,
            INK,
        );
        let mut switch = None;
        let can_switch = self.preview.as_ref().is_none_or(|p| p.assisted);
        let mut overview = false;
        if can_switch {
            popup(ui, &picker, 243., |ui| {
                overview = item(ui, "layout-grid", "View all plates", false);
                ui.separator();
                for n in 1..=design.count() {
                    if item(ui, "layers", &format!("Plate {n}"), n == design.plate())
                        && n != design.plate()
                    {
                        switch = Some(n);
                    }
                }
            });
        } else {
            picker.on_hover_text("Review or discard the preview before switching plates");
        }
        let mut at = x + choice.width() + 20.;
        let mut add = false;
        if can_edit {
            let plus = hit(
                ui,
                "add plate",
                rect(floor, at - 7., y, 40., 40.),
                "Add plate",
            );
            surface(ui, &plus, false);
            paint_icon(ui, plus.rect.center(), "plus", 24., INK);
            add = plus.on_hover_text("Add build plate").clicked();
            at += 52.;
        }
        // Reserve the view cube and enough space for the camera toolbar
        // before choosing between a full label and the compact grid button.
        let right = if compact { w - 80. } else { w - 297. };
        if can_switch && (can_edit || design.count() > 1) {
            let start = at - 8.;
            let width = if right - start >= 298. { 169. } else { 40. };
            let button = rect(floor, start, y, width, 40.);
            let r =
                hit(ui, "all plates", button, "View all plates").on_hover_text("View all plates");
            surface(ui, &r, false);
            paint_icon(
                ui,
                button.left_center() + vec2(20., 0.),
                "layout-grid",
                22.,
                INK,
            );
            if width > 40. {
                text(
                    ui,
                    rect(button, 39., 0., width - 45., 40.),
                    Align::Min,
                    "View all plates",
                    bold(18.),
                    INK,
                );
            }
            overview |= r.clicked();
            at = start + width + 15.;
        }
        if overview {
            self.model_state.overview = Some(plates::Overview::new(
                ui.ctx(),
                v,
                design,
                past,
                self.preview.is_some(),
            ));
            self.log
                .start("View all plates")
                .succeed("Opened the plate overview");
        }
        let empty = sheet.objects.is_empty();
        let fit = sheet.errors.is_empty();
        let warning = if fit { "Fits" } else { "Check" };
        let printer = printer_name(&design.scene.printer);
        let status = if empty {
            "Empty".to_owned()
        } else {
            format!("{warning} {printer}")
        };
        let slot = (right - at).max(24.);
        let measure =
            |label: &str| ui.fonts(|f| f.layout_no_wrap(label.into(), regular(20.), INK).size().x);
        let label = if !empty && measure(&status) + 35. > slot {
            warning
        } else {
            &status
        };
        let status_width = measure(label);
        let status_area = rect(floor, at, y, (status_width + 43.).min(slot), 40.);
        let good = if empty {
            MUTED
        } else if fit {
            ACTION
        } else {
            ui.visuals().error_fg_color
        };
        ui.painter()
            .circle_filled(status_area.left_center() + vec2(12., -1.), 12., good);
        paint_icon(
            ui,
            status_area.left_center() + vec2(12., -1.),
            if empty {
                "minus"
            } else if fit {
                "check"
            } else {
                "circle-alert"
            },
            17.,
            PAPER,
        );
        if status_area.width() >= status_width + 35. {
            text(
                ui,
                rect(status_area, 35., 0., status_area.width() - 35., 40.),
                Align::Min,
                label,
                regular(20.),
                if fit { INK } else { good },
            );
        }
        let (mut repair, mut ask) = (false, false);
        let health = hit(ui, "check fit", status_area, "Check print volume")
            .on_hover_text(format!("{status} · Check print volume"));
        popup(ui, &health, 335., |ui| {
            ui.label(strong("Build volume", 21.));
            let machine = design.scene.printer;
            let [x, y, z] = machine.volume_mm();
            ui.label(format!("{printer}  ·  {x} × {y} × {z} mm"));
            ui.weak("Width × depth × height");
            if let Some([x, y]) = machine.excluded_corner_mm() {
                ui.label(format!("Keep the front-left {x} × {y} mm clear."));
            }
            if machine.dual_nozzle() {
                ui.weak("Full plate shown. Check each nozzle’s reach in Studio.");
            }
            if fit {
                ui.label("All parts are within the nominal build volume.");
            }
            if !fit {
                ui.separator();
                ui.label(strong("Validation results", 19.));
                if can_edit {
                    repair = ui.button("Preview fix").clicked();
                    ask = ui.button("Ask Assistant").clicked();
                }
                ui.weak(format!("Plate {} · {}", design.plate(), sheet.errors.len()));
                egui::ScrollArea::vertical()
                    .max_height(220.)
                    .show(ui, |ui| {
                        for error in sheet.errors {
                            ui.colored_label(ui.visuals().error_fg_color, error);
                        }
                        for (index, object) in
                            sheet.objects.iter().enumerate().filter(|(_, o)| o.invalid)
                        {
                            if ui
                                .button(format!("Locate {}", design.scene.parts[index].name))
                                .clicked()
                            {
                                self.selected = index;
                                self.camera.fit(Some(object));
                                ui.close_menu();
                            }
                        }
                    });
            }
        });
        let toolbar = if compact {
            rect(
                floor,
                10.,
                if floor.height() < 265. {
                    floor.height() - 43.
                } else {
                    61.
                },
                158.,
                38.,
            )
        } else {
            let left = (w * 0.47)
                .clamp(297., 410.)
                .max(at + status_area.width() + 12.);
            rect(
                floor,
                left,
                y - 1.,
                (w - left - 118.).clamp(167., 209.),
                47.,
            )
        };
        camera_bar(
            ui,
            toolbar,
            &mut self.camera,
            sheet.objects.get(self.selected),
        );
        if let Some(rev) = past.map(|p| &p.rev) {
            let strip = rect(bounds, 12., if compact { 5. } else { 18. }, w - 24., 43.);
            ui.painter().rect(
                strip,
                9,
                crate::skin::NOTICE,
                Stroke::new(1., AMBER),
                StrokeKind::Inside,
            );
            paint_icon(ui, strip.left_center() + vec2(25., 0.), "info", 22., INK);
            let caption = if compact {
                format!("{} · Read only", &rev[..8])
            } else {
                format!("Viewing {}  ·  Read only", &rev[..8])
            };
            text(
                ui,
                rect(strip, 45., 0., strip.width() - 193., 43.),
                Align::Min,
                &caption,
                regular(18.),
                INK,
            );
            let back = hit(
                ui,
                "latest",
                rect(strip, strip.width() - 145., 5., 136., 33.),
                "Back to latest",
            );
            surface(ui, &back, false);
            paint_icon(
                ui,
                back.rect.left_center() + vec2(17., 0.),
                "rotate-ccw",
                17.,
                INK,
            );
            text(
                ui,
                rect(back.rect, 32., 0., 101., 33.),
                Align::Min,
                "Back to latest",
                bold(16.),
                INK,
            );
            if back.clicked() {
                self.latest(v);
            }
        }
        if let Some(added) = &mut self.model_state.added {
            let now = ui.input(|i| i.time);
            let end = *added.until.get_or_insert(now + 6.);
            let selected = v.objects.get(self.selected);
            if !can_edit || !v.can_undo || now >= end || selected.is_none_or(|o| o.id != added.id) {
                self.model_state.added = None;
            } else {
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_secs_f64(end - now));
                if import_message(ui, floor, &added.label, compact) {
                    self.undo_edit();
                }
            }
        }
        if repair {
            self.preview_repair();
        }
        if ask {
            self.ask_for_repair(&v.fit);
        }
        if let Some(n) = switch {
            self.select_plate(n);
        }
        if add {
            self.act("Add build plate", |b| {
                let mut d = b.design.clone();
                d.add_plate()?;
                b.draft(d)?;
                Ok(note("Added plate"))
            });
        }
        if create {
            self.open_editor(Dialog::Tools);
        }
    }
}
