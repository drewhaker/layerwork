//! Name-based checkpoint selection. A source is only opened on the worker,
//! while its history is loaded or an independent copy is made.
use super::*;
use crate::desktop::widgets::{item, popup};
use egui::Rect;
use layerwork_storage::{Checkpoint, Project};

pub(in crate::desktop) struct Source {
    pub row: ProjectRecord,
    branches: Vec<String>,
    tags: Vec<String>,
    history: Vec<Checkpoint>,
}

impl Source {
    pub(in crate::desktop) fn read(row: ProjectRecord) -> Result<Self> {
        let project = Project::open_listed(&row)?;
        Ok(Self {
            row,
            branches: project.branches()?,
            tags: project.tags()?,
            history: project.timeline("HEAD")?,
        })
    }
}

#[derive(Default)]
pub(in crate::desktop) enum Choice {
    #[default]
    Latest,
    Saved {
        title: String,
        rev: String,
    },
    Enter(String),
}

impl Choice {
    pub(in crate::desktop) fn at(rev: &str, current: &View) -> Self {
        let short = rev.get(..8).unwrap_or(rev);
        let title = current
            .history
            .iter()
            .find(|entry| entry.id == rev)
            .map_or_else(
                || format!("Checkpoint · {short}"),
                |c| format!("{} · {short}", c.title),
            );
        Self::Saved {
            rev: rev.to_owned(),
            title,
        }
    }

    pub(in crate::desktop) fn field(&mut self, ui: &mut Ui, current: &View) {
        ui.label("From checkpoint, branch or tag");
        let (field, _) = ui.allocate_exact_size(vec2(ui.available_width(), 47.), Sense::hover());
        self.picker(ui, field, None, Some(current));
    }

    pub(in crate::desktop) fn value(&self) -> &str {
        match self {
            Self::Latest => "HEAD",
            Self::Saved { rev, .. } | Self::Enter(rev) => rev.trim(),
        }
    }

    pub(in crate::desktop) fn picker(
        &mut self,
        ui: &mut Ui,
        field: Rect,
        source: Option<&Source>,
        current: Option<&View>,
    ) {
        let (branches, tags, history) = match (source, current) {
            (Some(s), _) => (&s.branches, &s.tags, &s.history),
            (_, Some(v)) => (&v.branches, &v.tags, &v.history),
            _ => {
                text(
                    ui,
                    field,
                    Align::Center,
                    "Choose a project first",
                    regular(18.),
                    MUTED,
                );
                return;
            }
        };
        let (rect_for_menu, title) = match self {
            Self::Latest => (field, "Latest checkpoint"),
            Self::Saved { title, .. } => (field, title.as_str()),
            Self::Enter(rev) => {
                let width = field.width() - 54.;
                let entry = rect(field, 0., 0., width, field.height());
                let mut row = zone(ui, "enter revision", entry.expand(1.));
                row.put(
                    entry,
                    line(rev, width).hint_text("Branch, tag or checkpoint"),
                );
                (rect(field, width + 7., 0., 47., field.height()), "")
            }
        };
        let r = hit(ui, "choose revision", rect_for_menu, "Choose a checkpoint");
        surface(ui, &r, false);
        text(
            ui,
            rect(field, 15., 0., field.width() - 57., field.height()),
            Align::Min,
            title,
            regular(19.),
            INK,
        );
        paint_icon(
            ui,
            r.rect.right_center() - vec2(23., 0.),
            "chevron-down",
            23.,
            INK,
        );
        popup(ui, &r, field.width() - 16., |ui| {
            if item(
                ui,
                "history",
                "Latest checkpoint",
                matches!(self, Self::Latest),
            ) {
                *self = Self::Latest;
            }
            for (icon, prefix, names) in [("git-branch", "heads", branches), ("tag", "tags", tags)]
            {
                for name in names {
                    let rev = format!("refs/{prefix}/{name}");
                    if item(ui, icon, name, self.value() == rev) {
                        *self = Self::Saved {
                            title: name.clone(),
                            rev,
                        };
                    }
                }
            }
            ui.separator();
            for c in history {
                let title = format!("{} · {}", c.title, &c.id[..7]);
                if item(ui, "git-commit-horizontal", &title, self.value() == c.id) {
                    *self = Self::Saved {
                        title,
                        rev: c.id.clone(),
                    };
                }
            }
            ui.separator();
            if item(
                ui,
                "pencil",
                "Enter a revision…",
                matches!(self, Self::Enter(_)),
            ) {
                *self = Self::Enter(String::new());
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opening_a_reused_folder_does_not_touch_the_replacement() -> Result<()> {
        let t = tempfile::tempdir()?;
        let dest = t.path().join("Projects");
        let data = t.path().join("data");
        let original = managed::create(&dest, "Tea", Printer::A1, false, &data)?;
        let row = original.lib.recent_projects()?.remove(0);
        drop(original);
        std::fs::rename(&row.root, dest.join("Moved"))?;
        let replacement = managed::create(&dest, "Tea", Printer::A1, false, &data)?;
        assert_ne!(replacement.project.id(), row.id);
        drop(replacement);
        let lock = row.root.join(".git/layerwork/editor.lock");
        std::fs::remove_file(&lock)?;
        assert!(Project::open_listed(&row).is_err());
        assert!(!lock.exists());
        Ok(())
    }

    #[test]
    fn listing_a_copy_source_releases_its_lock_and_checks_its_identity() -> Result<()> {
        let t = tempfile::tempdir()?;
        let dest = t.path().join("Projects");
        let data = t.path().join("data");
        let original = managed::create(&dest, "Rack", Printer::A1, true, &data)?;
        let mut row = original.lib.recent_projects()?.remove(0);
        let head = original.project.head()?;
        drop(original);
        let source = Source::read(row.clone())?;
        assert!(source.branches.iter().any(|b| b == "pivot-pin"));
        assert!(source.tags.iter().any(|t| t == "v2-baseline"));
        assert_eq!(source.history[0].id, head);
        let original = Project::open_listed(&row)?;
        let chosen = &source.history[1];
        let choice = Choice::Saved {
            title: chosen.title.clone(),
            rev: chosen.id.clone(),
        };
        let copied = managed::duplicate(&original, &dest, "Rack copy", choice.value(), &data)?;
        assert_eq!(copied.project.scene("HEAD")?, original.scene(&chosen.id)?);
        assert_eq!(original.head()?, head);
        drop(original);
        row.id = uuid::Uuid::new_v4().to_string();
        assert!(Project::open_listed(&row).is_err());
        Ok(())
    }
}
