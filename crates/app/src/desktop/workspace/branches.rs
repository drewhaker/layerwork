//! Reviewing a branch is separate from accepting an ordinary draft edit.
//! Only the worker can resolve a new preview or publish a checkpoint.
use super::*;
use crate::assistant::BranchAction;
use crate::document::merge::{Conflict, MergeReview, Side};
use layerwork_storage::{BranchDeletion, DeletedBranch};

struct Plate {
    objects: Vec<Object>,
    errors: Vec<String>,
}

enum Task {
    Merge {
        review: Box<MergeReview>,
        plates: Vec<Plate>,
        selected: usize,
    },
    Delete {
        review: BranchDeletion,
        typed: String,
    },
    Restore {
        deleted: Vec<DeletedBranch>,
        index: usize,
        name: String,
    },
}

pub(in crate::desktop) struct BranchReview {
    task: Task,
    trace: Option<diagnostics::Trace>,
}

impl BranchReview {
    pub(in crate::desktop) fn assisted(&self) -> bool {
        self.trace.is_some()
    }

    pub(in crate::desktop) fn open(
        b: &Bench,
        action: BranchAction,
        trace: Option<diagnostics::Trace>,
    ) -> Result<Notice> {
        match action {
            BranchAction::Merge(name) => Task::merge(b.preview_merge(&name)?, trace),
            BranchAction::Delete(name) => {
                b.writable()?;
                Ok(Task::Delete {
                    review: b.project.preview_delete_branch(&name)?,
                    typed: String::new(),
                }
                .notice(trace))
            }
        }
    }
}

impl Task {
    fn notice(self, trace: Option<diagnostics::Trace>) -> Notice {
        Notice {
            branch_review: Some(Box::new(BranchReview { task: self, trace })),
            ..Notice::default()
        }
    }

    fn merge(mut review: MergeReview, trace: Option<diagnostics::Trace>) -> Result<Notice> {
        let mut plates = vec![];
        let mut selected = 0;
        if let Some(preview) = &mut review.preview {
            let d = &mut preview.design;
            selected = d.plate() - 1;
            for n in 1..=d.count() {
                d.select(n)?;
                let (objects, errors) = revisions::checked_objects(d)?;
                plates.push(Plate { objects, errors });
            }
            d.select(selected + 1)?;
        }
        Ok(Self::Merge {
            review: Box::new(review),
            plates,
            selected,
        }
        .notice(trace))
    }

    fn title(&self) -> &'static str {
        match self {
            Self::Merge { review, .. } if review.ready() => "Merge preview",
            Self::Merge { .. } => "Resolve changes",
            Self::Delete { .. } => "Delete branch?",
            Self::Restore { .. } => "Restore deleted branch",
        }
    }

    fn show(&mut self, ui: &mut Ui) {
        match self {
            Self::Merge {
                review,
                plates,
                selected,
            } => merge_body(ui, review, plates, selected),
            Self::Delete { review, typed } => {
                ui.label(strong(&review.name, 22.));
                ui.label(format!(
                    "Checkpoint {} will remain available in Restore deleted branch.",
                    &review.tip[..8]
                ));
                if review.unmerged > 0 {
                    ui.colored_label(
                        ui.visuals().warn_fg_color,
                        if review.unmerged == 1 {
                            "One checkpoint on this branch is missing from main.".to_owned()
                        } else {
                            format!(
                                "{} checkpoints on this branch are missing from main.",
                                review.unmerged
                            )
                        },
                    );
                    ui.label("Type the exact branch name to confirm deletion.");
                    ui.add(line(typed, ui.available_width() - 28.).hint_text("Branch name"));
                }
            }
            Self::Restore {
                deleted,
                index,
                name,
            } => {
                ui.label(
                    "Choose a saved branch tip. Restoring it leaves your working branch open.",
                );
                for (i, branch) in deleted.iter().enumerate() {
                    let title = format!("{}  ·  {}", branch.name, &branch.tip[..8]);
                    if ui.selectable_value(index, i, title).clicked() {
                        *name = branch.name.clone();
                    }
                }
                ui.label("Restore as");
                ui.add(line(name, ui.available_width() - 28.).hint_text("New branch name"));
            }
        }
    }

    fn submit(&self) -> (String, bool) {
        match self {
            Self::Merge { review, .. } if review.ready() => ("Merge into main".into(), true),
            Self::Merge { review, .. } => (
                "Preview merge".into(),
                review.conflicts.iter().all(|c| c.choice.is_some()),
            ),
            Self::Delete { review, typed } => (
                format!("Delete {}", review.name),
                review.unmerged == 0 || *typed == review.name,
            ),
            Self::Restore { name, .. } => ("Restore branch".into(), !name.trim().is_empty()),
        }
    }
}

fn choose_versions(ui: &mut Ui, conflicts: &mut [Conflict], source: &str) {
    ui.label(
        "Both branches changed these items. Choose a version for each, then preview the result.",
    );
    for (index, conflict) in conflicts.iter_mut().enumerate() {
        ui.push_id(index, |ui| {
            ui.add_space(6.);
            ui.label(strong(&conflict.title, 20.));
            let mut variant = |ui: &mut Ui, side: Side, label: String, summary: &str| {
                ui.radio_value(&mut conflict.choice, Some(side), label);
                ui.label(summary);
            };
            let incoming = format!("Use {source}");
            if ui.available_width() >= 520. {
                ui.columns(2, |columns| {
                    variant(
                        &mut columns[0],
                        Side::Main,
                        "Keep main".into(),
                        &conflict.main,
                    );
                    variant(&mut columns[1], Side::Branch, incoming, &conflict.branch);
                });
            } else {
                variant(ui, Side::Main, "Keep main".into(), &conflict.main);
                variant(ui, Side::Branch, incoming, &conflict.branch);
            }
            ui.separator();
        });
    }
}

fn merge_body(ui: &mut Ui, review: &mut MergeReview, plates: &[Plate], selected: &mut usize) {
    let heads = &review.heads;
    ui.label(strong(format!("{} into main", heads.source), 23.));
    ui.weak(format!(
        "Branch {}  ·  Main {}  ·  Common checkpoint {}",
        &heads.incoming[..8],
        &heads.main[..8],
        &heads.base[..8]
    ));
    if !review.conflicts.is_empty() {
        ui.separator();
        if review.ready() {
            ui.collapsing("Review chosen versions", |ui| {
                choose_versions(ui, &mut review.conflicts, &heads.source)
            });
        } else {
            choose_versions(ui, &mut review.conflicts, &heads.source);
        }
    }
    if !review.ready() {
        return;
    }
    let Some(preview) = &review.preview else {
        return;
    };
    let count = plates.len();
    let parts: usize = plates.iter().map(|p| p.objects.len()).sum();
    ui.add_space(4.);
    ui.label(strong(
        format!("Merged project    Plates {count}   ·   Parts {parts}"),
        21.,
    ));
    if count > 1 {
        ui.horizontal_wrapped(|ui| {
            for (i, plate) in plates.iter().enumerate() {
                let marker = if plate.errors.is_empty() || plate.objects.is_empty() {
                    ""
                } else {
                    " · Check fit"
                };
                ui.selectable_value(selected, i, format!("Plate {}{marker}", i + 1));
            }
        });
    }
    let plate = &plates[*selected];
    if plate.objects.is_empty() {
        ui.weak("Empty plate");
    } else {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 184.), Sense::hover());
        ui.painter()
            .rect_filled(rect, 8, Color32::from_rgb(237, 242, 247));
        crate::viewport::plate_thumbnail(ui, rect.shrink(8.), &plate.objects);
        if plate.errors.is_empty() {
            ui.colored_label(GREEN, "Fits this plate");
        }
    }
    if plates
        .iter()
        .any(|p| !p.objects.is_empty() && !p.errors.is_empty())
    {
        ui.colored_label(
            ui.visuals().warn_fg_color,
            "Resolve these fit problems before export.",
        );
        for (i, p) in plates
            .iter()
            .enumerate()
            .filter(|(_, p)| !p.objects.is_empty())
        {
            for error in &p.errors {
                ui.label(format!("Plate {} · {error}", i + 1));
            }
        }
    }
    ui.label(strong("Changes to main", 20.));
    if preview.changes.is_empty() {
        ui.weak("The design is unchanged. The merge will connect both checkpoint histories.");
    }
    for change in &preview.changes {
        ui.label(change.replace(" → ", " to "));
    }
    ui.separator();
    ui.label(
        "Merging creates a checkpoint on main and opens it. The source branch stays available.",
    );
}

impl App {
    pub(super) fn start_merge(&mut self, name: &str) {
        if self.pending_preview() || self.busy {
            return;
        }
        let name = name.to_owned();
        self.model_state.dialog = None;
        self.act("Preview branch merge", move |b| {
            BranchReview::open(b, BranchAction::Merge(name), None)
        });
    }

    pub(super) fn start_branch_deletion(&mut self, name: &str) {
        if self.pending_preview() || self.busy {
            return;
        }
        let name = name.to_owned();
        self.model_state.dialog = None;
        self.act("Preview branch deletion", move |b| {
            BranchReview::open(b, BranchAction::Delete(name), None)
        });
    }

    pub(super) fn branch_tools(&mut self, ui: &mut Ui, v: &View) {
        ui.separator();
        ui.label(strong("Manage branches", 22.));
        for branch in v.branches.iter().filter(|name| name.as_str() != "main") {
            ui.push_id(branch, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(strong(branch, 18.));
                    if action(ui, "Merge into main", "git-merge", 0., 38., false).clicked() {
                        self.start_merge(branch);
                    }
                    if branch != &v.branch
                        && action(ui, "Delete branch…", "trash-2", 0., 38., false).clicked()
                    {
                        self.start_branch_deletion(branch);
                    }
                });
            });
        }
        if action(ui, "Restore deleted branch", "rotate-ccw", 0., 39., false).clicked()
            && !self.pending_preview()
        {
            self.model_state.dialog = None;
            self.act("List deleted branches", |b| {
                let deleted = b.project.deleted_branches()?;
                let Some(first) = deleted.first() else {
                    return Ok(note("There are no deleted branches to restore."));
                };
                let name = first.name.clone();
                Ok(Task::Restore {
                    deleted,
                    index: 0,
                    name,
                }
                .notice(None))
            });
        }
    }

    pub(super) fn branch_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut state) = self.model_state.branch_review.take() else {
            return;
        };
        if self.preview.is_some() {
            return;
        }
        let task = &mut state.task;
        let mut submit = false;
        let mut cancel = false;
        let id = egui::Id::new(("branch review", task.title()));
        let modal = egui::Modal::new(id)
            .area(egui::Modal::default_area(id).default_height(ctx.screen_rect().height() - 30.))
            .frame(egui::Frame::window(&ctx.style()).inner_margin(22))
            .show(ctx, |ui| {
                let wide = matches!(task, Task::Merge { .. });
                let width = (ctx.screen_rect().width() - 70.).min(if wide { 736. } else { 510. });
                ui.set_width(width);
                if self.busy {
                    ui.disable();
                }
                ui.label(strong(task.title(), 27.));
                ui.separator();
                egui::ScrollArea::vertical()
                    .max_height((ctx.screen_rect().height() - 206.).max(120.))
                    .show(ui, |ui| task.show(ui));
                ui.separator();
                let (label, enabled) = task.submit();
                ui.horizontal(|ui| {
                    cancel = action(ui, "Cancel", "", 102., 46., false).clicked();
                    submit = ui
                        .add_enabled_ui(enabled, |ui| {
                            action(ui, &label, "", ui.available_width(), 46., true)
                        })
                        .inner
                        .clicked();
                });
            });
        if submit {
            let BranchReview { task, trace } = *state;
            match task {
                Task::Merge { review, .. } if review.ready() => {
                    self.act(
                        self.log
                            .user_action("Merge branch into main", trace.as_ref()),
                        move |b| {
                            let revision = b.merge_into_main(*review)?;
                            Ok(note(format!("Merged into main · {}", &revision[..8])))
                        },
                    );
                }
                Task::Merge { review, .. } => self.act(
                    self.log
                        .user_action("Preview merge resolutions", trace.as_ref()),
                    move |b| Task::merge(b.resolve_merge(*review)?, trace),
                ),
                Task::Delete { review, typed } => self.act(
                    self.log.user_action("Delete branch", trace.as_ref()),
                    move |b| {
                        b.writable()?;
                        b.project.delete_branch(&review, &typed)?;
                        Ok(note("Branch deleted. Restore it from History tools."))
                    },
                ),
                Task::Restore {
                    deleted,
                    index,
                    name,
                } => self.act("Restore branch", move |b| {
                    b.writable()?;
                    b.project.restore_branch(&deleted[index], name.trim())?;
                    Ok(note("Branch restored"))
                }),
            }
        } else if cancel || modal.should_close() {
            self.log
                .user_action("Cancel branch review", state.trace.as_ref())
                .cancel("No branch changes applied");
        } else {
            self.model_state.branch_review = Some(state);
        }
    }
}
