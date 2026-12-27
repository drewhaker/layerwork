use super::*;
use layerwork_domain::{Anchor, Axis, Edit, FitOptions, Part, Placement};
use preferences::Units;
use uuid::Uuid;

pub(super) struct Tools {
    new_shape: Shape,
    name: String,
    editing: Option<String>,
    dimensions: Option<Shape>,
    transform: Placement,
    offset: [f64; 3],
    reference: String,
    axis: Axis,
    angle: f64,
    split: f64,
    anchor: Anchor,
    spacing: f64,
    clearance: FitOptions,
}

pub(super) fn starting_position(
    design: &Design,
    right_edge: f64,
    bounds: layerwork_domain::Bounds,
) -> [f64; 3] {
    let scene = &design.scene;
    let brim = design.clearance.brim_mm;
    let mut x = right_edge + scene.spacing_mm.max(3.) + 2. * brim;
    let mut y = 5_f64.max(brim);
    if let Some([width, depth]) = scene.printer.excluded_corner_mm() {
        // Keep the first part on the current row when possible. A part
        // spanning the full plate width can start behind the exclusion.
        if x - brim < width && y - brim < depth {
            if width + bounds.size()[0] + 2. * brim <= scene.printer.bed_mm()[0] {
                x = width + brim;
            } else {
                x = brim;
                y = depth + brim;
            }
        }
    }
    [x - bounds.min[0], y - bounds.min[1], -bounds.min[2]]
}

impl Default for Tools {
    fn default() -> Self {
        Self {
            new_shape: Shape::Box {
                size: [24., 18., 10.],
            },
            name: String::new(),
            editing: None,
            dimensions: None,
            transform: Placement::default(),
            offset: [25., 0., 0.],
            reference: String::new(),
            axis: Axis::X,
            angle: 90.,
            split: 10.,
            anchor: Anchor::Center,
            spacing: 2.,
            clearance: FitOptions::default(),
        }
    }
}

fn distance(ui: &mut egui::Ui, units: Units, label: &str, value: &mut f64) {
    ui.horizontal(|ui| {
        ui.label(label);
        ui.add(units.input(value));
    });
}

fn xyz(ui: &mut egui::Ui, units: Units, values: &mut [f64; 3]) {
    for (label, v) in ["X", "Y", "Z"].into_iter().zip(values) {
        distance(ui, units, label, v);
    }
}

fn name(shape: &Shape) -> &'static str {
    match shape {
        Shape::Box { .. } => "Block",
        Shape::Cylinder { .. } => "Cylinder",
        Shape::Sphere { .. } => "Sphere",
        Shape::Extrude { .. } => "Sketch",
        Shape::Clip { .. } => "Clip",
        Shape::Pin(_) => "Pin",
        _ => "Mesh",
    }
}
fn dimensions(ui: &mut egui::Ui, units: Units, shape: &mut Shape) {
    match shape {
        Shape::Box { size } => xyz(ui, units, size),
        Shape::Cylinder {
            diameter_mm,
            height_mm,
        } => {
            distance(ui, units, "Diameter", diameter_mm);
            distance(ui, units, "Height", height_mm);
        }
        Shape::Sphere { diameter_mm } => distance(ui, units, "Diameter", diameter_mm),
        Shape::Pin(pin) => {
            distance(ui, units, "Shank Ø", &mut pin.shank_mm);
            distance(ui, units, "Head Ø", &mut pin.head_mm);
            distance(ui, units, "Lip", &mut pin.lip_mm);
            distance(ui, units, "Slot", &mut pin.slot_mm);
        }
        Shape::Clip { tongue_mm, peg_mm } => {
            distance(ui, units, "Tongue", tongue_mm);
            distance(ui, units, "Peg Ø", peg_mm);
        }
        Shape::Extrude { outline, height_mm } => {
            ui.label("Closed outline · X and Y");
            let mut remove = None;
            let can_remove = outline.len() > 3;
            for (i, point) in outline.iter_mut().enumerate() {
                ui.horizontal_wrapped(|ui| {
                    for value in point.iter_mut() {
                        ui.add(units.input(value));
                    }
                    if can_remove && ui.button("−").clicked() {
                        remove = Some(i);
                    }
                });
            }
            if let Some(i) = remove {
                outline.remove(i);
            }
            if outline.len() < 128 && ui.button("Add vertex").clicked() {
                let a = outline[0];
                let b = outline[outline.len() - 1];
                outline.push([(b[0] + a[0]) / 2., (b[1] + a[1]) / 2.]);
            }
            distance(ui, units, "Extrude", height_mm);
        }
        Shape::Oriented { source, .. } => dimensions(ui, units, source),
        Shape::Boolean {
            base,
            tool,
            tool_placement,
            ..
        } => {
            ui.collapsing("Base dimensions", |ui| dimensions(ui, units, base));
            ui.collapsing("Tool dimensions", |ui| {
                dimensions(ui, units, tool);
                ui.label("Tool position relative to base");
                xyz(ui, units, &mut tool_placement.xyz);
            });
        }
        Shape::Section {
            source, offset_mm, ..
        } => {
            distance(ui, units, "Section offset", offset_mm);
            ui.collapsing("Original dimensions", |ui| dimensions(ui, units, source));
        }
        Shape::Mesh(_) => {
            ui.label("Imported mesh · original dimensions retained");
        }
    }
}

fn axis_picker(ui: &mut egui::Ui, axis: &mut Axis) {
    ui.horizontal_wrapped(|ui| {
        for option in [Axis::X, Axis::Y, Axis::Z] {
            ui.selectable_value(axis, option, format!("{option:?}"));
        }
    });
}

impl Tools {
    pub(super) fn sync(&mut self, design: &Design) {
        self.editing = None;
        self.spacing = design.scene.spacing_mm;
        self.clearance = design.clearance.clone();
    }
    fn create(&mut self, units: Units, ui: &mut egui::Ui, view: &View) -> Option<Edit> {
        let mut edit = None;
        egui::CollapsingHeader::new("Create part")
            .default_open(view.objects.is_empty())
            .show(ui, |ui| {
                let choices = [
                    Shape::Box {
                        size: [24., 18., 10.],
                    },
                    Shape::Cylinder {
                        diameter_mm: 18.,
                        height_mm: 12.,
                    },
                    Shape::Sphere { diameter_mm: 18. },
                    Shape::Extrude {
                        outline: vec![[0., 0.], [30., 0.], [20., 20.], [0., 20.]],
                        height_mm: 6.,
                    },
                    Shape::Pin(Default::default()),
                    Shape::Clip {
                        tongue_mm: 4.,
                        peg_mm: 2.,
                    },
                ];
                egui::ComboBox::from_id_salt("primitive")
                    .selected_text(name(&self.new_shape))
                    .show_ui(ui, |ui| {
                        for shape in choices {
                            let text = name(&shape);
                            if ui
                                .selectable_label(text == name(&self.new_shape), text)
                                .clicked()
                            {
                                self.new_shape = shape;
                            }
                        }
                    });
                field(ui, "Part name (optional)", &mut self.name);
                dimensions(ui, units, &mut self.new_shape);
                if primary(ui, "Preview new part") {
                    let part_name = if self.name.trim().is_empty() {
                        format!("{} {}", name(&self.new_shape), view.objects.len() + 1)
                    } else {
                        self.name.trim().into()
                    };
                    let x = view
                        .objects
                        .iter()
                        .map(|o| o.bounds[1][0])
                        .fold(0., f64::max);
                    let mut part = Part {
                        id: Uuid::new_v4().to_string(),
                        name: part_name,
                        shape: self.new_shape.clone(),
                        placement: Placement::default(),
                        material: view.design.starter_material(),
                    };
                    if let Ok(bounds) = part.bounds() {
                        part.placement.xyz = starting_position(&view.design, x, bounds);
                    }
                    edit = Some(Edit::Add(part));
                }
            });
        edit
    }

    fn selected(
        &mut self,
        units: Units,
        ui: &mut egui::Ui,
        view: &View,
        index: usize,
    ) -> Option<Edit> {
        let part = view.design.scene.parts.get(index)?;
        let id = &part.id;
        if self.editing.as_ref() != Some(id) {
            self.editing = Some(id.clone());
            self.dimensions = match &part.shape {
                Shape::Mesh(_) | Shape::Pin(_) => None,
                _ => Some(part.shape.clone()),
            };
            self.transform = part.placement;
            self.split = (view.objects[index].bounds[1][0] - view.objects[index].bounds[0][0]) / 2.;
            self.offset = [
                view.objects[index].bounds[1][0] - view.objects[index].bounds[0][0] + 3.,
                0.,
                0.,
            ];
            self.reference = view
                .objects
                .iter()
                .find(|p| p.id != *id)
                .map(|p| p.id.clone())
                .unwrap_or_default();
        }
        let mut edit = None;
        if let Some(shape) = &mut self.dimensions {
            ui.collapsing("Edit dimensions", |ui| {
                if part.placement.scale != 1. {
                    ui.weak(format!(
                        "Source dimensions before {:.2}% scale. Use the Part panel to edit final dimensions.",
                        part.placement.scale * 100.
                    ));
                }
                dimensions(ui, units, shape);
                if ui.button("Preview dimensions").clicked() {
                    edit = Some(Edit::Reshape {
                        id: id.clone(),
                        shape: shape.clone(),
                    });
                }
            });
        }
        ui.collapsing("Position and copies", |ui| {
            ui.label("Position in plate coordinates");
            xyz(ui, units, &mut self.transform.xyz);
            ui.add(
                egui::DragValue::new(&mut self.transform.rotation_deg)
                    .speed(1.)
                    .prefix("Z rotation ")
                    .suffix("°"),
            );
            if ui.button("Preview transform").clicked() {
                edit = Some(Edit::Transform {
                    id: id.clone(),
                    placement: self.transform,
                });
            }
            if ui.button("Place on bed").clicked() {
                let mut placement = part.placement;
                placement.xyz[2] -= view.objects[index].bounds[0][2];
                edit = Some(Edit::Transform {
                    id: id.clone(),
                    placement,
                });
            }
            ui.separator();
            ui.label("Offset for copy");
            xyz(ui, units, &mut self.offset);
            if ui.button("Preview duplicate").clicked() {
                edit = Some(Edit::Duplicate {
                    id: id.clone(),
                    new_id: Uuid::new_v4().to_string(),
                    offset_mm: self.offset,
                });
            }
            if ui.button("Preview removal").clicked() {
                edit = Some(Edit::Remove { id: id.clone() });
            }
        });
        ui.collapsing("Rotate or split", |ui| {
            axis_picker(ui, &mut self.axis);
            ui.add(egui::DragValue::new(&mut self.angle).speed(1.).suffix("°"));
            if ui.button("Rotate and seat").clicked() {
                edit = Some(Edit::Rotate {
                    id: id.clone(),
                    axis: self.axis,
                    degrees: self.angle,
                });
            }
            ui.label("Cut from the low end of the selected axis");
            distance(ui, units, "Offset", &mut self.split);
            if ui.button("Preview split").clicked() {
                edit = Some(Edit::Split {
                    id: id.clone(),
                    new_id: Uuid::new_v4().to_string(),
                    axis: self.axis,
                    offset_mm: self.split,
                });
            }
        });
        if view.objects.len() > 1 {
            ui.collapsing("Measure, align or combine", |ui| {
                let label = view
                    .objects
                    .iter()
                    .find(|o| o.id == self.reference)
                    .map(|o| o.name.as_str())
                    .unwrap_or("Choose reference");
                egui::ComboBox::from_id_salt("reference")
                    .selected_text(label)
                    .show_ui(ui, |ui| {
                        for other in view.objects.iter().filter(|o| o.id != *id) {
                            ui.selectable_value(&mut self.reference, other.id.clone(), &other.name);
                        }
                    });
                if let Some(reference) = view.objects.iter().find(|o| o.id == self.reference) {
                    let target = &view.objects[index];
                    let delta: [f64; 3] = std::array::from_fn(|i| {
                        (target.bounds[0][i] + target.bounds[1][i]
                            - reference.bounds[0][i]
                            - reference.bounds[1][i])
                            * 0.5
                    });
                    let [x, y, z] = delta.map(|d| d / units.scale());
                    let unit = units.symbol();
                    ui.label(format!("Center distance {:.3} {unit}", x.hypot(y).hypot(z)));
                    ui.label(format!("ΔXYZ · {x:.3}, {y:.3}, {z:.3} {unit}"));
                }
                ui.horizontal_wrapped(|ui| {
                    for (op, label) in [
                        (layerwork_domain::BooleanOp::Cut, "Cut out reference"),
                        (layerwork_domain::BooleanOp::Union, "Join solids"),
                    ] {
                        if ui.button(label).clicked() {
                            edit = Some(Edit::Boolean {
                                target: id.clone(),
                                tool: self.reference.clone(),
                                op,
                            });
                        }
                    }
                });
                axis_picker(ui, &mut self.axis);
                ui.horizontal_wrapped(|ui| {
                    for edge in [Anchor::Min, Anchor::Center, Anchor::Max] {
                        ui.selectable_value(&mut self.anchor, edge, format!("{edge:?}"));
                    }
                });
                if ui.button("Preview alignment").clicked() {
                    edit = Some(Edit::Align {
                        id: id.clone(),
                        reference: self.reference.clone(),
                        axis: self.axis,
                        anchor: self.anchor,
                    });
                }
            });
        }
        edit
    }
}

impl App {
    pub(super) fn operations(&mut self, ui: &mut egui::Ui, view: &View) {
        let units = self.defaults.units;
        let add = self.tools.create(units, ui, view);
        let selected = self.tools.selected(units, ui, view, self.selected);
        if let Some(edit) = add.or(selected) {
            let action = match &edit {
                Edit::Add(_) => "Preview new part",
                Edit::Reshape { .. } => "Preview shape change",
                Edit::Transform { .. } => "Preview part placement",
                Edit::Rotate { .. } => "Preview part rotation",
                Edit::Duplicate { .. } => "Preview duplicate part",
                Edit::Remove { .. } => "Preview part removal",
                Edit::Align { .. } => "Preview alignment",
                Edit::Arrange { .. } => "Preview plate arrangement",
                Edit::Assign { .. } => "Preview filament assignment",
                Edit::Boolean { .. } => "Preview boolean operation",
                Edit::Split { .. } => "Preview part split",
            };
            self.stage(action, move |b| b.edit_preview(edit));
        }
        ui.collapsing("Arrange and clearances", |ui| {
            distance(ui, units, "Spacing", &mut self.tools.spacing);
            distance(ui, units, "Brim", &mut self.tools.clearance.brim_mm);
            let mut remove = None;
            for (idx, (low, high)) in self.tools.clearance.reserved.iter_mut().enumerate() {
                ui.label(format!("Reserved area {} · min/max XY", idx + 1));
                for point in [low, high] {
                    ui.horizontal_wrapped(|ui| {
                        for coord in point {
                            ui.add(units.input(coord));
                        }
                    });
                }
                if ui.button("Remove reservation").clicked() {
                    remove = Some(idx);
                }
            }
            if let Some(idx) = remove {
                self.tools.clearance.reserved.remove(idx);
            }
            if ui.button("Reserve purge or support area").clicked() {
                self.tools.clearance.reserved.push(([0., 0.], [30., 30.]));
            }
            let spacing = self.tools.spacing;
            let clearance = self.tools.clearance.clone();
            if ui.button("Check these clearances").clicked() {
                self.stage("Preview clearance settings", move |b| {
                    let mut next = b.design.clone();
                    next.clearance = clearance;
                    next.scene.spacing_mm = spacing;
                    Review::new(b, "Update process clearances", next)
                });
            } else if ui.button("Preview auto-arrange").clicked() {
                self.stage("Preview plate arrangement", move |b| {
                    b.arrange_preview(spacing, clearance)
                });
            }
        });
    }
}

#[cfg(test)]
mod starting_positions {
    use super::*;
    use layerwork_domain::Scene;

    #[test]
    fn a_generated_part_starts_beside_or_behind_the_excluded_corner() {
        for width in [24., 252.] {
            let mut design = Design::new(Scene::rack());
            design.scene.printer = Printer::P1S;
            design.clearance.brim_mm = 2.;
            design.scene.parts.truncate(1);
            let part = &mut design.scene.parts[0];
            part.shape = Shape::Box {
                size: [width, 18., 10.],
            };
            part.placement = Placement::default();
            let bounds = part.bounds().unwrap();
            design.scene.parts[0].placement.xyz = starting_position(&design, 0., bounds);
            let fit = design.fit();
            assert!(fit.errors.is_empty(), "{:?}", fit.errors);
            if width == 24. {
                assert_eq!(fit.min[0], 20.);
            } else {
                assert_eq!(fit.min[1], 30.);
            }
        }
    }
}
