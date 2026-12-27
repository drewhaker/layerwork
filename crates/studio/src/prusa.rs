//! PrusaSlicer's 3MF dialect stores each object as a single mesh and records
//! its independently editable volumes as inclusive, zero-based face ranges.
//! See PrusaSlicer 2.9.8 src/libslic3r/Format/3mf.cpp and docs/printers.md.
use super::*;
use crate::{
    package::{escape, CORE, REL},
    plan::Project,
    verify::{children, section},
};
use roxmltree::{Document, Node};
use std::fmt::Write as _;

fn config(p: &Project<'_>) -> Result<String> {
    let machine = match p.printer {
        Printer::PrusaMini => "MINIIS",
        Printer::PrusaMk3S => "MK3S",
        Printer::PrusaMk4S => "MK4S",
        Printer::PrusaMk4SMmu3 => "MK4SMMU3",
        Printer::PrusaCoreOne => "COREONE",
        Printer::PrusaCoreOneL => "COREONEL",
        Printer::PrusaXl => "XLIS",
        Printer::PrusaXl2 => "XL2IS",
        Printer::PrusaXl5 => "XL5IS",
        _ => bail!("Choose a Prusa printer"),
    };
    let tools = Slicer::material_limit(p.printer);
    ensure!(p.materials.len() <= tools, "{} has room for {tools} filament(s). Choose an MMU or multi-tool profile or export fewer filaments.",p.printer.studio_name());
    ensure!(
        p.materials.iter().all(|m| m.slot.is_none()),
        "PrusaSlicer assigns extruders in project order. Clear the AMS tray assignments."
    );
    let [x, y, z] = p.printer.volume_mm();
    let nozzle = p.hardware().nozzle.mm();
    // PrusaSlicer expects one value per extruder even if the project only
    // uses a subset. Unused extruders inherit the first filament.
    let ids = (0..tools)
        .map(|i| if i < p.materials.len() { i } else { 0 })
        .collect::<Vec<_>>();
    let numeric = |field: &dyn Fn(usize) -> String| {
        ids.iter().map(|&i| field(i)).collect::<Vec<_>>().join(",")
    };
    // String vectors use C-style quotes and semicolons. Control characters
    // have already been rejected by the shared project validator.
    let labels = |field: fn(&Material) -> &str| {
        ids.iter()
            .map(|&i| {
                let label = field(p.materials[i])
                    .replace('\\', "\\\\")
                    .replace('"', "\\\"");
                format!("\"{label}\"")
            })
            .collect::<Vec<_>>()
            .join(";")
    };
    let mut text = String::from("; Layerwork editable project\n\n");
    let mut add = |key: &str, value: String| writeln!(text, "; {key} = {value}").unwrap();
    add("printer_technology", "FFF".into());
    add("printer_model", machine.into());
    add("printer_variant", nozzle.to_string());
    add(
        "printer_settings_id",
        format!("Layerwork {} {nozzle} mm", p.printer.studio_name()),
    );
    add("print_settings_id", "Layerwork".into());
    add("bed_shape", format!("0x0,{x}x0,{x}x{y},0x{y}"));
    add("max_print_height", z.to_string());
    add("nozzle_diameter", numeric(&|_| nozzle.to_string()));
    add(
        "single_extruder_multi_material",
        u8::from(p.printer == Printer::PrusaMk4SMmu3).to_string(),
    );
    add("filament_diameter", numeric(&|_| "1.75".into()));
    add("filament_colour", labels(|m| &m.color));
    add("filament_type", labels(|m| &m.family));
    add("filament_settings_id", labels(|m| &m.name));
    add(
        "temperature",
        numeric(&|i| p.materials[i].nozzle_c.to_string()),
    );
    add(
        "bed_temperature",
        numeric(&|i| p.materials[i].bed_c.to_string()),
    );
    add("external_perimeter_speed", p.outer_wall_mm_s.to_string());
    if let Some(s) = &p.settings {
        let process = &s.process;
        add(
            "first_layer_temperature",
            numeric(&|i| s.filaments[i].first_nozzle_c.to_string()),
        );
        add(
            "first_layer_bed_temperature",
            numeric(&|i| s.filaments[i].first_bed_c.to_string()),
        );
        add(
            "extrusion_multiplier",
            numeric(&|i| s.filaments[i].flow_ratio.to_string()),
        );
        add(
            "filament_max_volumetric_speed",
            numeric(&|i| s.filaments[i].max_volumetric_mm3_s.to_string()),
        );
        for key in ["min_fan_speed", "max_fan_speed"] {
            add(
                key,
                numeric(&|i| s.filaments[i].cooling_percent.to_string()),
            );
        }
        add("layer_height", process.layer_height_mm.to_string());
        // The standard profiles use a distinct first layer. Without this,
        // a clean PrusaSlicer install falls back to a generic 0.35 mm.
        let first = if matches!(p.printer, Printer::PrusaMini | Printer::PrusaMk3S) && nozzle == 0.8
        {
            "0.3"
        } else {
            "0.2"
        };
        add("first_layer_height", first.into());
        add("perimeter_speed", process.inner_wall_mm_s.to_string());
        add("first_layer_speed", process.first_layer_mm_s.to_string());
        add("brim_width", process.brim_mm.to_string());
        add(
            "brim_type",
            if process.brim_mm > 0. {
                "outer_only"
            } else {
                "no_brim"
            }
            .into(),
        );
        add("support_material", u8::from(process.support).to_string());
        add("wipe_tower", u8::from(process.prime_tower).to_string());
    }
    Ok(text)
}

pub(super) fn files(p: &Project<'_>) -> Result<Vec<(&'static str, String)>> {
    let settings = config(p)?;
    let mut model = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><model unit="millimeter" xml:lang="en-US" xmlns="{CORE}" xmlns:slic3rpe="http://schemas.slic3r.org/3mf/2017/06"><metadata name="slic3rpe:Version3mf">1</metadata><metadata name="Application">Layerwork</metadata><resources>"#
    );
    let mut build = String::from("<build>");
    let mut meta = String::from("<config>");
    for object in &p.objects {
        let base = &p.parts[object.members[0]];
        let id = object.id;
        let name = escape(&base.part.name);
        let [x, y] = p.beds[base.bed].origin;
        write!(
            build,
            r#"<item objectid="{id}" transform="1 0 0 0 1 0 0 0 1 {x} {y} 0"/>"#
        )?;
        write!(
            model,
            r#"<object id="{id}" type="model" name="{name}"><mesh><vertices>"#
        )?;
        write!(
            meta,
            r#"<object id="{id}" instances_count="1"><metadata type="object" key="name" value="{name}"/><metadata type="object" key="extruder" value="{}"/>"#,
            base.material + 1
        )?;
        for &index in &object.members {
            for [x, y, z] in &p.parts[index].part.vertices {
                write!(model, r#"<vertex x="{x}" y="{y}" z="{z}"/>"#)?;
                ensure!(
                    model.len() as u64 <= layerwork_mesh_xml::MAX_EXPANDED_BYTES,
                    layerwork_mesh_xml::TOO_LARGE
                );
            }
        }
        model.push_str("</vertices><triangles>");
        let mut offset = 0;
        let mut first = 0;
        for &index in &object.members {
            let mesh = &p.parts[index];
            let last = first + mesh.part.triangles.len() - 1;
            write!(
                meta,
                r#"<volume firstid="{first}" lastid="{last}"><metadata type="volume" key="name" value="{}"/><metadata type="volume" key="volume_type" value="ModelPart"/><metadata type="volume" key="extruder" value="{}"/></volume>"#,
                escape(&mesh.part.name),
                mesh.material + 1
            )?;
            for [a, b, c] in &mesh.part.triangles {
                write!(
                    model,
                    r#"<triangle v1="{}" v2="{}" v3="{}"/>"#,
                    a + offset,
                    b + offset,
                    c + offset
                )?;
                ensure!(
                    model.len() as u64 <= layerwork_mesh_xml::MAX_EXPANDED_BYTES,
                    layerwork_mesh_xml::TOO_LARGE
                );
            }
            offset += mesh.part.vertices.len() as u32;
            first = last + 1;
        }
        model.push_str("</triangles></mesh></object>");
        meta.push_str("</object>");
    }
    model.push_str("</resources>");
    model.push_str(&build);
    model.push_str("</build></model>");
    meta.push_str("</config>");
    Ok(vec![
        ("[Content_Types].xml",r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="model" ContentType="application/vnd.ms-package.3dmanufacturing-3dmodel+xml"/><Override PartName="/Metadata/Slic3r_PE_model.config" ContentType="application/xml"/><Override PartName="/Metadata/Slic3r_PE.config" ContentType="text/plain"/></Types>"#.into()),
        ("_rels/.rels",format!(r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="model" Target="/3D/3dmodel.model" Type="{REL}"/></Relationships>"#)),
        ("3D/3dmodel.model",model),
        ("Metadata/Slic3r_PE_model.config",meta),
        ("Metadata/Slic3r_PE.config",settings)
    ])
}

pub(super) fn verify(
    p: &Project<'_>,
    objects: &[Node<'_, '_>],
    items: &[Node<'_, '_>],
    tables: &layerwork_mesh_xml::Model,
    metadata: &str,
    settings: &str,
) -> Result<()> {
    ensure!(settings == config(p)?, "PrusaSlicer settings mismatch");
    let doc = Document::parse(metadata)?;
    let groups = children(doc.root_element(), "object");
    ensure!(
        [objects.len(), items.len(), groups.len()]
            .iter()
            .all(|n| *n == p.objects.len()),
        "Unexpected PrusaSlicer object count"
    );
    for (i, object) in p.objects.iter().enumerate() {
        let id = object.id.to_string();
        let base = &p.parts[object.members[0]];
        let [x, y] = p.beds[base.bed].origin;
        ensure!(
            objects[i].attribute("id") == Some(&id)
                && items[i].attribute("objectid") == Some(&id)
                && groups[i].attribute("id") == Some(&id)
                && items[i].attribute("transform")
                    == Some(format!("1 0 0 0 1 0 0 0 1 {x} {y} 0").as_str()),
            "Incorrect PrusaSlicer plate placement"
        );
        let mesh = section(objects[i], "mesh")?;
        let vertices = tables
            .vertices
            .get(&section(mesh, "vertices")?.range().start)
            .context("Missing vertices")?;
        let faces = tables
            .triangles
            .get(&section(mesh, "triangles")?.range().start)
            .context("Missing faces")?;
        let volumes = children(groups[i], "volume");
        ensure!(
            volumes.len() == object.members.len(),
            "Unexpected PrusaSlicer volume count"
        );
        let (mut start, mut first) = (0, 0);
        for (&index, v) in object.members.iter().zip(volumes) {
            let m = &p.parts[index];
            let end = start + m.part.vertices.len();
            let last = first + m.part.triangles.len() - 1;
            ensure!(
                vertices.get(start..end) == Some(m.part.vertices.as_slice())
                    && faces
                        .get(first..=last)
                        .is_some_and(|f| f.iter().copied().eq(m
                            .part
                            .triangles
                            .iter()
                            .map(|face| face.map(|j| j + start as u32)))),
                "PrusaSlicer geometry mismatch"
            );
            ensure!(
                v.attribute("firstid") == Some(first.to_string().as_str())
                    && v.attribute("lastid") == Some(last.to_string().as_str()),
                "PrusaSlicer face range mismatch"
            );
            for (key, value) in [
                ("name", m.part.name.clone()),
                ("extruder", (m.material + 1).to_string()),
            ] {
                ensure!(
                    children(v, "metadata")
                        .iter()
                        .any(|n| n.attribute("type") == Some("volume")
                            && n.attribute("key") == Some(key)
                            && n.attribute("value") == Some(&value)),
                    "Incorrect volume assignment"
                );
            }
            start = end;
            first = last + 1;
        }
        ensure!(
            vertices.len() == start && faces.len() == first,
            "Unexpected PrusaSlicer geometry"
        );
    }
    Ok(())
}
