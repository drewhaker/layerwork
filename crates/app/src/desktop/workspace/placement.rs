//! Direct XY placement lives entirely in a preview until Apply. Keep the
//! original transform, other plates, materials, and source files untouched.
use super::*;
use crate::{
    review::Base,
    viewport::{PlacementMap, Plate},
};
use layerwork_domain::Edit;

pub(super) struct Placement {
    base: Base,
    id: String,
    copy: bool,
    offset: [f64; 2],
    map: PlacementMap,
}

fn center_offset(bounds: [[f64; 3]; 2], bed: f64) -> [f64; 2] {
    std::array::from_fn(|i| (bed - bounds[0][i] - bounds[1][i]) * 0.5)
}

// Try adjacent spots before falling back to an edge. Bounding rectangles
// give a cheap conservative starting point. The worker performs the actual
// footprint and fit checks when the user places the copy.
fn nearby(bounds: [[f64; 3]; 2], objects: &[Object], plate: &Plate, spacing: f64) -> [f64; 2] {
    let [lo, hi] = bounds;
    let brim = plate.clearance.brim_mm;
    let gap = spacing.max(3.) + 2. * brim;
    let obstacles = objects
        .iter()
        .map(|o| {
            let [a, b] = o.bounds;
            ([a[0], a[1]], [b[0], b[1]], gap)
        })
        .chain(plate.clearance.reserved.iter().map(|&(a, b)| (a, b, brim)))
        .collect::<Vec<_>>();
    let mut offsets = vec![];
    for axis in 0..2 {
        for &(a, b, gap) in &obstacles {
            for d in [b[axis] + gap - lo[axis], a[axis] - gap - hi[axis]] {
                let mut delta = [0., 0.];
                delta[axis] = d;
                offsets.push(delta);
            }
        }
    }
    offsets.sort_by(|a, b| a[0].hypot(a[1]).total_cmp(&b[0].hypot(b[1])));
    for x in [brim - lo[0], plate.size_mm - brim - hi[0]] {
        for y in [brim - lo[1], plate.size_mm - brim - hi[1]] {
            offsets.push([x, y]);
        }
    }
    offsets
        .into_iter()
        .find(|d| {
            (0..2)
                .all(|i| lo[i] + d[i] >= brim - 1e-6 && hi[i] + d[i] <= plate.size_mm - brim + 1e-6)
                && obstacles.iter().all(|(a, b, gap)| {
                    (0..2).any(|i| {
                        lo[i] + d[i] >= b[i] + gap - 1e-6 || hi[i] + d[i] <= a[i] - gap + 1e-6
                    })
                })
        })
        .unwrap_or([5., 5.])
}

fn plate(v: &View) -> Plate {
    Plate {
        size_mm: v.design.scene.printer.limit_mm(),
        clearance: v.design.effective_clearance(&v.design.clearance),
    }
}

impl Placement {
    fn controls(&mut self, ui: &mut Ui, v: &View, selected: usize) {
        let object = &v.objects[selected];
        let plate = plate(v);
        let centered = center_offset(object.bounds, plate.size_mm);
        let screen = ui.ctx().screen_rect().size();
        let width = (screen.x - 64.).clamp(260., 760.);
        ui.set_width(width);
        ui.horizontal(|ui| {
            ui.label(strong(if self.copy { "Duplicate" } else { "Move" }, 25.));
            ui.add(
                egui::Label::new(format!("Plate {}  ·  {}", v.design.plate(), object.name))
                    .truncate(),
            );
        });
        ui.label("Drag to position the part. Scroll or pinch to zoom. Pan with two fingers or the middle button.");
        let height = (screen.y - if width < 570. { 380. } else { 292. }).clamp(160., 570.);
        ui.allocate_ui(vec2(width, height), |ui| {
            self.map.draw(
                ui,
                &plate,
                &v.objects,
                selected,
                self.copy,
                &mut self.offset,
            );
        });
        ui.horizontal_wrapped(|ui| {
            ui.label("Offset");
            for (i, axis) in ["X", "Y"].iter().enumerate() {
                ui.add(
                    egui::DragValue::new(&mut self.offset[i])
                        .prefix(format!("{axis}  "))
                        .speed(0.1)
                        .max_decimals(3)
                        .range(-100_000.0..=100_000.0)
                        .suffix(" mm"),
                );
            }
            if ui.button("Center on plate").clicked() {
                self.offset = centered;
            }
            if ui.button("Reset view").clicked() {
                self.map = PlacementMap::default();
            }
        });
        let [x, y] = std::array::from_fn(|i| plate.size_mm / 2. - centered[i] + self.offset[i]);
        let outside = (0..2).any(|i| {
            object.bounds[0][i] + self.offset[i] < plate.clearance.brim_mm - 1e-6
                || object.bounds[1][i] + self.offset[i]
                    > plate.size_mm - plate.clearance.brim_mm + 1e-6
        });
        if outside {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                "Outside the printable area. Center the part or adjust its position.",
            );
        } else {
            ui.weak(format!(
                "Part center   X {x:.2} mm    Y {y:.2} mm      ·      {} mm plate",
                plate.size_mm
            ));
        }
    }
}

impl App {
    pub(super) fn start_placement(&mut self, v: &View, copy: bool) {
        let object = &v.objects[self.selected];
        self.model_state.placement = Some(Placement {
            base: v.base.clone(),
            id: object.id.clone(),
            copy,
            offset: if copy {
                nearby(
                    object.bounds,
                    &v.objects,
                    &plate(v),
                    v.design.scene.spacing_mm,
                )
            } else {
                [0.; 2]
            },
            map: PlacementMap::default(),
        });
    }

    pub(super) fn placement_dialog(&mut self, ctx: &egui::Context, v: &View) {
        let Some(mut draft) = self.model_state.placement.take() else {
            return;
        };
        if v.base != draft.base
            || v.objects
                .get(self.selected)
                .is_none_or(|o| o.id != draft.id)
            || self.preview.is_some()
            || self.model_state.past.is_some()
        {
            return;
        }
        let label = if draft.copy {
            "Place copy"
        } else {
            "Apply move"
        };
        let mut apply = false;
        let mut cancel = false;
        let modal = egui::Modal::new(egui::Id::new("place part"))
            .frame(egui::Frame::window(&ctx.style()).inner_margin(20))
            .show(ctx, |ui| {
                if self.busy {
                    ui.disable();
                }
                draft.controls(ui, v, self.selected);
                ui.separator();
                ui.horizontal(|ui| {
                    cancel = action(ui, "Cancel", "", 100., 44., false).clicked();
                    apply = ui
                        .add_enabled_ui(draft.copy || draft.offset != [0.; 2], |ui| {
                            action(ui, label, "", ui.available_width(), 44., true)
                        })
                        .inner
                        .clicked();
                });
            });
        if apply {
            let id = draft.id;
            let [x, y] = draft.offset;
            let (edit, selection) = if draft.copy {
                let new_id = uuid::Uuid::new_v4().to_string();
                (
                    Edit::Duplicate {
                        id,
                        new_id: new_id.clone(),
                        offset_mm: [x, y, 0.],
                    },
                    new_id,
                )
            } else {
                let mut placement = v.design.scene.parts[self.selected].placement;
                placement.xyz[0] += x;
                placement.xyz[1] += y;
                (
                    Edit::Transform {
                        id: id.clone(),
                        placement,
                    },
                    id,
                )
            };
            self.act(label, move |b| {
                anyhow::ensure!(
                    b.base()? == draft.base,
                    "The project changed. Place the part again."
                );
                let review = b.edit_preview(edit)?;
                if !review.next.fit().errors.is_empty() {
                    return Ok(Notice {
                        preview: Some(Preview::from_review(b, review, false)?),
                        ..note("Review plate clearance before applying")
                    });
                }
                b.accept(review)?;
                Ok(Notice {
                    selection: Some(selection),
                    ..note(if draft.copy {
                        "Copy added"
                    } else {
                        "Part moved"
                    })
                })
            });
            self.camera.fit(None);
        } else if !cancel && !modal.should_close() {
            self.model_state.placement = Some(draft);
        }
    }
}
