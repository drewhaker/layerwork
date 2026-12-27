//! Window layout is independent of the editor, revision and conversation.
//! Keep preferred widths when a temporary resize forces narrower panes.
use super::*;

#[derive(Default)]
pub(in crate::desktop) struct Panes {
    history: Option<bool>,
    pub inspector_hidden: bool,
    history_width: Option<f32>,
    inspector_width: Option<f32>,
}

impl Panes {
    pub(in crate::desktop) fn history_visible(&self, assistant: bool, expanded: bool) -> bool {
        self.history.unwrap_or(!assistant || expanded)
    }

    pub(in crate::desktop) fn show_history(&mut self, visible: bool) {
        self.history = Some(visible);
    }

    pub(in crate::desktop) fn can_show_history(body: Rect) -> bool {
        body.width() >= 1070. && body.height() > 480.
    }

    pub(super) fn widths(&self, body: Rect, assistant: bool, expanded: bool) -> (f32, f32) {
        let available = body.width() - 412.;
        let right_min = if self.inspector_hidden { 0. } else { 316. };
        let history = Self::can_show_history(body) && self.history_visible(assistant, expanded);
        let left = if history {
            let ideal: f32 = if expanded { 336. } else { 264. };
            self.history_width
                .unwrap_or(ideal.min((body.width() - 819.).max(220.)))
                .clamp(220., available - right_min)
        } else {
            0.
        };
        let right = if self.inspector_hidden {
            0.
        } else {
            self.inspector_width
                .unwrap_or(if assistant { 424. } else { 389. })
                .clamp(right_min, (available - left).max(right_min))
        };
        (left, right)
    }

    pub(super) fn dividers(&mut self, ui: &Ui, left: f32, right: f32) {
        let body = ui.max_rect();
        if body.width() >= 750. && body.height() >= 425. {
            if left > 0. {
                let drag = divider(ui, "Resize history", body.left() + left);
                if drag != 0. {
                    self.history_width =
                        Some((left + drag).clamp(220., body.width() - right - 412.));
                }
            }
            if right > 0. {
                let drag = divider(ui, "Resize Part and Assistant", body.right() - right);
                if drag != 0. {
                    self.inspector_width =
                        Some((right - drag).clamp(316., body.width() - left - 412.));
                }
            }
        }
    }
}

fn divider(ui: &Ui, name: &str, x: f32) -> f32 {
    let center = egui::pos2(x, ui.max_rect().center().y);
    // A broad grip for touch without covering the history scrollbar.
    let region = Rect::from_center_size(center, vec2(28., 124.));
    let response = ui
        .interact(region, ui.make_persistent_id(name), Sense::drag())
        .on_hover_cursor(egui::CursorIcon::ResizeHorizontal)
        .on_hover_text(name);
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Other, ui.is_enabled(), name));
    let color = if response.hovered() || response.dragged() {
        ACTION
    } else {
        MUTED
    };
    ui.painter()
        .rect_filled(Rect::from_center_size(center, vec2(5., 54.)), 3, color);
    response.drag_delta().x
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shrinking_and_restoring_preserves_both_widths() {
        let mut panes = Panes {
            history: Some(true),
            history_width: Some(410.),
            inspector_width: Some(515.),
            ..Default::default()
        };
        let body = |w| Rect::from_min_size(egui::Pos2::ZERO, vec2(w, 720.));
        assert_eq!(panes.widths(body(1500.), true, false), (410., 515.));
        assert_eq!(panes.widths(body(1070.), true, false), (342., 316.));
        assert_eq!(panes.widths(body(800.), true, false), (0., 388.));
        panes.inspector_hidden = true;
        assert_eq!(panes.widths(body(1500.), true, false), (410., 0.));
        panes.show_history(false);
        assert_eq!(panes.widths(body(1500.), false, false), (0., 0.));
        panes.inspector_hidden = false;
        assert_eq!(panes.widths(body(1500.), false, false), (0., 515.));
        panes.show_history(true);
        assert_eq!(panes.widths(body(1500.), true, false), (410., 515.));
    }
}
