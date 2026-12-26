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

fn plan(size: Vec2, camera: &Camera, [width, depth]: [f64; 2]) -> Projection {
    let padding = (size.min_elem() * 0.16).min(46.);
    let usable = (size - Vec2::splat(padding)).max(Vec2::splat(1.));
    Projection {
        center: [width / 2., depth / 2., 0.],
        offset: size * 0.5 + camera.pan,
        scale: (usable.x / width as f32).min(usable.y / depth as f32) * camera.zoom,
        perspective: 0.,
        yaw: (0., 1.),
        pitch: (1., 0.),
    }
}

fn translate(offset: &mut [f64; 2], delta: Vec2, scale: f32) {
    offset[0] += f64::from(delta.x / scale);
    offset[1] -= f64::from(delta.y / scale);
}

enum Gesture {
    Drag(Vec2),
    Place(Pos2),
}

// Convert the click from map-local pixels into the printer's XY frame.
// The gesture always repositions the draft, never the committed mesh.
fn offset_at(
    point: Vec2,
    view: Projection,
    bed: [f64; 2],
    [lo, hi]: [[f64; 3]; 2],
) -> Option<[f64; 2]> {
    let mut target = [view.center[0], view.center[1]];
    translate(&mut target, point - view.offset, view.scale);
    (0..2)
        .all(|i| (0.0..=bed[i]).contains(&target[i]))
        .then(|| std::array::from_fn(|i| target[i] - (lo[i] + hi[i]) * 0.5))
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
    fn interact(&mut self, ui: &Ui, response: &egui::Response) -> Option<Gesture> {
        if !response.enabled() || !ui.input(|i| i.focused) {
            self.pinching = false;
            return None;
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
            return None;
        }
        // Touch creates mouse events too. In particular, the last finger
        // after a pinch must never translate the part on its way up.
        if self.pinching {
            self.pinching = ui.input(|i| i.pointer.primary_down());
            return None;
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
        } else if response.dragged_by(PointerButton::Primary) {
            return Some(Gesture::Drag(response.drag_delta()));
        } else if response.clicked_by(PointerButton::Primary) {
            return response.interact_pointer_pos().map(Gesture::Place);
        }
        None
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
        let gesture = self.interact(ui, &response);
        let bed = plate.printer.bed_mm();
        let view = plan(rect.size(), &self.camera, bed);
        let object = &objects[selected];
        match gesture {
            Some(Gesture::Drag(delta)) => translate(offset, delta, view.scale),
            Some(Gesture::Place(point)) => {
                if let Some(next) = offset_at(point - rect.min, view, bed, object.bounds) {
                    *offset = next;
                }
            }
            None => {}
        }
        environment::draw(&painter, rect, view, plate);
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
    fn a_click_repositions_only_the_pending_part_after_pan_and_zoom() {
        use egui::{Event, Modifiers};
        let ctx = egui::Context::default();
        let plate = Plate {
            printer: layerwork_domain::Printer::H2D,
            clearance: Default::default(),
        };
        let size = vec2(760., 500.);
        let mut map = PlacementMap::default();
        map.camera.zoom = 1.7;
        map.camera.pan = vec2(-120., 30.);
        let view = plan(size, &map.camera, plate.printer.bed_mm());
        let part = layerwork_domain::Scene::pins().parts.remove(0);
        let mesh = part.placed_mesh().unwrap();
        let objects = [Object::new(part.name, part.id, mesh.clone())];
        let mut offset = [9., 25.];
        let mut frame = |events| {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                events,
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ctx, |ui| {
                        map.draw(ui, &plate, &objects, 0, false, &mut offset);
                    });
            });
            offset
        };
        let click = |pos| {
            let mut events = vec![Event::PointerMoved(pos)];
            events.extend([true, false].map(|pressed| Event::PointerButton {
                pos,
                pressed,
                button: PointerButton::Primary,
                modifiers: Modifiers::NONE,
            }));
            events
        };
        frame(vec![]);
        let target = [300., 185., 0.];
        let placed = frame(click(view.project(target).0.to_pos2()));
        let [lo, hi] = objects[0].bounds;
        for i in 0..2 {
            assert!(((lo[i] + hi[i]) / 2. + placed[i] - target[i]).abs() < 0.0001);
        }
        assert_eq!(frame(click(pos2(751., 276.))), placed);
        assert_eq!(objects[0].mesh, mesh);
    }

    #[test]
    fn top_view_centers_both_dimensions_without_stretching_the_part() {
        let bed = layerwork_domain::Printer::H2D.bed_mm();
        for (size, margin) in [
            (vec2(760., 520.), 23.),
            (vec2(300., 600.), 23.),
            (vec2(500., 500.), 23.),
            (vec2(340., 136.), 10.88),
        ] {
            let view = plan(size, &Camera::default(), bed);
            let lower = view.project([0.; 3]).0;
            let upper = view.project([bed[0], bed[1], 0.]).0;
            assert!(((lower + upper) - size).length() < 0.001);
            assert!((lower.x.min(upper.y) - margin).abs() < 0.001);
            let ratio = (upper.x - lower.x) / (lower.y - upper.y);
            assert!((ratio - 350. / 320.).abs() < 0.0001);
        }
    }
    #[test]
    fn plan_drag_tracks_printer_axes_at_every_zoom() {
        for bed in layerwork_domain::Printer::ALL.map(|printer| printer.bed_mm()) {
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
                let point = view.project(end).0;
                let clicked =
                    offset_at(point, view, bed, [[40., 8., 0.], [46., 12., 10.]]).unwrap();
                for i in 0..2 {
                    assert!((clicked[i] - offset[i]).abs() < 0.0001);
                }
                assert!(offset_at(
                    view.project([0., bed[1] + 1., 0.]).0,
                    view,
                    bed,
                    [[0.; 3]; 2]
                )
                .is_none());
            }
        }
    }
}
