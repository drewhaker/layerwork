use super::*;
use std::time::{SystemTime, UNIX_EPOCH};

fn age(now: u64, then: u64) -> String {
    let seconds = now.saturating_sub(then);
    if seconds < 60 {
        return "just now".into();
    }
    let (period, unit) = if seconds < 3600 {
        (60, "min")
    } else if seconds < 86400 {
        (3600, "h")
    } else if seconds < 86400 * 365 {
        (86400, "d")
    } else {
        (86400 * 365, "y")
    };
    format!("{} {unit} ago", seconds / period)
}

fn block(ui: &mut Ui, h: f32) -> Rect {
    ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover())
        .0
}
fn line(ui: &mut Ui) {
    let r = block(ui, 1.5);
    rule(ui, r.left_center(), r.right_center());
}
fn section(ui: &mut Ui, label: &str, icon: &str, expanded: bool, add: bool) -> bool {
    let r = block(ui, 56.);
    let x = if expanded { 38. } else { 0. };
    if expanded {
        paint_icon(ui, r.left_center() + vec2(15., 0.), icon, 25., INK);
    }
    text(
        ui,
        rect(r, x, 0., r.width() - x - 44., 56.),
        Align::Min,
        label,
        bold(22.),
        INK,
    );
    if expanded && !add && icon == "layers" {
        let more = hit(
            ui,
            "commit tools",
            rect(r, r.width() - 44., 6., 44., 44.),
            "History tools",
        );
        more_icon(ui, &more);
        return more.on_hover_text("History tools").clicked();
    }
    if add {
        let plus = hit(
            ui,
            ("add", label),
            rect(r, r.width() - 38., 10., 36., 36.),
            &format!("Add to {label}"),
        );
        surface(ui, &plus, false);
        paint_icon(ui, plus.rect.center(), "plus", 22., INK);
        return plus.clicked();
    }
    false
}

fn more_icon(ui: &Ui, r: &egui::Response) {
    if r.hovered() || r.has_focus() {
        ui.painter()
            .rect_filled(r.rect.shrink(3.), 7, crate::skin::HOVER);
    }
    paint_icon(ui, r.rect.center(), "ellipsis", 24., INK);
}

fn target(row: Rect, expanded: bool) -> Rect {
    if expanded {
        row.with_max_x(row.right() - 44.)
    } else {
        row
    }
}

impl App {
    fn entry_actions(&mut self, ui: &Ui, row: Rect, v: &View, rev: String, title: &str) {
        let cell = Rect::from_center_size(row.right_center() - vec2(22., 0.), vec2(44., 42.));
        let button = hit(
            ui,
            ("ref menu", &rev),
            cell,
            &format!("Actions for {title}"),
        );
        // In the compact tree, show the active branch check until the
        // branch gets pointer or keyboard focus. The same menu stays
        // reachable by touch, right-click and keyboard in both layouts.
        let compact_current = rev.strip_prefix("refs/heads/") == Some(v.branch.as_str())
            && !self.model_state.expanded
            && self.panel != Panel::History
            && self.model_state.past.is_none();
        if compact_current && !ui.rect_contains_pointer(row) && !button.has_focus() {
            paint_icon(ui, cell.center(), "check", 25., ACTION);
        } else {
            more_icon(ui, &button);
        }
        if button.clicked() {
            self.model_state.merge_picker = None;
        }
        widgets::expandable_popup(ui, &button, 270., |ui| {
            if let Some(name) = rev
                .strip_prefix("refs/heads/")
                .filter(|_| !v.readonly && v.branches.len() > 1)
            {
                self.branch_actions(ui, v, name, true);
                ui.separator();
            }
            if item(ui, "eye", "View checkpoint", false) {
                ui.memory_mut(|m| m.close_popup());
                self.view_checkpoint(rev.clone(), v.design.plate());
            }
            for (label, icon, dialog) in [
                ("Create branch here", "git-branch", Dialog::Branch),
                ("Add tag here", "tag", Dialog::Tag),
                ("Compare or restore", "history", Dialog::History),
            ] {
                if item(ui, icon, label, false) && !self.pending_preview() {
                    ui.memory_mut(|m| m.close_popup());
                    self.open_editor(dialog);
                    self.comparison = None;
                    self.revision = projects::checkpoint::Choice::Saved {
                        rev: rev.clone(),
                        title: title.to_owned(),
                    };
                }
            }
        });
    }

    pub(super) fn view_checkpoint(&mut self, revision: String, plate: usize) {
        if self.pending_preview() {
            return;
        }
        self.act("Inspect historical checkpoint", move |b| {
            let rev = b.project.resolve(&revision)?;
            let mut design = Design::read_supported(&b.project.scene(&rev)?)?;
            design.select(plate.min(design.count()))?;
            Ok(Notice {
                past: Some(Past::new(rev, design)?),
                ..Default::default()
            })
        });
    }
    pub(in crate::desktop) fn latest(&mut self, v: &View) {
        if self.pending_preview() {
            return;
        }
        self.model_state.past = None;
        self.revision = Default::default();
        self.model_state.expanded = false;
        self.selected = initial(&v.design);
        self.camera.fit_parts();
        if self.panel == Panel::History {
            self.panel = Panel::Model;
        }
    }

    pub(super) fn history(&mut self, ui: &mut Ui, v: &View) {
        let source = self.revision.value().to_owned();
        self.revision.field(ui, v);
        if self.revision.value() != source {
            self.comparison = None;
        }
        ui.add_space(3.);
        self.compare_ui(ui, v);
        ui.add_space(5.);
        ui.separator();
        ui.add_space(5.);
        let width = ui.available_width();
        let wide = width >= 567.;
        let size = if wide { (width - 20.) / 3. } else { width };
        let mut actions = |ui: &mut Ui| {
            if action(ui, "View checkpoint", "eye", size, 46., false).clicked() {
                self.view_checkpoint(self.revision.value().to_owned(), v.design.plate());
            }
            for (label, icon, d) in [
                ("Create branch", "git-branch", Dialog::Branch),
                ("Add tag", "tag", Dialog::Tag),
            ] {
                if action(ui, label, icon, size, 46., false).clicked() {
                    let target = std::mem::take(&mut self.revision);
                    self.open_editor(d);
                    self.revision = target;
                }
            }
        };
        if wide {
            ui.horizontal(actions);
        } else {
            actions(ui);
        }
        ui.add_space(5.);
        ui.separator();
        ui.add_space(5.);
        ui.label(strong("Working branch", 22.));
        let (field, _) = ui.allocate_exact_size(vec2(width, 47.), Sense::hover());
        let r = hit(ui, "working branch", field, "Switch branch");
        surface(ui, &r, false);
        paint_icon(
            ui,
            field.left_center() + vec2(25., 0.),
            "git-branch",
            24.,
            ACTION,
        );
        text(
            ui,
            rect(field, 50., 0., width - 94., 47.),
            Align::Min,
            &v.branch,
            bold(19.),
            INK,
        );
        paint_icon(
            ui,
            field.right_center() - vec2(22., 0.),
            "chevron-down",
            23.,
            INK,
        );
        popup(ui, &r, width - 16., |ui| {
            for branch in &v.branches {
                if item(ui, "git-branch", branch, *branch == v.branch) {
                    self.choose_branch(v, branch);
                }
            }
        });
        if v.dirty {
            ui.label(
                "This branch has a saved draft. Save a checkpoint to include it in a new branch.",
            );
            let stacked = width < 461.;
            let size = if stacked { width } else { (width - 10.) / 2. };
            let mut draft = |ui: &mut Ui| {
                if action(ui, "Save checkpoint", "bookmark", size, 46., true).clicked() {
                    self.open_editor(Dialog::Checkpoint);
                }
                if action(ui, "Discard draft…", "trash-2", size, 46., false).clicked() {
                    self.open_editor(Dialog::Discard);
                }
            };
            if stacked {
                draft(ui);
            } else {
                ui.horizontal(draft);
            }
        }
        if !v.readonly {
            self.branch_tools(ui, v);
        }
    }

    pub(super) fn past_info(&mut self, ui: &mut Ui, v: &View) {
        let Some(past) = &self.model_state.past else {
            return;
        };
        let rev = past.rev.clone();
        ui.label(strong("Checkpoint", 27.));
        if let Some(c) = v.history.iter().find(|c| c.id == rev) {
            ui.label(strong(&c.title, 22.));
        }
        ui.weak(format!(
            "{} · Plate {} of {} · Read only",
            &rev[..8],
            past.design.plate(),
            past.design.count()
        ));
        if let Some(part) = past.design.scene.parts.get(self.selected) {
            ui.label(format!(
                "{}  ·  Plate {}",
                name(&part.name),
                past.design.plate()
            ));
        }
        ui.separator();
        ui.label(strong("History tools", 23.));
        for (label, icon, d) in [
            ("Create branch", "git-branch", Dialog::Branch),
            ("Add tag", "tag", Dialog::Tag),
            ("Compare or restore", "history", Dialog::History),
        ] {
            if action(ui, label, icon, ui.available_width(), 46., false).clicked() {
                self.open_editor(d);
            }
        }
        if action(
            ui,
            "Back to latest",
            "rotate-ccw",
            ui.available_width(),
            49.,
            true,
        )
        .clicked()
        {
            self.latest(v);
        }
    }

    pub(super) fn timeline(&mut self, ui: &mut Ui, v: &View, expanded: bool) {
        let bounds = ui.max_rect().shrink2(vec2(16., 0.));
        let mut col = zone(ui, "clock", bounds);
        col.spacing_mut().item_spacing.y = 0.;
        let title = block(&mut col, 60.);
        let h = if expanded { 27. } else { 25. };
        let r = hit(&col, "history actions", title, "Project history");
        text(&col, title, Align::Min, "Project history", bold(h), INK);
        if expanded || r.hovered() || r.has_focus() {
            paint_icon(
                &col,
                title.right_center() - vec2(15., 0.),
                "ellipsis",
                25.,
                INK,
            );
        }
        popup(&col, &r, 249., |ui| {
            if item(ui, "history", "History tools", false) {
                self.open_editor(Dialog::History);
            }
            if item(ui, "bookmark", "Save checkpoint", false) {
                self.open_editor(Dialog::Checkpoint);
            }
            if item(ui, "git-branch", "Create branch", false) {
                self.open_editor(Dialog::Branch);
            }
            if item(ui, "tag", "Add tag", false) {
                self.open_editor(Dialog::Tag);
            }
            if item(
                ui,
                "panel-left",
                if expanded {
                    "Simplify history"
                } else {
                    "Expand history"
                },
                false,
            ) {
                self.model_state.expanded = !expanded;
                if expanded && self.panel == Panel::History {
                    self.panel = Panel::Model;
                }
            }
        });
        let tabs = block(&mut col, 44.);
        let width = tabs.width() / 3.;
        for (i, label) in ["Timeline", "Graph", "Compare"].into_iter().enumerate() {
            let area = rect(tabs, i as f32 * width, 0., width, tabs.height());
            let tab = hit(&col, ("history tab", i), area, label);
            let active = i == usize::from(self.model_state.graph);
            if active || tab.hovered() || tab.has_focus() {
                col.painter().rect_filled(
                    area.shrink2(vec2(0., 4.)),
                    6,
                    if active { SELECTED } else { crate::skin::HOVER },
                );
            }
            text(
                &col,
                area,
                Align::Center,
                label,
                bold(if width < 68. { 14. } else { 16. }),
                if active { ACTION } else { INK },
            );
            if tab.clicked() {
                if i == 2 {
                    self.open_editor(Dialog::History);
                } else {
                    self.model_state.graph = i == 1;
                }
            }
        }
        line(&mut col);
        if self.model_state.graph {
            egui::ScrollArea::vertical()
                .id_salt("history-graph")
                .show(&mut col, |ui| self.branch_graph(ui, v));
            return;
        }
        egui::ScrollArea::vertical()
            .id_salt("tree")
            .show(&mut col, |ui| {
                ui.spacing_mut().item_spacing.y = 0.;
                if section(ui, "Branches", "git-branch", expanded, true) {
                    self.open_editor(Dialog::Branch);
                }
                let mut branches = v.branches.iter().collect::<Vec<_>>();
                branches.sort_by_key(|b| *b != "main");
                let child = expanded && branches.first().is_some_and(|b| *b == "main");
                for (i, branch) in branches.iter().enumerate() {
                    if child && i > 0 && self.model_state.branches_folded {
                        break;
                    }
                    let row = block(ui, if expanded { 45. } else { 47. });
                    if child && i == 0 && branches.len() > 1 {
                        let r = hit(
                            ui,
                            "fold branches",
                            rect(row, 0., 0., 30., 45.),
                            "Show or hide branches",
                        );
                        let icon = if self.model_state.branches_folded {
                            "chevron-right"
                        } else {
                            "chevron-down"
                        };
                        paint_icon(
                            ui,
                            r.rect.center(),
                            icon,
                            20.,
                            if r.has_focus() || r.hovered() {
                                ACTION
                            } else {
                                INK
                            },
                        );
                        if r.clicked() {
                            self.model_state.branches_folded ^= true;
                        }
                    }
                    let indent = if child && i > 0 {
                        42.
                    } else if expanded {
                        30.
                    } else {
                        0.
                    };
                    if child && i > 0 {
                        let p = row.left_center() + vec2(16., 0.);
                        let shift = if i + 1 == branches.len() { 0. } else { 24. };
                        rule(ui, p - vec2(0., 24.), p + vec2(0., shift));
                        rule(ui, p, p + vec2(19., 0.));
                    }
                    let tile = rect(row, indent, 2., row.width() - indent, 42.);
                    let r = hit(ui, ("branch", branch), target(tile, true), branch);
                    let selected = **branch == v.branch;
                    if selected || r.hovered() || r.has_focus() {
                        ui.painter().rect_filled(
                            tile,
                            8,
                            if selected {
                                SELECTED
                            } else {
                                crate::skin::HOVER
                            },
                        );
                    }
                    paint_icon(
                        ui,
                        tile.left_center() + vec2(22., 0.),
                        "git-branch",
                        25.,
                        if selected { ACTION } else { INK },
                    );
                    text(
                        ui,
                        rect(tile, 46., 0., tile.width() - 92., 42.),
                        Align::Min,
                        branch,
                        if selected { bold(20.) } else { regular(20.) },
                        INK,
                    );
                    let rev = format!("refs/heads/{branch}");
                    self.entry_actions(ui, tile, v, rev.clone(), branch);
                    // Open after drawing the menu, so the click outside the
                    // ellipsis doesn't close it in the same frame.
                    if r.secondary_clicked() {
                        self.model_state.merge_picker = None;
                        let id = ui.make_persistent_id(("ref menu", &rev)).with("choices");
                        ui.memory_mut(|m| m.open_popup(id));
                        ui.ctx().request_repaint();
                    }
                    if r.on_hover_text(*branch).clicked() {
                        if selected {
                            self.latest(v);
                        } else {
                            self.choose_branch(v, branch);
                        }
                    }
                }
                ui.add_space(20.);
                line(ui);
                if section(ui, "Tags", "tag", expanded, expanded) {
                    self.open_editor(Dialog::Tag);
                }
                if v.tags.is_empty() {
                    let row = block(ui, 34.);
                    let r = hit(ui, "add tag", row, "Add tag");
                    text(ui, row, Align::Min, "+  Add tag", regular(18.), ACTION);
                    if r.clicked() {
                        self.open_editor(Dialog::Tag);
                    }
                }
                for tag in &v.tags {
                    let row = block(ui, 43.);
                    let r = hit(ui, ("tag", tag), target(row, expanded), tag);
                    if expanded {
                        paint_icon(
                            ui,
                            row.left_center() + vec2(16., 0.),
                            "chevron-down",
                            20.,
                            INK,
                        );
                        paint_icon(ui, row.left_center() + vec2(52., 0.), "tag", 22., INK);
                        text(
                            ui,
                            rect(row, 73., 0., row.width() - 118., 43.),
                            Align::Min,
                            tag,
                            regular(19.),
                            if r.has_focus() || r.hovered() {
                                ACTION
                            } else {
                                INK
                            },
                        );
                        self.entry_actions(ui, row, v, format!("refs/tags/{tag}"), tag);
                    } else {
                        let w = ui
                            .fonts(|f| {
                                f.layout_no_wrap(tag.clone(), regular(18.), INK).size().x + 24.
                            })
                            .min(row.width() - 43.);
                        let chip = rect(row, 39., 4., w, 32.);
                        paint_icon(ui, row.left_center() + vec2(18., -1.), "tag", 23., INK);
                        ui.painter().rect_filled(
                            chip,
                            8,
                            if r.hovered() || r.has_focus() {
                                crate::skin::HOVER
                            } else {
                                SELECTED
                            },
                        );
                        text(
                            ui,
                            chip.shrink2(vec2(8., 0.)),
                            Align::Center,
                            tag,
                            regular(18.),
                            INK,
                        );
                    }
                    if r.on_hover_text(tag).clicked() {
                        self.view_checkpoint(format!("refs/tags/{tag}"), v.design.plate());
                    }
                }
                ui.add_space(if expanded { 28. } else { 14. });
                line(ui);
                if section(ui, "Commits", "layers", expanded, false) {
                    self.open_editor(Dialog::History);
                }
                if expanded {
                    ui.add_space(6.);
                }
                let now = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_secs();
                if ui.is_visible() {
                    ui.ctx()
                        .request_repaint_after(std::time::Duration::from_secs(60));
                }
                let selected = self
                    .model_state
                    .past
                    .as_ref()
                    .map_or_else(|| v.head.clone(), |p| p.rev.clone());
                let mut groups = BTreeMap::new();
                for c in &v.history {
                    if let Some(id) = layerwork_storage::request_id(&c.title) {
                        *groups.entry(id).or_insert(0usize) += 1;
                    }
                }
                let mut shown = std::collections::BTreeSet::new();
                for (i, c) in v.history.iter().enumerate() {
                    let request = layerwork_storage::request_id(&c.title);
                    if let Some(id) = request.filter(|id| groups[id] > 1) {
                        if shown.insert(id) {
                            let open = self.model_state.requests.contains(id);
                            let label = format!("AI {id} · {} steps", groups[id]);
                            let row = block(ui, 46.);
                            let r = hit(ui, ("request", id), row, &label);
                            ui.painter()
                                .rect_filled(row.shrink2(vec2(0., 3.)), 7, SELECTED);
                            paint_icon(
                                ui,
                                row.left_center() + vec2(15., 0.),
                                if open {
                                    "chevron-down"
                                } else {
                                    "chevron-right"
                                },
                                18.,
                                ACTION,
                            );
                            text(
                                ui,
                                rect(row, 29., 0., row.width() - 32., 46.),
                                Align::Min,
                                &label,
                                bold(16.),
                                ACTION,
                            );
                            if r.clicked() && !self.model_state.requests.remove(id) {
                                self.model_state.requests.insert(id.into());
                            }
                        }
                        if !self.model_state.requests.contains(id) {
                            continue;
                        }
                    }
                    let row = block(ui, if expanded { 103. } else { 73. });
                    if !ui.is_rect_visible(row.expand(4.)) {
                        continue;
                    }
                    let current = selected == c.id;
                    let r = hit(ui, ("checkpoint", &c.id), target(row, expanded), &c.title);
                    if current || r.hovered() || r.has_focus() {
                        ui.painter().rect_filled(
                            row.shrink2(vec2(0., 3.))
                                .with_min_x(row.left() + if expanded { 35. } else { 0. }),
                            8,
                            if current {
                                SELECTED
                            } else {
                                crate::skin::HOVER
                            },
                        );
                    }
                    let point = row.left_center() + vec2(17., if expanded { 0. } else { -10. });
                    if i > 0 {
                        ui.painter().vline(
                            point.x,
                            row.top() - 1. ..=point.y,
                            Stroke::new(
                                1.4,
                                if expanded && current {
                                    ACTION
                                } else {
                                    crate::skin::BORDER
                                },
                            ),
                        );
                    }
                    if i + 1 < v.history.len() {
                        ui.painter().vline(
                            point.x,
                            point.y..=row.bottom() + 1.,
                            Stroke::new(1.4, if current { ACTION } else { crate::skin::BORDER }),
                        );
                    }
                    ui.painter().circle(
                        point,
                        if current { 9. } else { 7.5 },
                        PAPER,
                        Stroke::new(2., if current { ACTION } else { MUTED }),
                    );
                    if current {
                        ui.painter()
                            .circle_filled(point, if expanded { 11. } else { 5.5 }, ACTION);
                    }
                    if expanded {
                        self.entry_actions(
                            ui,
                            row,
                            v,
                            c.id.clone(),
                            &format!("{} · {}", c.title, &c.id[..8]),
                        );
                    }
                    text(
                        ui,
                        rect(row, 48., 7., r.rect.width() - 54., 30.),
                        Align::Min,
                        if request.is_some() {
                            c.title
                                .split_once("] ")
                                .map_or(c.title.as_str(), |(_, title)| title)
                        } else {
                            &c.title
                        },
                        if current { bold(19.) } else { regular(19.) },
                        INK,
                    );
                    text(
                        ui,
                        rect(row, 49., 35., r.rect.width() - 54., 29.),
                        Align::Min,
                        &format!("{}  ·  {}", &c.id[..7], age(now, c.committed_at)),
                        regular(17.),
                        MUTED,
                    );
                    let node = v.graph.iter().find(|n| n.id == c.id);
                    if let Some(n) = node.filter(|_| expanded) {
                        text(
                            ui,
                            rect(row, 49., 64., r.rect.width() - 54., 26.),
                            Align::Min,
                            &format!("{} · {}", n.author, n.validation),
                            regular(16.),
                            MUTED,
                        );
                    }
                    let details =
                        node.map_or_else(|| format!("{}\n{}", c.title, c.id), graph::details);
                    if r.on_hover_text(details).clicked() {
                        if c.id == v.head && !v.dirty {
                            self.latest(v);
                        } else {
                            self.view_checkpoint(c.id.clone(), v.design.plate());
                        }
                    }
                }
                ui.add_space(20.);
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn recent_ages_are_read_from_immutable_commits() -> Result<()> {
        let data = tempfile::tempdir()?;
        let mut b = Bench::create(&data.path().join("Sample"), true, data.path())?;
        b.pins()?;
        let id = b.commit("Five pin sizes")?;
        let entry = b.project.timeline("HEAD")?.remove(0);
        assert_eq!(entry.id, id);
        assert_eq!(entry.title, "Five pin sizes");
        assert!(entry.committed_at > 0);
        assert_eq!(
            age(entry.committed_at + 7201, entry.committed_at),
            "2 h ago"
        );
        let original = b.project.resolve("refs/tags/v2-baseline")?;
        let old = Design::read_supported(&b.project.scene(&original)?)?;
        assert_eq!(old.scene.parts.len(), 1);
        assert_eq!(initial(&b.design), 2);
        assert_eq!(b.project.head()?, id);
        assert!(b.project.draft()?.is_none());
        Ok(())
    }
}
