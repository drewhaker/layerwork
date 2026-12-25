use eframe::egui::{self, pos2, vec2, Color32, Pos2, Rect, Sense, Stroke, TouchPhase, Vec2};
use layerwork_domain::Mesh;
use std::collections::BTreeMap;

pub struct Object {
    pub wire: bool,
    pub visible: bool,
    pub name: String,
    pub id: String,
    pub mesh: Mesh,
    pub bounds: [[f64; 3]; 2],
}
impl Object {
    pub fn new(name: String, id: String, mesh: Mesh) -> Self {
        let mut bounds = [[f64::INFINITY; 3], [f64::NEG_INFINITY; 3]];
        for point in &mesh.vertices {
            for i in 0..3 {
                bounds[0][i] = bounds[0][i].min(point[i]);
                bounds[1][i] = bounds[1][i].max(point[i]);
            }
        }
        Self {
            wire: false,
            visible: true,
            name,
            id,
            mesh,
            bounds,
        }
    }
}

pub struct Camera {
    yaw: f32,
    pitch: f32,
    zoom: f32,
    pan: Vec2,
    contacts: BTreeMap<(u64, u64), Pos2>,
    focused: Option<String>,
}
impl Default for Camera {
    fn default() -> Self {
        Self {
            yaw: -0.52,
            pitch: 0.68,
            zoom: 1.0,
            pan: Vec2::ZERO,
            contacts: BTreeMap::new(),
            focused: None,
        }
    }
}
impl Camera {
    pub fn fit(&mut self, object: Option<&Object>) {
        *self = Self {
            focused: object.map(|o| o.id.clone()),
            ..Self::default()
        };
    }
    fn orbit(&mut self, d: Vec2) {
        self.yaw += d.x * 0.009;
        self.pitch = (self.pitch + d.y * 0.009).clamp(-1.45, 1.5);
    }
    fn zoom_at(&mut self, factor: f32, point: Pos2, center: Pos2) {
        let old = self.zoom;
        self.zoom = (old * factor).clamp(0.2, 35.0);
        let factor = self.zoom / old;
        self.pan = (point - center) + (self.pan - (point - center)) * factor;
    }
    fn touch(&mut self, id: (u64, u64), phase: TouchPhase, p: Pos2, rect: Rect) {
        match phase {
            TouchPhase::Start => {
                if rect.contains(p) {
                    self.contacts.insert(id, p);
                }
            }
            TouchPhase::End | TouchPhase::Cancel => {
                self.contacts.remove(&id);
            }
            TouchPhase::Move => {
                if !self.contacts.contains_key(&id) {
                    return;
                }
                let old = self.contacts.clone();
                self.contacts.insert(id, p);
                if old.len() == 1 {
                    self.orbit(p - old[&id]);
                }
                if old.len() == 2 {
                    let pair = |points: &BTreeMap<(u64, u64), Pos2>| {
                        let mut v = points.values();
                        let a = *v.next().unwrap();
                        let b = *v.next().unwrap();
                        (a + (b - a) * 0.5, a.distance(b))
                    };
                    let (a, old_span) = pair(&old);
                    let (b, new_span) = pair(&self.contacts);
                    if old_span > 1.0 && new_span > 1.0 {
                        self.zoom_at(new_span / old_span, a, rect.center());
                    }
                    self.pan += b - a;
                }
            }
        }
    }
    pub fn draw(
        &mut self,
        ui: &mut egui::Ui,
        objects: &[Object],
        selected: &mut usize,
        bed: f64,
        height: f32,
    ) {
        let (response, painter) = ui.allocate_painter(
            vec2(ui.available_width(), height.max(125.0)),
            Sense::click_and_drag(),
        );
        let rect = response.rect;
        let center = rect.center();
        painter.rect_filled(rect, 5.0, Color32::from_rgb(233, 240, 237));
        let had_touch = !self.contacts.is_empty();
        let mut touch_frame = false;
        ui.input(|i| {
            if !i.focused {
                self.contacts.clear();
                return;
            }
            for e in &i.events {
                if let egui::Event::Touch {
                    device_id,
                    id,
                    phase,
                    pos,
                    ..
                } = e
                {
                    touch_frame = true;
                    self.touch((device_id.0, id.0), *phase, *pos, rect);
                }
            }
        });
        if !had_touch && self.contacts.is_empty() && !touch_frame {
            let delta = ui.input(|i| i.pointer.delta());
            if response.dragged_by(egui::PointerButton::Primary) {
                self.orbit(delta);
            }
            if response.dragged_by(egui::PointerButton::Middle) {
                self.pan += delta;
            }
            if response.hovered() {
                let scroll = ui.input(|i| i.raw_scroll_delta.y);
                if scroll != 0.0 {
                    self.zoom_at(
                        (scroll * 0.003).exp(),
                        response.hover_pos().unwrap_or(center),
                        center,
                    );
                }
            }
        }
        if response.clicked() {
            response.request_focus();
        }
        if response.has_focus() {
            ui.input(|i| {
                for (key, d) in [
                    (egui::Key::ArrowLeft, vec2(-8., 0.)),
                    (egui::Key::ArrowRight, vec2(8., 0.)),
                    (egui::Key::ArrowUp, vec2(0., -8.)),
                    (egui::Key::ArrowDown, vec2(0., 8.)),
                ] {
                    if i.key_pressed(key) {
                        self.orbit(d);
                    }
                }
                if i.key_pressed(egui::Key::Plus) {
                    self.zoom_at(1.2, center, center);
                }
                if i.key_pressed(egui::Key::Minus) {
                    self.zoom_at(1. / 1.2, center, center);
                }
            });
        }
        let mut low = [f64::INFINITY; 3];
        let mut high = [f64::NEG_INFINITY; 3];
        let focused = self
            .focused
            .as_ref()
            .filter(|id| objects.iter().any(|o| &o.id == *id));
        for o in objects
            .iter()
            .filter(|o| focused.is_none_or(|id| *id == o.id))
        {
            for a in 0..3 {
                low[a] = low[a].min(o.bounds[0][a]);
                high[a] = high[a].max(o.bounds[1][a]);
            }
        }
        if objects.is_empty() {
            low = [0.; 3];
            high = [bed, bed, 0.];
        }
        // Fit the default isometric projection once, keeping orbit scale constant.
        let [w, d, h] = std::array::from_fn(|i| (high[i] - low[i]) as f32);
        let width = (0.87 * w + 0.50 * d).max(12.0);
        let height = (0.32 * w + 0.55 * d + 0.78 * h).max(12.0);
        let scale = (rect.width() * 0.84 / width).min(rect.height() * 0.82 / height) * self.zoom;
        let (s, c) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        let project = |point: [f64; 3]| {
            let [x, y, z] = std::array::from_fn(|a| (point[a] - (low[a] + high[a]) * 0.5) as f32);
            let lateral = x * c - y * s;
            let back = x * s + y * c;
            (
                center + self.pan + vec2(lateral, -back * sp - z * cp) * scale,
                -back * cp + z * sp,
            )
        };
        let grid = Stroke::new(1., Color32::from_rgb(197, 213, 207));
        for n in (0..=bed as usize).step_by(10) {
            let n = n as f64;
            for (a, b) in [([0., n, 0.], [bed, n, 0.]), ([n, 0., 0.], [n, bed, 0.])] {
                painter.line_segment([project(a).0, project(b).0], grid);
            }
        }
        let mut faces = Vec::new();
        let mut wires = Vec::new();
        for (index, obj) in objects.iter().enumerate() {
            if !obj.visible {
                continue;
            }
            let projected: Vec<_> = obj.mesh.vertices.iter().map(|&v| project(v)).collect();
            for tri in &obj.mesh.triangles {
                let [a, b, c] = tri.map(|n| projected[n as usize]);
                if obj.wire {
                    for edge in [[a.0, b.0], [b.0, c.0], [c.0, a.0]] {
                        wires.push(egui::Shape::line_segment(
                            edge,
                            Stroke::new(0.75, Color32::from_rgba_unmultiplied(35, 97, 200, 100)),
                        ));
                    }
                    continue;
                }
                let depth = (a.1 + b.1 + c.1) / 3.;
                let [p, q, r] = tri.map(|i| obj.mesh.vertices[i as usize]);
                let u: [f64; 3] = std::array::from_fn(|i| q[i] - p[i]);
                let v: [f64; 3] = std::array::from_fn(|i| r[i] - p[i]);
                let [nx, ny, nz] = [
                    u[1] * v[2] - u[2] * v[1],
                    u[2] * v[0] - u[0] * v[2],
                    u[0] * v[1] - u[1] * v[0],
                ];
                let light =
                    (-0.36 * nx - 0.48 * ny + 0.8 * nz) / nx.hypot(ny).hypot(nz).max(f64::EPSILON);
                let shade = 0.68 + 0.32 * light as f32;
                let base = if index == *selected {
                    [215, 143, 66]
                } else {
                    [61, 153, 144]
                };
                let color = Color32::from_rgb(
                    (base[0] as f32 * shade) as u8,
                    (base[1] as f32 * shade) as u8,
                    (base[2] as f32 * shade) as u8,
                );
                faces.push((depth, index, [a.0, b.0, c.0], color));
            }
        }
        faces.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        let click = response
            .clicked()
            .then(|| response.interact_pointer_pos())
            .flatten();
        let mut mesh = egui::Mesh::default();
        for (_, i, tri, color) in faces {
            if click.is_some_and(|p| contains(tri, p)) {
                *selected = i;
            }
            let start = mesh.vertices.len() as u32;
            for p in tri {
                mesh.colored_vertex(p, color);
            }
            mesh.add_triangle(start, start + 1, start + 2);
        }
        painter.add(mesh);
        painter.extend(wires);
        painter.text(
            pos2(rect.left() + 12., rect.bottom() - 12.),
            egui::Align2::LEFT_BOTTOM,
            "XYZ   /   mm",
            egui::FontId::monospace(12.),
            Color32::from_rgb(63, 90, 85),
        );
    }
}
fn contains([a, b, c]: [Pos2; 3], p: Pos2) -> bool {
    let cross = |a: Pos2, b: Pos2| (b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x);
    let v = [cross(a, b), cross(b, c), cross(c, a)];
    v.iter().all(|n| *n > 0.) || v.iter().all(|n| *n < 0.)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn touch_rebases_and_zooms_about_the_centroid() {
        let r = Rect::from_min_size(Pos2::ZERO, vec2(400., 300.));
        let mut c = Camera::default();
        c.touch((0, 1), TouchPhase::Start, pos2(100., 80.), r);
        c.touch((0, 1), TouchPhase::Move, pos2(110., 80.), r);
        let yaw = c.yaw;
        c.touch((0, 2), TouchPhase::Start, pos2(210., 80.), r);
        c.touch((0, 2), TouchPhase::Move, pos2(260., 80.), r);
        assert_eq!(c.yaw, yaw);
        assert!((c.zoom - 1.5).abs() < 0.001);
        c.touch((0, 2), TouchPhase::End, pos2(260., 80.), r);
        c.touch((0, 1), TouchPhase::Move, pos2(110., 80.), r);
        assert_eq!(c.yaw, yaw);
        c.touch((0, 1), TouchPhase::Cancel, pos2(110., 80.), r);
        assert!(c.contacts.is_empty());
    }
}
