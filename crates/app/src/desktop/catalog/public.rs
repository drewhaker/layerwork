//! A local search index with independent, user-initiated verified downloads.
use super::*;
use crate::discovery::public::{all, Listing, INDEXES};
use layerwork_import::Imported;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Default)]
struct Filter {
    words: String,
    source: Option<&'static str>,
    format: Option<&'static str>,
    license: Option<&'static str>,
}

impl Filter {
    fn matches(&self, item: Listing) -> bool {
        let text = format!(
            "{} {} {} {}",
            item.title, item.author, item.file, item.index.label
        )
        .to_lowercase();
        self.source.is_none_or(|value| item.index.label == value)
            && self.format.is_none_or(|value| item.format() == value)
            && self.license.is_none_or(|value| item.license == value)
            && self
                .words
                .to_lowercase()
                .split_whitespace()
                .all(|word| text.contains(word))
    }
}

struct Job {
    item: Listing,
    cancel: Arc<AtomicBool>,
    result: mpsc::Receiver<Result<Imported>>,
    review: bool,
}

impl Drop for Job {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

#[derive(Default)]
pub(super) struct State {
    filter: Filter,
    pending: Option<Job>,
    ready: Option<(Listing, Imported, Vec<Object>)>,
    failed: Option<Listing>,
}

fn select(
    ui: &mut Ui,
    title: &str,
    selected: &mut Option<&'static str>,
    values: impl IntoIterator<Item = &'static str>,
) {
    egui::ComboBox::from_id_salt(title)
        .selected_text(selected.unwrap_or(title))
        .show_ui(ui, |ui| {
            ui.selectable_value(selected, None, title);
            for value in values {
                ui.selectable_value(selected, Some(value), value);
            }
        });
}

impl State {
    fn fetch(&mut self, ctx: &egui::Context, item: Listing, review: bool) {
        if let Some(job) = self.pending.as_mut().filter(|job| job.item == item) {
            job.review |= review;
            return;
        }
        self.failed = None;
        let ctx = ctx.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        let (tx, result) = mpsc::channel();
        thread::spawn(move || {
            let _ = tx.send(item.download(&flag));
            ctx.request_repaint();
        });
        self.pending = Some(Job {
            item,
            cancel,
            result,
            review,
        });
    }

    fn poll(&mut self) -> Option<(Listing, Imported)> {
        let job = self.pending.as_ref()?;
        let (item, review) = (job.item, job.review);
        let result = match job.result.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return None,
            Err(_) => Err(anyhow!("Catalog worker stopped")),
        };
        self.pending = None;
        match result {
            Ok(model) if review => return Some((item, model)),
            Ok(model) => {
                let objects = model
                    .parts
                    .iter()
                    .map(|part| {
                        let mut object =
                            Object::new(part.name.clone(), String::new(), part.mesh.clone());
                        object.paint("#31837a", None);
                        object
                    })
                    .collect();
                self.ready = Some((item, model, objects));
            }
            Err(_) => self.failed = Some(item),
        }
        None
    }

    pub(super) fn show(&mut self, ui: &mut Ui, plate: usize) -> Option<(Listing, Imported)> {
        let f = &mut self.filter;
        ui.add(
            egui::TextEdit::singleline(&mut f.words)
                .hint_text("Search verified public models and profiles")
                .desired_width(f32::INFINITY)
                .char_limit(128),
        );
        ui.horizontal_wrapped(|ui| {
            select(
                ui,
                "All sources",
                &mut f.source,
                INDEXES.iter().map(|i| i.label),
            );
            select(ui, "All formats", &mut f.format, ["3MF", "STL"]);
            select(
                ui,
                "All licenses",
                &mut f.license,
                ["BSD-2-Clause", "CC BY-SA", "AGPL-3.0"],
            );
            if ui.button("Reset filters").clicked() {
                *f = Filter::default();
            }
        });
        if self
            .pending
            .as_ref()
            .is_some_and(|job| !f.matches(job.item))
        {
            self.pending = None;
        }
        if let Some(job) = &self.pending {
            let file = job.item.file;
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(format!("Verifying {file}"));
                if ui.button("Cancel download").clicked() {
                    self.pending = None;
                }
            });
        }
        if let Some(result) = self.poll() {
            return Some(result);
        }
        if let Some(item) = self.failed {
            ui.colored_label(ui.visuals().error_fg_color,format!("{} · {} unavailable or failed verification. Retry later or choose another model.",item.index.label,item.file));
        }
        ui.label(format!(
            "Click to download a preview from GitHub. Double-click to review on Plate {plate}."
        ));
        ui.weak("Curated public examples. Your searches stay on this device.");
        let mut count = 0;
        for item in all()
            .filter(|entry| self.filter.matches(*entry))
            .collect::<Vec<_>>()
        {
            count += 1;
            ui.separator();
            let mut request = None;
            ui.horizontal_wrapped(|ui| {
                let response = ui
                    .selectable_label(
                        self.ready.as_ref().is_some_and(|v| v.0 == item),
                        egui::RichText::new(item.title).strong(),
                    )
                    .on_hover_text(item.file);
                if response.clicked() {
                    request = Some(response.double_clicked());
                }
                ui.label(item.format());
                if ui.button("Review import").clicked() {
                    request = Some(true);
                }
            });
            ui.weak(format!(
                "{} · {} · {}",
                item.index.label, item.author, item.license
            ));
            if let Some((_, _, objects)) = self.ready.as_ref().filter(|v| v.0 == item) {
                let (art, response) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 160.), Sense::click());
                ui.painter().rect_filled(art, 8, INSET);
                crate::viewport::thumbnail(ui, art.shrink(4.), objects);
                if response.double_clicked() {
                    request = Some(true);
                }
            }
            if let Some(review) = request {
                if self.ready.as_ref().is_some_and(|v| v.0 == item) {
                    self.pending = None;
                    if review {
                        return self.ready.take().map(|(item, model, _)| (item, model));
                    }
                } else {
                    self.fetch(ui.ctx(), item, review);
                }
            }
        }
        if count == 0 {
            ui.label("No matching examples. Change the filters or choose Local file.");
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn combined_filters_restrict_format_source_and_license() {
        let mut f = Filter {
            format: Some("3MF"),
            ..Default::default()
        };
        assert!(INDEXES
            .iter()
            .all(|index| all().any(|item| item.index == index && f.matches(item))));
        f.words = "heLix".into();
        assert_eq!(all().filter(|item| f.matches(*item)).count(), 1);
        f.source = Some("lib3mf");
        f.license = Some("AGPL-3.0");
        assert!(!all().any(|item| f.matches(item)));
        f.license = Some("BSD-2-Clause");
        assert_eq!(
            all().find(|item| f.matches(*item)).unwrap().file,
            "Helix.3mf"
        );
    }
    #[test]
    fn outage_does_not_block_a_separate_source_or_publish_partial_results() {
        let mut state = State::default();
        let mut deliver = |item, result| {
            let (tx, rx) = mpsc::channel();
            tx.send(result).unwrap();
            state.pending = Some(Job {
                item,
                review: false,
                cancel: Default::default(),
                result: rx,
            });
            assert!(state.poll().is_none());
            (state.failed, state.ready.as_ref().map(|v| v.0))
        };
        let first = all().next().unwrap();
        let second = all()
            .find(|item| item.index != first.index && item.format() == "STL")
            .unwrap();
        assert_eq!(deliver(first, Err(anyhow!("offline"))), (Some(first), None));
        let sample = layerwork_import::read_bytes(
            Path::new(second.file),
            include_bytes!("../../../../../fixtures/gallery/jar-bracket.stl").to_vec(),
            1.,
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(deliver(second, Ok(sample)).1, Some(second));
        assert!(!state.ready.unwrap().2.is_empty());
    }
}
