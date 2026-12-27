#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod assistant;
mod color_demo;
mod colors;
mod compare;
mod discovery;
mod document;
mod handoff;
mod materials;
mod platform;
mod review;
pub mod skin;
mod viewport;
mod workbench;
use anyhow::{bail, Context, Result};
use std::{collections::BTreeMap, env, path::Path};
use workbench::{data_dir, Bench};

const HELP: &str = "Layerwork · local print design

layerwork [gui [PROJECT]]
layerwork new PROJECT
layerwork test --help
layerwork import PROJECT FILE MM_PER_STL_UNIT [--apply]
layerwork commit PROJECT MESSAGE
layerwork inspect PROJECT
layerwork rename PROJECT NAME
layerwork duplicate PROJECT REVISION DEST NAME
layerwork archive PROJECT
layerwork unarchive PROJECT
layerwork compare PROJECT FROM TO
layerwork export PROJECT REVISION OUTPUT_DIR [PLATE]
layerwork export-plates PROJECT REVISION OUTPUT_DIR all|1,3,...
layerwork reproduce PROJECT EXPORT_ID OUTPUT_DIR
layerwork backup PROJECT DEST
layerwork restore BACKUP DEST
layerwork launch PROJECT EXPORT_ID SLICER_EXECUTABLE

export leaves multiple filaments unassigned. export-plates preserves your
plate order and uses matching saved tray assignments. A single material
without a slot uses the external spool in Bambu Studio. For PrusaSlicer,
materials follow project order. Review the printer preset before slicing.";

const TEST_HELP: &str = "Layerwork · tests and sample projects

Print history:
  layerwork test list PROJECT REVISION
  layerwork test record PROJECT REVISION PART_ID OUTCOME NOTE [PHOTO]

Sample projects and fixtures:
  layerwork test demo NEW_PROJECT
  layerwork test five-pins PROJECT
  layerwork test spice-demo NEW_PROJECT OUTPUT_DIR
  layerwork test joint-demo NEW_PROJECT OUTPUT_DIR
  layerwork test plates-demo NEW_PROJECT OUTPUT_DIR
  layerwork test color-demo NEW_PROJECT OUTPUT_DIR

Use a temporary XDG_DATA_HOME for sample projects. joint-demo and plates-demo
save A1/A3 slot assignments; color-demo saves four spools and A1–A4.
spice-demo leaves inventory and tray plans intact. Review assignments in Studio.";

fn export_selection(
    b: &Bench,
    rev: &str,
    out: &Path,
    selection: &str,
) -> Result<workbench::Exported> {
    // Look up the plan against the same immutable revision we will publish.
    let rev = b.project.resolve(rev)?;
    let mut d = workbench::Design::read_supported(&b.project.scene(&rev)?)?;
    let numbers: Vec<usize> = if selection == "all" {
        (1..=d.count()).collect()
    } else {
        selection
            .split(',')
            .map(|s| {
                s.trim()
                    .parse()
                    .context("Choose all or a comma-separated list of plate numbers such as 1,3")
            })
            .collect::<Result<_>>()?
    };
    let used = d.selected_materials(&numbers)?;
    d.select(numbers[0])?;
    let printer = workbench::printer_name(&d.scene.printer);
    let previous: BTreeMap<String, Option<u8>> = b
        .lib
        .slot_plan(printer)?
        .map(|bytes| serde_json::from_slice(&bytes))
        .transpose()?
        .unwrap_or_default();
    let mut slots = BTreeMap::new();
    let example = used.iter().all(|id| workbench::sample::slot(id).is_some());
    for id in &used {
        let slot = if d.scene.printer.brand() == layerwork_domain::Brand::Prusa {
            None
        } else if example {
            workbench::sample::slot(id)
        } else {
            previous.get(id).copied().flatten()
        };
        slots.insert(id.clone(), slot);
    }
    drop(d);
    b.export_plates(&rev, &numbers, None, &slots, out)
}

fn report_export(file: &workbench::Exported) {
    for warning in &file.warnings {
        eprintln!("Warning · {warning}");
    }
    println!("{}  {}  {}", file.id, file.digest, file.path.display());
}

fn run() -> Result<()> {
    let mut args: Vec<String> = env::args().skip(1).collect();
    if args.len() >= 2 && args[0] == "test" {
        let command = match args[1].as_str() {
            "list" => Some("tests"),
            "record" => Some("record-test"),
            _ => None,
        };
        if let Some(command) = command {
            args.splice(0..2, [command.to_owned()]);
        }
    }
    let s: Vec<_> = args.iter().map(String::as_str).collect();
    match s.as_slice() {
        [] | ["gui"] => desktop::run(None),
        ["gui" | "open", p] => desktop::run(Some(desktop::Launch::Path(p.into()))),
        ["gui", "--project-id", id] => desktop::run(Some(desktop::Launch::Project((*id).into()))),
        ["--help"] | ["-h"] => {
            println!("{HELP}");
            Ok(())
        }
        ["test"] | ["test", "--help" | "-h"] => {
            println!("{TEST_HELP}");
            Ok(())
        }
        ["--version"] => {
            println!("{}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        ["restore", backup, dest] => layerwork_storage::restore(Path::new(backup), Path::new(dest)),
        ["test", "spice-demo", p, out] => {
            let mut b = Bench::create(Path::new(p), true, &data_dir()?)?;
            b.finish_spice_sample()?;
            let a = export_selection(&b, "HEAD", Path::new(out), "all")?;
            println!("{}  {}  {}", a.id, a.digest, a.path.display());
            Ok(())
        }
        ["test", "color-demo", p, out] => {
            let a = color_demo::create(Path::new(p), Path::new(out))?;
            println!("{}  {}  {}", a.id, a.digest, a.path.display());
            Ok(())
        }
        ["test", mode @ ("joint-demo" | "plates-demo"), p, out] => {
            let mut b = Bench::create(Path::new(p), true, &data_dir()?)?;
            let [a, c] = materials::example_filaments();
            let body = b.save_profile(a)?;
            let inlay = b.save_profile(c)?;
            let mut process = materials::Process {
                name: "Joint test · 0.16 mm".into(),
                ..Default::default()
            };
            process.settings.layer_height_mm = 0.16;
            let process = b.save_process(process)?;
            let link = b.save_link(materials::Link {
                members: [body.clone(), inlay.clone()],
                process,
                rationale: "Demonstration only · lowest common bed and slower outer wall".into(),
                confirmed: true,
                ..Default::default()
            })?;
            let multi = *mode == "plates-demo";
            if multi {
                b.assign(0, &body)?;
            }
            b.accept(b.link_preview(&link.id, 0, true, false)?)?;
            let (message, numbers): (&str, &[usize]) = if multi {
                let mut next = b.design.clone();
                next.add_plate()?;
                b.draft(next)?;
                b.accept(b.transfer_preview("end-clips", "clip-1", false)?)?;
                b.assign(0, &inlay)?;
                (
                    "Prepare a solid pin, a linked joint and a clip on three plates",
                    &[1, 2, 3],
                )
            } else {
                ("Test body and inlay on plate 2", &[2])
            };
            let rev = b.commit(message)?;
            let slots = BTreeMap::from([(body, Some(1)), (inlay, Some(3))]);
            let a = b.export_plates(&rev, numbers, None, &slots, Path::new(out))?;
            println!("{}  {}  {}", a.id, a.digest, a.path.display());
            Ok(())
        }
        ["new", p] => {
            let b = Bench::create(Path::new(p), false, &data_dir()?)?;
            println!(
                "Created {} at {}",
                b.project.name(),
                b.project.root().display()
            );
            Ok(())
        }
        ["test", "demo", p] => {
            let b = Bench::create(Path::new(p), true, &data_dir()?)?;
            println!(
                "Created {} at {}",
                b.project.name(),
                b.project.root().display()
            );
            Ok(())
        }
        ["test", "five-pins", p] => {
            let mut b = Bench::open(Path::new(p), &data_dir()?)?;
            for message in &b.recovery {
                eprintln!("{message}");
            }
            b.writable()?;
            anyhow::ensure!(
                b.project.draft()?.is_none(),
                "Resolve the existing draft first"
            );
            b.pins()?;
            println!("{}", b.commit("Five pin sizes")?);
            Ok(())
        }
        ["test", ..] => bail!("{TEST_HELP}"),
        [command, p, tail @ ..]
            if matches!(
                *command,
                "import"
                    | "commit"
                    | "inspect"
                    | "rename"
                    | "duplicate"
                    | "archive"
                    | "unarchive"
                    | "compare"
                    | "tests"
                    | "record-test"
                    | "export"
                    | "export-plates"
                    | "reproduce"
                    | "backup"
                    | "launch"
            ) =>
        {
            let mut b = Bench::open(Path::new(p), &data_dir()?)?;
            for message in &b.recovery {
                eprintln!("{message}");
            }
            if let Err(e) = b.writable() {
                if matches!(*command, "inspect" | "tests")
                    || (*command == "backup" && !b.lib.is_read_only() && !b.project.is_read_only())
                {
                    eprintln!("Read-only · {e}");
                } else {
                    return Err(e);
                }
            }
            match (*command, tail) {
                ("import", [file, scale, flags @ ..])
                    if flags.is_empty() || flags == ["--apply"] =>
                {
                    let preview = b.import_preview(
                        Path::new(file),
                        scale.parse()?,
                        Default::default(),
                        &Default::default(),
                    )?;
                    println!("{}", preview.title);
                    for line in preview.warnings.iter().chain(&preview.next.fit().errors) {
                        println!("{line}");
                    }
                    if flags.is_empty() {
                        println!("Review these changes. Add --apply to import into the draft.");
                    } else {
                        b.accept(preview)?;
                        println!("Draft saved");
                    }
                }
                ("commit", [message]) => {
                    anyhow::ensure!(b.project.draft()?.is_some(), "No saved draft to commit");
                    println!("{}", b.commit(message)?);
                }
                ("rename", [name]) => {
                    b.project.rename(name)?;
                    b.refresh_index()?;
                }
                ("duplicate", [revision, dest, name]) => {
                    let copy = b.project.duplicate(Path::new(dest), name, revision)?;
                    b.lib.index_project(&copy)?;
                }
                ("archive" | "unarchive", []) => {
                    b.lib.set_archived(b.project.id(), *command == "archive")?
                }
                ("tests", [rev]) => {
                    for t in b.project.tests(rev)? {
                        println!(
                            "{}  {}  {}  {}  {}",
                            t.id, t.recorded_at, t.part_id, t.outcome, t.notes
                        );
                    }
                }
                ("record-test", [rev, part, outcome, note, photo @ ..]) if photo.len() <= 1 => {
                    let design = workbench::Design::read_supported(&b.project.scene(rev)?)?;
                    anyhow::ensure!(
                        design
                            .plates()
                            .flat_map(|s| &s.parts)
                            .any(|p| p.id == *part),
                        "Unknown part ID in this checkpoint"
                    );
                    println!(
                        "{}",
                        b.project.record_test(
                            rev,
                            part,
                            outcome,
                            note,
                            photo.first().map(Path::new)
                        )?
                    );
                }
                ("backup", [dest]) => {
                    b.lib.backup(&b.project, Path::new(dest))?;
                }
                ("compare", [old, new]) => {
                    let a = workbench::Design::read_supported(&b.project.scene(old)?)?;
                    let d = workbench::Design::read_supported(&b.project.scene(new)?)?;
                    let changes = compare::revisions(&a, &d);
                    println!(
                        "{}",
                        if changes.is_empty() {
                            "Equivalent scene and process".into()
                        } else {
                            changes.join("\n")
                        }
                    );
                }
                ("inspect", []) => {
                    println!(
                        "{} · {} · {}\n{} parts · {}\n{}",
                        b.project.name(),
                        b.project.branch()?,
                        b.project.head()?,
                        b.design.scene.parts.len(),
                        workbench::printer_name(&b.design.scene.printer),
                        b.design.fit().errors.join("\n")
                    );
                    for (i, plate) in b.design.plates().enumerate() {
                        println!(
                            "Plate {} · {}",
                            i + 1,
                            workbench::printer_name(&plate.printer)
                        );
                        for part in &plate.parts {
                            println!("  {}  {}  {}", part.id, part.name, part.material);
                        }
                    }
                    for r in b.lib.exports(b.project.id())? {
                        println!("{}  {}  {}", r.id, r.state, r.path.display());
                    }
                }
                ("export", [rev, out, tail @ ..]) if tail.len() <= 1 => {
                    let mut d = workbench::Design::read_supported(&b.project.scene(rev)?)?;
                    if let Some(n) = tail.first() {
                        d.select(n.parse()?)?;
                    }
                    let plan = d
                        .used()
                        .into_iter()
                        .map(|id| (id, None))
                        .collect::<BTreeMap<_, _>>();
                    let a = b.export(rev, d.plate(), None, &plan, Path::new(out))?;
                    report_export(&a);
                }
                ("export-plates", [rev, out, selection]) => {
                    let a = export_selection(&b, rev, Path::new(out), selection)?;
                    report_export(&a);
                }
                ("reproduce", [id, out]) => {
                    let a = b.reproduce(id, Path::new(out))?;
                    report_export(&a);
                }
                ("launch", [id, exe]) => b.launch(id, Path::new(exe))?,
                _ => bail!("{HELP}"),
            }
            Ok(())
        }
        _ => bail!("{HELP}"),
    }
}
mod desktop;
fn main() {
    #[cfg(all(windows, not(debug_assertions)))]
    if env::args_os().len() > 1 {
        // GUI launches should not open a console. A CLI invocation can use
        // the parent's console when one exists. Redirected pipes still work.
        use windows_sys::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
        // SAFETY: this is a system-defined process selector, with no pointers.
        unsafe {
            AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }
    if let Err(e) = run().context("Layerwork") {
        eprintln!("{e:#}");
        std::process::exit(1);
    }
}
