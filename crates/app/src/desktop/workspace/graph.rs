//! The graph uses real parent IDs. A merge splits the active lane into
//! parents, and common ancestors join existing lanes without synthetic edges.
use super::*;
use layerwork_storage::HistoryNode;

pub(super) fn details(node: &HistoryNode) -> String {
    format!(
        "{}\n{}\n{} · {}\nValidation · {}\n{}",
        node.title, node.names, node.author, node.timestamp, node.validation, node.id
    )
}

impl App {
    pub(super) fn branch_graph(&mut self, ui: &mut Ui, v: &View) {
        let mut lanes: Vec<&str> = vec![];
        let active = self
            .model_state
            .past
            .as_ref()
            .map_or_else(|| v.head.clone(), |p| p.rev.clone());
        // Use a uniform scale from top to bottom. Even a branch tip that
        // first appears midway through the list cannot shift existing edges.
        let rows = v
            .graph
            .iter()
            .map(|node| {
                let before = lanes.clone();
                let lane = lanes
                    .iter()
                    .position(|id| *id == node.id)
                    .unwrap_or(lanes.len());
                if lane < lanes.len() {
                    lanes.remove(lane);
                }
                let mut at = lane;
                for parent in &node.parents {
                    if !lanes.contains(&parent.as_str()) {
                        lanes.insert(at, parent.as_str());
                        at += 1;
                    }
                }
                (node, before, lane, lanes.clone())
            })
            .collect::<Vec<_>>();
        let columns = rows
            .iter()
            .map(|(_, _, lane, after)| (*lane + 1).max(after.len()))
            .max()
            .unwrap_or(1);
        let width = (columns as f32 * 17. + 15.).min(ui.available_width() * 0.34);
        let step = (width - 14.) / columns as f32;
        for (node, before, lane, after) in rows {
            let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 110.), Sense::hover());
            if !ui.is_rect_visible(row.expand(5.)) {
                continue;
            }
            let x = |i: usize| row.left() + 8. + step * i as f32;
            let point = egui::pos2(x(lane), row.center().y);
            let draw = |a, b, color| {
                ui.painter().line_segment([a, b], Stroke::new(1.8, color));
            };
            for (i, id) in before.iter().enumerate() {
                let mid = egui::pos2(x(i), point.y);
                draw(egui::pos2(x(i), row.top()), mid, MUTED);
                if let Some(j) = after.iter().position(|other| *other == *id) {
                    draw(mid, egui::pos2(x(j), row.bottom()), MUTED);
                }
            }
            for id in &node.parents {
                if let Some(j) = after.iter().position(|other| *other == id) {
                    draw(point, egui::pos2(x(j), row.bottom()), ACTION);
                }
            }
            let current = active == node.id;
            ui.painter().circle(
                point,
                if node.parents.len() > 1 { 7. } else { 5. },
                if current { ACTION } else { PAPER },
                Stroke::new(2., ACTION),
            );
            let card = row.with_min_x(row.left() + width).shrink2(vec2(0., 3.));
            let response = hit(ui, ("graph", &node.id), card, &node.title);
            if current || response.hovered() || response.has_focus() {
                ui.painter().rect_filled(
                    card,
                    7,
                    if current {
                        SELECTED
                    } else {
                        crate::skin::HOVER
                    },
                );
            }
            let title = if node.names.is_empty() {
                node.id[..8].to_string()
            } else {
                node.names.clone()
            };
            let meta = format!(
                "{} · {}",
                node.author,
                node.timestamp.get(..10).unwrap_or(&node.timestamp)
            );
            for (i, (label, font, color)) in [
                (title.as_str(), bold(15.), ACTION),
                (&node.title, bold(17.), INK),
                (&meta, regular(15.), MUTED),
                (
                    node.validation,
                    regular(15.),
                    if node.validation == "Passed" {
                        GREEN
                    } else {
                        MUTED
                    },
                ),
            ]
            .into_iter()
            .enumerate()
            {
                text(
                    ui,
                    rect(card, 6., 3. + i as f32 * 24., card.width() - 12., 24.),
                    Align::Min,
                    label,
                    font,
                    color,
                );
            }
            if response.on_hover_text(details(node)).clicked() {
                self.view_checkpoint(node.id.clone(), v.design.plate());
            }
        }
    }
}
