//! Orthographic placement uses the same printer coordinates and shaded meshes
//! as the orbit view. Dragging translates a cached texture, even for large STLs.
use super::{
    egui, environment, pos2, raster, vec2, Camera, Color32, Object, Plate, Pos2, Projection, Rect,
    Sense, Stroke, Vec2,
};
use crate::skin;
use egui::{cache::FramePublisher, Painter, PointerButton, TextureHandle, Ui};

#[derive(Default)]
pub struct PlacementMap {
    camera: Camera,
    pinching: bool,
}

fn plan(size: Vec2, camera: &Camera, bed: f64) -> Projection {
    Projection {
        center: [bed / 2., bed / 2., 0.],
        offset: size * 0.5 + camera.pan,
        scale: (size.min_elem() - 46.).max(1.) * camera.zoom / bed as f32,
        perspective: 0.,
        yaw: (0., 1.),
        pitch: (1., 0.),
    }
}

fn translate(offset: &mut [f64; 2], delta: Vec2, scale: f32) {
    offset[0] += f64::from(delta.x / scale);
    offset[1] -= f64::from(delta.y / scale);
}

// Cache a tight, transparent top-down projection for each part. Sample at
// the initial fit scale so zoom and drag never retessellate or rerasterize.
type Textures = FramePublisher<(u64, u32, u32), TextureHandle>;

fn paint(
    ui: &Ui,
    painter: &Painter,
    view: Projection,
    origin: Pos2,
    object: &Object,
    shift: Vec2,
    scale: f32,
) -> Rect {
    let [lo, hi] = object.bounds;
    let bounds = Rect::from_two_pos(origin + view.project(lo).0, origin + view.project(hi).0)
        .translate(shift);
    let span = vec2((hi[0] - lo[0]) as f32, (hi[1] - lo[1]) as f32);
    let scale = scale.min(768. / span.max_elem().max(0.001));
    let extent = span * scale + Vec2::splat(12.);
    let screen = Rect::from_center_size(bounds.center(), extent * (view.scale / scale));
    if !painter.clip_rect().intersects(screen) {
        return bounds;
    }
    let key = (
        object.revision,
        scale.to_bits(),
        painter.pixels_per_point().to_bits(),
    );
    let cached = ui.memory_mut(|m| m.caches.cache::<Textures>().get(&key).cloned());
    let texture = cached.unwrap_or_else(|| {
        let local = Projection {
            center: std::array::from_fn(|i| (lo[i] + hi[i]) / 2.),
            offset: extent * 0.5,
            scale,
            ..view
        };
        raster::preview(painter, extent, local, std::slice::from_ref(object))
    });
    painter.image(
        texture.id(),
        screen,
        Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
        Color32::WHITE,
    );
    ui.memory_mut(|m| m.caches.cache::<Textures>().set(key, texture));
    bounds
}

impl PlacementMap {
    fn interact(&mut self, ui: &Ui, response: &egui::Response) -> Vec2 {
        if !response.enabled() || !ui.input(|i| i.focused) {
            self.pinching = false;
            return Vec2::ZERO;
        }
        let center = response.rect.center();
        if let Some(touch) = ui.input(|i| i.multi_touch()) {
            self.pinching = true;
            if response.rect.contains(touch.center_pos) {
                self.camera.zoom_at(
                    touch.zoom_delta,
                    touch.center_pos - touch.translation_delta,
                    center,
                );
                self.camera.pan += touch.translation_delta;
            }
            return Vec2::ZERO;
        }
        // Touch creates mouse events too. In particular, the last finger
        // after a pinch must never translate the part on its way up.
        if self.pinching {
            self.pinching = ui.input(|i| i.pointer.primary_down());
            return Vec2::ZERO;
        }
        if response.hovered() {
            ui.ctx().set_cursor_icon(if response.dragged() {
                egui::CursorIcon::Grabbing
            } else {
                egui::CursorIcon::Grab
            });
            let factor = ui.input_mut(|i| {
                i.smooth_scroll_delta.y = 0.;
                let zoom = i.zoom_delta();
                if zoom != 1. {
                    zoom
                } else {
                    (i.raw_scroll_delta.y * 0.003).exp()
                }
            });
            if factor != 1. {
                self.camera
                    .zoom_at(factor, response.hover_pos().unwrap_or(center), center);
            }
        }
        if response.dragged_by(PointerButton::Middle) {
            self.camera.pan += response.drag_delta();
        }
        if response.dragged_by(PointerButton::Primary) {
            response.drag_delta()
        } else {
            Vec2::ZERO
        }
    }

    pub fn draw(
        &mut self,
        ui: &mut Ui,
        plate: &Plate,
        objects: &[Object],
        selected: usize,
        copy: bool,
        offset: &mut [f64; 2],
    ) {
        let (response, painter) = ui.allocate_painter(ui.available_size(), Sense::click_and_drag());
        let rect = response.rect;
        let delta = self.interact(ui, &response);
        let view = plan(rect.size(), &self.camera, plate.size_mm);
        translate(offset, delta, view.scale);
        environment::draw(&painter, rect, view, plate);
        let object = &objects[selected];
        let shift = vec2(offset[0] as f32, -offset[1] as f32) * view.scale;
        let scale = view.scale / self.camera.zoom;
        for (index, other) in objects.iter().enumerate() {
            if (index != selected || copy) && other.visible {
                paint(ui, &painter, view, rect.min, other, Vec2::ZERO, scale);
            }
        }
        let outline = paint(ui, &painter, view, rect.min, object, shift, scale);
        let center = outline.center();
        let stroke = Stroke::new(1.8, skin::ACTION);
        painter.rect_stroke(outline.expand(3.), 4., stroke, egui::StrokeKind::Outside);
        painter.circle_filled(center, 12., skin::PAPER);
        painter.circle_stroke(center, 12., stroke);
        for axis in [Vec2::X, Vec2::Y] {
            for sign in [-1., 1.] {
                let tip = center + axis * (8. * sign);
                let tail = center + axis * (5. * sign);
                painter.line_segment([center, tip], stroke);
                for side in [-1., 1.] {
                    painter.line_segment([tip, tail + axis.rot90() * (3. * side)], stroke);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn plan_drag_tracks_printer_axes_at_every_zoom() {
        for bed in [180., 256.] {
            for zoom in [0.5, 1., 3.] {
                let camera = Camera {
                    zoom,
                    pan: vec2(60., -14.),
                    ..Camera::default()
                };
                let view = plan(vec2(760., 520.), &camera, bed);
                let start = [43., 10., 5.];
                let end = [87., 23., 5.];
                let delta = view.project(end).0 - view.project(start).0;
                let mut offset = [0.; 2];
                translate(&mut offset, delta, view.scale);
                for i in 0..2 {
                    assert!((offset[i] + start[i] - end[i]).abs() < 0.0001);
                }
            }
        }
    }
}
