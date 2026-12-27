use super::widgets::{preview_action, rect};
use super::*;
use crate::{
    compare,
    skin::{self, action, regular, strong, MUTED},
};
use egui::vec2;
mod import;

pub(super) struct Preview {
    pub(super) trace: Option<diagnostics::Trace>,
    pub(super) previous_part: Option<String>,
    pub assisted: bool,
    pub(super) request_intent: crate::assistant::Intent,
    pub(super) repair: bool,
    review: Review,
    pub objects: Vec<Object>,
    pub errors: Vec<String>,
    affected: Vec<usize>,
    all_errors: Vec<String>,
    changes: Vec<String>,
}
impl Preview {
    pub(super) fn from_review(b: &Bench, mut review: Review, assisted: bool) -> Result<Self> {
        let mut repair = false;
        if assisted
            && review.branch.is_none()
            && !review.next.fit().errors.is_empty()
            && b.design.fit().errors.is_empty()
        {
            // Only retry the assistant's new finding. A failed retry leaves
            // the original proposal available with the outstanding errors.
            if let Ok(candidate) = super::repairs::propose(&review.next) {
                review.next = candidate;
                review.warnings.push("Placement or surface repaired in this preview. Applying protects the previous draft first.".into());
                repair = true;
            }
        }
        // A very detailed edit or repeated join can replace an editable
        // recipe with its final mesh. Warn before the user accepts the edit.
        let recipes: std::collections::HashSet<_> = b
            .design
            .plates()
            .flat_map(|s| &s.parts)
            .filter(|p| !matches!(p.shape, Shape::Mesh(_)))
            .map(|p| p.id.as_str())
            .collect();
        if review
            .next
            .plates()
            .flat_map(|s| &s.parts)
            .any(|p| matches!(p.shape, Shape::Mesh(_)) && recipes.contains(p.id.as_str()))
        {
            review.warnings.push("This edit turns a part into a finished mesh. Save a checkpoint first to keep its original editable dimensions.".into());
        }
        let changes = compare::revisions(&b.design, &review.next);
        let (objects, errors) = checked_objects(&review.next)?;
        let mut affected = Vec::new();
        let mut all_errors = Vec::new();
        if assisted || review.import.is_some() {
            let before = &b.design;
            let after = &review.next;
            for (index, scene) in after.plates().enumerate() {
                let number = index + 1;
                if before.plates().nth(index) == Some(scene)
                    && !scene.parts.iter().any(|p| {
                        before.colors.get(&p.id) != after.colors.get(&p.id)
                            || before.links.get(&p.id) != after.links.get(&p.id)
                    })
                {
                    continue;
                }
                affected.push(number);
                let issues = if number == after.plate() {
                    errors.clone()
                } else {
                    after.check_plate(scene).errors
                };
                all_errors.extend(issues.into_iter().map(|e| format!("Plate {number} · {e}")));
            }
        } else {
            all_errors.clone_from(&errors);
        }
        Ok(Self {
            trace: None,
            affected,
            all_errors,
            previous_part: None,
            objects,
            errors,
            review,
            changes,
            assisted,
            request_intent: crate::assistant::Intent::Design,
            repair,
        })
    }
    pub(super) fn added(&self) -> Option<&str> {
        if self.review.assets.is_empty() {
            return None;
        }
        self.review
            .next
            .scene
            .parts
            .last()
            .map(|part| part.id.as_str())
    }
    pub(super) fn explanation(&self) -> Option<&str> {
        self.assisted
            .then(|| self.review.warnings.first().map(String::as_str))
            .flatten()
    }
    pub(super) fn design(&self) -> &Design {
        &self.review.next
    }
    fn plate_hint(&self) -> Option<String> {
        match self.affected.as_slice() {
            [] => None,
            [plate] if *plate == self.design().plate() => None,
            [plate] => Some(format!("Switch to plate {plate} to see the change.")),
            plates => {
                let numbers = plates
                    .iter()
                    .map(usize::to_string)
                    .collect::<Vec<_>>()
                    .join(", ");
                Some(format!("Changes on plates {numbers}. Use the plate menu to inspect them before applying."))
            }
        }
    }
    /// Only the preview changes. The live draft and proposal's source stay
    /// fixed while the user inspects the other proposed plates.
    pub(super) fn show_plate(&mut self, number: usize) -> Result<()> {
        let previous = self.review.next.plate();
        self.review.next.select(number)?;
        match checked_objects(&self.review.next) {
            Ok((objects, errors)) => {
                self.objects = objects;
                self.errors = errors;
                Ok(())
            }
            Err(error) => {
                self.review.next.select(previous)?;
                Err(error)
            }
        }
    }
}
pub(super) struct Comparison {
    rev: String,
    changes: Vec<String>,
    overlay: Vec<Object>,
    before: usize,
    target: Option<String>,
    reverse: Vec<String>,
    camera: crate::viewport::ComparisonCamera,
    printers: [Printer; 2],
    plate: usize,
    replace: bool,
}

pub(super) fn checked_objects(design: &Design) -> Result<(Vec<Object>, Vec<String>)> {
    let fit = design.fit();
    let mut objects = objects(design)?;
    for o in &mut objects {
        o.invalid = fit.offending.contains(&o.id);
    }
    Ok((objects, fit.errors))
}

fn objects(design: &Design) -> Result<Vec<Object>> {
    design
        .scene
        .parts
        .iter()
        .map(|p| {
            if let Some(plan) = design.colors.get(&p.id) {
                let mut bands = plan.meshes(p, &design.profiles)?.into_iter();
                let first = bands.next().context("Missing first color region")?;
                let mut object = Object::new(p.name.clone(), p.id.clone(), first);
                let others = bands
                    .zip(&plan.profiles[1..])
                    .map(|(mesh, id)| (mesh, design.profiles[id].color.as_str()))
                    .collect();
                object.paint_regions(&design.profiles[&p.material].color, others);
                return Ok(object);
            }
            let (mesh, ring) = if let Some(link) = design.links.get(&p.id) {
                let (body, inlay) = link.meshes(p)?;
                (
                    body,
                    Some((
                        inlay,
                        design.profiles[&link.profile.members[1]].color.as_str(),
                    )),
                )
            } else {
                (p.placed_mesh().map_err(anyhow::Error::msg)?, None)
            };
            let mut obj = Object::new(p.name.clone(), p.id.clone(), mesh);
            obj.paint(&design.profiles[&p.material].color, ring);
            Ok(obj)
        })
        .collect()
}

impl App {
    // A cancelable job only computes a preview. The worker owns the editable
    // project, and publishes nothing until a separate user action approves it.
    pub(super) fn stage(
        &mut self,
        action: &'static str,
        build: impl FnOnce(&Bench) -> Result<Review> + Send + 'static,
    ) {
        self.stage_cancellable(action, move |b, _| build(b));
    }
    pub(super) fn stage_cancellable(
        &mut self,
        action: &'static str,
        build: impl FnOnce(&Bench, &std::sync::atomic::AtomicBool) -> Result<Review> + Send + 'static,
    ) {
        if self.busy {
            self.log
                .start(action)
                .blocked("Another project operation is running");
            return;
        }
        let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.cancel = Some(cancel.clone());
        self.act(action, move |b| {
            let review = build(b, &cancel)?;
            if cancel.load(std::sync::atomic::Ordering::Acquire) {
                return Ok(note("Canceled"));
            }
            Ok(Notice {
                preview: Some(Preview::from_review(b, review, false)?),
                ..Default::default()
            })
        });
    }
    pub(super) fn review_ui(&mut self, ui: &mut egui::Ui) {
        let Some(preview) = self.preview.as_ref() else {
            return;
        };
        ui.label(strong("Preview", 27.));
        ui.label(strong(&preview.review.title, 21.));
        for warning in &preview.review.warnings {
            ui.label(warning);
        }
        if let (Some(preview), Some(view)) = (self.preview.as_mut(), self.view.as_ref()) {
            if let Err(error) = preview.import_ui(ui, view) {
                ui.colored_label(ui.visuals().error_fg_color, error.to_string());
            }
        }
        ui.add_space(4.);
        changes(ui, &self.preview.as_ref().unwrap().changes);
        self.preview_actions(ui);
    }

    pub(super) fn chat_preview(&mut self, ui: &mut egui::Ui) {
        let Some(p) = self.preview.as_ref() else {
            return;
        };
        let pins = p.design().scene.parts.len() == 5
            && p.design()
                .scene
                .parts
                .iter()
                .all(|part| matches!(part.shape, Shape::Pin(_)));
        let featured = pins
            && p.assisted
            && (self.assistant.local_trace.is_some()
                || self.view.as_ref().is_some_and(|v| v.objects.len() != 5));
        ui.separator();
        ui.add_space(3.);
        let title = if featured {
            "Previewing 5 pins".to_owned()
        } else if p.assisted {
            format!("Preview · Plate {}", p.design().plate())
        } else {
            p.review.title.clone()
        };
        ui.label(strong(title, 23.));
        ui.label(
            RichText::new("No changes applied")
                .font(regular(19.))
                .color(MUTED),
        );
        for warning in p.review.warnings.iter().skip(usize::from(p.assisted)) {
            ui.label(warning);
        }
        if featured {
            ui.weak("Replaces the active plate with five pins.");
        }
        if let Some(hint) = p.plate_hint() {
            ui.label(hint);
        }
        self.preview_actions(ui);
        if let Some(p) = self.preview.as_ref() {
            ui.collapsing("See every change", |ui| changes(ui, &p.changes));
        }
    }

    fn preview_actions(&mut self, ui: &mut egui::Ui) {
        let Some(preview) = self.preview.as_ref() else {
            return;
        };
        let checkpoint = preview.assisted
            && self.assistant.local_trace.is_none()
            && !preview.repair
            && preview.review.branch.is_none();
        let direct = self.direct_edit;
        let (caption, short) = if checkpoint {
            ui.label("Applying saves pending manual work as a protected checkpoint first.");
            if direct {
                ("Commit direct edit", "Commit")
            } else {
                ("Save review branch", "Review")
            }
        } else if let Some(branch) = &preview.review.branch {
            if branch.saves_checkpoint() {
                ui.strong(format!(
                    "Save a checkpoint on {}?",
                    preview.review.base.branch
                ));
                ui.label(format!("Save every plate and import, then apply these changes only on the new branch “{}”.", branch.name));
                ("Save, branch and apply", "Save & branch")
            } else {
                ui.label(format!(
                    "Apply only on a new branch named “{}”. The current branch stays unchanged.",
                    branch.name
                ));
                ("Branch and apply", "Branch")
            }
        } else if preview.review.import.is_some() {
            ("Confirm import", "Confirm")
        } else {
            ("Apply preview", "Apply")
        };
        for error in &preview.all_errors {
            ui.colored_label(ui.visuals().error_fg_color, error);
        }
        if !preview.all_errors.is_empty() {
            ui.label("You can save this draft. Resolve fit errors before export.");
        }
        ui.add_space(5.);
        let (row, _) =
            ui.allocate_exact_size(vec2(ui.available_width(), 52.), egui::Sense::hover());
        let narrow = row.width() < 319.;
        let w = row.width() - if narrow { 96. } else { 126. };
        let apply = preview_action(ui, rect(row, 0., 0., w, 52.), caption, short);
        let gap = if narrow { 8. } else { 14. };
        let mut side = super::widgets::zone(
            ui,
            "discard",
            rect(row, w + gap, 0., row.width() - w - gap, 52.),
        );
        let dismiss = if preview.review.import.is_some() {
            "Cancel"
        } else {
            "Discard"
        };
        let discard = action(&mut side, dismiss, "", row.width() - w - gap, 52., false).clicked();
        if apply.clicked() {
            let preview = self.preview.take().unwrap();
            let action = self
                .log
                .user_action("Apply preview", preview.trace.as_ref());
            if self.message.trim().is_empty() {
                self.message = preview.review.title.clone();
            }
            let selection = preview.objects.get(self.selected).map(|o| o.id.clone());
            self.act(action, move |b| {
                let added = preview.added().map(str::to_owned);
                let branch = preview.review.branch.as_ref().map(|plan| plan.name.clone());
                if preview.assisted && !checkpoint {
                    assist::policy::Policy::write_allowed(preview.request_intent)?;
                    assist::policy::Policy::write_allowed(crate::assistant::Intent::Design)?;
                    if branch.is_some() {
                        assist::policy::Policy::write_allowed(crate::assistant::Intent::History)?;
                    }
                }
                if checkpoint {
                    let saved = super::checkpoints::Saved::stage(
                        b,
                        preview.review,
                        direct,
                        preview.request_intent,
                    )?;
                    return Ok(Notice {
                        saved_edit: Some(saved),
                        ..note("Assistant checkpoint saved")
                    });
                }
                if preview.repair {
                    b.accept_repair(preview.review)?;
                } else {
                    b.accept(preview.review)?;
                }
                Ok(if added.is_some() {
                    Notice {
                        added,
                        ..Default::default()
                    }
                } else {
                    Notice {
                        selection,
                        ..note(branch.map_or_else(
                            || "Preview applied to draft".into(),
                            |name| format!("Changes applied to {name}"),
                        ))
                    }
                })
            });
        } else if discard {
            let preview = self.preview.take().unwrap();
            let action = self
                .log
                .user_action("Discard preview", preview.trace.as_ref());
            action.succeed("No changes applied");
            if preview.assisted {
                self.assistant.invalidate();
            }
            if let Some(v) = &self.view {
                // A removal preview cannot select the part it hides. Restore
                // the original target so a second Delete never hits a neighbor.
                if let Some(original) = preview
                    .previous_part
                    .as_ref()
                    .and_then(|id| v.objects.iter().position(|o| &o.id == id))
                {
                    self.selected = original;
                    self.camera.fit(None);
                } else if v.design.plate() != preview.design().plate()
                    || !v.objects.get(self.selected).is_some_and(|o| {
                        preview
                            .objects
                            .get(self.selected)
                            .is_some_and(|q| o.id == q.id)
                    })
                {
                    self.selected = workspace::initial(&v.design);
                    self.camera.fit(None);
                }
            }
            self.status = "Preview discarded".into();
            self.error = false;
        }
    }

    pub(super) fn compare_ui(&mut self, ui: &mut egui::Ui, view: &View) {
        let target = &mut self.model_state.comparison_target;
        let previous = target.clone();
        egui::ComboBox::from_id_salt("compare against")
            .selected_text(target.as_ref().map_or("Working plate", |id| &id[..8]))
            .show_ui(ui, |ui| {
                ui.selectable_value(target, None, "Working plate");
                for node in &view.graph {
                    ui.selectable_value(
                        target,
                        Some(node.id.clone()),
                        format!("{} · {}", &node.id[..8], node.title),
                    );
                }
            });
        if previous != *target {
            self.comparison = None;
        }
        let against = target.clone();
        let w = ui.available_width();
        let stacked = w < 525.;
        let restore = if stacked { w } else { 212. };
        let compare = if stacked { w } else { w - restore - 10. };
        let actions = |ui: &mut egui::Ui| {
            if action(
                ui,
                if against.is_some() {
                    "Compare checkpoints"
                } else if compare < 316. {
                    "Compare with plate"
                } else {
                    "Compare with working plate"
                },
                "git-compare",
                compare,
                47.,
                true,
            )
            .clicked()
            {
                let revision = self.revision.value().to_owned();
                self.act("Compare revisions", move |b| {
                    let rev = b.project.resolve(&revision)?;
                    let mut old = Design::read_supported(&b.project.scene(&rev)?)?;
                    let mut other = against
                        .as_ref()
                        .map(|id| Design::read_supported(&b.project.scene(id)?))
                        .transpose()?;
                    let plate = b.design.plate();
                    if plate <= old.count() {
                        old.select(plate)?;
                    }
                    if let Some(d) = &mut other {
                        if plate <= d.count() {
                            d.select(plate)?;
                        }
                    }
                    let new = other.as_ref().unwrap_or(&b.design);
                    // A missing plate renders empty. Never juxtapose different plate numbers.
                    let mut overlay = if plate <= old.count() {
                        objects(&old)?
                    } else {
                        Vec::new()
                    };
                    let before = overlay.len();
                    if plate <= new.count() {
                        overlay.extend(objects(new)?);
                    }

                    let comparison = Comparison {
                        rev,
                        changes: compare::revisions(&old, new),
                        reverse: compare::revisions(new, &old),
                        printers: [old.scene.printer, new.scene.printer],
                        plate,
                        target: against,
                        overlay,
                        before,
                        camera: Default::default(),
                        replace: false,
                    };
                    Ok(Notice {
                        comparison: Some(comparison),
                        ..Default::default()
                    })
                });
            }
            if action(ui, "Preview restore", "rotate-ccw", restore, 47., false).clicked() {
                let rev = self.revision.value().to_owned();
                self.stage("Preview checkpoint restore", move |b| {
                    b.restore_preview(&rev)
                });
            }
        };
        if stacked {
            actions(ui);
        } else {
            ui.horizontal(actions);
        }
        if let Some(c) = &mut self.comparison {
            c.camera.controls(ui);
            let target = c.target.as_ref().map_or(
                if view.dirty {
                    "current draft"
                } else {
                    "working plate"
                },
                |id| &id[..8],
            );
            let (from, to, changes) = if c.camera.swapped {
                (target, &c.rev[..8], &c.reverse)
            } else {
                (&c.rev[..8], target, &c.changes)
            };
            ui.heading(format!(
                "{from} {} {to} · Plate {}",
                skin::glyph("arrow-right"),
                c.plate
            ));
            if self.model_state.past.is_none() && !self.assistant.reviewing() {
                ui.horizontal_wrapped(|ui| {
                    if c.target.is_none()
                        && !c.camera.swapped
                        && ui.button("Ask about this comparison").clicked()
                    {
                        self.assistant.compare_next(&c.rev);
                        self.model_state.dialog = None;
                        self.panel = Panel::Assistant;
                    }
                    if ui
                        .add_enabled(
                            self.assistant.can_draft_summary(),
                            egui::Button::new("Draft summary"),
                        )
                        .on_hover_text(
                            "Prepare a prompt from computed changes. Review before sending.",
                        )
                        .clicked()
                    {
                        self.assistant.draft_summary(from, to, changes);
                        self.model_state.dialog = None;
                        self.panel = Panel::Assistant;
                    }
                });
            }
            c.camera.draw(ui, &c.overlay, c.before, c.printers);
            if changes.is_empty() {
                ui.label("No tracked differences detected.");
            }
            for change in changes {
                ui.label(change.replace('→', skin::glyph("arrow-right")));
            }
            if c.target.is_some() || c.camera.swapped {
                return;
            }
            let mut action = None;
            ui.checkbox(&mut c.replace, "Replace a matching part ID after review");
            ui.horizontal_wrapped(|ui| {
                for part in c.overlay.iter().take(c.before) {
                    if ui.button(format!("Copy {}", part.name)).clicked() {
                        action = Some((c.rev.clone(), part.id.clone(), c.replace));
                    }
                }
            });
            if let Some((rev, id, replace)) = action {
                self.stage("Preview part transfer", move |b| {
                    b.transfer_preview(&rev, &id, replace)
                });
            }
        }
    }
}

fn changes(ui: &mut egui::Ui, lines: &[String]) {
    egui::ScrollArea::vertical()
        .id_salt("review-diff")
        .max_height(196.)
        .show(ui, |ui| {
            for change in lines {
                // Retain the full stable ID on hover without filling the panel
                // with long opaque strings for added and removed parts.
                let label = change
                    .strip_suffix(')')
                    .and_then(|s| s.rsplit_once(" ("))
                    .filter(|(_, id)| uuid::Uuid::parse_str(id).is_ok())
                    .map_or(change.as_str(), |(name, _)| name);
                let r = ui.label(label.replace('→', skin::glyph("arrow-right")));
                if label != change {
                    r.on_hover_text(change);
                }
            }
        });
}

#[cfg(test)]
mod plate_review_tests {
    use super::*;
    use layerwork_domain::{Part, Placement};

    #[test]
    fn plate_hint_only_points_to_changes_on_other_plates() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let b = Bench::create(&temp.path().join("Review"), false, temp.path())?;
        let mut next = b.design.clone();
        next.add_plate()?;
        let review = Review::new(&b, "Add a plate", next.clone())?;
        let local = Preview::from_review(&b, review, false)?;
        assert_eq!(local.plate_hint(), None);
        let review = Review::new(&b, "Add a plate", next)?;
        let mut assisted = Preview::from_review(&b, review, true)?;
        assert_eq!(assisted.plate_hint(), None);
        assisted.show_plate(1)?;
        assert_eq!(
            assisted.plate_hint().as_deref(),
            Some("Switch to plate 2 to see the change.")
        );
        Ok(())
    }

    #[test]
    fn initial_preview_reports_other_plates_and_new_parts_without_switching_the_bench() -> Result<()>
    {
        let temp = tempfile::tempdir()?;
        let b = Bench::create(&temp.path().join("Review"), false, temp.path())?;
        let mut next = b.design.clone();
        let part = Part {
            id: "outside".into(),
            name: "Off bed".into(),
            material: Filament::default().id,
            placement: Placement {
                xyz: [290., 30., 0.],
                ..Default::default()
            },
            shape: Shape::Box { size: [4.; 3] },
        };
        next.scene.parts.push(part.clone());
        next.add_plate()?;
        next.scene.parts.push(Part {
            id: "inside".into(),
            name: "New cover".into(),
            placement: Placement {
                xyz: [15., 15., 0.],
                ..Default::default()
            },
            ..part
        });
        let review = Review::new(&b, "Both plates", next)?;
        let mut preview = Preview::from_review(&b, review, true)?;
        assert_eq!(preview.affected, [1, 2]);
        assert!(preview.plate_hint().unwrap().contains("plates 1, 2"));
        assert!(preview.changes.iter().any(|s| s.contains("New cover")));
        assert!(preview.errors.is_empty());
        assert!(preview.all_errors.iter().any(|e| e.starts_with("Plate 1")));
        preview.show_plate(1)?;
        assert!(!preview.errors.is_empty());
        assert!(preview.objects[0].invalid);
        preview.show_plate(2)?;
        assert!(preview.errors.is_empty());
        assert!(!preview.all_errors.is_empty());
        assert_eq!(b.design.count(), 1);
        assert!(b.project.draft()?.is_none());
        Ok(())
    }
}
