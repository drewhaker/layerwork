//! Crop in the orientation-corrected source image, never in thumbnail pixels.
use super::*;
use egui::{vec2, CursorIcon, Pos2, Rect, Sense, Stroke, StrokeKind, Ui};

const GRIP: f32 = 16.;

fn region(display: Rect, [w, h]: [u32; 2], crop: Crop) -> Rect {
    let scale = display.size() / vec2(w as f32, h as f32);
    Rect::from_min_size(
        display.min + scale * vec2(crop.x as f32, crop.y as f32),
        scale * vec2(crop.width as f32, crop.height as f32),
    )
}

fn corners(r: Rect) -> [Pos2; 4] {
    [
        r.left_top(),
        r.right_top(),
        r.right_bottom(),
        r.left_bottom(),
    ]
}

#[derive(Clone, Copy)]
pub(super) enum Drag {
    Select(Pos2),
    Move(Pos2, Crop),
}

impl Drag {
    fn start(display: Rect, dimensions: [u32; 2], crop: Crop, start: Pos2) -> Self {
        let area = region(display, dimensions, crop);
        let grips = corners(area);
        let nearest = (0..4)
            .min_by(|i, j| {
                grips[*i]
                    .distance(start)
                    .total_cmp(&grips[*j].distance(start))
            })
            .unwrap();
        if grips[nearest].distance(start) <= GRIP {
            Self::Select(grips[(nearest + 2) % 4])
        } else if [crop.width, crop.height] != dimensions && area.contains(start) {
            Self::Move(start, crop)
        } else {
            Self::Select(start)
        }
    }

    fn selection(self, display: Rect, dimensions: [u32; 2], at: Pos2) -> Crop {
        match self {
            Self::Select(anchor) => drag_crop(display, dimensions, anchor, at),
            Self::Move(start, crop) => {
                let [w, h] = dimensions;
                let delta = (at - start) * vec2(w as f32, h as f32) / display.size();
                Crop {
                    x: (crop.x as f32 + delta.x)
                        .round()
                        .clamp(0., (w - crop.width) as f32) as u32,
                    y: (crop.y as f32 + delta.y)
                        .round()
                        .clamp(0., (h - crop.height) as f32) as u32,
                    ..crop
                }
            }
        }
    }
}

impl Still {
    pub(super) fn edit_crop(&mut self, ui: &mut Ui, size: egui::Vec2) {
        let dimensions = self.photo.dimensions();
        let [w, h] = dimensions;
        let pixels = vec2(w as f32, h as f32);
        let (bounds, _) = ui.allocate_exact_size(size, Sense::hover());
        let fit = (bounds.shrink(8.).size() / pixels).min_elem();
        let display = Rect::from_center_size(bounds.center(), pixels * fit);
        ui.painter().rect_filled(bounds, 10, crate::skin::INSET);
        egui::Image::new((self.texture(ui).id(), display.size()))
            .corner_radius(7)
            .paint_at(ui, display);
        let response = ui.interact(display.expand(8.), ui.id().with("crop"), Sense::drag());
        let cursor = response.hover_pos().map_or(CursorIcon::Crosshair, |at| {
            match Drag::start(display, dimensions, self.crop, at) {
                Drag::Move(..) => CursorIcon::Grab,
                Drag::Select(anchor) if anchor != at => {
                    if (anchor.x - at.x) * (anchor.y - at.y) > 0. {
                        CursorIcon::ResizeNwSe
                    } else {
                        CursorIcon::ResizeNeSw
                    }
                }
                _ => CursorIcon::Crosshair,
            }
        });
        if response.dragged() {
            if let Some((from, at)) =
                ui.input(|i| i.pointer.press_origin().zip(i.pointer.interact_pos()))
            {
                let drag = self
                    .drag
                    .get_or_insert_with(|| Drag::start(display, dimensions, self.crop, from));
                self.crop = drag.selection(display, dimensions, at);
            }
        } else {
            self.drag = None;
        }
        response.on_hover_cursor(cursor);
        paint_selection(ui, display, region(display, dimensions, self.crop));
    }

    pub(super) fn numeric_crop(&mut self, ui: &mut Ui) {
        let [width, height] = self.photo.dimensions();
        ui.collapsing("Adjust by pixels", |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label("Left");
                ui.add(egui::DragValue::new(&mut self.crop.x).range(0..=width - 1));
                ui.label("Top");
                ui.add(egui::DragValue::new(&mut self.crop.y).range(0..=height - 1));
                self.crop.width = self.crop.width.min(width - self.crop.x);
                self.crop.height = self.crop.height.min(height - self.crop.y);
                ui.label("Width");
                ui.add(egui::DragValue::new(&mut self.crop.width).range(1..=width - self.crop.x));
                ui.label("Height");
                ui.add(egui::DragValue::new(&mut self.crop.height).range(1..=height - self.crop.y));
            });
        });
    }
}

fn paint_selection(ui: &Ui, display: Rect, area: Rect) {
    let paint = ui.painter();
    let middle = display.with_min_y(area.top()).with_max_y(area.bottom());
    for rect in [
        display.with_max_y(area.top()),
        display.with_min_y(area.bottom()),
        middle.with_max_x(area.left()),
        middle.with_min_x(area.right()),
    ] {
        if rect.is_positive() {
            paint.rect_filled(rect, 0, Color32::from_black_alpha(108));
        }
    }
    let shade = Color32::from_black_alpha(165);
    paint.rect_stroke(area, 0, Stroke::new(2., shade), StrokeKind::Outside);
    paint.rect_stroke(area, 0, Stroke::new(2., Color32::WHITE), StrokeKind::Inside);
    for t in [1. / 3., 2. / 3.] {
        let at = area.lerp_inside(vec2(t, t));
        let stroke = Stroke::new(1., Color32::from_white_alpha(187));
        paint.hline(area.x_range(), at.y, stroke);
        paint.vline(at.x, area.y_range(), stroke);
    }
    for grip in corners(area) {
        let rect = Rect::from_center_size(grip, egui::Vec2::splat(14.));
        paint.rect_stroke(rect, 3, Stroke::new(1., shade), StrokeKind::Outside);
        paint.rect_filled(rect, 3, Color32::WHITE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moving_and_resizing_a_crop_preserve_the_source_bounds() {
        let rect = Rect::from_min_size(egui::pos2(100., 50.), vec2(400., 300.));
        let size = [1600, 1200];
        let crop = Crop {
            x: 400,
            y: 300,
            width: 800,
            height: 600,
        };
        let area = region(rect, size, crop);
        let moving = Drag::start(rect, size, crop, area.center());
        assert_eq!(
            moving.selection(rect, size, rect.min),
            Crop { x: 0, y: 0, ..crop }
        );
        assert_eq!(
            moving.selection(rect, size, rect.max),
            Crop {
                x: 800,
                y: 600,
                ..crop
            }
        );
        let resize = Drag::start(rect, size, crop, area.right_top());
        assert_eq!(
            resize.selection(rect, size, rect.right_top()),
            Crop {
                x: 400,
                y: 0,
                width: 1200,
                height: 900
            }
        );
        let redraw = Drag::start(rect, size, crop, rect.min);
        assert_eq!(
            redraw.selection(rect, size, area.center()),
            Crop {
                x: 0,
                y: 0,
                width: 800,
                height: 600
            }
        );
    }
}
