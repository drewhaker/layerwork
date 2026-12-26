//! The example cards are rendered from the same local solids we import.
//! Work that parses meshes and computes normals stays off the UI thread.
use super::*;
use crate::{viewport::thumbnail, workbench::gallery::MODELS};

#[derive(Default)]
pub(super) struct Gallery {
    query: String,
    selected: usize,
    last_click: Option<(usize, f64)>,
    preview: bool,
    objects: Vec<Option<Result<Object>>>,
    inbox: Option<mpsc::Receiver<(usize, Result<Object>)>>,
}

fn results(query: &str) -> Vec<usize> {
    let query = query.to_lowercase();
    MODELS
        .iter()
        .enumerate()
        .filter_map(|(index, model)| {
            let name = model.name.to_lowercase();
            query
                .split_whitespace()
                .all(|word| name.contains(word))
                .then_some(index)
        })
        .collect()
}

impl Gallery {
    fn load(&mut self, ctx: &egui::Context) {
        if self.objects.is_empty() {
            self.objects.resize_with(MODELS.len(), || None);
            let (tx, rx) = mpsc::channel();
            self.inbox = Some(rx);
            let ctx = ctx.clone();
            thread::spawn(move || {
                for (index, model) in MODELS.iter().enumerate() {
                    if tx.send((index, model.object())).is_err() {
                        break;
                    }
                    ctx.request_repaint();
                }
            });
        }
        if let Some(rx) = &self.inbox {
            for (i, object) in rx.try_iter() {
                self.objects[i] = Some(object);
            }
            if self.objects.iter().all(Option::is_some) {
                self.inbox = None;
            }
        }
    }

    fn controls(&mut self, ui: &mut Ui, r: Rect) -> Vec<usize> {
        let w = r.width();
        let narrow = w < 640.;
        let mode_width = if w < 483. {
            51.
        } else if narrow {
            176.
        } else {
            (w * 0.244).min(237.)
        };
        let arrows = if narrow { 0. } else { 156. };
        let box_width = w - arrows - mode_width - if narrow { 8. } else { 17. };
        let input = rect(r, arrows, 0., box_width, r.height());
        let clear = if self.query.is_empty() { 5. } else { 38. };
        let entry = rect(input, 47., 0., box_width - 47. - clear, r.height());
        let resp = ui.put(
            entry,
            egui::TextEdit::singleline(&mut self.query)
                .frame(false)
                .vertical_align(Align::Center)
                .font(regular(if narrow { 18. } else { 22. }))
                .min_size(entry.size())
                .hint_text("Search example models"),
        );
        ui.painter().rect_stroke(
            input,
            9,
            Stroke::new(
                1.35,
                if resp.has_focus() {
                    TEAL
                } else {
                    Color32::from_rgb(195, 204, 217)
                },
            ),
            StrokeKind::Inside,
        );
        paint_icon(ui, input.left_center() + vec2(27., 0.), "search", 25., INK);
        if !self.query.is_empty() {
            let x = hit(
                ui,
                "clear",
                rect(input, box_width - 38., 0., 38., r.height()),
                "Clear search",
            );
            paint_icon(ui, x.rect.center(), "x", 21., MUTED);
            if x.clicked() {
                self.query.clear();
            }
        }
        let list = results(&self.query);
        if !list.contains(&self.selected) {
            self.selected = list.first().copied().unwrap_or(0);
        }
        if !narrow {
            for (i, (symbol, label)) in [
                ("arrow-left", "Previous example"),
                ("arrow-right", "Next example"),
            ]
            .into_iter()
            .enumerate()
            {
                let btn = hit(
                    ui,
                    label,
                    rect(r, 72. * i as f32, 0., 60., r.height()),
                    label,
                );
                surface(ui, &btn, false);
                paint_icon(
                    ui,
                    btn.rect.center(),
                    symbol,
                    28.,
                    if list.len() > 1 { INK } else { LINE },
                );
                if btn.on_hover_text(label).clicked() && list.len() > 1 {
                    let pos = list.iter().position(|&id| id == self.selected).unwrap_or(0);
                    self.selected = list[if i == 0 {
                        (pos + list.len() - 1) % list.len()
                    } else {
                        (pos + 1) % list.len()
                    }];
                }
            }
        }
        let label = if self.preview {
            "Preview first"
        } else {
            "Direct import"
        };
        let mode = hit(
            ui,
            "mode",
            rect(r, w - mode_width, 0., mode_width, r.height()),
            label,
        );
        surface(ui, &mode, false);
        if mode_width > 60. {
            text(
                ui,
                rect(mode.rect, 16., 0., mode_width - 51., r.height()),
                Align::Min,
                label,
                regular(if narrow { 18. } else { 21. }),
                INK,
            );
        }
        paint_icon(
            ui,
            mode.rect.right_center() - vec2(23., 0.),
            if mode_width < 60. {
                "settings-2"
            } else {
                "chevron-down"
            },
            23.,
            INK,
        );
        popup(ui, &mode, 205., |ui| {
            if item(ui, "download", "Direct import", !self.preview) {
                self.preview = false;
            }
            if item(ui, "scan", "Preview first", self.preview) {
                self.preview = true;
            }
        });
        mode.on_hover_text("Use direct import for examples, or review before adding");
        list
    }

    fn guide(&self, ui: &Ui, r: Rect, plate: usize, empty: bool) -> bool {
        let narrow = r.width() < 695.;
        let offset = if narrow { 12. } else { 72. };
        let msg = if empty {
            "No matching models".into()
        } else if narrow {
            MODELS[self.selected].name.to_owned()
        } else if self.preview {
            "Double-click a model to preview it.".into()
        } else {
            format!("Double-click a model to add it to Plate {plate}.")
        };
        let label = if self.preview { "Preview" } else { "Add part" };
        ui.painter().rect_filled(r, 11, MINT);
        if !narrow {
            paint_icon(ui, r.left_center() + vec2(39., 0.), "mouse", 34., TEAL);
        }
        text(
            ui,
            rect(r, offset, 0., r.width() - offset - 130., r.height()),
            Align::Min,
            &msg,
            bold(if narrow { 18. } else { 22. }),
            TEAL,
        );
        if empty {
            return false;
        }
        let btn = hit(
            ui,
            "use-example",
            rect(r, r.width() - 123., (r.height() - 43.) / 2., 116., 43.),
            label,
        );
        if btn.has_focus() || btn.hovered() {
            ui.painter().rect_filled(btn.rect, 8, PAPER);
        }
        text(ui, btn.rect, Align::Center, label, bold(19.), TEAL);
        btn.clicked()
    }

    fn card(&mut self, ui: &Ui, r: Rect, i: usize) -> bool {
        let w = r.width();
        let compact = w < 273.;
        let caption = if compact { 42. } else { 51. };
        let label = MODELS[i].name;
        let response = hit(ui, ("model", i), r, label);
        // egui counts clicks across widgets. A fast click on a plate or a
        // neighboring card must never be mistaken for consent to import.
        let mut double = false;
        if response.clicked() {
            self.selected = i;
            let (time, pair) = ui.input(|input| {
                let releases = input
                    .raw
                    .events
                    .iter()
                    .filter(|e| {
                        matches!(e, egui::Event::PointerButton {
                        pos, button:egui::PointerButton::Primary, pressed:false, ..
                    } if r.contains(*pos))
                    })
                    .count();
                (input.time, releases >= 2)
            });
            double = pair
                || self
                    .last_click
                    .is_some_and(|(id, stamp)| id == i && time - stamp < 0.35);
            self.last_click = if double { None } else { Some((i, time)) };
        }
        let active = self.selected == i;
        if !ui.is_rect_visible(r) {
            return false;
        }
        let frame = if active {
            Color32::from_rgb(0, 137, 92)
        } else if response.hovered() || response.has_focus() {
            TEAL
        } else {
            LINE
        };
        ui.painter().rect(
            r,
            12,
            PAPER,
            Stroke::new(if active { 2.75 } else { 1.25 }, frame),
            StrokeKind::Inside,
        );
        let inset = if active { 4. } else { 1.5 };
        let preview = rect(
            r,
            inset,
            inset,
            w - inset * 2.,
            r.height() - caption - inset,
        );
        // The soft gray backdrop keeps both ivory and graphite readable.
        ui.painter()
            .rect_filled(preview, 10, Color32::from_rgb(207, 209, 213));
        for k in 0..32 {
            let t = k as f32 / 32.;
            ui.painter().rect_filled(
                preview.shrink2(vec2(
                    preview.width() * 0.34 * t,
                    preview.height() * 0.42 * t,
                )),
                10,
                Color32::from_rgba_premultiplied(6, 6, 6, 6),
            );
        }
        match &self.objects[i] {
            Some(Ok(object)) => thumbnail(ui, preview, std::slice::from_ref(object)),
            Some(Err(_)) => text(
                ui,
                preview,
                Align::Center,
                "No preview",
                regular(18.),
                MUTED,
            ),
            None => {
                egui::Spinner::new()
                    .size(25.)
                    .paint_at(ui, Rect::from_center_size(preview.center(), vec2(26., 26.)));
            }
        }
        let row = rect(r, 0., r.height() - caption, w, caption);
        let badge = if w > 209. { 71. } else { 12. };
        text(
            ui,
            rect(
                row,
                if compact { 10. } else { 17. },
                0.,
                w - badge - 15.,
                caption,
            ),
            Align::Min,
            label,
            bold(if compact { 18. } else { 22. }),
            INK,
        );
        if w > 209. {
            let chip = rect(row, w - 67., (caption - 27.) / 2., 53., 27.);
            ui.painter().rect_filled(
                chip,
                8,
                if active {
                    MINT
                } else {
                    Color32::from_rgb(218, 226, 235)
                },
            );
            text(
                ui,
                chip,
                Align::Center,
                "STL",
                bold(16.5),
                if active { TEAL } else { MUTED },
            );
        }
        let enter = response.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        response.on_hover_text(format!("{label} · Layerwork example · STL"));
        double || enter
    }

    fn show(&mut self, ui: &mut Ui, plate: usize) -> Option<(usize, bool)> {
        self.load(ui.ctx());
        let bounds = ui.max_rect();
        let compact = bounds.height() < 540. || bounds.width() < 660.;
        let gap = if compact { 10. } else { 20. };
        let row = if compact { 44. } else { 49. };
        let banner = if compact { 46. } else { 61. };
        let list = self.controls(ui, rect(bounds, 0., 0., bounds.width(), row));
        let mut add = self.guide(
            ui,
            rect(bounds, 0., row + gap, bounds.width(), banner),
            plate,
            list.is_empty(),
        );
        let start = row + gap * 2. + banner;
        let body = rect(bounds, 0., start, bounds.width(), bounds.height() - start);
        let mut cards = zone(ui, "cards", body);
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(&mut cards, |ui| {
                let cols = if body.width() >= 728. {
                    3
                } else if body.width() >= 435. {
                    2
                } else {
                    1
                };
                let gap = 11.;
                let width = (ui.available_width() + gap) / cols as f32 - gap;
                let h = ((body.height() - gap) / 2.).clamp(168., 238.);
                ui.spacing_mut().item_spacing.y = gap;
                for row in list.chunks(cols) {
                    let (r, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
                    for (col, &index) in row.iter().enumerate() {
                        if self.card(ui, rect(r, (width + gap) * col as f32, 0., width, h), index) {
                            add = true;
                        }
                    }
                }
            });
        (add && list.contains(&self.selected)).then_some((self.selected, self.preview))
    }
}

impl App {
    pub(super) fn examples(&mut self, ui: &mut Ui) {
        let plate = self.catalog.plate.unwrap_or(1);
        if let Some((index, preview)) = self.catalog.gallery.show(ui, plate) {
            if preview {
                self.stage("Preview gallery part", move |b| {
                    b.gallery_preview(index, plate)
                });
            } else {
                self.act("Add gallery part", move |b| {
                    let review = b.gallery_preview(index, plate)?;
                    let id = review
                        .next
                        .scene
                        .parts
                        .last()
                        .context("Missing example part")?
                        .id
                        .clone();
                    b.accept(review)?;
                    Ok(Notice {
                        added: Some(id),
                        destination: Some(Panel::Model),
                        ..Default::default()
                    })
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn searches_match_model_names_in_any_word_order_without_changing_ids() {
        assert_eq!(results("  JAR  spi "), [0]);
        assert_eq!(results("holder"), [1, 5]);
        assert!(results("absent").is_empty());
        assert_eq!(results("").len(), MODELS.len());
    }
}
