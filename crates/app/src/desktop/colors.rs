//! Color choices stay local. A proposed split keeps the selected mesh intact
//! until the user approves the same preview that will be exported.
use super::*;
use crate::{colors::ColorPlan, review::Base};
use layerwork_domain::{Axis, Part};
use layerwork_storage::FilamentStock;

type Choice<'a> = (&'a Filament, &'a FilamentStock);

pub(super) fn choices(v: &View) -> impl Iterator<Item = Choice<'_>> {
    let process = v.design.effective_process();
    v.stock
        .palette()
        .filter(move |(f, _)| f.compatible(v.design.scene.printer, &process).is_ok())
}

pub(super) struct Editor {
    base: Base,
    id: String,
    size: [f64; 3],
    plan: ColorPlan,
}

impl Editor {
    pub(super) fn new(v: &View, part: &Part, obj: &Object) -> Self {
        let size = std::array::from_fn(|i| obj.bounds[1][i] - obj.bounds[0][i]);
        let plan = v.design.colors.get(&part.id).cloned().unwrap_or_else(|| {
            let palette = choices(v).collect::<Vec<_>>();
            let mut plan = ColorPlan {
                axis: Axis::Z,
                offsets_mm: vec![],
                profiles: vec![part.material.clone()],
            };
            if !palette.iter().any(|(f, _)| f.id == part.material) {
                if let Some((f, _)) = palette.first() {
                    plan.profiles[0].clone_from(&f.id);
                }
            }
            if palette.len() >= 2 {
                resize(&mut plan, 2, size, &palette);
            }
            plan
        });
        Self {
            base: v.base.clone(),
            id: part.id.clone(),
            size,
            plan,
        }
    }
}

fn resize(plan: &mut ColorPlan, count: usize, size: [f64; 3], palette: &[Choice<'_>]) {
    plan.profiles.truncate(count);
    while plan.profiles.len() < count {
        let candidate = palette
            .iter()
            .find(|(f, _)| !plan.profiles.contains(&f.id))
            .or_else(|| {
                palette
                    .iter()
                    .find(|(f, _)| Some(&f.id) != plan.profiles.last())
            });
        plan.profiles
            .push(candidate.map(|(f, _)| f.id.clone()).unwrap_or_default());
    }
    let span = size[plan.axis.index()];
    // Match the precision of the numeric inputs. A nominal 16 mm part can
    // measure a few ulps taller after placement.
    plan.offsets_mm = (1..count)
        .map(|i| (span * i as f64 / count as f64 * 10_000.).round() / 10_000.)
        .collect();
}

pub(super) fn choice_name(f: &Filament, spool: &FilamentStock) -> String {
    if spool.spool_label.trim().is_empty() {
        f.name.clone()
    } else {
        spool.spool_label.clone()
    }
}

pub(super) fn details(f: &Filament, spool: &FilamentStock) -> String {
    let mut text = format!(
        "{} · {}\n{} · {}",
        f.name,
        f.color,
        f.family,
        filaments::short(&f.id)
    );
    if !spool.spool_label.trim().is_empty() {
        text.push_str(&format!(" · {}", spool.spool_label));
    }
    text
}

fn display_colors(ui: &mut egui::Ui, design: &Design, part: &Part, object: &Object) {
    ui.scope(|ui| {
        // These rows describe the saved colors. Keep the touch target size of
        // every actionable control at 48 points.
        ui.spacing_mut().interact_size.y = 22.;
        let mut row = |label: &str, key: &str| {
            let f = &design.profiles[key];
            ui.horizontal_wrapped(|ui| {
                filaments::swatch(ui, f);
                ui.label(format!("{label}{}", f.name))
                    .on_hover_text(format!(
                        "{} · {} · {}",
                        f.family,
                        f.color,
                        filaments::short(key)
                    ));
            });
        };
        if let Some(plan) = design.colors.get(&part.id) {
            let k = plan.axis.index();
            let size = object.bounds[1][k] - object.bounds[0][k];
            let mut start = 0.;
            for (i, key) in plan.profiles.iter().enumerate() {
                let end = plan.offsets_mm.get(i).copied().unwrap_or(size);
                row(&format!("{:?} {start:.2}–{end:.2} mm  ·  ", plan.axis), key);
                start = end;
            }
        } else if let Some(link) = design.link(&part.id) {
            row("Body · ", &part.material);
            match design.number(part) {
                Some(n) => row(&format!("Number {n} · "), &link.members[1]),
                None => row("Inlay · ", &link.members[1]),
            }
        } else {
            row("", &part.material);
        }
    });
}

impl App {
    pub(super) fn open_inventory(&mut self) {
        self.filaments.show_inventory();
        self.panel = Panel::Materials;
    }

    pub(super) fn color_strip(&mut self, ui: &mut egui::Ui, v: &View) {
        if let Some(preview) = &self.preview {
            let d = preview.design();
            if let Some(p) = d.scene.parts.get(self.selected) {
                if d.colors.contains_key(&p.id)
                    || v.design.colors.contains_key(&p.id)
                    || v.design.links.get(&p.id) != d.links.get(&p.id)
                    || v.design
                        .scene
                        .parts
                        .iter()
                        .any(|old| old.id == p.id && old.material != p.material)
                {
                    ui.separator();
                    ui.strong(format!("Proposed colors · {}", p.name));
                    display_colors(ui, d, p, &preview.objects[self.selected]);
                }
            }
            return;
        }
        let Some(part) = v.design.scene.parts.get(self.selected) else {
            return;
        };
        if v.readonly {
            return;
        }
        let mut palette = choices(v).peekable();
        if palette.peek().is_none() {
            return;
        }
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            ui.strong("One color");
            let single =
                !v.design.colors.contains_key(&part.id) && !v.design.links.contains_key(&part.id);
            for (f, spool) in palette.take(8) {
                let color = Color32::from_hex(&f.color).unwrap_or(Color32::GRAY);
                let selected = single && part.material == f.id;
                let response = ui
                    .add(
                        egui::Button::new("")
                            .min_size(egui::vec2(48., 48.))
                            .fill(color)
                            .stroke(egui::Stroke::new(1., Color32::from_black_alpha(60))),
                    )
                    .on_hover_text(format!("{}\nPreview on the whole part", details(f, spool)));
                response.widget_info(|| {
                    egui::WidgetInfo::selected(
                        egui::WidgetType::Button,
                        true,
                        selected,
                        details(f, spool),
                    )
                });
                if selected {
                    ui.painter().rect_stroke(
                        response.rect.expand(2.),
                        5.,
                        egui::Stroke::new(2., INK),
                        egui::StrokeKind::Outside,
                    );
                }
                if response.clicked() && !selected {
                    let id = part.id.clone();
                    let plan = ColorPlan {
                        axis: Axis::Z,
                        offsets_mm: vec![],
                        profiles: vec![f.id.clone()],
                    };
                    self.stage("Preview part color", move |b| b.color_preview(&id, &plan));
                }
            }
            if ui.button("Colors & trays").clicked() {
                self.open_inventory();
            }
        });
    }

    pub(super) fn color_summary(&mut self, ui: &mut egui::Ui, v: &View, part: &Part) {
        display_colors(ui, &v.design, part, &v.objects[self.selected]);
        if v.readonly {
            return;
        }
        let split = v.design.colors.contains_key(&part.id);
        ui.horizontal_wrapped(|ui| {
            if ui
                .button(if split {
                    "Edit color bands"
                } else {
                    "Split into colors"
                })
                .clicked()
            {
                self.color_edit = Some(Editor::new(v, part, &v.objects[self.selected]));
            }
            if choices(v).next().is_none() && ui.button("Colors & trays").clicked() {
                self.open_inventory();
            }
        });
    }

    pub(super) fn edit_colors(&mut self, ui: &mut egui::Ui, v: &View) -> bool {
        let Some(editor) = &mut self.color_edit else {
            return false;
        };
        let selected = v.design.scene.parts.get(self.selected);
        if v.readonly || editor.base != v.base || selected.is_none_or(|part| part.id != editor.id) {
            self.color_edit = None;
            return false;
        }
        let part = selected.unwrap();
        let palette = choices(v).collect::<Vec<_>>();
        let mut back = false;
        ui.horizontal_wrapped(|ui| {
            back = ui
                .add_sized([48., 48.], egui::Button::new("Back"))
                .clicked();
            ui.heading("Color bands");
        });
        if back {
            self.color_edit = None;
            return true;
        }
        ui.strong(&part.name);
        if palette.len() < 2 {
            ui.label("To split a part, add or restore two compatible spools in Filaments. Check the printer and wall speed.");
            if ui.button("Colors & trays").clicked() {
                self.open_inventory();
                return true;
            }
            if palette.is_empty() {
                return true;
            }
        }
        let plan = &mut editor.plan;
        let mut count = plan.profiles.len();
        let old = count;
        ui.horizontal_wrapped(|ui| {
            ui.label("Bands");
            for i in 1..=4 {
                if ui
                    .add_sized(
                        [48., 48.],
                        egui::Button::new(i.to_string()).selected(count == i),
                    )
                    .clicked()
                {
                    count = i;
                }
            }
        });
        let mut reset = old != count;
        if count > 1 {
            let axis = plan.axis;
            ui.horizontal_wrapped(|ui| {
                ui.label("Axis");
                for axis in [Axis::X, Axis::Y, Axis::Z] {
                    if ui
                        .add_sized(
                            [48., 48.],
                            egui::Button::new(format!("{axis:?}")).selected(plan.axis == axis),
                        )
                        .clicked()
                    {
                        plan.axis = axis;
                    }
                }
                reset |= ui
                    .button("Equal")
                    .on_hover_text("Space the bands evenly")
                    .clicked();
            });
            reset |= axis != plan.axis;
        }
        if reset {
            resize(plan, count, editor.size, &palette);
        }
        let length = editor.size[plan.axis.index()];
        if count > 1 {
            ui.label(match plan.axis {
                Axis::Z => "End height from the part’s base (mm)",
                Axis::X => "End distance from minimum X (mm)",
                Axis::Y => "End distance from minimum Y (mm)",
            });
        } else {
            ui.label("One spool replaces all color regions.");
        }
        if let Some(inlay) = v.design.links.get(&part.id) {
            ui.label(format!("This replaces the {}.", inlay.label()));
        }
        for (i, id) in plan.profiles.iter_mut().enumerate() {
            ui.push_id(("region", i), |ui| {
                let current = palette.iter().find(|(f, _)| f.id == *id);
                let label = match current {
                    Some((f, spool)) => choice_name(f, spool),
                    None => "Choose a spool".into(),
                };
                let compact = count > 1 && ui.available_width() >= 232.;
                ui.horizontal(|ui| {
                    ui.strong((i + 1).to_string());
                    if let Some(f) = current
                        .map(|(f, _)| *f)
                        .or_else(|| v.design.profiles.get(id))
                    {
                        filaments::swatch(ui, f);
                    }
                    let combo_width = if compact {
                        ui.available_width() - 82.
                    } else {
                        ui.available_width()
                    };
                    egui::ComboBox::from_id_salt("filament")
                        .width(combo_width.min(325.))
                        .truncate()
                        .selected_text(label)
                        .show_ui(ui, |ui| {
                            for (f, spool) in &palette {
                                ui.horizontal(|ui| {
                                    filaments::swatch(ui, f);
                                    ui.selectable_value(id, f.id.clone(), details(f, spool));
                                });
                            }
                        });
                    if compact {
                        if let Some(cut) = plan.offsets_mm.get_mut(i) {
                            ui.add_sized(
                                [72., 48.],
                                egui::DragValue::new(cut)
                                    .range(0.0..=length)
                                    .speed(0.05)
                                    .max_decimals(4),
                            )
                            .on_hover_text(format!("Cut {} (mm)", i + 1));
                        } else {
                            ui.label(format!("{length:.2}"));
                        }
                    }
                });
                if let Some(cut) = plan.offsets_mm.get_mut(i).filter(|_| !compact) {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(format!("Cut {}", i + 1));
                        ui.add(
                            egui::DragValue::new(cut)
                                .range(0.0..=length)
                                .speed(0.05)
                                .max_decimals(4)
                                .suffix(" mm"),
                        );
                    });
                }
            });
        }
        let can_preview = if plan
            .profiles
            .iter()
            .any(|id| !palette.iter().any(|(f, _)| f.id == *id))
        {
            ui.label("Choose an available filament for each band.");
            false
        } else if plan.profiles.windows(2).any(|pair| pair[0] == pair[1]) {
            ui.label("Choose different spools for neighboring bands.");
            false
        } else if plan.offsets_mm.iter().any(|x| *x <= 0. || *x >= length)
            || plan.offsets_mm.windows(2).any(|w| w[0] >= w[1])
        {
            ui.label("Place each cut inside the part, in increasing order.");
            false
        } else {
            v.design.colors.get(&part.id) != Some(plan)
                && (count > 1
                    || part.material != plan.profiles[0]
                    || v.design.links.contains_key(&part.id)
                    || v.design.colors.contains_key(&part.id))
        };
        let mut preview = false;
        let mut inventory = false;
        ui.horizontal_wrapped(|ui| {
            ui.add_enabled_ui(can_preview, |ui| preview = primary(ui, "Preview colors"));
            inventory = ui.button("Colors & trays").clicked();
        });
        if preview {
            let id = part.id.clone();
            let plan = plan.clone();
            self.stage("Preview color bands", move |b| b.color_preview(&id, &plan));
        }
        if inventory {
            self.open_inventory()
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn two_spools_can_alternate_across_four_bands_and_return_to_one() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let b = Bench::create(&directory.path().join("pin"), true, directory.path())?;
        for f in crate::materials::example_filaments() {
            b.save_profile(f)?;
        }
        let v = View::read(&b)?;
        let mut editor = Editor::new(&v, &v.design.scene.parts[0], &v.objects[0]);
        let palette = choices(&v).collect::<Vec<_>>();
        let plan = &mut editor.plan;
        assert_eq!(plan.offsets_mm, [8.]);
        resize(plan, 4, editor.size, &palette);
        assert_eq!(plan.offsets_mm, [4., 8., 12.]);
        assert_eq!(plan.profiles[0], plan.profiles[2]);
        assert_eq!(plan.profiles[1], plan.profiles[3]);
        let preview = b.color_preview(&editor.id, plan)?;
        assert_eq!(preview.next.used().len(), 2);
        plan.axis = Axis::X;
        resize(plan, 3, editor.size, &palette);
        assert_eq!(plan.offsets_mm, [6., 12.]);
        resize(plan, 1, editor.size, &palette);
        assert!(plan.offsets_mm.is_empty());
        assert_eq!(b.color_preview(&editor.id, plan)?.next.used().len(), 1);
        Ok(())
    }
}
