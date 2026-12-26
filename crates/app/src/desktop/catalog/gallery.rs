//! Contact sheets are temporary. Only explicitly chosen files reach the
//! thumbnail worker, and the import worker reopens the selected source.
use super::*;
use discovery::files::Arrival;
use std::sync::atomic::{AtomicBool, Ordering};

pub(super) const MAX_FILES: usize = 6;
// Keep the interactive grid light. Larger models are still available to the
// regular, cancellable import review with its full size and geometry limits.
const MAX_PREVIEW_BYTES: u64 = 4 * 1024 * 1024;
const MAX_PREVIEW_FACES: usize = 60_000;

#[derive(Clone)]
pub(super) enum Model {
    Local(PathBuf),
    Download(Arrival),
}

impl Model {
    pub(super) fn path(&self) -> &Path {
        match self {
            Self::Local(path) => path,
            Self::Download(file) => &file.path,
        }
    }

    pub(super) fn checked_path(self) -> Result<PathBuf> {
        match self {
            Self::Local(path) => Ok(path),
            Self::Download(file) => file.checked_path(),
        }
    }

    fn thumbnail(self, color: &str, cancel: &AtomicBool) -> Option<Vec<Object>> {
        let path = self.checked_path().ok()?;
        let metadata = path.symlink_metadata().ok()?;
        if !metadata.is_file() || metadata.len() > MAX_PREVIEW_BYTES {
            return None;
        }
        let input = layerwork_import::read_cancellable(&path, 1., cancel).ok()?;
        let faces = input
            .parts
            .iter()
            .map(|p| p.mesh.triangles.len())
            .sum::<usize>();
        if faces == 0 || faces > MAX_PREVIEW_FACES || cancel.load(Ordering::Relaxed) {
            return None;
        }
        Some(
            input
                .parts
                .into_iter()
                .map(|part| {
                    let mut object = Object::new(part.name, String::new(), part.mesh);
                    object.paint(color, None);
                    object
                })
                .collect(),
        )
    }
}

struct Thumbnails {
    cancel: Arc<AtomicBool>,
    inbox: mpsc::Receiver<Vec<Object>>,
    models: Vec<Vec<Object>>,
}

impl Drop for Thumbnails {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

impl Thumbnails {
    fn start(ctx: egui::Context, files: Vec<Model>, color: String) -> Self {
        let cancel = Arc::new(AtomicBool::new(false));
        let stopped = cancel.clone();
        let (tx, inbox) = mpsc::channel();
        // One decoder at a time, even for a mix of STEP assemblies and meshes.
        thread::spawn(move || {
            for file in files {
                if stopped.load(Ordering::Relaxed) {
                    return;
                }
                let objects = file.thumbnail(&color, &stopped).unwrap_or_default();
                if tx.send(objects).is_err() {
                    return;
                }
                ctx.request_repaint();
            }
        });
        Self {
            cancel,
            inbox,
            models: Vec::new(),
        }
    }
}

#[derive(Default)]
pub(super) struct Gallery {
    files: Vec<Model>,
    current: usize,
    thumbnails: Option<Thumbnails>,
}

impl Gallery {
    pub(super) fn new(files: Vec<Model>) -> Self {
        debug_assert!(files.len() <= MAX_FILES);
        Self {
            files,
            ..Default::default()
        }
    }

    pub(super) fn len(&self) -> usize {
        self.files.len()
    }

    pub(super) fn selected(&self) -> Option<&Model> {
        self.files.get(self.current)
    }

    pub(super) fn show(&mut self, ui: &mut Ui, design: &Design, scale: &mut f64) -> bool {
        if self.files.is_empty() {
            return false;
        }
        let previews = self.thumbnails.get_or_insert_with(|| {
            let color = design.profiles.get(&design.starter_material()).map_or_else(
                || Filament::default().color,
                |profile| profile.color.clone(),
            );
            Thumbnails::start(ui.ctx().clone(), self.files.clone(), color)
        });
        previews.models.extend(previews.inbox.try_iter());
        let width = ui.available_width();
        let cols = self.files.len().min(if width > 745. {
            3
        } else if width > 478. {
            2
        } else {
            1
        });
        let gap = 12.;
        let w = (width + gap) / cols as f32 - gap;
        let h = (w * 0.745).clamp(150., 236.);
        let mut review = false;
        for (row, group) in self.files.chunks(cols).enumerate() {
            let band = ui.allocate_space(vec2(width, h)).1;
            for (col, file) in group.iter().enumerate() {
                let index = row * cols + col;
                let bounds = rect(band, col as f32 * (w + gap), 0., w, h);
                let label = file
                    .path()
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy();
                let r = hit(ui, ("model-choice", index), bounds, &label).on_hover_text(label);
                if r.gained_focus() {
                    r.scroll_to_me(None);
                }
                if r.clicked() {
                    if self.current != index {
                        *scale = 1.;
                        self.current = index;
                    }
                    review = r.double_clicked();
                }
                if ui.is_rect_visible(bounds) {
                    card(
                        ui,
                        &r,
                        file.path(),
                        self.current == index,
                        previews.models.get(index).map(Vec::as_slice),
                    );
                }
            }
        }
        review
    }
}

fn card(
    ui: &Ui,
    response: &egui::Response,
    file: &Path,
    selected: bool,
    preview: Option<&[Object]>,
) {
    let bounds = response.rect;
    let active = selected || response.hovered() || response.has_focus();
    let painter = ui.painter();
    let caption = bounds.with_min_y(bounds.bottom() - 48.);
    let art = bounds.with_max_y(caption.top());
    painter.rect_filled(bounds, 12, PAPER);
    painter.rect_filled(art, 12, if active { HOVER } else { INSET });
    match preview {
        Some([]) => {
            paint_icon(ui, art.center() - vec2(0., 13.), "box", 38., MUTED);
            text(
                ui,
                art.translate(vec2(0., 28.)),
                Align::Center,
                "View in review",
                regular(16.),
                MUTED,
            );
        }
        Some(objects) => crate::viewport::thumbnail(ui, art.shrink(4.), objects),
        None => egui::Spinner::new()
            .color(ACTION)
            .paint_at(ui, Rect::from_center_size(art.center(), vec2(32., 32.))),
    }
    let badge = rect(caption, caption.width() - 72., 10., 58., 28.);
    painter.rect_filled(badge, 8, if active { SELECTED } else { INSET });
    let format = file
        .extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_uppercase();
    text(ui, badge, Align::Center, &format, bold(16.), INK);
    let name = file.file_stem().unwrap_or_default().to_string_lossy();
    let title = caption
        .with_min_x(caption.left() + 16.)
        .with_max_x(badge.left() - 8.);
    text(
        ui,
        title,
        Align::Min,
        &name,
        bold(if bounds.width() >= 300. { 22. } else { 18. }),
        INK,
    );
    painter.rect_stroke(
        bounds,
        12,
        if active {
            Stroke::new(if selected { 2.5 } else { 1.5 }, ACTION)
        } else {
            Stroke::new(1., LINE)
        },
        StrokeKind::Inside,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn worker_preserves_slots_and_keeps_large_files_for_full_review() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let missing = dir.path().join("missing.step");
        let model = dir.path().join("fixture.stl");
        std::fs::write(
            &model,
            include_bytes!("../../../../../fixtures/gallery/jar-bracket.stl"),
        )?;
        let large = dir.path().join("large.stl");
        std::fs::File::create(&large)?.set_len(MAX_PREVIEW_BYTES + 1)?;
        let worker = Thumbnails::start(
            egui::Context::default(),
            vec![
                Model::Local(missing),
                Model::Local(model),
                Model::Local(large.clone()),
            ],
            "#AABBCC".into(),
        );
        let next = || {
            worker
                .inbox
                .recv_timeout(std::time::Duration::from_secs(10))
        };
        assert!(next()?.is_empty());
        let models = next()?;
        assert_eq!(models.len(), 1);
        assert_eq!(models[0].name, "fixture");
        assert!(next()?.is_empty());
        assert_eq!(Model::Local(large.clone()).checked_path()?, large);
        Ok(())
    }

    #[test]
    fn download_changes_are_checked_at_preview_and_import() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let model = dir.path().join("fixture.stl");
        std::fs::write(&model, b"partial")?;
        let arrival = discovery::files::recent(dir.path(), std::time::UNIX_EPOCH)
            .pop()
            .unwrap();
        let file = Model::Download(arrival);
        std::fs::write(
            &model,
            include_bytes!("../../../../../fixtures/gallery/jar-bracket.stl"),
        )?;
        assert!(file
            .clone()
            .thumbnail("#FFFFFF", &AtomicBool::new(false))
            .is_none());
        assert!(file.checked_path().is_err());
        Ok(())
    }
}
