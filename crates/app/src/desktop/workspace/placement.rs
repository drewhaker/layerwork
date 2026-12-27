//! Direct XY placement lives entirely in a preview until Apply. Keep the
//! original transform, other plates, materials, and source files untouched.
use super::*;
use crate::{
    review::Base,
    viewport::{PlacementMap, Plate},
};
use layerwork_domain::{Edit, FIT_EPSILON};

pub(super) struct Placement {
    base: Base,
    id: String,
    copy: bool,
    offset: [f64; 2],
    map: PlacementMap,
}

fn center_offset(bounds: [[f64; 3]; 2], bed: [f64; 2]) -> [f64; 2] {
    std::array::from_fn(|i| (bed[i] - bounds[0][i] - bounds[1][i]) * 0.5)
}

fn within_edges([lo, hi]: [[f64; 3]; 2], delta: [f64; 2], plate: &Plate) -> bool {
    let bed = plate.printer.bed_mm();
    let brim = plate.clearance.brim_mm;
    (0..2).all(|i| {
        lo[i] + delta[i] >= brim - FIT_EPSILON && hi[i] + delta[i] <= bed[i] - brim + FIT_EPSILON
    })
}

fn clears([lo, hi]: [[f64; 3]; 2], delta: [f64; 2], a: [f64; 2], b: [f64; 2], gap: f64) -> bool {
    (0..2).any(|i| {
        lo[i] + delta[i] >= b[i] + gap - FIT_EPSILON || hi[i] + delta[i] <= a[i] - gap + FIT_EPSILON
    })
}

// Try adjacent spots before falling back to an edge. Bounding rectangles
// give a cheap conservative starting point. The worker performs the actual
// footprint and fit checks when the user places the copy.
fn nearby(bounds: [[f64; 3]; 2], objects: &[Object], plate: &Plate, spacing: f64) -> [f64; 2] {
    let [lo, hi] = bounds;
    let [width, depth] = plate.printer.bed_mm();
    let brim = plate.clearance.brim_mm;
    let gap = spacing.max(3.) + 2. * brim;
    let obstacles = objects
        .iter()
        .map(|o| {
            let [a, b] = o.bounds;
            ([a[0], a[1]], [b[0], b[1]], gap)
        })
        .chain(plate.reserved_areas().map(|(a, b)| (a, b, brim)))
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
    for x in [brim - lo[0], width - brim - hi[0]] {
        for y in [brim - lo[1], depth - brim - hi[1]] {
            offsets.push([x, y]);
        }
    }
    offsets
        .into_iter()
        .find(|d| {
            within_edges(bounds, *d, plate)
                && obstacles
                    .iter()
                    .all(|&(a, b, gap)| clears(bounds, *d, a, b, gap))
        })
        .unwrap_or([5., 5.])
}

fn plate(v: &View) -> Plate {
    Plate {
        printer: v.design.scene.printer,
        clearance: v.design.effective_clearance(&v.design.clearance),
    }
}

impl Placement {
    fn controls(&mut self, ui: &mut Ui, v: &View, selected: usize, units: preferences::Units) {
        let object = &v.objects[selected];
        let plate = plate(v);
        let bed = plate.printer.bed_mm();
        let centered = center_offset(object.bounds, bed);
        let screen = ui.ctx().screen_rect().size();
        let width = ui.available_width();
        let compact = width < 570. || screen.y < 640.;
        ui.horizontal(|ui| {
            ui.label(strong(if self.copy { "Duplicate" } else { "Move" }, 25.));
            ui.add(
                egui::Label::new(format!("Plate {}  ·  {}", v.design.plate(), object.name))
                    .truncate(),
            );
        });
        if compact {
            ui.label("Click or drag to place. Scroll to zoom.");
        } else {
            ui.label("Click to place the part or drag to move it. Scroll or pinch to zoom. Pan with two fingers or the middle button.");
        }
        let height = (screen.y - if width < 570. { 380. } else { 316. }).clamp(136., 570.);
        ui.allocate_ui(vec2(width, height), |ui| {
            ui.set_height(height);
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
            if !compact {
                ui.label("Offset");
            }
            for (i, axis) in ["X", "Y"].iter().enumerate() {
                ui.add(
                    units
                        .input(&mut self.offset[i])
                        .prefix(if compact {
                            format!("Δ{axis} ")
                        } else {
                            format!("{axis}  ")
                        })
                        .max_decimals(3)
                        .range(-100_000.0 / units.scale()..=100_000.0 / units.scale()),
                );
            }
            if ui.button("Center on plate").clicked() {
                self.offset = centered;
            }
            if ui.button("Reset view").clicked() {
                self.map = PlacementMap::default();
            }
        });
        let [x, y] = std::array::from_fn(|i| bed[i] / 2. - centered[i] + self.offset[i]);
        let x = x / units.scale();
        let y = y / units.scale();
        let unit = units.symbol();
        if !within_edges(object.bounds, self.offset, &plate) {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                if compact {
                    "Outside the printable area."
                } else {
                    "Outside the printable area. Center the part or adjust its position."
                },
            );
        } else if plate
            .reserved_areas()
            .any(|(a, b)| !clears(object.bounds, self.offset, a, b, plate.clearance.brim_mm))
        {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                if compact {
                    "May overlap a reserved area."
                } else {
                    "The part may overlap a reserved area. Check its position before applying."
                },
            );
        } else if compact {
            ui.weak(format!(
                "Center {x:.2}, {y:.2} {unit} · {} × {} mm",
                bed[0], bed[1]
            ));
        } else {
            ui.weak(format!(
                "Part center   X {x:.3} {unit}    Y {y:.3} {unit}      ·      {} × {} mm plate",
                bed[0], bed[1]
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
                let screen = ctx.screen_rect().size();
                ui.set_width((screen.x - 64.).clamp(260., 760.));
                // Keep Apply and Cancel reachable even when the numeric
                // controls and clearance warnings wrap on a short display.
                if screen.y < 640. {
                    egui::ScrollArea::vertical()
                        .max_height((screen.y - 128.).max(120.))
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            draft.controls(ui, v, self.selected, self.defaults.units)
                        });
                } else {
                    draft.controls(ui, v, self.selected, self.defaults.units);
                }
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn placement_bounds_follow_width_depth_brim_and_machine_exclusions() {
        let mut plate = Plate {
            printer: Printer::H2D,
            clearance: Default::default(),
        };
        let bounds = [[2., 3., 0.], [12., 11., 4.]];
        assert_eq!(center_offset(bounds, plate.printer.bed_mm()), [168., 153.]);
        plate.clearance.brim_mm = 2.;
        assert!(within_edges(bounds, [336., 307.], &plate));
        assert!(!within_edges(bounds, [337., 307.], &plate));
        assert!(!within_edges(bounds, [336., 308.], &plate));
        plate.printer = Printer::X1Carbon;
        let delta = nearby(bounds, &[], &plate, 0.);
        assert!(within_edges(bounds, delta, &plate));
        assert_eq!(delta, [18., 0.]);
        plate.clearance.reserved.push(([18., 0.], [42., 20.]));
        let next = nearby(bounds, &[], &plate, 0.);
        assert!(within_edges(bounds, next, &plate));
        assert!(plate
            .reserved_areas()
            .all(|(a, b)| clears(bounds, next, a, b, 2.)));
    }
}
