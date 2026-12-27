use super::*;
use crate::assistant::Intent;
use anyhow::ensure;
use assist::policy::Policy;

#[derive(Clone)]
pub(super) struct Saved {
    base: crate::review::Base,
    before: String,
    source: Option<String>,
    tip: String,
    request_intent: Intent,
}

impl Saved {
    pub(super) fn stage(
        b: &mut Bench,
        mut review: Review,
        direct: bool,
        request_intent: Intent,
    ) -> Result<Self> {
        ensure!(
            review.branch.is_none(),
            "Request a new preview for this draft."
        );
        b.check_review(&review)?;
        Policy::write_allowed(request_intent)?;
        Policy::write_allowed(Intent::History)?;
        Policy::write_allowed(Intent::Design)?;
        ensure!(
            !direct || Policy::direct_allowed(Intent::Design)?,
            "Enable Execute for Model edits in Advanced AI."
        );
        review.next.validate()?;
        ensure!(
            b.design.bytes()? != review.next.bytes()?,
            "These values are already applied"
        );
        for scene in review.next.plates().filter(|s| !s.parts.is_empty()) {
            if let Some(error) = review.next.check_plate(scene).errors.first() {
                anyhow::bail!("Review required · {error}");
            }
        }
        let id = uuid::Uuid::new_v4().simple().to_string();
        let id = &id[..8];
        let destination = b.project.branch()?;
        let source = (!direct).then(|| format!("ai-{id}"));
        let before = if b.project.draft()?.is_some() {
            b.commit(&format!("[AI {id}] Protect manual draft"))?
        } else {
            b.project.head()?
        };
        if let Some(name) = &source {
            b.fork_current(name, None)?;
        }
        let result = (|| -> Result<String> {
            review.base = b.base()?;
            let title = review
                .title
                .lines()
                .next()
                .unwrap_or("Assistant edit")
                .chars()
                .take(100)
                .collect::<String>();
            b.accept(review)?;
            b.commit(&format!("[AI {id}] {title}"))
        })();
        if source.is_some() {
            b.switch_branch(&destination)?;
        }
        Ok(Self {
            base: b.base()?,
            before,
            source,
            tip: result?,
            request_intent,
        })
    }

    fn finish(self, b: &mut Bench, action: Action) -> Result<Notice> {
        ensure!(
            self.base.matches_view(&b.base()?, &b.design)?,
            "The project changed. Open the review from history."
        );
        Policy::write_allowed(Intent::History)?;
        if let Some(branch) = self.source {
            let current = b.project.preview_delete_branch(&branch)?;
            ensure!(current.tip == self.tip, "Review the latest changes first.");
            match action {
                Action::Merge => {
                    Policy::write_allowed(self.request_intent)?;
                    Policy::write_allowed(Intent::Design)?;
                    b.project
                        .merge_assistant_review(&branch, &self.before, &self.tip)?;
                    b.reload()?;
                    Ok(note("Merged reviewed checkpoints"))
                }
                Action::Revise => {
                    b.switch_branch(&branch)?;
                    Ok(Notice {
                        destination: Some(Panel::Assistant),
                        ..note("Describe the revision on the review branch.")
                    })
                }
                Action::Discard => {
                    b.project.delete_branch(&current, &branch)?;
                    Ok(note(
                        "Review discarded. The branch is available in deleted history.",
                    ))
                }
            }
        } else {
            Policy::write_allowed(Intent::Design)?;
            ensure!(
                b.project.head()? == self.tip,
                "The direct edit is no longer the latest checkpoint."
            );
            let restore = b.restore_preview(&self.before)?;
            b.accept(restore)?;
            b.commit("Undo direct assistant edit")?;
            Ok(note("Direct edit undone"))
        }
    }
}
enum Action {
    Merge,
    Revise,
    Discard,
}

impl App {
    pub(super) fn review_window(&mut self, ctx: &egui::Context) {
        let Some(saved) = self.saved_edit.as_ref() else {
            return;
        };
        let mut selected = None;
        let mut close = false;
        egui::Window::new("Assistant checkpoints")
            .resizable(false)
            .show(ctx, |ui| {
                ui.add_enabled_ui(!self.busy, |ui| {
                    if let Some(branch) = &saved.source {
                        ui.label(format!("{} → {}", branch, saved.base.branch));
                        if ui.button("Merge changes").clicked() {
                            selected = Some(Action::Merge);
                        }
                        if ui.button("Request revision").clicked() {
                            selected = Some(Action::Revise);
                        }
                        if ui.button("Discard changes").clicked() {
                            selected = Some(Action::Discard);
                        }
                    } else if ui.button("Undo direct edit").clicked() {
                        selected = Some(Action::Discard);
                    }
                    close = ui.button("Keep in history").clicked();
                });
            });
        if let Some(action) = selected {
            let saved = self.saved_edit.take().unwrap();
            self.act("Review assistant checkpoints", move |b| {
                saved.finish(b, action)
            });
        } else if close {
            self.saved_edit = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn review_retains_manual_work_and_merges_only_exact_heads() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let mut bench = Bench::create(&temp.path().join("test"), false, temp.path())?;
        let mut d = bench.design.clone();
        d.wall_speed = 33.;
        bench.draft(d.clone())?;
        d.wall_speed = 42.;
        let r = Review::new(&bench, "Adjust speed", d)?;
        let saved = Saved::stage(&mut bench, r, false, Intent::Auto)?;
        assert_eq!(bench.design.wall_speed, 33.);
        let replay = saved.clone();
        saved.finish(&mut bench, Action::Merge)?;
        assert_eq!(bench.design.wall_speed, 42.);
        assert!(replay.finish(&mut bench, Action::Merge).is_err());
        Ok(())
    }

    #[test]
    fn rejected_proposals_leave_the_manual_draft_and_branches_untouched() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let mut b = Bench::create(&temp.path().join("review"), false, temp.path())?;
        let mut d = b.design.clone();
        d.wall_speed = 33.;
        b.draft(d.clone())?;
        let before = b.base()?;
        let bytes = b.project.draft()?;
        let branches = b.project.branches()?;
        let identical = Review::new(&b, "No change", d.clone())?;
        assert!(Saved::stage(&mut b, identical, false, Intent::Auto).is_err());
        d.wall_speed = 42.;
        let mut stale = Review::new(&b, "Unavailable color", d)?;
        stale.require_stock(["removed".to_owned()]);
        assert!(Saved::stage(&mut b, stale, false, Intent::Auto).is_err());
        assert!(before == b.base()?);
        assert_eq!(bytes, b.project.draft()?);
        assert_eq!(branches, b.project.branches()?);
        Ok(())
    }
}
