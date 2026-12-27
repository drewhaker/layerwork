mod comparison;
pub use comparison::ComparisonCamera;
mod cube;
mod environment;
mod lighting;
mod placement;
pub use placement::PlacementMap;
mod preview;
mod raster;
pub use preview::{plate_thumbnail, thumbnail};

use eframe::egui::{self, pos2, vec2, Color32, Pos2, Rect, Sense, Stroke, TouchPhase, Vec2};
use egui::emath::GuiRounding;
use layerwork_domain::{Mesh, Printer};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};

/// Printer-space constraints shared by the angled view and the placement tool.
pub struct Plate {
    pub printer: Printer,
    pub clearance: layerwork_domain::FitOptions,
}

impl Plate {
    /// Printer exclusions follow the selected machine, never the saved
    /// design's user-reserved areas or process settings.
    pub fn reserved_areas(&self) -> impl Iterator<Item = ([f64; 2], [f64; 2])> + '_ {
        self.clearance
            .reserved
            .iter()
            .copied()
            .chain(self.printer.excluded_corner_mm().map(|hi| ([0.; 2], hi)))
    }
}

/// A selection can change on click. Its accent belongs to the active tool,
/// independent of the stock color used to paint the mesh.
pub struct Selection<'a> {
    pub index: &'a mut usize,
    pub accent: Color32,
}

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
    // Geometry, shading and the cache identity change together in paint_regions.
    mesh: Mesh,
    normals: lighting::Normals,
    revision: u64,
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
            normals: Default::default(),
            revision: 0,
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
        // A preview can replace an object with the same ID and bounds. Do not
        // key the viewport by ID, allocation address or triangle count alone.
        static NEXT_REVISION: AtomicU64 = AtomicU64::new(1);
        self.revision = NEXT_REVISION.fetch_add(1, Ordering::Relaxed);
        self.normals = lighting::Normals::new(&self.mesh);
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

#[derive(Clone, Copy)]
struct Bounds {
    low: [f64; 3],
    high: [f64; 3],
}

impl Bounds {
    fn of<'a>(mut objects: impl Iterator<Item = &'a Object>) -> Option<Self> {
        let [mut low, mut high] = objects.next()?.bounds;
        for o in objects {
            for a in 0..3 {
                low[a] = low[a].min(o.bounds[0][a]);
                high[a] = high[a].max(o.bounds[1][a]);
            }
        }
        Some(Self { low, high })
    }

    fn center(self) -> [f64; 3] {
        std::array::from_fn(|i| (self.low[i] + self.high[i]) * 0.5)
    }

    fn size(self) -> [f32; 3] {
        std::array::from_fn(|i| (self.high[i] - self.low[i]) as f32)
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Projection {
    center: [f64; 3],
    offset: Vec2,
    scale: f32,
    /// Reciprocal eye distance in mm. Zero selects orthographic projection.
    perspective: f32,
    yaw: (f32, f32),
    pitch: (f32, f32),
}

impl Projection {
    // Coordinates are local to the canvas so scrolling the page doesn't
    // invalidate a rendered frame. Increasing depth is closer to the camera.
    fn project(&self, point: [f64; 3]) -> (Vec2, f32) {
        let [x, y, z] = std::array::from_fn(|a| (point[a] - self.center[a]) as f32);
        let (s, c) = self.yaw;
        let (sp, cp) = self.pitch;
        let lateral = x * c - y * s;
        let back = x * s + y * c;
        let depth = -back * cp + z * sp;
        // Dividing depth by the same homogeneous w makes the depth field
        // affine in screen space under both projections. The lens always
        // sits outside the complete model bounds, including hidden parts.
        let w = (1. - self.perspective * depth).max(0.001);
        (
            self.offset + vec2(lateral, -back * sp - z * cp) * (self.scale / w),
            depth / w,
        )
    }
}

const YAW: f32 = 0.475;
const PITCH: f32 = 0.395;

#[derive(Default, Debug, PartialEq)]
enum Framing {
    #[default]
    Plate,
    Parts,
    Selection(String),
}

pub struct Camera {
    raster: raster::Cache,
    yaw: f32,
    pitch: f32,
    zoom: f32,
    pan: Vec2,
    pan_mode: bool,
    axis: Option<cube::Axis>,
    contacts: BTreeMap<(u64, u64), Pos2>,
    tap_start: Option<Pos2>,
    framing: Framing,
}
impl Default for Camera {
    fn default() -> Self {
        Self {
            raster: raster::Cache::default(),
            yaw: YAW,
            pitch: PITCH,
            zoom: 1.0,
            pan: Vec2::ZERO,
            pan_mode: false,
            axis: None,
            contacts: BTreeMap::new(),
            tap_start: None,
            framing: Framing::Plate,
        }
    }
}
impl Camera {
    pub fn fit(&mut self, object: Option<&Object>) {
        self.reframe(object.map_or(Framing::Plate, |o| Framing::Selection(o.id.clone())));
    }

    /// Fit the visible parts as a group. This is separate from Home, which
    /// always brings the physical plate and its clearance areas into view.
    pub fn fit_parts(&mut self) {
        self.reframe(Framing::Parts);
    }

    fn reframe(&mut self, framing: Framing) {
        *self = Self {
            framing,
            pan_mode: self.pan_mode,
            ..Self::default()
        };
    }
    pub fn set_pan_mode(&mut self, pan: bool) {
        self.pan_mode = pan;
    }

    /// Match Page Up/Down when a card or the part menu changes selection.
    /// An unfitted camera keeps its current pan and zoom.
    pub fn follow_selection(&mut self, object: Option<&Object>) {
        if matches!(&self.framing, Framing::Selection(id) if Some(id.as_str()) != object.map(|p| p.id.as_str()))
        {
            self.fit(object);
        }
    }

    pub fn pan_mode(&self) -> bool {
        self.pan_mode
    }

    fn drag(&mut self, delta: Vec2) {
        if self.pan_mode() {
            self.pan += delta;
        } else {
            self.orbit(delta);
        }
    }

    fn align(&mut self, axis: cube::Axis) {
        if self.axis == Some(axis) {
            self.fit(None);
        } else {
            (self.yaw, self.pitch) = axis.angles();
            self.axis = Some(axis);
            self.pan = Vec2::ZERO;
            self.zoom = 1.;
        }
    }

    fn orbit(&mut self, d: Vec2) {
        self.axis = None;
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
                    self.drag(p - last);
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
        for (key, axis) in [
            (Key::X, cube::Axis::X),
            (Key::Y, cube::Axis::Y),
            (Key::Z, cube::Axis::Z),
        ] {
            if input.consume_key(plain, key) {
                self.align(axis);
            }
        }
        if input.consume_key(plain, Key::Home) {
            self.fit(None);
        }
        if input.consume_key(Modifiers::SHIFT, Key::F) {
            self.fit_parts();
        } else if input.consume_key(plain, Key::F) {
            self.fit(objects.get(*selected).filter(|o| o.visible));
        }
        for (key, forward) in [(Key::PageUp, false), (Key::PageDown, true)] {
            if input.consume_key(plain, key) {
                let n = objects.len();
                for step in 1..=n {
                    let i = (*selected + if forward { step } else { n - step }) % n;
                    if objects[i].visible && !objects[i].wire {
                        *selected = i;
                        if matches!(self.framing, Framing::Selection(_)) {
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
        cube: Rect,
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
                && (cube.contains(p)
                    || !response.interact_rect.contains(p)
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
                self.drag(response.drag_delta());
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
        printer: Printer,
        height: f32,
    ) {
        self.draw_workspace(
            ui,
            objects,
            Selection {
                index: selected,
                accent: crate::skin::ORANGE,
            },
            &Plate {
                printer,
                clearance: Default::default(),
            },
            height,
            None,
        );
    }

    fn projection(&self, size: Vec2, objects: &[Object], bed: [f64; 2]) -> Projection {
        let mut visible = objects.iter().filter(|o| o.visible);
        let parts = Bounds::of(visible.clone());
        let floor = [bed[0], bed[1], 0.];
        let mut scene = parts.unwrap_or(Bounds {
            low: [0.; 3],
            high: floor,
        });
        // Home is a stable view of the physical bed. Moving one part must not
        // recenter the camera on it and make the change appear to do nothing.
        // Keep out-of-bounds geometry visible so it can be recovered.
        for (i, extent) in floor.into_iter().enumerate() {
            scene.low[i] = scene.low[i].min(0.);
            scene.high[i] = scene.high[i].max(extent);
        }
        let focus = match &self.framing {
            Framing::Plate => None,
            Framing::Parts => parts,
            Framing::Selection(id) => visible.find(|o| &o.id == id).map(|o| Bounds {
                low: o.bounds[0],
                high: o.bounds[1],
            }),
        };
        let bounds = focus.unwrap_or(scene);
        let [w, d, h] = bounds.size();
        // Look a little further down at broad, shallow trays and brackets
        // to show their inside surfaces without changing model proportions.
        let tray = ((d / w.max(0.001) - 0.4) / 0.6).clamp(0., 1.)
            * ((d.min(w) / h.max(0.001) - 1.2) / 1.7).clamp(0., 1.);
        let tilt = if self.axis.is_some() { 0. } else { tray * 0.19 };
        let home = PITCH + tilt;
        // Fit once at the home angle. Keeping this scale during orbit avoids
        // making the model pulse as the projected dimensions change.
        let (s, c) = YAW.sin_cos();
        let (sp, cp) = home.sin_cos();
        let width = (w * c + d * s).max(0.001);
        let height = ((w * s + d * c) * sp + h * cp).max(0.001);
        let (width, height) = match self.axis {
            Some(cube::Axis::X) => (d, h),
            Some(cube::Axis::Y) => (w, h),
            Some(cube::Axis::Z) => (w, d),
            None => (width, height),
        };
        let baseline = environment::baseline(size, self.axis.is_some());
        let bottom = baseline - (size.y * 0.03).clamp(8., 18.);
        // A newly focused broad part sits below the import notice. Vary
        // clearance with the tray tilt so fitting a pin stays unchanged.
        let mut top = (size.y * 0.15).min(78.);
        if focus.is_some() && self.axis.is_none() {
            top += (size.y * 0.125).min(92.) * tray;
        }
        let vertical = (size.y * 0.73).min((bottom - top) * 0.95);
        let [sw, sd, sh] = scene.size();
        let perspective = if self.axis.is_none() {
            0.13 / sw.hypot(sd).hypot(sh).max(0.001)
        } else {
            0.
        };
        // The front right corner of a deep, narrow object can be closer
        // than the target plane. Leave room for its magnified silhouette
        // and the selection stroke on the short side of the biased view.
        let bias_x = size.x * 0.025;
        let right_depth = ((d * c - w * s) * cp + h * sp) * 0.5;
        let safe_width =
            (size.x - 2. * (bias_x + bias_x.min(10.))) * (1. - perspective * right_depth);
        let span = (size.x
            * if focus.is_some() {
                0.90 - tilt * 0.88
            } else {
                0.88
            })
        .min(safe_width);
        let scale = (span / width.max(0.001)).min(vertical / height.max(0.001));
        let bias_y = (size.y * 0.034).min(bottom - height * scale * 0.53 - size.y * 0.5);
        Projection {
            center: bounds.center(),
            offset: size * 0.5 + self.pan + vec2(bias_x, bias_y) * self.zoom,
            scale: scale * self.zoom,
            perspective,
            yaw: self.yaw.sin_cos(),
            pitch: (self.pitch + tilt)
                .min(std::f32::consts::FRAC_PI_2)
                .sin_cos(),
        }
    }

    /// The diameter describes the selected upright shank, never its head.
    pub fn draw_workspace(
        &mut self,
        ui: &mut egui::Ui,
        objects: &[Object],
        selection: Selection<'_>,
        plate: &Plate,
        height: f32,
        pin_diameter_mm: Option<f64>,
    ) -> egui::Response {
        let (response, painter) = ui.allocate_painter(
            vec2(ui.available_width(), height.max(125.0)),
            Sense::click_and_drag(),
        );
        let rect = response.rect.round_to_pixels(painter.pixels_per_point());
        let Selection {
            index: selected,
            accent,
        } = selection;
        let before = *selected;
        let previous = (self.yaw, self.pitch, self.zoom, self.pan);
        let cube = cube::Cube::new(rect);
        let hover = cube.interact(ui, &response, self);
        let click = self.interact(ui, &response, cube.rect, objects, selected);
        if !rect.is_positive() || !rect.intersects(painter.clip_rect()) {
            return response;
        }
        if self.axis.is_none() && previous != (self.yaw, self.pitch, self.zoom, self.pan) {
            self.raster.motion(ui.ctx());
        }
        let view = self.projection(rect.size(), objects, plate.printer.bed_mm());
        environment::draw(&painter, rect, view, plate);
        environment::rulers(&painter, rect, view, plate.printer.volume_mm());
        self.raster.draw(
            &painter,
            rect,
            view,
            objects,
            Selection {
                index: selected,
                accent,
            },
            click,
        );
        if let (Some(diameter), Some(object)) = (
            pin_diameter_mm
                .filter(|v| view.pitch.0 > 0.04 && v.is_finite() && *v > 0. && *selected == before),
            objects.get(*selected).filter(|o| o.visible && !o.wire),
        ) {
            if let Some(anchor) = environment::anchor(view, object, diameter, |p| {
                self.raster.owner_at(p) == Some(*selected)
            }) {
                environment::diameter(
                    &painter,
                    rect,
                    rect.min + anchor,
                    diameter,
                    accent,
                    &self.raster,
                );
            }
        }
        cube.draw(&painter, hover, self.axis);
        if response.hovered() && self.pan_mode() && hover.is_none() {
            ui.ctx().set_cursor_icon(if response.dragged() {
                egui::CursorIcon::Grabbing
            } else {
                egui::CursorIcon::Grab
            });
        }
        response
    }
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
        assert_eq!(camera.framing, Framing::Selection(objects[0].id.clone()));
        assert_eq!(press(&mut camera, Key::PageDown, Modifiers::NONE), 2);
        assert_eq!(camera.framing, Framing::Selection(objects[2].id.clone()));
        assert_eq!(press(&mut camera, Key::PageUp, Modifiers::NONE), 0);
        press(&mut camera, Key::F, Modifiers::SHIFT);
        assert_eq!(camera.framing, Framing::Parts);
        press(&mut camera, Key::Home, Modifiers::NONE);
        assert_eq!(camera.framing, Framing::Plate);
        assert_eq!(objects[0].mesh, before);
    }

    #[test]
    fn group_framing_keeps_the_whole_row_and_home_restores_the_print_bed() {
        let mut parts = layerwork_domain::Scene::pins()
            .parts
            .into_iter()
            .map(|p| {
                let mesh = p.placed_mesh().unwrap();
                Object::new(p.name, p.id, mesh)
            })
            .collect::<Vec<_>>();
        let mut camera = Camera::default();
        for size in [vec2(814., 732.), vec2(405., 700.), vec2(750., 300.)] {
            let home = camera.projection(size, &parts, Printer::A1.bed_mm());
            camera.fit_parts();
            let group = camera.projection(size, &parts, Printer::A1.bed_mm());
            assert!(group.scale > home.scale * 1.5);
            let safe = Rect::from_min_size(Pos2::ZERO, size).shrink(4.);
            for point in parts.iter().flat_map(|p| &p.mesh.vertices) {
                assert!(safe.contains(group.project(*point).0.to_pos2()));
            }
            camera.follow_selection(Some(&parts[1]));
            assert!(camera.projection(size, &parts, Printer::A1.bed_mm()) == group);
            parts[0].visible = false;
            assert!(
                camera.projection(size, &parts, Printer::A1.bed_mm()).center[0] > group.center[0]
            );
            parts[0].visible = true;
            camera.fit(None);
            assert!(camera.projection(size, &parts, Printer::A1.bed_mm()) == home);
        }
    }

    #[test]
    fn home_includes_the_real_plate_and_keeps_it_still_as_a_part_moves() {
        for machine in Printer::ALL {
            let bed @ [width, depth] = machine.bed_mm();
            let part = |x| {
                Object::new(
                    "Part".into(),
                    "part".into(),
                    Mesh {
                        vertices: vec![[x, 3., 0.], [x + 5., 3., 0.], [x, 10., 14.]],
                        triangles: vec![[0, 1, 2]],
                    },
                )
            };
            for size in [vec2(814., 732.), vec2(405., 700.), vec2(750., 300.)] {
                let mut camera = Camera::default();
                for top in [false, true] {
                    if top {
                        camera.align(cube::Axis::Z);
                    }
                    let view = camera.projection(size, &[part(2.)], bed);
                    let moved = camera.projection(size, &[part(width - 6.)], bed);
                    assert_eq!(view.center, [width * 0.5, depth * 0.5, 7.]);
                    let inside = Rect::from_min_size(Pos2::ZERO, size).shrink(5.);
                    for corner in [
                        [0., 0., 0.],
                        [width, 0., 0.],
                        [width, depth, 0.],
                        [0., depth, 0.],
                    ] {
                        let xy = view.project(corner).0;
                        assert!(inside.contains(xy.to_pos2()), "{size:?} {xy:?}");
                        assert_eq!(xy, moved.project(corner).0);
                    }
                }
            }
        }
    }

    #[test]
    fn workspace_fits_real_pin_placements_and_drag_mode_does_not_rotate() {
        let objects = layerwork_domain::Scene::pins()
            .parts
            .into_iter()
            .map(|part| {
                let mesh = part.placed_mesh().unwrap();
                Object::new(part.name, part.id, mesh)
            })
            .collect::<Vec<_>>();
        let mut camera = Camera::default();
        for size in [
            vec2(814., 732.),
            vec2(405., 700.),
            vec2(750., 300.),
            vec2(816., 343.),
        ] {
            let view = camera.projection(size, &objects, Printer::A1.bed_mm());
            let safe = Rect::from_min_size(Pos2::ZERO, size)
                .with_max_y(environment::baseline(size, false))
                .shrink(5.);
            for object in &objects {
                assert!(object
                    .mesh
                    .vertices
                    .iter()
                    .all(|&point| safe.contains(view.project(point).0.to_pos2())));
            }
            assert!(
                environment::anchor(view, &objects[0], 8.7, |_| true)
                    .unwrap()
                    .y
                    > environment::anchor(view, &objects[4], 9.1, |_| true)
                        .unwrap()
                        .y
            );
        }
        camera.set_pan_mode(true);
        camera.drag(vec2(-31., 16.));
        assert_eq!(camera.pan, vec2(-31., 16.));
        assert_eq!(camera.yaw, YAW);
        camera.set_pan_mode(false);
        camera.drag(vec2(-31., 16.));
        assert_ne!(camera.yaw, YAW);
    }
    #[test]
    fn axis_views_use_true_scale_and_orbit_unlocks_them() {
        use cube::Axis;
        let mut camera = Camera::default();
        for (i, axis) in [Axis::X, Axis::Y, Axis::Z].into_iter().enumerate() {
            camera.align(axis);
            let view = camera.projection(vec2(814., 732.), &[], Printer::H2D.bed_mm());
            assert_eq!(view.perspective, 0.);
            let mut point = view.center;
            point[i] += 100.;
            let delta = (view.project(point).0 - view.project(view.center).0).length();
            assert!(delta < 0.001);
            camera.align(axis);
            assert_eq!(camera.axis, None);
        }
        camera.align(Axis::Y);
        camera.orbit(vec2(10., 10.));
        assert_eq!(camera.axis, None);
        assert!(
            camera
                .projection(vec2(814., 732.), &[], Printer::H2D.bed_mm())
                .perspective
                > 0.
        );
    }

    #[test]
    fn fitting_deep_walls_keeps_the_near_edge_inside_portrait_canvases() {
        let wall = Object::new(
            "Wall".into(),
            "wall".into(),
            Mesh {
                vertices: vec![[1., 0., 50.], [0., 250., 0.], [0., 250., 50.]],
                triangles: vec![[0, 1, 2]],
            },
        );
        let mut camera = Camera::default();
        for size in [vec2(415., 720.), vec2(505., 1250.), vec2(255., 350.)] {
            let view = camera.projection(size, std::slice::from_ref(&wall), Printer::A1.bed_mm());
            let inside = Rect::from_min_size(Pos2::ZERO, size).shrink(5.);
            assert!(wall
                .mesh
                .vertices
                .iter()
                .all(|&p| inside.contains(view.project(p).0.to_pos2())));
            camera.orbit(vec2(20., 5.));
            assert_eq!(
                camera
                    .projection(size, std::slice::from_ref(&wall), Printer::A1.bed_mm())
                    .scale,
                view.scale
            );
            camera.fit(None);
        }
    }

    #[test]
    fn focused_clip_clears_the_import_notice_and_the_lower_ruler() {
        let mesh = layerwork_domain::import_stl(
            include_bytes!("../../../fixtures/gallery/spice-jar-clip.stl"),
            1.,
        )
        .unwrap();
        let objects = [Object::new("Clip".into(), "clip".into(), mesh)];
        let size = vec2(814., 732.);
        let mut camera = Camera::default();
        camera.fit(Some(&objects[0]));
        let view = camera.projection(size, &objects, Printer::A1.bed_mm());
        let safe = (145. + 30. + 3.)..(environment::baseline(size, false) - 10.);
        for &point in &objects[0].mesh.vertices {
            assert!(safe.contains(&view.project(point).0.y));
        }
    }

    #[test]
    fn shallow_wide_objects_fit_and_reveal_their_inside() {
        let part = layerwork_domain::Scene::rack().parts.remove(0);
        let mesh = part.placed_mesh().unwrap();
        let objects = [Object::new(part.name, part.id, mesh)];
        for size in [vec2(800., 710.), vec2(365., 510.), vec2(840., 260.)] {
            let view = Camera::default().projection(size, &objects, Printer::A1.bed_mm());
            assert!(view.pitch.0 > PITCH.sin());
            let inside = Rect::from_min_size(Pos2::ZERO, size).shrink(4.);
            assert!(objects[0]
                .mesh
                .vertices
                .iter()
                .all(|&p| inside.contains(view.project(p).0.to_pos2())));
        }
    }
}
