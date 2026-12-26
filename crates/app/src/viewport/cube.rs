//! A fixed three-face control keeps all three axis views available even
//! after aligning exactly with a side of the model.
use super::{egui, vec2, Camera, Color32, Pos2, Rect, Stroke};
use crate::skin;
use egui::{emath::Rot2, epaint::TextShape, Painter, Shape};
use std::f32::consts::FRAC_PI_2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Axis {
    X,
    Y,
    Z,
}

impl Axis {
    pub(super) fn angles(self) -> (f32, f32) {
        match self {
            Self::X => (FRAC_PI_2, 0.),
            Self::Y => (0., 0.),
            Self::Z => (0., FRAC_PI_2),
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Cube {
    pub rect: Rect,
    scale: f32,
}

impl Cube {
    pub(super) fn new(canvas: Rect) -> Self {
        let scale = (canvas.width() / 740.)
            .min(canvas.height() / 640.)
            .clamp(0.55, 1.);
        let rect = if canvas.width() < 240. || canvas.height() < 200. {
            Rect::NOTHING
        } else {
            Rect::from_min_size(
                canvas.right_top() + vec2(-104., 23.) * scale,
                vec2(84., 99.) * scale,
            )
        };
        Self { rect, scale }
    }

    fn face(self, point: Pos2) -> Option<Axis> {
        let p = (point - self.rect.min) / self.scale;
        let slope = (p.x - 42.).abs() * (24. / 42.);
        if !self.rect.contains(point) || p.y < slope || p.y > 99. - slope {
            return None;
        }
        if p.y <= 48. - slope {
            Some(Axis::Z)
        } else if p.x < 42. {
            Some(Axis::X)
        } else {
            Some(Axis::Y)
        }
    }

    pub(super) fn interact(
        self,
        ui: &mut egui::Ui,
        canvas: &egui::Response,
        camera: &mut Camera,
    ) -> Option<Axis> {
        if !self.rect.is_positive() {
            return None;
        }
        let response = ui.interact(
            self.rect,
            canvas.id.with("view-cube"),
            egui::Sense::click_and_drag(),
        );
        if response.dragged() {
            camera.orbit(response.drag_delta());
            canvas.request_focus();
        }
        let hover = response
            .interact_pointer_pos()
            .or_else(|| response.hover_pos())
            .and_then(|pos| self.face(pos));
        if let Some(face) = hover {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            if response.clicked() {
                camera.align(face);
                canvas.request_focus();
            }
            response.on_hover_text(format!("{face:?} view · Click again to reset"));
        }
        hover
    }

    pub(super) fn draw(self, painter: &Painter, hover: Option<Axis>, selected: Option<Axis>) {
        if !self.rect.is_positive() {
            return;
        }
        let p = |x, y| self.rect.min + vec2(x, y) * self.scale;
        let a = p(42., 0.);
        let b = p(84., 24.);
        let c = p(84., 75.);
        let d = p(42., 99.);
        let e = p(0., 75.);
        let f = p(0., 24.);
        let m = p(42., 48.);
        let outline = Stroke::new(1., Color32::from_rgb(139, 149, 163));
        for i in 0..6 {
            let delta = vec2(0., i as f32 + 1.) * self.scale;
            painter.add(Shape::convex_polygon(
                [a, b, c, d, e, f].map(|point| point + delta).to_vec(),
                Color32::from_black_alpha(3),
                Stroke::NONE,
            ));
        }
        for (axis, face, background, angle) in [
            (
                Axis::X,
                [f, m, d, e],
                Color32::from_rgb(248, 250, 252),
                -0.24,
            ),
            (
                Axis::Y,
                [m, b, c, d],
                Color32::from_rgb(229, 234, 240),
                0.22,
            ),
            (
                Axis::Z,
                [a, b, m, f],
                Color32::from_rgb(252, 253, 255),
                0.48,
            ),
        ] {
            let fill = if hover == Some(axis) {
                Color32::from_rgb(193, 244, 230)
            } else if selected == Some(axis) {
                skin::SELECTED
            } else {
                background
            };
            painter.add(Shape::convex_polygon(face.to_vec(), fill, outline));
            let center = face[0].lerp(face[2], 0.5);
            let ink = if axis == Axis::Z {
                Color32::from_rgb(29, 50, 235)
            } else {
                skin::INK
            };
            let label =
                painter.layout_no_wrap(format!("{axis:?}"), skin::bold(17. * self.scale), ink);
            let top_left = center - Rot2::from_angle(angle) * label.size() * 0.5;
            painter.add(TextShape::new(top_left, label, ink).with_angle(angle));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn face_targets_follow_canvas_size_and_do_not_include_corner_gaps() {
        for size in [vec2(814., 732.), vec2(350., 275.)] {
            let cube = Cube::new(Rect::from_min_size(egui::pos2(383., 67.), size));
            let hit = |x, y| cube.face(cube.rect.min + vec2(x, y) * cube.scale);
            assert_eq!(hit(20., 60.), Some(Axis::X));
            assert_eq!(hit(68., 52.), Some(Axis::Y));
            assert_eq!(hit(42., 23.), Some(Axis::Z));
            assert_eq!(hit(4., 2.), None);
        }
    }
}
