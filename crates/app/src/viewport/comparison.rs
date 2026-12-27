//! Both revisions share camera state, bounds and projection in project coordinates.
//! Separate depth buffers keep coincident surfaces from occluding the overlay.
use super::*;

pub struct ComparisonCamera {
    camera: Camera,
    other: raster::Cache,
    overlay: bool,
    opacity: f32,
    pub swapped: bool,
}

impl Default for ComparisonCamera {
    fn default() -> Self {
        let mut camera = Camera::default();
        camera.fit_parts();
        Self {
            camera,
            other: Default::default(),
            overlay: false,
            opacity: 0.5,
            swapped: false,
        }
    }
}

impl ComparisonCamera {
    pub fn controls(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.radio_value(&mut self.overlay, false, "Side by side");
            ui.radio_value(&mut self.overlay, true, "Overlay");
            if ui.button("Swap revisions").clicked() {
                self.swapped = !self.swapped;
            }
            ui.toggle_value(&mut self.camera.pan_mode, "Pan");
            if ui.button("Reset view").clicked() {
                self.camera.fit_parts();
            }
            if self.overlay {
                ui.add(
                    egui::Slider::new(&mut self.opacity, 0.0..=1.0).text("Second revision opacity"),
                );
            }
        });
    }

    pub fn draw(
        &mut self,
        ui: &mut egui::Ui,
        objects: &[Object],
        split: usize,
        printers: [Printer; 2],
    ) {
        let (mut response, painter) =
            ui.allocate_painter(vec2(ui.available_width(), 260.), Sense::click_and_drag());
        let rect = response.rect.round_to_pixels(painter.pixels_per_point());
        if !rect.is_positive() || !rect.intersects(painter.clip_rect()) {
            return;
        }
        let mut rects = [rect; 2];
        if !self.overlay {
            let half = vec2((rect.width() / 2. - 2.).max(1.), rect.height());
            rects = [
                Rect::from_min_size(rect.min, half),
                Rect::from_min_size(rect.right_top() - vec2(half.x, 0.), half),
            ];
            // Anchor zoom to the pointer within its half of the canvas.
            response.rect =
                rects[usize::from(response.hover_pos().is_some_and(|p| p.x > rect.center().x))];
        }
        let before = (
            self.camera.yaw,
            self.camera.pitch,
            self.camera.zoom,
            self.camera.pan,
        );
        let mut selected = 0;
        self.camera
            .interact(ui, &response, Rect::NOTHING, objects, &mut selected);
        if before
            != (
                self.camera.yaw,
                self.camera.pitch,
                self.camera.zoom,
                self.camera.pan,
            )
        {
            self.camera.raster.motion(ui.ctx());
            self.other.motion(ui.ctx());
        }
        let [a, b] = printers.map(|p| p.bed_mm());
        let bed = [a[0].max(b[0]), a[1].max(b[1])];
        let view = self.camera.projection(rects[0].size(), objects, bed);
        let (earlier, later) = objects.split_at(split);
        for (i, cache) in [&mut self.camera.raster, &mut self.other]
            .into_iter()
            .enumerate()
        {
            let source = i ^ usize::from(self.swapped);
            let rect = rects[i];
            let mut layer = painter.with_clip_rect(rect);
            if self.overlay && i == 1 {
                layer.multiply_opacity(self.opacity);
            } else {
                environment::draw(
                    &layer,
                    rect,
                    view,
                    &Plate {
                        printer: printers[source],
                        clearance: Default::default(),
                    },
                );
            }
            let mut none = usize::MAX;
            cache.draw(
                &layer,
                rect,
                view,
                [earlier, later][source],
                Selection {
                    index: &mut none,
                    accent: crate::skin::ORANGE,
                },
                None,
            );
        }
    }
}
