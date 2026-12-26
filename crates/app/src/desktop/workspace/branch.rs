use super::*;

impl App {
    pub(super) fn branch_editor(&mut self, ui: &mut Ui, v: &View) -> bool {
        ui.label("Branch name");
        let field = ui.add(
            line(&mut self.ref_name, ui.available_width() - 28.)
                .hint_text("New branch")
                .margin(egui::Margin::symmetric(12, 2)),
        );
        if self.model_state.focus_name {
            field.request_focus();
            self.model_state.focus_name = false;
        }
        self.revision.field(ui, v);
        let rev = self.revision.value();
        // An explicit saved checkpoint stays pinned, even at the tip.
        let current = rev == "HEAD"
            || rev == v.branch
            || rev.strip_prefix("refs/heads/") == Some(v.branch.as_str());
        let save = current && v.dirty;
        let name = self.ref_name.trim();
        let used = v.branches.iter().chain(&v.tags).any(|n| n == name);
        if used {
            ui.colored_label(
                ui.visuals().error_fg_color,
                "A branch or tag already uses that name.",
            );
        }
        let title = if save {
            let dest = if name.is_empty() {
                "the new branch"
            } else {
                name
            };
            ui.add_space(8.);
            ui.label(strong(&format!("Save a checkpoint on {}?", v.branch), 20.));
            ui.label(format!("Save your changes to every plate on {} before opening {dest}. Both branches will start with the same parts and colors.",v.branch));
            ui.add(
                line(
                    &mut self.model_state.branch_message,
                    ui.available_width() - 28.,
                )
                .hint_text("Checkpoint message (optional)")
                .margin(egui::Margin::symmetric(12, 2)),
            );
            "Save checkpoint and create branch"
        } else {
            ui.label(
                "The new branch will contain every plate and part at the selected checkpoint.",
            );
            if v.dirty {
                ui.weak(format!("Your draft stays on {}.", v.branch));
            }
            "Create branch"
        };
        let enabled = !name.is_empty() && !used;
        let caption = if save && ui.available_width() < 400. {
            "Save and branch"
        } else {
            title
        };
        let submit = ui
            .add_enabled_ui(enabled, |ui| {
                action(ui, caption, "git-branch", ui.available_width(), 48., true)
            })
            .inner;
        if ui.button("Cancel").clicked() {
            return true;
        }
        // Enter in the name field must not implicitly approve a commit.
        let enter = !save && field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if !enabled || !(submit.clicked() || enter) {
            return false;
        }
        let name = name.to_owned();
        let rev = rev.to_owned();
        let message = save.then(|| {
            let entry = self.model_state.branch_message.trim();
            if entry.is_empty() {
                format!("Before branching to {name}")
            } else {
                entry.to_owned()
            }
        });
        let base = v.base.clone();
        self.act(title, move |b| {
            anyhow::ensure!(
                b.base()? == base,
                "The project changed. Review the branch again."
            );
            if current {
                b.fork_current(&name, message.as_deref())?;
            } else {
                b.project.fork(&name, &rev)?;
                b.reload()?;
            }
            Ok(note(if b.design.count() == 1 {
                format!("Created branch {name}")
            } else {
                format!("Created {name} with all {} plates", b.design.count())
            }))
        });
        true
    }
}
