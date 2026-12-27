//! A finite CadQuery subset. Parse a parameter header and compare the body
//! exactly to a known template. No Python interpreter or shell is launched.
use super::*;
use anyhow::ensure;
use layerwork_domain::{BooleanOp, Edit, Part, Placement};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Block,
    Cylinder,
    Knob,
    Slotted,
}
const TYPES: [(Kind, &str); 4] = [
    (Kind::Block, "Block"),
    (Kind::Cylinder, "Cylinder"),
    (Kind::Knob, "Knob"),
    (Kind::Slotted, "Slotted pin"),
];

#[derive(Clone)]
pub(super) struct Editor {
    kind: Kind,
    values: [f64; 3],
    source: String,
    target: Option<String>,
    description: String,
    error: String,
}
impl Default for Editor {
    fn default() -> Self {
        Self::new(Kind::Block, [30., 20., 10.])
    }
}

impl Editor {
    fn new(kind: Kind, values: [f64; 3]) -> Self {
        let mut editor = Self {
            kind,
            values,
            source: String::new(),
            target: None,
            description: String::new(),
            error: String::new(),
        };
        editor.source = editor.render();
        editor
    }
    pub(super) fn block(values: [f64; 3]) -> Self {
        Self::new(Kind::Block, values)
    }
    pub(super) fn knob(values: [f64; 3]) -> Self {
        Self::new(Kind::Knob, values)
    }
    fn from_part(p: &Part) -> Option<Self> {
        let mut editor = match &p.shape {
            Shape::Box { size } => Self::new(Kind::Block, *size),
            Shape::Cylinder {
                diameter_mm,
                height_mm,
            } => Self::new(Kind::Cylinder, [*diameter_mm, *height_mm, 0.]),
            Shape::Boolean {
                base,
                tool,
                op: BooleanOp::Cut,
                ..
            } => {
                let Shape::Cylinder {
                    diameter_mm,
                    height_mm,
                } = **base
                else {
                    return None;
                };
                match **tool {
                    Shape::Cylinder {
                        diameter_mm: bore, ..
                    } => Self::knob([diameter_mm, height_mm, bore]),
                    Shape::Box { size } => {
                        Self::new(Kind::Slotted, [diameter_mm, height_mm, size[0]])
                    }
                    _ => return None,
                }
            }
            _ => return None,
        };
        if editor.shape().ok().as_ref() != Some(&p.shape) {
            return None;
        }
        editor.target = Some(p.id.clone());
        Some(editor)
    }
    fn parameters(&self) -> &'static [&'static str] {
        match self.kind {
            Kind::Block => &["width", "depth", "height"],
            Kind::Cylinder => &["diameter", "height"],
            Kind::Knob => &["diameter", "height", "bore"],
            Kind::Slotted => &["diameter", "height", "slot"],
        }
    }
    fn render(&self) -> String {
        let mut s = String::from("# Layerwork CadQuery v1 (mm)\nimport cadquery as cq\n");
        for (name, value) in self.parameters().iter().zip(self.values) {
            s.push_str(&format!("{name} = {value}\n"));
        }
        s.push_str(match self.kind{
          Kind::Block=>"result = cq.Workplane('XY').box(width, depth, height, centered=(False, False, False))",
          Kind::Cylinder=>"result = cq.Workplane('XY').circle(diameter/2).extrude(height)",
          Kind::Knob=>"result = cq.Workplane('XY').circle(diameter/2).circle(bore/2).extrude(height)",
          Kind::Slotted=>"pin = cq.Workplane('XY').circle(diameter/2).extrude(height)\ncut = cq.Workplane('XY').box(slot, diameter+2, height/2+1, centered=(True, True, False)).translate((0,0,height/2))\nresult = pin.cut(cut)"
        });
        s
    }
    fn parse(&mut self) -> Result<()> {
        ensure!(
            self.source.len() <= 2048,
            "Source exceeds the template limit"
        );
        let mut next = self.clone();
        let mut lines = self.source.lines().skip(2);
        for (i, name) in self.parameters().iter().enumerate() {
            next.values[i] = lines
                .next()
                .and_then(|l| l.strip_prefix(&format!("{name} = ")))
                .context("Keep the named parameter lines")?
                .parse()
                .context("Enter a numeric millimeter value")?;
        }
        // Allow numeric formatting variations only in the declared parameters.
        let render = next.render();
        let mut canonical: Vec<_> = self.source.lines().collect();
        let count = self.parameters().len();
        let lines: Vec<_> = render.lines().collect();
        canonical[2..2 + count].copy_from_slice(&lines[2..2 + count]);
        ensure!(
            canonical == lines,
            "Only the supported CadQuery template and its dimensions can be edited"
        );
        next.shape()?;
        self.values = next.values;
        self.source = render;
        Ok(())
    }
    fn shape(&self) -> Result<Shape> {
        let [x, y, z] = self.values;
        ensure!(
            self.values
                .iter()
                .take(self.parameters().len())
                .all(|n| (0.1..=1500.).contains(n)),
            "Use dimensions between 0.1 and 1500 mm"
        );
        if self.kind == Kind::Block {
            return Ok(Shape::Box { size: self.values });
        }
        let base = Shape::Cylinder {
            diameter_mm: x,
            height_mm: y,
        };
        if self.kind == Kind::Cylinder {
            return Ok(base);
        }
        ensure!(z < x - 0.1, "The opening must leave material around it");
        let (tool, xyz) = if self.kind == Kind::Knob {
            (
                Shape::Cylinder {
                    diameter_mm: z,
                    height_mm: y + 2.,
                },
                [0., 0., -1.],
            )
        } else {
            (
                Shape::Box {
                    size: [z, x + 2., y / 2. + 1.],
                },
                [-z / 2., -x / 2. - 1., y / 2.],
            )
        };
        Ok(Shape::Boolean {
            base: Box::new(base),
            tool: Box::new(tool),
            op: BooleanOp::Cut,
            tool_placement: Placement {
                xyz,
                ..Default::default()
            },
        })
    }
    fn review(&self, b: &Bench) -> Result<Review> {
        ensure!(
            self.source == self.render(),
            "Validate source changes before previewing"
        );
        let shape = self.shape()?;
        let edit = if let Some(id) = &self.target {
            ensure!(
                b.design
                    .scene
                    .parts
                    .iter()
                    .any(|p| p.id == *id && Self::from_part(p).is_some()),
                "Reopen the part parameters"
            );
            Edit::Reshape {
                id: id.clone(),
                shape,
            }
        } else {
            let mut part = Part {
                id: uuid::Uuid::new_v4().to_string(),
                name: format!(
                    "CadQuery · {}",
                    TYPES.iter().find(|v| v.0 == self.kind).unwrap().1
                ),
                shape,
                placement: Default::default(),
                material: b.design.starter_material(),
            };
            let right = b
                .design
                .scene
                .parts
                .iter()
                .filter_map(|p| p.bounds().ok())
                .map(|b| b.max[0])
                .fold(0., f64::max);
            let bounds = part.bounds().map_err(anyhow::Error::msg)?;
            part.placement.xyz = super::modeling::starting_position(&b.design, right, bounds);
            Edit::Add(part)
        };
        let part_id = match &edit {
            Edit::Add(part) => part.id.clone(),
            Edit::Reshape { id, .. } => id.clone(),
            _ => unreachable!(),
        };
        let mut review = b.edit_preview(edit)?;
        review.next.cad_sources.insert(part_id, self.source.clone());
        review.title = "Preview CadQuery parameters".into();
        Ok(review)
    }
}
impl App {
    pub(super) fn cad_ui(&mut self, ui: &mut egui::Ui, v: &View) {
        if v.readonly || self.preview.is_some() || self.model_state.past.is_some() {
            return;
        }
        ui.horizontal_wrapped(|ui| {
            if ui.button("New CadQuery part").clicked() {
                self.cad = Some(Editor::default());
            }
            if let Some(part) = v.design.scene.parts.get(self.selected) {
                if Editor::from_part(part).is_some() && ui.button("Parameters").clicked() {
                    self.cad = Editor::from_part(part);
                }
            }
        });
    }

    pub(super) fn cad_window(&mut self, ctx: &egui::Context) {
        let Some(editor) = &mut self.cad else {
            return;
        };
        let mut open = true;
        let mut preview = false;
        egui::Window::new("CadQuery parameters")
            .open(&mut open)
            .default_width(435.)
            .vscroll(true)
            .show(ctx, |ui| {
                ui.label("Use a supported template. All source dimensions are in millimeters.");
                if editor.target.is_none() {
                    ui.text_edit_singleline(&mut editor.description);
                    if ui.button("Choose from description").clicked() {
                        let input = editor.description.to_lowercase();
                        let kind = if input.contains("slot") {
                            Kind::Slotted
                        } else if input.contains("knob") {
                            Kind::Knob
                        } else if input.contains("cylinder") {
                            Kind::Cylinder
                        } else {
                            Kind::Block
                        };
                        let mut raw = if kind == Kind::Block {
                            [30., 20., 10.]
                        } else {
                            [18., 24., 3.]
                        };
                        for (i, n) in input
                            .split(|c: char| !c.is_ascii_digit() && c != '.')
                            .filter_map(|n| n.parse().ok())
                            .take(3)
                            .enumerate()
                        {
                            raw[i] = n;
                        }
                        *editor = Editor::new(kind, raw);
                    }
                }
                let previous = editor.kind;
                ui.horizontal_wrapped(|ui| {
                    for (kind, label) in TYPES {
                        ui.selectable_value(&mut editor.kind, kind, label);
                    }
                });
                let mut changed = previous != editor.kind;
                for (i, name) in editor.parameters().iter().enumerate() {
                    ui.horizontal(|ui| {
                        ui.label(*name);
                        changed |= ui
                            .add(
                                egui::DragValue::new(&mut editor.values[i])
                                    .speed(0.1)
                                    .suffix(" mm"),
                            )
                            .changed();
                    });
                }
                if ui.button("Reset dimensions").clicked() {
                    editor.values = [18., 24., 3.];
                    changed = true;
                }
                if changed {
                    editor.source = editor.render();
                    editor.error.clear();
                }
                ui.collapsing("Advanced · CadQuery source", |ui| {
                    ui.add(
                        egui::TextEdit::multiline(&mut editor.source)
                            .code_editor()
                            .desired_rows(8),
                    );
                    if ui.button("Validate source").clicked() {
                        editor.error = editor
                            .parse()
                            .err()
                            .map(|e| e.to_string())
                            .unwrap_or_default();
                    }
                });
                if !editor.error.is_empty() {
                    ui.colored_label(ui.visuals().error_fg_color, &editor.error);
                }
                preview = ui
                    .add_enabled(
                        !self.busy && self.preview.is_none(),
                        egui::Button::new("Preview part"),
                    )
                    .clicked();
            });
        if preview {
            if let Err(e) = editor.parse() {
                editor.error = e.to_string();
                return;
            }
            let next = editor.clone();
            let base = self.view.as_ref().map(|v| v.base.clone());
            self.act("Preview CadQuery parameters", move |b| {
                ensure!(
                    Some(b.base()?) == base,
                    "Project changed. Review parameters again."
                );
                Ok(Notice {
                    preview: Some(Preview::from_review(b, next.review(b)?, false)?),
                    ..Default::default()
                })
            });
            open = false;
        }
        if !open {
            self.cad = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn source_parameters_stay_synchronized_and_cannot_run_code() -> Result<()> {
        let mut editor = Editor::new(Kind::Slotted, [18., 20., 2.]);
        editor.source = editor.source.replace("diameter = 18", "diameter = 19.5");
        editor.parse()?;
        assert_eq!(editor.values[0], 19.5);
        editor.source.push_str("\nwhile True: pass");
        assert!(editor.parse().is_err());
        let tmp = tempfile::tempdir()?;
        let mut bench = Bench::create(&tmp.path().join("parts"), false, tmp.path())?;
        assert!(editor.review(&bench).is_err());
        editor.source = editor.render();
        let review = editor.review(&bench)?;
        bench.accept(review)?;
        bench.commit("Parametric slot")?;
        bench.reload()?;
        let part = &bench.design.scene.parts[0];
        let id = part.id.clone();
        assert_eq!(bench.design.cad_sources[&id], editor.source);
        let mut again = Editor::from_part(part).unwrap();
        assert_eq!(again.source, editor.source);
        again.values[0] = 21.;
        again.source = again.render();
        let review = again.review(&bench)?;
        bench.accept(review)?;
        assert_eq!(bench.design.scene.parts[0].id, id);
        assert_eq!(bench.design.cad_sources[&id], again.source);
        bench.design.duplicate_plate()?;
        assert_eq!(bench.design.cad_sources.len(), 2);
        bench.design.remove_plate()?;
        assert_eq!(bench.design.cad_sources.len(), 1);
        assert_eq!(bench.design.cad_sources[&id], again.source);
        Ok(())
    }
}
