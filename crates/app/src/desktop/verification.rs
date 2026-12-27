//! Verify only a freshly generated, checked snapshot of the active plate.
//! A result belongs to one immutable revision, plate and CLI selection.
use super::*;
use layerwork_slicing::{Profile, Report, Request, Tool, PRUSA_VERSION};
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

fn slice(view: &View, path: &Path, cancel: &AtomicBool) -> Result<Report> {
    let d = &view.design;
    let model = d.scene.printer;
    let nozzle = d.hardware.get(model).nozzle.mm();
    let target = Slicer::for_printer(model).name();
    if !layerwork_slicing::supported(target, PRUSA_VERSION, model.studio_name(), nozzle) {
        return Ok(Report::Unsupported("No matching real slice fixture"));
    }
    if !path.is_file() {
        return Ok(Report::Unavailable(
            "Configure a local slicer executable in Export",
        ));
    }
    if view.readonly || !view.fit.is_empty() || d.scene.parts.is_empty() {
        return Ok(Report::Unavailable(
            "Choose an editable, nonempty plate that fits",
        ));
    }
    let mut resolved = d.resolve_materials(&d.used().into_iter().map(|id| (id, None)).collect())?;
    if resolved.materials.len() != 1 {
        return Ok(Report::Unsupported("Choose one MK4S filament"));
    }
    let plate = d.studio_plate(&view.project_id, &view.base.hash, &mut resolved)?;
    let settings = resolved.settings.context("Missing process settings")?;
    let profile = Profile {
        first_mm_s: settings.process.first_layer_mm_s,
        outer_mm_s: plate.outer_wall_mm_s,
        inner_mm_s: settings.process.inner_wall_mm_s,
        tools: plate
            .materials
            .iter()
            .zip(&settings.filaments)
            .map(|(m, f)| Tool {
                nozzle_c: [f.first_nozzle_c, m.nozzle_c],
                bed_c: [f.first_bed_c, m.bed_c],
                max_flow_mm3_s: f.max_volumetric_mm3_s,
                filament_diameter_mm: 1.75,
            })
            .collect(),
    };
    let tmp = tempfile::tempdir()?;
    let artifact = layerwork_studio::write_project_with(tmp.path(), &plate, &settings)?;
    Ok(layerwork_slicing::verify(
        Request {
            cli: path,
            target,
            version: PRUSA_VERSION,
            model: model.studio_name(),
            nozzle_mm: nozzle,
            snapshot: &std::fs::read(artifact.path)?,
            profile: &profile,
        },
        Duration::from_secs(60),
        cancel,
    ))
}

type Job = (Arc<AtomicBool>, mpsc::Receiver<(Report, Duration)>);

#[derive(Default)]
pub(super) struct Verification {
    automatic: bool,
    base: Option<(crate::review::Base, String)>,
    report: Option<(Report, Duration)>,
    job: Option<Job>,
}
impl Verification {
    fn cancel(&mut self) {
        if let Some((stop, _)) = self.job.take() {
            stop.store(true, Ordering::Relaxed);
        }
    }
    fn start(&mut self, v: Arc<View>, path: String) {
        self.cancel();
        self.base = Some((v.base.clone(), path.clone()));
        self.report = None;
        let (tx, rx) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        self.job = Some((stop.clone(), rx));
        thread::spawn(move || {
            let now = Instant::now();
            let result = slice(&v, Path::new(&path), &stop).unwrap_or(Report::Unavailable(
                "Could not prepare this plate. Check materials and printer fit.",
            ));
            let _ = tx.send((result, now.elapsed()));
        });
    }
}

impl Drop for Verification {
    fn drop(&mut self) {
        self.cancel();
    }
}

impl App {
    pub(super) fn poll_slice(&mut self, ctx: &egui::Context) {
        let check = &mut self.verification;
        if !check.automatic && check.base.is_none() {
            return;
        }
        let Some(v) = &self.view else {
            check.cancel();
            check.base = None;
            check.report = None;
            return;
        };
        let path = self.locations[&Slicer::PrusaSlicer].executable();
        if check
            .base
            .as_ref()
            .is_none_or(|(b, p)| b != &v.base || *p != path)
        {
            check.cancel();
            check.report = None;
            check.base = None;
            if check.automatic && v.design.scene.printer == Printer::PrusaMk4S {
                check.start(v.clone(), path);
            }
        }
        if let Some((_, rx)) = &check.job {
            match rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(150))
                }
                response => {
                    check.report = Some(
                        response
                            .unwrap_or((Report::Unavailable("Slicer interrupted"), Duration::ZERO)),
                    );
                    check.job = None;
                }
            }
        }
    }
    pub(super) fn verification_ui(&mut self, ui: &mut egui::Ui) {
        ui.add_space(12.);
        ui.label(crate::skin::strong("G-code verification", 23.));
        ui.weak("PrusaSlicer 2.7.2 · Linux x64 · MK4S · 0.4 mm · one filament. Checks a local temporary copy of the active plate.");
        let check = &mut self.verification;
        if ui
            .checkbox(
                &mut check.automatic,
                "Check supported plates in the background this session",
            )
            .changed()
            && !check.automatic
        {
            check.cancel();
        }
        let Some(v) = self.view.clone() else {
            ui.label("Open a project to verify a plate.");
            return;
        };
        if check.job.is_some() {
            if ui.button("Cancel verification").clicked() {
                check.cancel();
            }
        } else if ui.button("Check active plate").clicked() {
            check.start(v, self.locations[&Slicer::PrusaSlicer].executable());
        }
        if let Some((report, elapsed)) = &check.report {
            let text=match report {
                Report::Pass{moves,limited}=>format!("Pass · {moves} perimeter moves checked · {limited} reduced speeds"),
                Report::Discrepancy{line,tool,field,expected,observed}=>format!("Discrepancy · Tool {} · {field} · expected {expected:.2}, observed {observed:.2} · {}",tool+1,if *line==0 {"Slicer settings".to_string()}else{format!("line {line}")}),
                Report::Unsupported(reason)=>format!("Unsupported · {reason}"),
                Report::Unavailable(reason)=>format!("Unavailable · {reason}"),
            };
            ui.label(format!("{text} · {:.2} s", elapsed.as_secs_f32()));
        }
        ui.add_space(12.);
    }
}
