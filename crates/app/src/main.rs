mod assistant;
mod compare;
mod discovery;
mod document;
mod handoff;
mod materials;
mod review;
mod viewport;
mod workbench;
use anyhow::{bail, Context, Result};
use std::{collections::BTreeMap, env, path::Path};
use workbench::{data_dir, Bench};

const HELP: &str = "Layerwork · local print design

layerwork [gui [PROJECT]]
layerwork new PROJECT
layerwork demo PROJECT
layerwork joint-demo NEW_PROJECT OUTPUT_DIR
layerwork import PROJECT FILE MM_PER_STL_UNIT [--apply]
layerwork commit PROJECT MESSAGE
layerwork inspect PROJECT
layerwork rename PROJECT NAME
layerwork duplicate PROJECT REVISION DEST NAME
layerwork archive PROJECT
layerwork unarchive PROJECT
layerwork compare PROJECT FROM TO
layerwork tests PROJECT REVISION
layerwork record-test PROJECT REVISION PART_ID OUTCOME NOTE [PHOTO]
layerwork five-pins PROJECT
layerwork export PROJECT REVISION OUTPUT_DIR [PLATE]
layerwork reproduce PROJECT EXPORT_ID OUTPUT_DIR
layerwork backup PROJECT DEST
layerwork restore BACKUP DEST
layerwork launch PROJECT EXPORT_ID STUDIO_EXECUTABLE

CLI export uses a single external spool. The joint demo saves a sample A1/A3 plan.
Use the desktop handoff to review your own AMS assignments.";
fn run() -> Result<()> {
    let args: Vec<String> = env::args().skip(1).collect();
    let s: Vec<_> = args.iter().map(String::as_str).collect();
    match s.as_slice() {
        [] | ["gui"] => desktop::run(None),
        ["gui" | "open", p] => desktop::run(Some(p.into())),
        ["--help"] | ["-h"] => {
            println!("{HELP}");
            Ok(())
        }
        ["--version"] => {
            println!("{}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        ["restore", backup, dest] => layerwork_storage::restore(Path::new(backup), Path::new(dest)),
        ["joint-demo", p, out] => {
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
            b.accept(b.link_preview(&link.id, 0, true, false)?)?;
            let rev = b.commit("Test body and inlay on plate 2")?;
            let slots = BTreeMap::from([(body, Some(1)), (inlay, Some(3))]);
            let a = b.export(&rev, 2, None, &slots, Path::new(out))?;
            println!("{}  {}  {}", a.id, a.digest, a.path.display());
            Ok(())
        }
        [mode @ ("demo" | "new"), p] => {
            let b = Bench::create(Path::new(p), *mode == "demo", &data_dir()?)?;
            println!(
                "Created {} at {}",
                b.project.name(),
                b.project.root().display()
            );
            Ok(())
        }
        [command, p, tail @ ..] => {
            let mut b = Bench::open(Path::new(p), &data_dir()?)?;
            for message in &b.recovery {
                eprintln!("{message}");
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
                    let design = workbench::Design::read(&b.project.scene(rev)?)?;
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
                    let a = workbench::Design::read(&b.project.scene(old)?)?;
                    let d = workbench::Design::read(&b.project.scene(new)?)?;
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
                ("five-pins", []) => {
                    anyhow::ensure!(
                        b.project.draft()?.is_none(),
                        "Resolve the existing draft first"
                    );
                    b.pins()?;
                    println!("{}", b.commit("Arrange five pin variants")?);
                }
                ("export", [rev, out, tail @ ..]) if tail.len() <= 1 => {
                    let mut d = workbench::Design::read(&b.project.scene(rev)?)?;
                    if let Some(n) = tail.first() {
                        d.select(n.parse()?)?;
                    }
                    let plan = d
                        .used()
                        .into_iter()
                        .map(|id| (id, None))
                        .collect::<BTreeMap<_, _>>();
                    let a = b.export(rev, d.plate(), None, &plan, Path::new(out))?;
                    println!("{}  {}  {}", a.id, a.digest, a.path.display());
                }
                ("reproduce", [id, out]) => {
                    let a = b.reproduce(id, Path::new(out))?;
                    println!("{}  {}  {}", a.id, a.digest, a.path.display());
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
    if let Err(e) = run().context("Layerwork") {
        eprintln!("{e:#}");
        std::process::exit(1);
    }
}
