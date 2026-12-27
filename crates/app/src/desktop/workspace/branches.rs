//! Reviewing a branch is separate from accepting an ordinary draft edit.
//! Only the worker can resolve a new preview or publish a checkpoint.
use super::*;
use crate::assistant::{BranchAction, Intent};
use crate::document::merge::{Conflict, MergeReview, Side};
use assist::policy::Policy;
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

// Carry the original task through conflict resolution. An assistant review
// can outlive a permission change made in another window.
struct Assistance {
    trace: diagnostics::Trace,
    intent: Intent,
}

fn check_permissions(assistance: Option<&Assistance>) -> Result<()> {
    if let Some(request) = assistance {
        Policy::write_allowed(request.intent)?;
        Policy::write_allowed(Intent::History)?;
    }
    Ok(())
}

pub(in crate::desktop) struct BranchReview {
    task: Task,
    assistance: Option<Assistance>,
}

impl BranchReview {
    pub(in crate::desktop) fn assisted(&self) -> bool {
        self.assistance.is_some()
    }

    pub(in crate::desktop) fn open(
        b: &Bench,
        action: BranchAction,
        request: Option<(diagnostics::Trace, Intent)>,
    ) -> Result<Notice> {
        let assistance = request.map(|(trace, intent)| Assistance { trace, intent });
        match action {
            BranchAction::Merge(name) => Task::merge(b.preview_merge(&name, "main")?, assistance),
            BranchAction::Delete(name) => {
                b.writable()?;
                Ok(Task::Delete {
                    review: b.project.preview_delete_branch(&name)?,
                    typed: String::new(),
                }
                .notice(assistance))
            }
        }
    }
}

impl Task {
    fn notice(self, assistance: Option<Assistance>) -> Notice {
        Notice {
            branch_review: Some(Box::new(BranchReview {
                task: self,
                assistance,
            })),
            ..Notice::default()
        }
    }

    fn merge(mut review: MergeReview, assistance: Option<Assistance>) -> Result<Notice> {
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
        .notice(assistance))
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
            Self::Merge { review, .. } if review.ready() => {
                (format!("Merge into {}", review.heads.destination), true)
            }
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

fn choose_versions(ui: &mut Ui, conflicts: &mut [Conflict], source: &str, destination: &str) {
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
                        Side::Destination,
                        format!("Keep {destination}"),
                        &conflict.destination,
                    );
                    variant(&mut columns[1], Side::Branch, incoming, &conflict.branch);
                });
            } else {
                variant(
                    ui,
                    Side::Destination,
                    format!("Keep {destination}"),
                    &conflict.destination,
                );
                variant(ui, Side::Branch, incoming, &conflict.branch);
            }
            ui.separator();
        });
    }
}

fn merge_body(ui: &mut Ui, review: &mut MergeReview, plates: &[Plate], selected: &mut usize) {
    let heads = &review.heads;
    ui.label(strong(
        format!("{} into {}", heads.source, heads.destination),
        23.,
    ));
    ui.weak(format!(
        "Source {}  ·  Destination {}  ·  Common checkpoint {}",
        &heads.incoming[..8],
        &heads.target[..8],
        &heads.base[..8]
    ));
    if !review.conflicts.is_empty() {
        ui.separator();
        if review.ready() {
            ui.collapsing("Review chosen versions", |ui| {
                choose_versions(ui, &mut review.conflicts, &heads.source, &heads.destination)
            });
        } else {
            choose_versions(ui, &mut review.conflicts, &heads.source, &heads.destination);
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
        ui.painter().rect_filled(rect, 8, crate::skin::INSET);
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
    ui.label(strong(format!("Changes to {}", heads.destination), 20.));
    if preview.changes.is_empty() {
        ui.weak("The design is unchanged. The merge will connect both checkpoint histories.");
    }
    for change in &preview.changes {
        ui.label(change.replace(" → ", " to "));
    }
    ui.separator();
    ui.label(format!(
        "Merging creates a checkpoint on {} and opens it. The source branch stays available.",
        heads.destination
    ));
}

enum MergeClick {
    Main,
    Toggle,
}

// The primary action keeps its existing shortcut. Main itself can only
// expand the chooser because there is no default destination for it.
fn merge_button(
    ui: &mut Ui,
    picker: egui::Id,
    source: &str,
    width: f32,
    expanded: bool,
    menu: bool,
) -> Option<MergeClick> {
    let (row, _) = ui.allocate_exact_size(vec2(width, 42.), Sense::hover());
    let arrow = row.with_min_x(row.right() - 42.);
    let primary = row.with_max_x(arrow.left());
    let label = if source == "main" {
        "Merge into…"
    } else {
        "Merge into main"
    };
    let button = hit(ui, (picker, "default"), primary, label);
    let more = hit(
        ui,
        picker,
        arrow,
        &format!("Choose merge destination for {source}"),
    );
    if !menu {
        ui.painter()
            .rect(row, 8, PAPER, Stroke::new(1., LINE), StrokeKind::Inside);
    }
    for r in [&button, &more] {
        if r.hovered() || r.has_focus() || (expanded && r.id == more.id) {
            ui.painter().rect_filled(r.rect, 7, SELECTED);
        }
    }
    paint_icon(
        ui,
        primary.left_center() + vec2(21., 0.),
        "git-merge",
        22.,
        MUTED,
    );
    text(
        ui,
        primary.with_min_x(primary.left() + 41.),
        Align::Min,
        label,
        regular(18.),
        INK,
    );
    if source != "main" {
        rule(
            ui,
            arrow.left_top() + vec2(0., 7.),
            arrow.left_bottom() - vec2(0., 7.),
        );
    }
    paint_icon(
        ui,
        arrow.center(),
        if expanded {
            "chevron-up"
        } else {
            "chevron-down"
        },
        21.,
        ACTION,
    );
    if button.clicked() && source != "main" {
        Some(MergeClick::Main)
    } else if button.clicked() || more.on_hover_text("Choose merge destination").clicked() {
        Some(MergeClick::Toggle)
    } else {
        None
    }
}

fn destinations<'a>(
    ui: &mut Ui,
    names: &'a [String],
    source: &str,
    filter: &mut String,
) -> Option<&'a str> {
    ui.weak("Merge into");
    if names.len() > 8 {
        ui.add(line(filter, ui.available_width() - 28.).hint_text("Filter branches"));
    }
    let query = filter.trim().to_lowercase();
    let mut any = false;
    let mut chosen = None;
    for name in names {
        if name == source || (!query.is_empty() && !name.to_lowercase().contains(&query)) {
            continue;
        }
        any = true;
        let entry = widgets::item_response(ui, "git-branch", name, false).on_hover_text(name);
        if entry.has_focus() {
            entry.scroll_to_me(None);
        }
        if entry.clicked() {
            chosen = Some(name.as_str());
        }
    }
    if !any {
        ui.weak("No matching branches");
    }
    chosen
}

impl App {
    fn start_merge(&mut self, name: &str, destination: &str) {
        if self.pending_preview() || self.busy {
            return;
        }
        let name = name.to_owned();
        let destination = destination.to_owned();
        self.model_state.dialog = None;
        self.act("Preview branch merge", move |b| {
            Task::merge(b.preview_merge(&name, &destination)?, None)
        });
    }

    fn start_branch_deletion(&mut self, name: &str) {
        if self.pending_preview() || self.busy {
            return;
        }
        let name = name.to_owned();
        self.model_state.dialog = None;
        self.act("Preview branch deletion", move |b| {
            BranchReview::open(b, BranchAction::Delete(name), None)
        });
    }

    // Both the branch menu and History tools use the same disclosure.
    // Only selecting a destination starts a review. There is no checkout here.
    pub(super) fn branch_actions(&mut self, ui: &mut Ui, v: &View, source: &str, menu: bool) {
        let picker = ui.make_persistent_id(("merge destinations", source));
        let expanded = self.model_state.merge_picker == Some(picker);
        let can_delete = source != "main" && source != v.branch;
        let mut delete = false;
        let available = ui.available_width();
        let width = if menu { available } else { available.min(246.) };
        let click = ui
            .horizontal_wrapped(|ui| {
                if !menu {
                    // Align the action columns and keep long names identifiable.
                    let name_width = if available >= 540. {
                        (available - 442.).min(246.)
                    } else {
                        available
                    };
                    ui.add_sized(
                        [name_width, 38.],
                        egui::Label::new(strong(source, 18.))
                            .truncate()
                            .halign(Align::Min),
                    )
                    .on_hover_text(source);
                }
                let click = merge_button(ui, picker, source, width, expanded, menu);
                if !menu && can_delete {
                    delete = action(ui, "Delete branch…", "trash-2", 0., 38., false).clicked();
                }
                click
            })
            .inner;
        if matches!(click, Some(MergeClick::Toggle)) {
            self.model_state.merge_picker = (!expanded).then_some(picker);
            self.model_state.merge_filter.clear();
        }
        let chosen = if matches!(click, Some(MergeClick::Main)) {
            Some("main")
        } else if self.model_state.merge_picker == Some(picker) {
            let choice = destinations(ui, &v.branches, source, &mut self.model_state.merge_filter);
            if !menu || can_delete {
                ui.separator();
            }
            choice
        } else {
            None
        };
        if menu && can_delete {
            delete = item(ui, "trash-2", "Delete branch…", false);
        }
        if chosen.is_some() || delete {
            self.model_state.merge_picker = None;
            if menu {
                ui.memory_mut(|m| m.close_popup());
            }
            if let Some(destination) = chosen {
                self.start_merge(source, destination);
            } else {
                self.start_branch_deletion(source);
            }
        }
    }

    pub(super) fn branch_tools(&mut self, ui: &mut Ui, v: &View) {
        ui.separator();
        ui.label(strong("Manage branches", 22.));
        if v.branches.len() > 1 {
            for branch in &v.branches {
                ui.push_id(branch, |ui| self.branch_actions(ui, v, branch, false));
            }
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
                                .on_hover_text(&label)
                        })
                        .inner
                        .clicked();
                });
            });
        if submit {
            let BranchReview { task, assistance } = *state;
            let trace = assistance.as_ref().map(|a| &a.trace);
            match task {
                Task::Merge { review, .. } if review.ready() => {
                    self.act(self.log.user_action("Merge branch", trace), move |b| {
                        check_permissions(assistance.as_ref())?;
                        let destination = review.heads.destination.clone();
                        let revision = b.merge_into(*review)?;
                        Ok(note(format!(
                            "Merged into {destination} · {}",
                            &revision[..8]
                        )))
                    });
                }
                Task::Merge { review, .. } => self.act(
                    self.log.user_action("Preview merge resolutions", trace),
                    move |b| {
                        check_permissions(assistance.as_ref())?;
                        Task::merge(b.resolve_merge(*review)?, assistance)
                    },
                ),
                Task::Delete { review, typed } => {
                    self.act(self.log.user_action("Delete branch", trace), move |b| {
                        check_permissions(assistance.as_ref())?;
                        b.writable()?;
                        b.project.delete_branch(&review, &typed)?;
                        Ok(note("Branch deleted. Restore it from History tools."))
                    })
                }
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
                .user_action(
                    "Cancel branch review",
                    state.assistance.as_ref().map(|a| &a.trace),
                )
                .cancel("No branch changes applied");
        } else {
            self.model_state.branch_review = Some(state);
        }
    }
}
