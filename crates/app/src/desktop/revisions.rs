use super::*;
use crate::compare;

pub(super) struct Preview {
    pub assisted: bool,
    review: Review,
    pub objects: Vec<Object>,
    pub errors: Vec<String>,
    changes: Vec<String>,
}
impl Preview {
    pub(super) fn from_review(b: &Bench, review: Review, assisted: bool) -> Result<Self> {
        let changes = compare::revisions(&b.design, &review.next);
        let (objects, errors) = checked_objects(&review.next)?;
        Ok(Self {
            objects,
            errors,
            review,
            changes,
            assisted,
        })
    }
    pub(super) fn design(&self) -> &Design {
        &self.review.next
    }
}
pub(super) struct Comparison {
    rev: String,
    changes: Vec<String>,
    overlay: Vec<Object>,
    before: usize,
    camera: Camera,
    selected: usize,
    show_before: bool,
    show_current: bool,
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
                let (body, inlay) = p.inlaid_pin().map_err(anyhow::Error::msg)?;
                (
                    body,
                    Some((inlay, design.profiles[&link.members[1]].color.as_str())),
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
    pub(super) fn stage(&mut self, build: impl FnOnce(&Bench) -> Result<Review> + Send + 'static) {
        self.stage_cancellable(move |b, _| build(b));
    }
    pub(super) fn stage_cancellable(
        &mut self,
        build: impl FnOnce(&Bench, &std::sync::atomic::AtomicBool) -> Result<Review> + Send + 'static,
    ) {
        if self.busy {
            return;
        }
        let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.cancel = Some(cancel.clone());
        self.act(move |b| {
            let review = build(b, &cancel)?;
            if cancel.load(std::sync::atomic::Ordering::Acquire) {
                return Ok(note("Canceled"));
            }
            let mut reply = note("Review the changes before applying them");
            reply.preview = Some(Preview::from_review(b, review, false)?);
            Ok(reply)
        });
    }
    pub(super) fn review_ui(&mut self, ui: &mut egui::Ui) {
        let Some(preview) = self.preview.as_ref() else {
            return;
        };
        ui.heading("Preview");
        ui.strong(&preview.review.title);
        for warning in &preview.review.warnings {
            ui.label(warning);
        }
        egui::ScrollArea::vertical()
            .id_salt("review-diff")
            .max_height(196.)
            .show(ui, |ui| {
                for change in &preview.changes {
                    ui.label(change);
                }
            });
        if !preview.errors.is_empty() {
            ui.colored_label(
                Color32::DARK_RED,
                "You can save this draft. Resolve the fit errors before export.",
            );
        }
        ui.horizontal_wrapped(|ui| {
            if primary(ui, "Apply preview") {
                let preview = self.preview.take().unwrap();
                if self.message.trim().is_empty() {
                    self.message = preview.review.title.clone();
                }
                self.act(move |b| {
                    b.accept(preview.review)?;
                    Ok(note("Preview applied to draft"))
                });
            }
            if ui.button("Discard preview").clicked() {
                self.preview = None;
                self.status = "Preview discarded".into();
            }
        });
    }

    pub(super) fn compare_ui(&mut self, ui: &mut egui::Ui, view: &View) {
        ui.horizontal_wrapped(|ui| {
            if ui.button("Compare with working plate").clicked() {
                let revision = self.revision.clone();
                self.act(move |b| {
                    let rev = b.project.resolve(&revision)?;
                    let mut old = Design::read_supported(&b.project.scene(&rev)?)?;
                    old.select(b.design.plate().min(old.count()))?;
                    let mut overlay = objects(&old)?;
                    let before = overlay.len();
                    overlay.extend(objects(&b.design)?);
                    let mut reply = note("Compared with the selected revision");
                    reply.comparison = Some(Comparison {
                        rev,
                        changes: compare::revisions(&old, &b.design),
                        overlay,
                        before,
                        camera: Camera::default(),
                        selected: 0,
                        show_before: true,
                        show_current: true,
                        replace: false,
                    });
                    Ok(reply)
                });
            }
            if ui.button("Preview restore").clicked() {
                let rev = self.revision.clone();
                self.stage(move |b| b.restore_preview(&rev));
            }
        });
        if let Some(c) = &mut self.comparison {
            ui.heading(format!("{} → current draft", &c.rev[..8]));
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(&mut c.show_before, "Earlier · blue wireframe");
                ui.checkbox(&mut c.show_current, "Current · solid");
                if ui.button("Reset view").clicked() {
                    c.camera.fit(None);
                }
            });
            for (i, o) in c.overlay.iter_mut().enumerate() {
                o.wire = i < c.before;
                o.visible = if o.wire {
                    c.show_before
                } else {
                    c.show_current
                };
            }
            c.camera.draw(
                ui,
                &c.overlay,
                &mut c.selected,
                view.design.scene.printer.limit_mm(),
                260.,
            );
            if c.changes.is_empty() {
                ui.label("The scenes match.");
            }
            for change in &c.changes {
                ui.label(change);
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
                self.stage(move |b| b.transfer_preview(&rev, &id, replace));
            }
        }
    }
}
