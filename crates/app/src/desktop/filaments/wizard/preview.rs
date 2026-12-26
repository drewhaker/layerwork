//! The left side of the wizard shows either the live spool or the actual
//! photos that will accompany this revision. Decode one image at a time.
use super::*;
use egui::StrokeKind;

const SWATCHES: [(&str, &str); 11] = [
    ("Red", "#E53E2D"),
    ("Orange", "#F47D00"),
    ("Yellow", "#F5CE00"),
    ("Lime", "#84BB07"),
    ("Green", "#00A321"),
    ("Teal", "#388B85"),
    ("Sky blue", "#0A9BDC"),
    ("Blue", "#1849B6"),
    ("Purple", "#804994"),
    ("White", "#FFFFFF"),
    ("Black", "#202020"),
];

fn swatches(ui: &mut Ui, color_hex: &mut String) {
    let w = ui.available_width();
    let span = (w / SWATCHES.len() as f32).min(45.);
    let radius = (span * 0.35).min(16.);
    let (bounds, _) = ui.allocate_exact_size(vec2(w, 43.), Sense::hover());
    for (i, (name, hex)) in SWATCHES.iter().enumerate() {
        let center = bounds.center() + vec2(span * (i as f32 - 5.), 0.);
        let hit = Rect::from_center_size(center, vec2(span, 43.));
        let response = ui
            .interact(hit, ui.id().with(name), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(format!("{name} · {hex}"));
        if response.clicked() {
            *color_hex = hex.to_string();
        }
        let active = hex.eq_ignore_ascii_case(color_hex);
        response.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::WidgetType::RadioButton,
                ui.is_enabled(),
                active,
                *name,
            )
        });
        let color = Color32::from_hex(hex).expect("fixed swatch");
        let p = ui.painter();
        if response.has_focus() || response.hovered() || active {
            p.circle_stroke(center, radius + 3., Stroke::new(1.5, skin::MUTED));
        }
        p.circle(
            center,
            radius,
            color,
            Stroke::new(1., Color32::from_black_alpha(65)),
        );
        if active {
            let ink = if matches!(*name, "White" | "Yellow" | "Lime" | "Orange") {
                skin::INK
            } else {
                Color32::WHITE
            };
            skin::paint_icon(ui, center, "check", radius * 1.5, ink);
        }
    }
}

impl Wizard {
    pub(in crate::desktop::filaments) fn loaded(
        &mut self,
        photo: Result<layerwork_media::Photo, String>,
    ) {
        self.preview = Some(photo.map(|p| media::Still::new("Label".into(), p)));
    }
}

impl Editor {
    pub(in crate::desktop::filaments) fn label_count(&self) -> usize {
        self.scans.len() + self.labels.len() + self.properties.labels.len()
    }

    pub(super) fn visual(&mut self, ui: &mut Ui, height: f32, review: bool) {
        if review && self.label_count() > 0 {
            self.carousel(ui, height);
            return;
        }
        let width = ui.available_width();
        let (area, _) = ui.allocate_exact_size(vec2(width, height - 52.), Sense::hover());
        ui.painter().rect(
            area,
            10.,
            skin::INSET,
            Stroke::new(1.2, skin::BORDER),
            StrokeKind::Inside,
        );
        let image = area.with_max_y(area.bottom() - 52.);
        let h = (image.height() - 20.).min(image.width());
        let reel = Rect::from_center_size(image.center(), vec2(0.9 * h, h));
        illustrations::spool_label(ui, reel, &self.profile, &self.properties);
        let colors = area.shrink(7.).with_min_y(image.bottom());
        let mut strip = ui.new_child(egui::UiBuilder::new().max_rect(colors));
        swatches(&mut strip, &mut self.profile.color);
        ui.horizontal(|ui| {
            ui.add_space((width * 0.5 - 113.).max(0.));
            ui.label(skin::strong("Color", 18.));
            ui.add_sized(
                vec2(137., 36.),
                egui::TextEdit::singleline(&mut self.profile.color)
                    .hint_text("#RRGGBB")
                    .vertical_align(Align::Center),
            );
        });
    }

    fn carousel(&mut self, ui: &mut Ui, height: f32) {
        let size = vec2(ui.available_width(), height - 62.);
        let count = self.label_count();
        let i = self.wizard.photo;
        match &mut self.wizard.preview {
            Some(Ok(still)) => still.draw_preview(ui, size),
            state => {
                ui.allocate_ui_with_layout(size, Layout::top_down(Align::Center), |ui| {
                    ui.set_min_size(size);
                    ui.add_space(size.y * 0.34);
                    if let Some(Err(message)) = state {
                        ui.colored_label(ui.visuals().error_fg_color, message);
                    } else {
                        ui.spinner();
                    }
                });
            }
        }
        ui.horizontal(|ui| {
            let w = ui.available_width();
            let target = w.min(345.);
            ui.add_space(((w - target) * 0.5).max(0.));
            ui.spacing_mut().item_spacing.x = 5.;
            let mut arrow = |ui: &mut Ui, left: bool| {
                let icon = if left {
                    "chevron-left"
                } else {
                    "chevron-right"
                };
                let action = if left {
                    "Previous label photo"
                } else {
                    "Next label photo"
                };
                if ui
                    .add_enabled_ui(count > 1, |ui| skin::action(ui, "", icon, 41., 40., false))
                    .inner
                    .on_hover_text(action)
                    .clicked()
                {
                    self.wizard.photo = if left {
                        (i + count - 1) % count
                    } else {
                        (i + 1) % count
                    };
                    self.wizard.preview = None;
                }
            };
            arrow(ui, true);
            let title = if w >= 330. {
                format!("Label photo  {} of {count}", i + 1)
            } else {
                format!("{} of {count}", i + 1)
            };
            ui.add_sized(
                vec2(target - 151., 40.),
                egui::Label::new(title).halign(Align::Center),
            );
            arrow(ui, false);
            if ui
                .add(egui::Button::new(skin::icon("trash-2", 20.)).frame(false))
                .on_hover_text("Remove from this revision")
                .clicked()
            {
                if i < self.scans.len() {
                    self.scans.remove(i);
                } else if i < self.scans.len() + self.labels.len() {
                    self.labels.remove(i - self.scans.len());
                } else {
                    self.properties
                        .labels
                        .remove(i - self.scans.len() - self.labels.len());
                }
                self.wizard.photo = i.min(count.saturating_sub(2));
                self.wizard.preview = None;
            }
        });
    }
}

impl App {
    pub(super) fn load_label_preview(&mut self) {
        let e = &self.filaments;
        if e.wizard.preview.is_some() || e.label_count() == 0 {
            return;
        }
        let i = e.wizard.photo;
        let scan = e.scans.get(i).cloned();
        let local = i
            .checked_sub(e.scans.len())
            .and_then(|i| e.labels.get(i))
            .cloned();
        let saved = i
            .checked_sub(e.scans.len() + e.labels.len())
            .and_then(|i| e.properties.labels.get(i))
            .cloned();
        self.library_job("Preview filament label", move |b| {
            let cancel = Default::default();
            let photo = if let Some(bytes) = scan {
                layerwork_media::decode_photo(&bytes, &cancel)
            } else if let Some(path) = local {
                layerwork_media::load_photo(&path, &cancel)
            } else {
                let id = saved.context("Choose a label photo")?;
                b.lib
                    .material_photo(&id)
                    .and_then(|bytes| layerwork_media::decode_photo(&bytes, &cancel))
            };
            Ok(Notice {
                saved: Some(Saved::LabelPhoto(photo.map_err(|e| e.to_string()))),
                ..Notice::default()
            })
        });
    }
}
