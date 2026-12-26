//! Chat belongs to the project. Keep the live composer separate from a
//! saved checkpoint and bind any action to the snapshot it came from.
use super::*;
use crate::{
    assistant::HistoryPlan,
    desktop::widgets::{hit, preview_action, rect, rule, text},
    skin::{action, bold, paint_icon, regular, LINE, MUTED, PAPER, SELECTED},
};
use egui::{vec2, Align, Color32, Rect, Sense, Stroke, StrokeKind, Ui};

impl Assistant {
    pub(super) fn checkpoint_changed(&mut self, past: Option<&workspace::Past>) {
        let next = past.map(|p| (p.rev.clone(), p.design.plate()));
        if next == self.checkpoint {
            return;
        }
        if let (Some((old, _)), Some((new, _))) = (&self.checkpoint, &next) {
            if old == new {
                self.checkpoint = next;
                return;
            }
        }
        if let Some(f) = &self.flight {
            if f.label == "Waiting for ChatGPT" {
                f.cancel.store(true, Ordering::Release);
            }
        }
        if self.checkpoint.is_none() {
            self.live_input = Some(std::mem::take(&mut self.input));
        }
        self.checkpoint = next;
        if self.checkpoint.is_some() {
            self.choose_intent(Intent::History);
        } else {
            self.invalidate();
            self.input = self.live_input.take().unwrap_or_default();
        }
    }
}

fn panel(ui: &Ui, r: Rect) {
    ui.painter()
        .rect(r, 12, PAPER, Stroke::new(1.2, LINE), StrokeKind::Inside);
}

/// Always show the actual names from the validated operation. Free-form
/// model prose stays in the full approval sheet alongside the consequences.
pub(super) fn plan(
    ui: &mut Ui,
    logo: &egui::TextureHandle,
    proposal: HistoryPlan<'_>,
    draft: bool,
) -> bool {
    let w = ui.available_width();
    let narrow = w < 338.;
    let gutter = if narrow { 38. } else { 56. };
    let mut fields = vec![];
    if let Some(branch) = proposal.branch {
        fields.push(("git-branch", "Create branch", branch));
    }
    if let Some(tag) = proposal.tag {
        fields.push(("tag", "Add tag", tag));
    }
    fields.push((
        "git-commit-horizontal",
        "From",
        if draft {
            "Draft"
        } else {
            &proposal.revision[..8]
        },
    ));
    let h = 47. * fields.len() as f32 + 7.;
    let (row, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
    let card = rect(row, gutter, 0., w - gutter, h);
    panel(ui, card);
    ui.painter().image(
        logo.id(),
        rect(row, 5., 5., gutter - 12., gutter - 12.),
        Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
        PAPER,
    );
    let left = if narrow { 125. } else { 0.59 * card.width() };
    for (i, (symbol, name, value)) in fields.iter().enumerate() {
        let row = rect(card, 3., 3. + i as f32 * 47., card.width() - 6., 47.);
        if i > 0 {
            rule(
                ui,
                row.left_top() + vec2(9., 0.),
                row.right_top() - vec2(9., 0.),
            );
        }
        paint_icon(
            ui,
            row.left_center() + vec2(if narrow { 13. } else { 26. }, 0.),
            symbol,
            if narrow { 17. } else { 22. },
            INK,
        );
        let x = if narrow { 26. } else { 54. };
        text(
            ui,
            rect(row, x, 0., left - x - 4., 47.),
            Align::Min,
            name,
            regular(if narrow { 15. } else { 18.5 }),
            INK,
        );
        let width = ui.fonts(|f| {
            f.layout_no_wrap((*value).to_owned(), bold(17.), INK)
                .size()
                .x
        }) + 21.;
        let badge = rect(row, left, 7., width.min(row.width() - left - 6.), 32.);
        ui.painter().rect_filled(
            badge,
            8,
            if *name == "From" {
                Color32::from_rgb(231, 234, 238)
            } else {
                SELECTED
            },
        );
        text(
            ui,
            badge.shrink2(vec2(5., 0.)),
            Align::Center,
            value,
            bold(17.),
            INK,
        );
        ui.interact(badge, ui.id().with(("value", i)), Sense::hover())
            .on_hover_text(*value);
    }
    ui.add_space(6.);
    let (row, _) = ui.allocate_exact_size(vec2(w, 51.), Sense::hover());
    preview_action(
        ui,
        rect(row, gutter, 0., w - gutter, 51.),
        "Review changes",
        "Review",
    )
    .clicked()
}

impl App {
    pub(super) fn reference_names(&mut self, ui: &mut Ui) {
        let Some(past) = &self.model_state.past else {
            return;
        };
        ui.label(format!(
            "Both names will point to {}. Choose distinct names, then review the changes.",
            &past.rev[..8]
        ));
        let [branch, tag] = &mut self.assistant.names;
        field(ui, "Branch name", branch);
        field(ui, "Tag name", tag);
        let valid =
            !branch.trim().is_empty() && !tag.trim().is_empty() && branch.trim() != tag.trim();
        if !branch.trim().is_empty() && branch.trim() == tag.trim() {
            ui.colored_label(
                ui.visuals().error_fg_color,
                "Choose different names for the branch and tag.",
            );
        }
        if ui
            .add_enabled_ui(valid, |ui| {
                action(
                    ui,
                    "Preview changes",
                    "scan",
                    ui.available_width(),
                    49.,
                    true,
                )
            })
            .inner
            .clicked()
        {
            let target = past.rev.clone();
            let branch = branch.trim().to_owned();
            let tag = tag.trim().to_owned();
            self.act("Preview a local branch and tag", move |b| {
                let pending = Pending::named_pair(b, &target, &branch, &tag)?;
                Ok(Notice {
                    assistant: Some(Update::LocalPair(Box::new(pending))),
                    ..Default::default()
                })
            });
        }
    }

    pub(super) fn history_tools(&mut self, ui: &mut Ui) {
        let w = ui.available_width();
        let narrow = w < 341.;
        let (slot, _) = ui.allocate_exact_size(vec2(w, 191.), Sense::hover());
        panel(ui, slot);
        paint_icon(ui, slot.left_top() + vec2(27., 26.), "layers", 24., INK);
        text(
            ui,
            rect(slot, 48., 0., 151., 53.),
            Align::Min,
            "History tools",
            bold(20.),
            INK,
        );
        if !narrow {
            text(
                ui,
                rect(slot, 181., 0., w - 196., 53.),
                Align::Max,
                "Selected checkpoint",
                regular(16.),
                MUTED,
            );
        }
        for (i, (icon, label, dialog)) in [
            ("git-branch", "Branches", workspace::Dialog::Branch),
            ("tag", "Tags", workspace::Dialog::Tag),
            (
                "git-commit-horizontal",
                "Commits",
                workspace::Dialog::History,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let row = rect(slot, 12., 53. + i as f32 * 44., w - 24., 44.);
            rule(ui, row.left_top(), row.right_top());
            let button = hit(ui, ("history", i), row, label);
            if button.hovered() || button.has_focus() {
                ui.painter().rect_filled(row.shrink(2.), 6, SELECTED);
            }
            paint_icon(ui, row.left_center() + vec2(23., 0.), icon, 21., INK);
            text(
                ui,
                rect(row, 53., 0., row.width() - 86., 44.),
                Align::Min,
                label,
                regular(19.),
                INK,
            );
            paint_icon(
                ui,
                row.right_center() - vec2(12., 0.),
                "chevron-right",
                22.,
                INK,
            );
            if button.clicked() {
                self.open_editor(dialog);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn changing_checkpoint_keeps_the_conversation_but_separates_draft_inputs() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let b = Bench::create(&tmp.path().join("pins"), true, tmp.path())?;
        let past = workspace::Past::new(b.project.head()?, b.design.clone())?;
        let mut a = Assistant::default();
        a.input.prompt = "Edit the working draft".into();
        a.turns
            .push(("Question about the draft".into(), "Reply".into()));
        let photo = layerwork_media::decode_photo(
            include_bytes!("../../../../storage/tests/test-photo.png"),
            &Default::default(),
        )?;
        a.media
            .received(media::Change::Photos(vec![("Draft".into(), photo)]))?;
        assert_eq!(a.media.count(), 1);

        a.checkpoint_changed(Some(&past));
        assert_eq!(a.input.intent, Intent::History);
        assert!(a.input.prompt.is_empty());
        assert_eq!(a.turns.len(), 1);
        assert_eq!(a.media.count(), 0);

        a.input.prompt = "Tag this checkpoint".into();
        a.turns
            .push(("Question about the checkpoint".into(), "Reply".into()));
        a.checkpoint_changed(Some(&past));
        assert_eq!(a.input.prompt, "Tag this checkpoint");
        assert_eq!(a.turns.len(), 2);

        a.checkpoint_changed(None);
        assert_eq!(a.input.prompt, "Edit the working draft");
        assert_eq!(a.turns.len(), 2);
        Ok(())
    }
}
