//! Model cards and Studio use the same shaded solids as the canvas. Cache
//! only the texture and plate transform. A thumbnail needs no picking buffer.
use super::{egui, pos2, vec2, Bounds, Color32, Object, Pos2, Projection, Rect, Stroke, Vec2};
use egui::{cache::FramePublisher, emath::GuiRounding, Painter, Shape, TextureHandle, Ui};

#[derive(Hash, PartialEq, Eq)]
struct Key {
    plate: bool,
    size: [u32; 2],
    density: u32,
    revisions: Vec<u64>,
}

#[derive(Clone)]
struct Preview {
    texture: TextureHandle,
    plate: Option<Plate>,
}

type Previews = FramePublisher<Key, Preview>;

/// Draw just the visible solids, with a transparent background.
pub fn thumbnail(ui: &Ui, rect: Rect, objects: &[Object]) {
    preview(ui, rect, objects, false);
}

/// Frame the actual relative placements on a gray gridded display base.
pub fn plate_thumbnail(ui: &Ui, rect: Rect, objects: &[Object]) {
    preview(ui, rect, objects, true);
}

fn preview(ui: &Ui, rect: Rect, objects: &[Object], plate: bool) {
    let painter = ui.painter_at(rect);
    let ppp = painter.pixels_per_point();
    let rect = rect.round_to_pixels(ppp);
    if !rect.is_positive() || !ui.is_rect_visible(rect) {
        return;
    }
    let key = Key {
        plate,
        size: [
            (rect.width() * ppp).round() as u32,
            (rect.height() * ppp).round() as u32,
        ],
        density: ppp.to_bits(),
        revisions: objects
            .iter()
            .filter(|o| o.visible && !o.wire)
            .map(|o| o.revision)
            .collect(),
    };
    if key.revisions.is_empty() {
        return;
    }
    // Never hold the context lock while uploading a new texture.
    let cached = ui.memory_mut(|m| m.caches.cache::<Previews>().get(&key).cloned());
    let result = cached.unwrap_or_else(|| {
        let (projection, plate) = arrange(rect.size(), objects, plate);
        let texture = super::raster::preview(&painter, rect.size(), projection, objects);
        Preview { texture, plate }
    });
    if let Some(plate) = &result.plate {
        plate.draw(&painter, rect);
    }
    painter.image(
        result.texture.id(),
        rect,
        Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
        Color32::WHITE,
    );
    ui.memory_mut(|m| m.caches.cache::<Previews>().set(key, result));
}

fn arrange(size: Vec2, objects: &[Object], on_plate: bool) -> (Projection, Option<Plate>) {
    let solids = objects.iter().filter(|o| o.visible && !o.wire);
    let bounds = Bounds::of(solids.clone()).expect("visible preview");
    let [w, d, h] = bounds.size();
    let span = w.max(d).max(0.001);
    let mut view = Projection {
        center: bounds.center(),
        scale: 1.,
        offset: Vec2::ZERO,
        yaw: 0.36_f32.sin_cos(),
        pitch: 0.42_f32.sin_cos(),
        perspective: 0.12 / span.max(h),
    };
    let mut projected = Rect::NOTHING;
    let base = if on_plate {
        let width = (w * 1.15).max(d * 1.35).max(h * 0.5);
        let depth = width * 0.85;
        view.yaw = (0., 1.);
        view.pitch = 0.54_f32.sin_cos();
        view.center[2] = 0.;
        view.perspective = 0.42 / width.max(bounds.high[2].abs() as f32);
        let corners = [[-1., -1.], [1., -1.], [1., 1.], [-1., 1.]].map(|[x, y]| {
            let p = [
                view.center[0] + x * width as f64 * 0.5,
                view.center[1] + y * depth as f64 * 0.5,
                0.,
            ];
            projected.extend_with(view.project(p).0.to_pos2());
            p
        });
        Some(corners)
    } else {
        None
    };
    for &vertex in solids.flat_map(|o| &o.mesh.vertices) {
        projected.extend_with(view.project(vertex).0.to_pos2());
    }
    let room = if on_plate {
        size * vec2(0.98, 0.91)
    } else {
        size * 0.9
    };
    view.scale = (room / projected.size().max(Vec2::splat(0.001))).min_elem();
    view.offset = size * vec2(0.5, if on_plate { 0.48 } else { 0.49 })
        - projected.center().to_vec2() * view.scale;
    (view, base.map(|corners| Plate { view, corners }))
}

#[derive(Clone)]
struct Plate {
    view: Projection,
    corners: [[f64; 3]; 4],
}

impl Plate {
    fn draw(&self, painter: &Painter, rect: Rect) {
        let project = |p| rect.min + self.view.project(p).0;
        let corners = self.corners.map(project);
        let mut perimeter = Vec::new();
        for i in 0..4 {
            let p = corners[i];
            let start = p.lerp(corners[(i + 3) % 4], 0.05);
            let end = p.lerp(corners[(i + 1) % 4], 0.05);
            for t in [0., 0.25, 0.5, 0.75, 1.] {
                perimeter.push(start.lerp(p, t).lerp(p.lerp(end, t), t));
            }
        }
        let thickness = rect.height() * 0.035;
        painter.add(Shape::convex_polygon(
            perimeter.iter().map(|p| *p + vec2(0., thickness)).collect(),
            Color32::from_rgb(172, 178, 184),
            Stroke::NONE,
        ));
        painter.add(Shape::convex_polygon(
            perimeter,
            Color32::from_rgb(227, 230, 233),
            Stroke::new(1., Color32::from_rgb(185, 190, 196)),
        ));
        let [a, b, c, _] = self.corners;
        let at = |x, y| project([a[0] + x * (b[0] - a[0]), a[1] + y * (c[1] - a[1]), 0.]);
        let grid = Stroke::new(0.85, Color32::from_rgb(197, 201, 207));
        let count = (rect.width() / 24.).round().clamp(6., 24.) as i32;
        for i in 1..count {
            let t = f64::from(i) / f64::from(count);
            painter.line_segment([at(t, 0.012), at(t, 0.988)], grid);
            painter.line_segment([at(0.01, t), at(0.99, t)], grid);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_textures_follow_paint_and_layout_but_not_scroll() {
        let part = layerwork_domain::Scene::pins().parts.remove(0);
        let mesh = part.placed_mesh().unwrap();
        let mut objects = [Object::new(part.name, part.id, mesh)];
        let ctx = egui::Context::default();
        let draw = |objects: &[Object], x: f32, plate: bool| {
            let output = ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let rect = Rect::from_min_size(pos2(x, 32.), vec2(80., 80.));
                    if plate {
                        super::super::plate_thumbnail(ui, rect, objects);
                    } else {
                        super::super::thumbnail(ui, rect, objects);
                    }
                });
            });
            output
                .textures_delta
                .set
                .iter()
                .filter(|(_, img)| img.image.size() == [80, 80])
                .count()
        };
        assert_eq!(draw(&objects, 40., false), 1);
        assert_eq!(draw(&objects, 15., false), 0);
        objects[0].paint("#DFA134", None);
        assert_eq!(draw(&objects, 15., false), 1);
        assert_eq!(draw(&objects, 15., true), 1);
        objects[0].visible = false;
        assert_eq!(draw(&objects, 15., true), 0);
    }
}
