//! The project owns each material revision. Tray assignment can change here
//! without recoloring parts or silently substituting a different spool.
use super::*;

fn swatch_color(f: &Filament) -> Color32 {
    Color32::from_hex(&f.color).unwrap_or(Color32::GRAY)
}

impl Handoff {
    pub(super) fn assignments(
        &mut self,
        ui: &mut Ui,
        v: &View,
        exe: &str,
        scale: f32,
    ) -> Result<()> {
        let prusa = self.slicer() == Slicer::PrusaSlicer;
        let single = self.input_count() == 1;
        let ids = self.ordered_revisions();
        let example = ids.iter().any(|id| sample::slot(id).is_some());
        let compact = ids.len() > 2;
        let title = row(ui, 65. * scale).shrink2(vec2(6. * scale, 0.));
        caption(
            ui,
            title,
            if single {
                "Filament"
            } else if prusa && self.instance().is_some() {
                "Input plan"
            } else if prusa {
                "Filaments"
            } else {
                "Tray plan"
            },
            bold(34. * scale),
            INK,
        );
        let subtitle = row(ui, 32. * scale)
            .shrink2(vec2(6. * scale, 0.))
            .translate(vec2(0., -12. * scale));
        caption(
            ui,
            subtitle,
            if let Some(m) = self.instance() {
                m.feed.label()
            } else if prusa {
                "Extruders in project order"
            } else if example {
                "Manual assignment · Example"
            } else if ids.len() > 1 {
                "Multiple filaments · Check compatibility"
            } else {
                "Manual assignment"
            },
            regular(if ids.len() > 1 {
                19. * scale
            } else {
                22. * scale
            }),
            if ids.len() > 1 { ACTION } else { MUTED },
        );
        if self.selected.is_empty() {
            ui.label("Choose a nonempty build plate.");
            return Err(anyhow!("Choose a nonempty build plate."));
        }
        let beds = self.slicer().max_plates();
        let mut limit = Slicer::material_limit(self.printer);
        if let Some(machine) = self.instance() {
            limit = limit.min(usize::from(machine.feed.inputs()));
            ui.label(format!(
                "{} · {} mm nozzle · {}",
                machine.name,
                machine.hardware.nozzle.mm(),
                machine.hardware.surface.label()
            ));
            ui.add_space(6.);
        }
        if self.selected.len() > beds || ids.len() > limit {
            let message = format!(
                "Select up to {beds} plates using at most {limit} filament revision(s) in total."
            );
            ui.colored_label(ui.visuals().error_fg_color, &message);
            return Err(anyhow!(message));
        }
        if !single && (!prusa || self.instance().is_some()) {
            if prusa {
                ui.weak("Advisory only. The file keeps project tool order. Confirm the physical mapping in PrusaSlicer.");
            }
            self.trays(ui, &ids, scale, compact);
        }
        let gap = if compact { 14. } else { 22. } * scale;
        ui.add_space(gap);
        ui.painter().hline(
            subtitle.expand2(vec2(6. * scale, 0.)).x_range(),
            ui.cursor().top(),
            Stroke::new(1.1, LINE),
        );
        ui.add_space(gap);
        let mut colors = BTreeSet::new();
        let mut repeated = false;
        for (i, id) in ids.iter().enumerate() {
            if i > 0 {
                ui.add_space(if compact { 10. } else { 16. } * scale);
            }
            let Some(profile) = self.design.profiles.get(id) else {
                continue;
            };
            repeated |= !colors.insert(profile.color.to_ascii_lowercase());
            self.assignment_row(ui, id, i, &v.stock, scale, compact);
            if !v.stock.is_available(id) && sample::slot(id).is_none() {
                ui.add_space(5.);
                ui.colored_label(ui.visuals().warn_fg_color,"This color uses an earlier or archived revision. Check the spool before slicing.");
            }
        }
        if repeated {
            ui.add_space(9.);
            ui.label("Some filaments share a color. Open each name to check the revision and spool label.");
        }
        if self.saved[self.index()].legacy {
            ui.add_space(9.);
            ui.label("Only known trays were recalled from an older plan. Check each assignment.");
        }
        let numbers = self.numbers();
        let resolved = self.check_plan().and_then(|()| {
            self.design
                .resolve_plates(&numbers, Some(self.printer), &self.slots)
        });
        let fits = self
            .selected
            .iter()
            .all(|&n| self.fit[n - 1][self.index()].errors.is_empty());
        if let Err(error) = &resolved {
            ui.add_space(12.);
            ui.colored_label(ui.visuals().error_fg_color, format!("{error:#}"));
        }
        if !fits {
            ui.add_space(12.);
            ui.colored_label(ui.visuals().error_fg_color,"Choose a different printer, exclude the affected plates or rearrange the parts in Models.");
        }
        let plans = resolved.as_deref().unwrap_or_default();
        ui.add_space(if compact { 20. } else { 32. } * scale);
        self.settings(ui, plans, &v.stock, exe, scale);
        for message in &v.recovery {
            ui.add_space(10.);
            ui.label(message);
        }
        let warnings: BTreeSet<_> = plans.iter().flat_map(|p| &p.warnings).collect();
        for warning in warnings {
            ui.add_space(10.);
            ui.colored_label(ui.visuals().warn_fg_color, warning);
        }
        ui.add_space(22. * scale);
        let external = self.slots.len() == 1 && self.slots.values().all(Option::is_none);
        let info = if prusa {
            "Check the installed machine preset, sheet, extruder order and purge settings in PrusaSlicer before slicing."
        } else if example {
            "Check your spools in Studio. Example slots won’t replace your saved plan."
        } else if external {
            "Check the external spool and clearances in Studio before slicing."
        } else {
            "Confirm physical slots in Studio before slicing."
        };
        let text_size = (22. * scale).min(ui.available_width() / 26.).max(15.);
        let text = ui.painter().layout(
            info.into(),
            regular(text_size),
            INK,
            ui.available_width() - 60. * scale,
        );
        let rect = row(ui, (55. * scale).max(text.size().y + 16.));
        ui.painter().rect_filled(rect, 10, HOVER);
        paint_icon(
            ui,
            rect.left_center() + vec2(29. * scale, 0.),
            "info",
            28. * scale,
            ACTION,
        );
        ui.painter().galley(
            rect.left_center() + vec2(59. * scale, -text.size().y / 2.),
            text,
            INK,
        );
        ui.add_space(8.);
        anyhow::ensure!(fits, "Some parts do not fit the selected printer.");
        resolved.map(|_| ())
    }

    fn trays(&mut self, ui: &mut Ui, ids: &[String], scale: f32, compact: bool) {
        let inputs = self.input_count();
        let plan = self.physical_plan();
        let width = ui.available_width() / f32::from(inputs);
        let height = ((if compact { 105. } else { 144. }) * scale).min(width * 1.08);
        ui.add_space(if compact { 2. } else { 8. } * scale);
        let rack = row(ui, height + 40. * scale);
        for n in 1..=inputs {
            let slot = Some(n);
            let x = rack.left() + width * (f32::from(n) - 0.5);
            let rect = Rect::from_min_size(
                pos2(x - width / 2. + 3., rack.top() - 6.),
                vec2(width - 6., rack.height() + 6.),
            );
            let body = Rect::from_center_size(
                pos2(x, rack.top() + height / 2.),
                vec2(height * 0.73, height),
            );
            let id = ids.iter().find(|id| plan.get(*id) == Some(&slot));
            let caption = self.input_name(n);
            let name = id
                .and_then(|id| self.design.profiles.get(id))
                .map_or("Choose a filament", |p| p.name.as_str());
            let hint = format!("{caption} · {name}");
            let response = hit(ui, rect, ("tray", n), &hint).on_hover_text(&hint);
            outline(ui, &response, PAPER, Color32::TRANSPARENT);
            if let Some(f) = id.and_then(|id| self.design.profiles.get(id)) {
                filaments::spool::paint(ui, body, swatch_color(f));
            } else {
                let mut path = Vec::new();
                egui::epaint::tessellator::path::rounded_rectangle(
                    &mut path,
                    body,
                    egui::epaint::CornerRadiusF32::same(15. * scale),
                );
                if let Some(first) = path.first() {
                    path.push(*first);
                }
                ui.painter().extend(egui::Shape::dashed_line(
                    &path,
                    Stroke::new(1.55, BORDER),
                    9. * scale,
                    7. * scale,
                ));
                paint_icon(ui, body.center(), "plus", 35. * scale, MUTED);
            }
            ui.painter().text(
                pos2(x, body.bottom() + 21. * scale),
                Align2::CENTER_CENTER,
                &caption,
                regular(22. * scale),
                INK,
            );
            let active = id.cloned();
            menu(ui, &response, |ui| {
                for (i, key) in ids.iter().enumerate() {
                    if let Some(f) = self.design.profiles.get(key) {
                        let label = format!("{} · {}", i + 1, f.name);
                        if ui
                            .selectable_label(active.as_ref() == Some(key), label)
                            .clicked()
                        {
                            self.assign_slot(key, slot);
                        }
                    }
                }
                if let Some(key) = active {
                    let clear = if ids.len() == 1 && self.instance().is_none() {
                        "Use external spool"
                    } else {
                        "Clear slot"
                    };
                    if ui.button(clear).clicked() {
                        self.assign_slot(&key, None);
                    }
                }
            });
        }
    }

    fn assignment_row(
        &mut self,
        ui: &mut Ui,
        id: &str,
        index: usize,
        stock: &filaments::Stock,
        scale: f32,
        compact: bool,
    ) {
        let profile = &self.design.profiles[id];
        let plan = self.physical_plan();
        let Some(&slot) = plan.get(id) else {
            return;
        };
        let multi = self.slots.len() > 1;
        let r = row(ui, ((if compact { 47. } else { 54. }) * scale).max(44.));
        let tiny = r.width() < 390.;
        let slot_rect = r.with_min_x(r.right() - if tiny { 85. } else { 117. * scale });
        let single = self.input_count() == 1;
        let field = if single {
            r
        } else {
            r.with_max_x(slot_rect.left() - if tiny { 8. } else { 20. * scale })
        };
        let details = hit(ui, field, ("revision", id), &profile.name).on_hover_text(format!(
            "Project filament {} · {}\n{}",
            index + 1,
            profile.name,
            self.material_parts(id)
        ));
        outline(ui, &details, PAPER, BORDER);
        let color = Rect::from_center_size(
            field.left_center() + vec2(30. * scale, 0.),
            vec2(29., 29.) * scale,
        );
        ui.painter().rect(
            color,
            6,
            swatch_color(profile),
            Stroke::new(1., Color32::from_black_alpha(22)),
            StrokeKind::Inside,
        );
        let text = field
            .with_min_x(field.left() + 62. * scale)
            .with_max_x(field.right() - 39. * scale);
        let width = caption(ui, text, &profile.name, regular(22. * scale), INK);
        paint_icon(
            ui,
            pos2(text.left() + width + 24. * scale, field.center().y),
            "chevron-down",
            24. * scale,
            MUTED,
        );
        menu(ui, &details, |ui| {
            ui.label(skin::strong(format!("Project filament {}", index + 1), 19.));
            ui.label(format!("{} · {}", profile.name, profile.color));
            if let Some(label) = stock.stock_label(id) {
                ui.label(label);
            }
            ui.label(format!("Revision {}", filaments::short(id)));
            ui.label(self.material_parts(id));
            ui.separator();
            ui.label("Edit the model to change its filament. This review uses the saved revision.");
        });
        if single {
            return;
        }
        if self.slicer() == Slicer::PrusaSlicer && self.instance().is_none() {
            caption(
                ui,
                slot_rect,
                &format!("Tool {}", index + 1),
                regular(19. * scale),
                INK,
            );
            return;
        }
        let name = if let Some(n) = slot {
            self.input_name(n)
        } else if self.instance().is_some() {
            "Choose".into()
        } else if multi {
            "In Studio".into()
        } else {
            "External".into()
        };
        let response = hit(
            ui,
            slot_rect,
            ("slot", id),
            &format!("Slot for {} · {name}", profile.name),
        )
        .on_hover_text("Choose an input. Selecting an occupied input swaps the assignments.");
        outline(
            ui,
            &response,
            PAPER,
            if (multi || self.instance().is_some()) && slot.is_none() {
                ui.visuals().warn_fg_color
            } else {
                BORDER
            },
        );
        let size = if slot.is_some() {
            23. * scale
        } else {
            (18. * scale).max(14.)
        };
        let padding = if slot.is_some() { 18. * scale } else { 8. };
        caption(
            ui,
            slot_rect.shrink2(vec2(padding, 0.)),
            &name,
            regular(size),
            INK,
        );
        paint_icon(
            ui,
            slot_rect.right_center() - vec2(if slot.is_some() { 31. * scale } else { 15. }, 0.),
            "chevron-down",
            22. * scale,
            MUTED,
        );
        menu(ui, &response, |ui| {
            for value in std::iter::once(None).chain((1..=self.input_count()).map(Some)) {
                let mut label = if self.instance().is_some() {
                    value.map_or_else(|| "Clear input".into(), |n| self.input_name(n))
                } else if value.is_none() && multi {
                    "Assign in Studio".to_owned()
                } else {
                    slot_label(value)
                };
                if value.is_some() && value != slot && plan.values().any(|v| *v == value) {
                    label.push_str(" · Swap");
                }
                if ui.selectable_label(value == slot, label).clicked() {
                    self.assign_slot(id, value);
                }
            }
        });
    }

    fn settings(
        &mut self,
        ui: &mut Ui,
        plans: &[crate::handoff::Handoff],
        stock: &filaments::Stock,
        exe: &str,
        scale: f32,
    ) {
        let tiny = ui.available_width() < 410.;
        let rect = row(ui, if tiny { 69. } else { 66. * scale });
        let button = hit(
            ui,
            rect,
            "print-settings",
            "Print settings and saved tray plan",
        );
        if button.clicked() {
            self.settings_open = !self.settings_open;
        }
        if button.hovered() || button.has_focus() {
            ui.painter().rect_filled(rect, 4, HOVER);
        }
        for y in [rect.top(), rect.bottom()] {
            ui.painter()
                .hline(rect.x_range(), y, Stroke::new(1.1, LINE));
        }
        let y = if tiny {
            rect.top() + 20.
        } else {
            rect.center().y
        };
        let title = rect
            .with_min_x(rect.left() + 44. * scale)
            .translate(vec2(0., y - rect.center().y));
        paint_icon(
            ui,
            pos2(rect.left() + 14. * scale, y),
            if self.settings_open {
                "chevron-down"
            } else {
                "chevron-right"
            },
            26. * scale,
            INK,
        );
        let w = caption(ui, title, "Print settings", bold(26. * scale), INK);
        let summary = if tiny {
            title.translate(vec2(0., 27.))
        } else {
            title.with_min_x(title.left() + w + 25. * scale)
        };
        let hardware = self.design.hardware.get(self.printer);
        let mut process = hardware.surface.label().to_owned();
        if let Some(settings) = plans.first().and_then(|p| p.settings.as_ref()) {
            process.push_str(&format!(" · {} mm", settings.process.layer_height_mm));
        }
        caption(ui, summary, &process, regular(21. * scale), MUTED);
        if self.settings_open {
            ui.scope(|ui|{
                ui.spacing_mut().item_spacing.y=8.;
                ui.add_space(10.);
                ui.label(format!("{} · {} mm nozzle · {process}",printer_name(&self.printer),hardware.nozzle.mm()));
                let mut shown=BTreeSet::new();
                for plan in plans {
                    if let Some(settings)=&plan.settings {
                        for (m,p) in plan.materials.iter().zip(&settings.filaments) {
                            if shown.insert(&m.revision) {
                                ui.label(format!("{} · nozzle {} / {} °C · bed {} / {} °C · {}% cooling · flow {} · {} mm³/s",
                                    m.name,p.first_nozzle_c,m.nozzle_c,p.first_bed_c,m.bed_c,p.cooling_percent,p.flow_ratio,p.max_volumetric_mm3_s));
                            }
                        }
                    }
                }
                if let Some(settings)=plans.first().and_then(|p|p.settings.as_ref()) {
                    ui.label(format!("{} mm/s outer wall · {} mm/s inner wall · {} mm/s first layer · {} mm brim", self.design.wall_speed,settings.process.inner_wall_mm_s,settings.process.first_layer_mm_s,settings.process.brim_mm));
                }
                let mut warnings=BTreeSet::new();
                for &n in &self.selected {
                    let fit=&self.fit[n-1][self.index()];
                    let [x,y,z]=std::array::from_fn(|k|fit.max[k]-fit.min[k]);
                    ui.label(format!("Plate {n} · {x:.2} × {y:.2} × {z:.2} mm"));
                    warnings.extend(&fit.warnings);
                }
                for message in warnings {ui.label(message);}
                if self.slicer()==Slicer::BambuStudio && self.instance().is_none() {self.saved[self.index()].show(ui,stock);}
                ui.label("Review the settings in the slicer. Opening a file never starts a print.");
                ui.label(format!("Open with {exe}"));
            });
            if button.clicked() {
                button.scroll_to_me(Some(egui::Align::TOP));
            }
        }
    }
}
