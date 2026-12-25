use eframe::egui::{self, pos2, vec2, Color32, Pos2, Rect, Sense, Stroke, TouchPhase, Vec2};
use layerwork_domain::Mesh;
use std::collections::BTreeMap;

fn filament_color(s: &str) -> Option<Color32> {
    let hex = s.strip_prefix('#')?;
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let [_, r, g, b] = u32::from_str_radix(hex, 16).ok()?.to_be_bytes();
    Some(Color32::from_rgb(r, g, b))
}

pub struct Object {
    pub invalid: bool,
    pub wire: bool,
    pub visible: bool,
    pub name: String,
    pub id: String,
    pub mesh: Mesh,
    pub bounds: [[f64; 3]; 2],
    body_vertices: usize,
    body_faces: usize,
    /// Exclusive end of each region's contiguous face range and its color.
    palette: Vec<(usize, Color32)>,
}
impl Object {
    pub fn new(name: String, id: String, mesh: Mesh) -> Self {
        let mut object = Self {
            invalid: false,
            wire: false,
            visible: true,
            name,
            id,
            body_vertices: mesh.vertices.len(),
            body_faces: mesh.triangles.len(),
            palette: Vec::new(),
            mesh,
            bounds: [[0.; 3]; 2],
        };
        object.paint("#3D9990", None);
        object
    }

    /// Display placed volumes as one selectable object. Repainting replaces
    /// the previous inlay without changing the original body's triangles.
    pub fn paint(&mut self, body: &str, inlay: Option<(Mesh, &str)>) {
        self.paint_regions(body, inlay.into_iter().collect());
    }

    /// Paint a body and any number of already positioned regions. Each
    /// region has its own mesh indices, even when two use the same spool.
    pub fn paint_regions(&mut self, body: &str, others: Vec<(Mesh, &str)>) {
        self.mesh.vertices.truncate(self.body_vertices);
        self.mesh.triangles.truncate(self.body_faces);
        self.palette.clear();
        self.palette.push((
            self.body_faces,
            filament_color(body).unwrap_or(Color32::GRAY),
        ));
        for (extra, color) in others {
            let offset = self.mesh.vertices.len() as u32;
            self.mesh.vertices.extend(extra.vertices);
            self.mesh
                .triangles
                .extend(extra.triangles.into_iter().map(|t| t.map(|i| i + offset)));
            self.palette.push((
                self.mesh.triangles.len(),
                filament_color(color).unwrap_or(Color32::GRAY),
            ));
        }
        self.bounds = [[f64::INFINITY; 3], [f64::NEG_INFINITY; 3]];
        for point in &self.mesh.vertices {
            for (i, &value) in point.iter().enumerate() {
                self.bounds[0][i] = self.bounds[0][i].min(value);
                self.bounds[1][i] = self.bounds[1][i].max(value);
            }
        }
    }

    fn color(&self, face: usize) -> Color32 {
        let region = self.palette.partition_point(|&(end, _)| end <= face);
        self.palette[region].1
    }
}

// Adjacent front-facing triangles share the same edge. Only unpaired edges
// can contribute to the silhouette. Fill after stroking so internal contours
// and occluded regions stay hidden, including the seam around an inlay.
fn outline(
    painter: &egui::Painter,
    projected: &[(Pos2, f32)],
    triangles: &[[u32; 3]],
    invalid: bool,
) {
    let mut boundary = std::collections::HashSet::new();
    for &[a, b, c] in triangles {
        let [p, q, r] = [a, b, c].map(|i| projected[i as usize].0);
        if (q.x - p.x) * (r.y - p.y) >= (q.y - p.y) * (r.x - p.x) {
            continue;
        }
        for (i, j) in [(a, b), (b, c), (c, a)] {
            let edge = (i.min(j), i.max(j));
            if !boundary.insert(edge) {
                boundary.remove(&edge);
            }
        }
    }
    for stroke in [
        Stroke::new(6., Color32::WHITE),
        Stroke::new(
            3.5,
            if invalid {
                Color32::from_rgb(185, 46, 28)
            } else {
                Color32::from_rgb(16, 78, 94)
            },
        ),
    ] {
        painter.extend(boundary.iter().map(|&(a, b)| {
            egui::Shape::line_segment([projected[a as usize].0, projected[b as usize].0], stroke)
        }));
    }
}

pub struct Camera {
    yaw: f32,
    pitch: f32,
    zoom: f32,
    pan: Vec2,
    contacts: BTreeMap<(u64, u64), Pos2>,
    tap_start: Option<Pos2>,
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
            tap_start: None,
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
    fn cancel_touches(&mut self) {
        self.contacts.clear();
        self.tap_start = None;
    }
    fn touch(&mut self, id: (u64, u64), phase: TouchPhase, p: Pos2, rect: Rect) -> Option<Pos2> {
        const TAP_RADIUS: f32 = 5.;
        match phase {
            TouchPhase::Start => {
                if rect.contains(p) {
                    self.tap_start = self.contacts.is_empty().then_some(p);
                    self.contacts.insert(id, p);
                }
            }
            TouchPhase::End | TouchPhase::Cancel => {
                self.contacts.remove(&id)?;
                if let Some(origin) = self.tap_start.take() {
                    if phase == TouchPhase::End
                        && origin.distance(p) <= TAP_RADIUS
                        && rect.contains(p)
                    {
                        return Some(p);
                    }
                }
            }
            TouchPhase::Move => {
                let last = std::mem::replace(self.contacts.get_mut(&id)?, p);
                if self.contacts.len() == 1 {
                    if self
                        .tap_start
                        .is_some_and(|origin| origin.distance(p) <= TAP_RADIUS)
                    {
                        return None;
                    }
                    self.tap_start = None;
                    self.orbit(p - last);
                } else if self.contacts.len() == 2 {
                    // Keep each movement relative to the current pair, so
                    // adding or lifting a finger never reuses an old span.
                    let (_, &other) = self.contacts.iter().find(|(key, _)| **key != id)?;
                    let old_span = other.distance(last);
                    let new_span = other.distance(p);
                    if old_span > 1.0 && new_span > 1.0 {
                        self.zoom_at(
                            new_span / old_span,
                            other + (last - other) * 0.5,
                            rect.center(),
                        );
                    }
                    self.pan += (p - last) * 0.5;
                }
            }
        }
        None
    }
    fn keyboard(
        &mut self,
        input: &mut egui::InputState,
        center: Pos2,
        objects: &[Object],
        selected: &mut usize,
    ) {
        use egui::{Key, Modifiers};
        let plain = Modifiers::NONE;
        for (key, delta) in [
            (Key::ArrowLeft, vec2(-8., 0.)),
            (Key::ArrowRight, vec2(8., 0.)),
            (Key::ArrowUp, vec2(0., -8.)),
            (Key::ArrowDown, vec2(0., 8.)),
        ] {
            if input.consume_key(Modifiers::SHIFT, key) {
                self.pan += delta * 2.;
            } else if input.consume_key(plain, key) {
                self.orbit(delta);
            }
        }
        if input.consume_key(plain, Key::Plus) || input.consume_key(plain, Key::Equals) {
            self.zoom_at(1.2, center, center);
        }
        if input.consume_key(plain, Key::Minus) {
            self.zoom_at(1. / 1.2, center, center);
        }
        if input.consume_key(plain, Key::Home) {
            self.fit(None);
        }
        if input.consume_key(plain, Key::F) {
            self.fit(objects.get(*selected).filter(|o| o.visible));
        }
        for (key, forward) in [(Key::PageUp, false), (Key::PageDown, true)] {
            if input.consume_key(plain, key) {
                let n = objects.len();
                for step in 1..=n {
                    let i = (*selected + if forward { step } else { n - step }) % n;
                    if objects[i].visible && !objects[i].wire {
                        *selected = i;
                        if self.focused.is_some() {
                            self.fit(Some(&objects[i]));
                        }
                        break;
                    }
                }
            }
        }
    }
    fn interact(
        &mut self,
        ui: &mut egui::Ui,
        response: &egui::Response,
        objects: &[Object],
        selected: &mut usize,
    ) -> Option<Pos2> {
        let rect = response.rect;
        let center = rect.center();
        if !response.enabled() || !ui.input(|i| i.focused) {
            self.cancel_touches();
            return None;
        }
        let mut click = None;
        let mut using_touch = !self.contacts.is_empty();
        let events = ui.input(|i| {
            i.events
                .iter()
                .filter_map(|e| match e {
                    egui::Event::Touch {
                        device_id,
                        id,
                        phase,
                        pos,
                        ..
                    } => Some(((device_id.0, id.0), *phase, *pos)),
                    _ => None,
                })
                .collect::<Vec<_>>()
        });
        for (id, phase, p) in events {
            using_touch = true;
            if phase == TouchPhase::Start
                && (!response.interact_rect.contains(p)
                    || ui.ctx().layer_id_at(p) != Some(response.layer_id))
            {
                continue;
            }
            click = self.touch(id, phase, p, rect).or(click);
        }
        // Touch also generates synthetic mouse events. Never replay those
        // events as an extra orbit, click, or zoom.
        if !using_touch {
            if response.dragged_by(egui::PointerButton::Primary) {
                self.orbit(response.drag_delta());
            }
            if response.dragged_by(egui::PointerButton::Middle) {
                self.pan += response.drag_delta();
            }
            if response.hovered() {
                let scroll = ui.input_mut(|i| {
                    // Prevent the enclosing scroll area from moving under
                    // the pointer. Wheel events outside the canvas pass through.
                    i.smooth_scroll_delta.y = 0.;
                    i.raw_scroll_delta.y
                });
                if scroll != 0.0 {
                    self.zoom_at(
                        (scroll * 0.003).exp(),
                        response.hover_pos().unwrap_or(center),
                        center,
                    );
                }
            }
            if response.clicked_by(egui::PointerButton::Primary) {
                click = response.interact_pointer_pos();
            }
        }
        if click.is_some() || response.drag_started() {
            response.request_focus();
        }
        if response.has_focus() {
            ui.memory_mut(|m| {
                m.set_focus_lock_filter(
                    response.id,
                    egui::EventFilter {
                        horizontal_arrows: true,
                        vertical_arrows: true,
                        ..Default::default()
                    },
                )
            });
            ui.input_mut(|i| self.keyboard(i, center, objects, selected));
        }
        click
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
        let click = self.interact(ui, &response, objects, selected);
        let mut low = [f64::INFINITY; 3];
        let mut high = [f64::NEG_INFINITY; 3];
        let focused = self
            .focused
            .as_ref()
            .filter(|id| objects.iter().any(|o| o.visible && &o.id == *id));
        for o in objects
            .iter()
            .filter(|o| o.visible && focused.is_none_or(|id| *id == o.id))
        {
            for a in 0..3 {
                low[a] = low[a].min(o.bounds[0][a]);
                high[a] = high[a].max(o.bounds[1][a]);
            }
        }
        if !low[0].is_finite() {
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
        let corners = [[0., 0., 0.], [bed, 0., 0.], [bed, bed, 0.], [0., bed, 0.]];
        painter.add(egui::Shape::closed_line(
            corners.map(|p| project(p).0).to_vec(),
            Stroke::new(1.6, Color32::from_rgb(94, 132, 124)),
        ));
        let mut faces = Vec::new();
        let mut wires = Vec::new();
        for (index, obj) in objects.iter().enumerate() {
            if !obj.visible {
                continue;
            }
            let projected: Vec<_> = obj.mesh.vertices.iter().map(|&v| project(v)).collect();
            if (obj.invalid || index == *selected) && !obj.wire {
                outline(&painter, &projected, &obj.mesh.triangles, obj.invalid);
            }
            for (face_index, tri) in obj.mesh.triangles.iter().enumerate() {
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
                let [red, green, blue, _] = obj.color(face_index).to_array();
                let [red, green, blue] =
                    [red, green, blue].map(|channel| (channel as f32 * shade) as u8);
                let color = Color32::from_rgb(red, green, blue);
                faces.push((depth, index, [a.0, b.0, c.0], color));
            }
        }
        faces.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        let mut mesh = egui::Mesh::default();
        for (_, i, tri, color) in faces {
            if click.is_some_and(|p| contains(tri, p)) {
                *selected = i;
                ui.ctx().request_repaint();
            }
            let start = mesh.vertices.len() as u32;
            for p in tri {
                mesh.colored_vertex(p, color);
            }
            mesh.add_triangle(start, start + 1, start + 2);
        }
        painter.add(mesh);
        painter.extend(wires);
        let origin = pos2(rect.left() + 33., rect.bottom() - 33.);
        for (label, axis, color) in [
            ("X", vec2(c, -s * sp), Color32::from_rgb(164, 58, 42)),
            ("Y", vec2(-s, -c * sp), Color32::from_rgb(23, 108, 73)),
            ("Z", vec2(0., -cp), Color32::from_rgb(40, 88, 162)),
        ] {
            painter.line_segment([origin, origin + axis * 19.], Stroke::new(2., color));
            painter.text(
                origin + axis * 26.,
                egui::Align2::CENTER_CENTER,
                label,
                egui::FontId::monospace(11.),
                color,
            );
        }
        if let Some(object) = objects.get(*selected).filter(|o| o.visible && !o.wire) {
            let [w, d, h] = std::array::from_fn(|i| object.bounds[1][i] - object.bounds[0][i]);
            let text = format!("{w:.1} × {d:.1} × {h:.1} mm");
            let label = painter.layout_no_wrap(
                text,
                egui::FontId::monospace(12.),
                Color32::from_rgb(32, 65, 64),
            );
            if label.size().x + 86. < rect.width() {
                let at = rect.right_bottom() - label.size() - vec2(12., 11.);
                painter.rect_filled(
                    Rect::from_min_size(at, label.size()).expand(5.),
                    4.,
                    Color32::from_white_alpha(228),
                );
                painter.galley(at, label, Color32::BLACK);
            }
        }
        if response.has_focus() {
            painter.rect_stroke(
                rect,
                5.,
                Stroke::new(2., Color32::from_rgb(11, 111, 103)),
                egui::StrokeKind::Inside,
            );
        }
        response.on_hover_text("Drag to orbit · Middle drag to pan · Wheel to zoom\nArrows orbit · Shift + arrows pan · + / − zoom\nPage Up / Down select · F fits selection · Home resets");
    }
}
fn contains([a, b, c]: [Pos2; 3], p: Pos2) -> bool {
    let cross = |a: Pos2, b: Pos2| (b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x);
    let v = [cross(a, b), cross(b, c), cross(c, a)];
    // Include shared edges, but never pick a triangle projected to a line.
    v.iter().sum::<f32>().abs() > f32::EPSILON
        && (v.iter().all(|n| *n >= 0.) || v.iter().all(|n| *n <= 0.))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn inlay_paints_one_object_and_replacement_never_duplicates_geometry() {
        let part = layerwork_domain::Scene::pins().parts.remove(0);
        let (body, ring) = part.inlaid_pin().unwrap();
        let mut object = Object::new(part.name, part.id, body.clone());
        for _ in 0..2 {
            object.paint("#187b82", Some((ring.clone(), "#F6A036")));
            assert_eq!(object.color(0), Color32::from_rgb(24, 123, 130));
            assert_eq!(
                object.color(body.triangles.len()),
                Color32::from_rgb(246, 160, 54)
            );
            assert_eq!(
                object.mesh.triangles.len(),
                body.triangles.len() + ring.triangles.len()
            );
            let face = object.mesh.triangles[body.triangles.len()];
            assert_eq!(
                face.map(|v| object.mesh.vertices[v as usize]),
                ring.triangles[0].map(|v| ring.vertices[v as usize])
            );
            object.mesh.validate().unwrap();
        }
        object.paint("#000000", None);
        assert_eq!(object.mesh, body);
        assert_eq!(object.color(0), Color32::BLACK);
        assert!(filament_color("#héllo").is_none());
    }
    #[test]
    fn four_regions_use_local_indices_and_repainting_restores_bounds() {
        let part = layerwork_domain::Scene::pins().parts.remove(0);
        let mesh = part.placed_mesh().unwrap();
        let n = mesh.triangles.len();
        let mut object = Object::new(part.name, part.id, mesh.clone());
        let original_bounds = object.bounds;
        let shifted = |z: f64| {
            let mut m = mesh.clone();
            for v in &mut m.vertices {
                v[2] += z;
            }
            m
        };
        object.paint_regions(
            "#FF0000",
            vec![
                (shifted(16.), "#00ff00"),
                (shifted(32.), "#0000FF"),
                (shifted(48.), "#FF0000"),
            ],
        );
        object.mesh.validate().unwrap();
        assert_eq!(object.mesh.triangles.len(), 4 * n);
        for (i, expected) in [Color32::RED, Color32::GREEN, Color32::BLUE, Color32::RED]
            .into_iter()
            .enumerate()
        {
            assert_eq!(object.color(i * n), expected);
            assert_eq!(object.color((i + 1) * n - 1), expected);
            let vertex = object.mesh.triangles[i * n][0] as usize;
            assert_eq!(
                vertex,
                i * mesh.vertices.len() + mesh.triangles[0][0] as usize
            );
        }
        assert_eq!(object.bounds[1][2], original_bounds[1][2] + 48.);
        object.paint("#111111", None);
        assert_eq!(object.mesh, mesh);
        assert_eq!(object.bounds, original_bounds);
    }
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
        let pivot = pos2(160., 80.) - r.center();
        assert_eq!(r.center() + c.pan + pivot * c.zoom, pos2(185., 80.));
        c.touch((0, 2), TouchPhase::End, pos2(260., 80.), r);
        c.touch((0, 1), TouchPhase::Move, pos2(110., 80.), r);
        assert_eq!(c.yaw, yaw);
        let pan = c.pan;
        c.touch((0, 2), TouchPhase::Start, pos2(300., 110.), r);
        c.touch((0, 2), TouchPhase::Move, pos2(300., 110.), r);
        assert_eq!(pan, c.pan);
        assert_eq!(c.zoom, 1.5);
        c.touch((0, 2), TouchPhase::Cancel, pos2(300., 110.), r);
        c.touch((0, 1), TouchPhase::Cancel, pos2(110., 80.), r);
        assert!(c.contacts.is_empty());
    }

    #[test]
    fn taps_do_not_orbit_and_gestures_cannot_end_in_a_tap() {
        let r = Rect::from_min_size(Pos2::ZERO, vec2(400., 300.));
        let mut c = Camera::default();
        let p = pos2(90., 100.);
        c.touch((0, 1), TouchPhase::Start, p, r);
        c.touch((0, 1), TouchPhase::Move, p + vec2(1., 1.), r);
        assert_eq!(c.touch((0, 1), TouchPhase::End, p, r), Some(p));
        assert_eq!(c.yaw, Camera::default().yaw);
        c.touch((0, 1), TouchPhase::Start, p, r);
        c.touch((0, 2), TouchPhase::Start, p + vec2(50., 0.), r);
        assert_eq!(c.touch((0, 2), TouchPhase::End, p, r), None);
        assert_eq!(c.touch((0, 1), TouchPhase::End, p, r), None);
        c.touch((0, 1), TouchPhase::Start, p, r);
        c.cancel_touches();
        c.touch((0, 1), TouchPhase::Move, p + vec2(90., 10.), r);
        assert_eq!(c.yaw, Camera::default().yaw);
        assert_eq!(c.touch((0, 1), TouchPhase::End, p, r), None);
        c.touch((0, 1), TouchPhase::Start, pos2(-5., 30.), r);
        assert!(c.contacts.is_empty());
    }

    #[test]
    fn keyboard_navigation_preserves_geometry_and_skips_hidden_parts() {
        use egui::{Key, Modifiers};
        let mut objects = layerwork_domain::Scene::pins()
            .parts
            .into_iter()
            .map(|part| {
                let mesh = part.placed_mesh().unwrap();
                Object::new(part.name, part.id, mesh)
            })
            .collect::<Vec<_>>();
        objects[1].visible = false;
        let before = objects[0].mesh.clone();
        let mut camera = Camera::default();
        let mut selected = 0;
        let mut press = |camera: &mut Camera, key, modifiers| {
            let mut i = egui::InputState::default();
            i.events.push(egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers,
            });
            camera.keyboard(&mut i, Pos2::ZERO, &objects, &mut selected);
            selected
        };
        press(&mut camera, Key::ArrowRight, Modifiers::SHIFT);
        assert_eq!(camera.pan, vec2(16., 0.));
        press(&mut camera, Key::Plus, Modifiers::NONE);
        assert!(camera.zoom > 1.);
        press(&mut camera, Key::F, Modifiers::NONE);
        assert_eq!(camera.focused.as_ref(), Some(&objects[0].id));
        assert_eq!(press(&mut camera, Key::PageDown, Modifiers::NONE), 2);
        assert_eq!(camera.focused.as_ref(), Some(&objects[2].id));
        assert_eq!(press(&mut camera, Key::PageUp, Modifiers::NONE), 0);
        press(&mut camera, Key::Home, Modifiers::NONE);
        assert!(camera.focused.is_none());
        assert_eq!(objects[0].mesh, before);
    }
}
