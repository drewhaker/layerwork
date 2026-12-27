//! A shared contact sheet for label scans and the assistant. Each still keeps
//! its own source pixels and crop when switching images or adding another batch.
use super::*;
use crate::skin::{strong, BORDER, INSET, SELECTED};
use egui::{vec2, Sense, Stroke, StrokeKind, Ui};

impl Attachments {
    pub(super) fn review_photos(&mut self, ui: &mut Ui) {
        let label = self.purpose == Purpose::Label;
        let width = ui.available_width();
        let narrow = width < 690.;
        let screen = ui.ctx().screen_rect().height();
        let height = if narrow {
            (screen - 565.).clamp(144., 302.)
        } else if label {
            (screen - 451.).clamp(210., 475.)
        } else {
            (screen - 501.).clamp(190., 389.)
        };
        let mut remove = None;
        if narrow {
            remove = self.photo_controls(ui, height).then_some(self.selected);
            self.thumbnail_strip(ui);
        } else {
            // Size the columns to the preview so the prompt stays nearby.
            // Pixel controls can still grow the row when expanded.
            ui.allocate_ui_with_layout(
                vec2(width, height + 52.),
                egui::Layout::left_to_right(egui::Align::Min),
                |ui| {
                    let sidebar = (width * if label { 0.33 } else { 0.30 }).min(390.);
                    ui.vertical(|ui| {
                        ui.set_width(width - sidebar - 27.);
                        remove = self.photo_controls(ui, height).then_some(self.selected);
                    });
                    let (divider, _) =
                        ui.allocate_exact_size(vec2(4., height + 52.), Sense::hover());
                    ui.painter().vline(
                        divider.center().x,
                        divider.y_range(),
                        Stroke::new(1., crate::skin::LINE),
                    );
                    ui.vertical(|ui| {
                        ui.set_width(sidebar);
                        let count = self.count();
                        let heading = if count == 1 {
                            "1 photo attached".to_owned()
                        } else {
                            format!("{count} photos attached")
                        };
                        ui.label(strong(heading, if sidebar > 239. { 23. } else { 19. }));
                        egui::ScrollArea::vertical()
                            .id_salt("photo-list")
                            .max_height(height - 44.)
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                let row = ((height - 64.) * 0.5).max(82.);
                                for i in 0..count {
                                    ui.push_id(i, |ui| {
                                        if label {
                                            ui.horizontal(|ui| {
                                                let width = ui.available_width();
                                                self.thumbnail(ui, i, vec2(width * 0.48, row));
                                                let still = &self.photos[i];
                                                ui.vertical(|ui| {
                                                    ui.set_width(width * 0.52 - 13.);
                                                    ui.add(
                                                        egui::Label::new(strong(
                                                            format!("{} · {}", i + 1, still.label),
                                                            16.,
                                                        ))
                                                        .truncate(),
                                                    );
                                                    if action(ui, "", "trash-2", 43., 42., false)
                                                        .on_hover_text(format!(
                                                            "Remove photo {}",
                                                            i + 1
                                                        ))
                                                        .clicked()
                                                    {
                                                        remove = Some(i);
                                                    }
                                                });
                                            });
                                        } else {
                                            self.thumbnail(ui, i, vec2(ui.available_width(), row));
                                        }
                                    });
                                }
                            });
                        self.add_button(ui, sidebar);
                    });
                },
            );
        }
        if let Some(index) = remove {
            self.remove_photo(index);
        }
    }

    fn photo_controls(&mut self, ui: &mut Ui, height: f32) -> bool {
        let size = vec2(ui.available_width(), height);
        let still = &mut self.photos[self.selected];
        let small = size.x < 389.;
        let button = ((size.x - ui.spacing().item_spacing.x) / 2.).min(218.);
        if still.editing {
            still.edit_crop(ui, size);
            ui.horizontal_wrapped(|ui| {
                ui.add_space((size.x / 2. - button - 5.).max(0.));
                if action(
                    ui,
                    "Reset crop",
                    if small { "" } else { "rotate-ccw" },
                    button,
                    44.,
                    false,
                )
                .clicked()
                {
                    let [width, height] = still.photo.dimensions();
                    still.crop = Crop {
                        x: 0,
                        y: 0,
                        width,
                        height,
                    };
                }
                if action(ui, "Done cropping", "", button, 44., true).clicked() {
                    still.editing = false;
                    still.drag = None;
                }
            });
            ui.weak("Drag to select, resize a corner or move the selection.");
            still.numeric_crop(ui);
            false
        } else {
            if self.sheet.is_some() {
                still.mark_reference(ui, size);
            } else {
                still.draw_preview(ui, size);
            }
            ui.horizontal(|ui| {
                ui.add_space((size.x / 2. - button - 5.).max(0.));
                if action(ui, "Crop", "crop", button, 44., false).clicked() {
                    still.reference = Default::default();
                    if let Some(sheet) = &mut self.sheet {
                        sheet.invalidate();
                    }
                    still.editing = true;
                }
                action(ui, "Remove", "trash-2", button, 44., false).clicked()
            })
            .inner
        }
    }

    fn thumbnail(&mut self, ui: &mut Ui, index: usize, size: egui::Vec2) {
        let selected = self.selected == index;
        let (bounds, response) = ui.allocate_exact_size(size, Sense::click());
        if selected && std::mem::take(&mut self.scroll_to_selected) {
            response.scroll_to_me(Some(egui::Align::Center));
        }
        let label = format!("View photo {}", index + 1);
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::WidgetType::Button, ui.is_enabled(), selected, &label)
        });
        let still = &mut self.photos[index];
        let active = selected || response.has_focus() || response.hovered();
        ui.painter()
            .rect_filled(bounds, 10, if active { SELECTED } else { INSET });
        still.paint_preview(ui, bounds.shrink(5.));
        ui.painter().rect_stroke(
            bounds,
            10,
            if active {
                Stroke::new(2.5, ACTION)
            } else {
                Stroke::new(1., BORDER)
            },
            StrokeKind::Inside,
        );
        let crop = still.crop;
        let suffix = if still.complete() { "" } else { " · Cropped" };
        if response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(format!(
                "{label} · {} × {}{suffix}",
                crop.width, crop.height
            ))
            .clicked()
        {
            self.selected = index;
        }
    }

    fn thumbnail_strip(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            let width = ui.available_width();
            let add_width = if width >= 385. { 161. } else { 52. };
            egui::ScrollArea::horizontal()
                .id_salt("photos")
                .max_width(width - add_width - 12.)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        for i in 0..self.count() {
                            self.thumbnail(ui, i, vec2(86., 70.));
                        }
                    });
                });
            self.add_button(ui, add_width);
        });
    }

    fn add_button(&mut self, ui: &mut Ui, width: f32) {
        let available = self.slots() > 0 && self.remaining_pixels() > 0;
        let label = if width < 150. { "" } else { "Add photos" };
        let add = ui
            .add_enabled_ui(available, |ui| {
                action(ui, label, "plus", width, 44., false)
                    .on_hover_text(format!(
                        "Add photos · {} of {MAX_PHOTOS} attached",
                        self.count()
                    ))
                    .on_disabled_hover_text("Remove a photo to add another.")
                    .clicked()
            })
            .inner;
        if add {
            self.add_more();
        }
    }

    pub(super) fn remove_photo(&mut self, index: usize) {
        if let Some(sheet) = &mut self.sheet {
            sheet.invalidate();
        }
        self.photos.remove(index);
        self.selected = if index < self.selected {
            self.selected - 1
        } else {
            self.selected.min(self.photos.len().saturating_sub(1))
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adding_and_removing_batches_keeps_the_selected_crop() -> Result<()> {
        let image = media::decode_photo(
            include_bytes!("../../../../../packaging/layerwork.png"),
            &AtomicBool::new(false),
        )?;
        let mut a = Attachments::label_scan();
        let photo = ("Camera".into(), image);
        a.received(Change::Photos(vec![photo.clone(), photo.clone()]))?;
        assert!(a.reviewing());
        a.add_more();
        assert!(!a.reviewing());
        a.received(Change::Photos(vec![photo.clone(), photo]))?;
        assert!(a.reviewing());
        assert_eq!(a.selected, 2);
        a.photos[2].crop = Crop {
            x: 2,
            y: 3,
            width: 16,
            height: 32,
        };
        a.remove_photo(0);
        assert_eq!(a.selected, 1);
        assert_eq!(a.included()?[1].1.dimensions(), [16, 32]);
        a.remove_photo(2);
        a.remove_photo(1);
        assert_eq!(a.selected, 0);
        a.remove_photo(0);
        assert!(!a.reviewing());
        a.clear();
        assert!(a.purpose == Purpose::Label);
        Ok(())
    }

    #[test]
    fn back_from_a_full_label_scan_keeps_the_draft_and_its_crops() -> Result<()> {
        let photo = media::decode_photo(
            include_bytes!("../../../../../packaging/layerwork.png"),
            &AtomicBool::new(false),
        )?;
        let mut scan = Attachments::label_scan();
        scan.received(Change::Photos(vec![
            ("Photo".to_owned(), photo);
            MAX_PHOTOS
        ]))?;
        scan.selected = 2;
        scan.photos[2].crop.width = 30;
        scan.add_more();
        assert!(!scan.reviewing());
        assert_eq!(scan.slots(), 0);
        scan.back_to_review();
        assert!(scan.reviewing());
        assert_eq!(scan.selected, 2);
        assert_eq!(scan.count(), MAX_PHOTOS);
        assert_eq!(scan.included()?[2].1.dimensions()[0], 30);
        Ok(())
    }
}
