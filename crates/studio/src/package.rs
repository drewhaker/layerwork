use super::{plan::Project, *};
use std::fmt::Write;

pub(crate) const CORE: &str = "http://schemas.microsoft.com/3dmanufacturing/core/2015/02";
pub(crate) const REL: &str = "http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel";
pub(super) fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}
fn meta(key: &str, value: &str) -> String {
    format!(r#"<metadata key="{key}" value="{}"/>"#, escape(value))
}

pub(crate) fn settings(p: &Project<'_>) -> Value {
    let machine = format!("Bambu Lab {}", p.printer.studio_name());
    let hardware = p.hardware();
    let nozzle = hardware.nozzle.mm().to_string();
    let bed_key = p.bed_temperature_key();
    let first_bed_key = format!("{bed_key}_initial_layer");
    let names: Vec<_> = p.materials.iter().map(|m| m.name.clone()).collect();
    let families: Vec<_> = p.materials.iter().map(|m| m.family.clone()).collect();
    let colors: Vec<_> = p.materials.iter().map(|m| m.color.clone()).collect();
    let bed: Vec<_> = p.materials.iter().map(|m| m.bed_c.to_string()).collect();
    let hotend: Vec<_> = p.materials.iter().map(|m| m.nozzle_c.to_string()).collect();
    let [width, depth, height] = p.printer.volume_mm();
    let nozzles = if p.printer.dual_nozzle() { 2 } else { 1 };
    let mut settings = json!({
        "version":"02.09.02.65","printer_model":machine,
        "printer_settings_id":format!("{machine} {nozzle} nozzle"),"printer_variant":nozzle,
        "nozzle_diameter":vec![&nozzle; nozzles],"print_settings_id":p.process_preset(),
        "printable_area":["0x0",format!("{width}x0"),format!("{width}x{depth}"),format!("0x{depth}")],
        "printable_height":height.to_string(),"curr_bed_type":hardware.surface.studio_name(),
        "filament_diameter":vec!["1.75";p.materials.len()],"filament_is_support":vec!["0";p.materials.len()],
        "filament_settings_id":names,"filament_ids":vec!["";p.materials.len()],
        "filament_colour":colors,"filament_type":families,"nozzle_temperature":hotend,
        "nozzle_temperature_initial_layer":hotend,(bed_key):bed,
        (first_bed_key.clone()):bed,"outer_wall_speed":[p.outer_wall_mm_s.to_string()]
    });
    if let Some([x, y]) = p.printer.excluded_corner_mm() {
        settings["bed_exclude_area"] = json!([
            "0x0",
            format!("{x}x0"),
            format!("{x}x{y}"),
            format!("0x{y}")
        ]);
    }
    if let Some(ranges) = p.nozzle_ranges_mm() {
        settings["extruder_printable_area"] = json!(ranges
            .map(|[left, right]| { format!("{left}x0,{right}x0,{right}x{depth},{left}x{depth}") }));
    }
    if let Some(options) = &p.settings {
        let values = |field: fn(&FilamentSettings) -> String| {
            Value::Array(
                options
                    .filaments
                    .iter()
                    .map(|m| Value::String(field(m)))
                    .collect(),
            )
        };
        settings["nozzle_temperature_initial_layer"] = values(|m| m.first_nozzle_c.to_string());
        settings[&first_bed_key] = values(|m| m.first_bed_c.to_string());
        settings["filament_flow_ratio"] = values(|m| m.flow_ratio.to_string());
        settings["filament_max_volumetric_speed"] = values(|m| m.max_volumetric_mm3_s.to_string());
        settings["fan_min_speed"] = values(|m| m.cooling_percent.to_string());
        settings["fan_max_speed"] = values(|m| m.cooling_percent.to_string());
        let process = &options.process;
        settings["layer_height"] = json!(process.layer_height_mm.to_string());
        settings["inner_wall_speed"] = json!([process.inner_wall_mm_s.to_string()]);
        settings["initial_layer_speed"] = json!([process.first_layer_mm_s.to_string()]);
        settings["brim_type"] = json!(if process.brim_mm > 0. {
            "outer_only"
        } else {
            "no_brim"
        });
        settings["brim_width"] = json!(process.brim_mm.to_string());
        settings["enable_support"] = json!(u8::from(process.support).to_string());
        settings["enable_prime_tower"] = json!(u8::from(process.prime_tower).to_string());
        if process.prime_tower {
            // Place the tower near the back, inside both nozzles' reach.
            let x = if p.printer.dual_nozzle() { "40" } else { "15" };
            settings["wipe_tower_x"] = json!(vec![x; p.beds.len()]);
            settings["wipe_tower_y"] = json!(vec![(depth - 50.).to_string(); p.beds.len()]);
        }
        // Desktop Studio refreshes unmarked keys from installed system presets,
        // even when its CLI round trip preserves our original JSON. Each entry
        // lists overrides for the process, each filament, then the printer.
        let mut overrides = vec![[
            "brim_type",
            "brim_width",
            "enable_prime_tower",
            "enable_support",
            "initial_layer_speed",
            "inner_wall_speed",
            "layer_height",
            "outer_wall_speed",
        ]
        .join(";")];
        let filament = [
            "fan_max_speed",
            "fan_min_speed",
            "filament_diameter",
            "filament_flow_ratio",
            "filament_is_support",
            "filament_max_volumetric_speed",
            "filament_type",
            "nozzle_temperature",
            "nozzle_temperature_initial_layer",
            bed_key,
            &first_bed_key,
        ]
        .join(";");
        overrides.resize(p.materials.len() + 1, filament);
        overrides.push(String::new());
        settings["different_settings_to_system"] = json!(overrides);
    }
    settings
}

pub(crate) fn files(p: &Project<'_>) -> Result<Vec<(&'static str, String)>> {
    let designer = if p.settings.is_some() {
        "Layerwork"
    } else {
        "Layerwork 0.1.0"
    };
    let mut model = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><model unit="millimeter" xml:lang="en-US" xmlns="{CORE}" xmlns:BambuStudio="http://schemas.bambulab.com/package/2021"><metadata name="Application">BambuStudio-02.09.02.65</metadata><metadata name="Designer">{designer}</metadata><metadata name="BambuStudio:3mfVersion">1</metadata><resources>"#
    );
    let mut config = String::from("<config>");
    let mut build = String::from("<build>");
    let mut plates: Vec<_> = (1..=p.beds.len())
        .map(|number| {
            let name = if p.beds.len() == 1 {
                "Layerwork".to_owned()
            } else {
                format!("Layerwork {number}")
            };
            format!(
                "<plate>{}{}",
                meta("plater_id", &number.to_string()),
                meta("plater_name", &name)
            )
        })
        .collect();
    for (i, mesh) in p.parts.iter().enumerate() {
        let part = mesh.part;
        let id = i + 1;
        write!(
            model,
            r#"<object id="{id}" type="model" name="{}"><mesh><vertices>"#,
            escape(&part.name)
        )
        .unwrap();
        for [x, y, z] in &part.vertices {
            write!(model, r#"<vertex x="{x}" y="{y}" z="{z}"/>"#).unwrap();
            // Very small floating point values can take hundreds of decimal
            // digits. Check while building the XML, before allocating more.
            ensure!(
                model.len() as u64 <= layerwork_mesh_xml::MAX_EXPANDED_BYTES,
                layerwork_mesh_xml::TOO_LARGE
            );
        }
        model.push_str("</vertices><triangles>");
        for [a, b, c] in &part.triangles {
            write!(model, r#"<triangle v1="{a}" v2="{b}" v3="{c}"/>"#).unwrap();
            ensure!(
                model.len() as u64 <= layerwork_mesh_xml::MAX_EXPANDED_BYTES,
                layerwork_mesh_xml::TOO_LARGE
            );
        }
        model.push_str("</triangles></mesh></object>");
    }
    for object in &p.objects {
        let id = object.id;
        let base = &p.parts[object.members[0]];
        if object.members.len() > 1 {
            write!(
                model,
                r#"<object id="{id}" type="model" name="{}"><components>"#,
                escape(&base.part.name)
            )
            .unwrap();
            for index in &object.members {
                write!(model, r#"<component objectid="{}"/>"#, index + 1).unwrap();
            }
            model.push_str("</components></object>");
        }
        if base.bed == 0 {
            write!(build, r#"<item objectid="{id}"/>"#).unwrap();
        } else {
            let [x, y] = p.beds[base.bed].origin;
            write!(
                build,
                r#"<item objectid="{id}" transform="1 0 0 0 1 0 0 0 1 {x} {y} 0"/>"#
            )
            .unwrap();
        }
        write!(
            config,
            r#"<object id="{id}">{}{}"#,
            meta("name", &base.part.name),
            meta("extruder", &(base.material + 1).to_string())
        )
        .unwrap();
        for &index in &object.members {
            let part = &p.parts[index];
            write!(
                config,
                r#"<part id="{}" subtype="normal_part">{}{}</part>"#,
                index + 1,
                meta("name", &part.part.name),
                meta("extruder", &(part.material + 1).to_string())
            )
            .unwrap();
        }
        config.push_str("</object>");
        write!(
            plates[base.bed],
            "<model_instance>{}{}{}</model_instance>",
            meta("object_id", &id.to_string()),
            meta("instance_id", "0"),
            meta("identify_id", &id.to_string())
        )
        .unwrap();
    }
    model.push_str("</resources>");
    model.push_str(&build);
    model.push_str("</build></model>");
    for plate in plates {
        config.push_str(&plate);
        config.push_str("</plate>");
    }
    config.push_str("</config>");
    Ok(vec![
        ("[Content_Types].xml",r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="model" ContentType="application/vnd.ms-package.3dmanufacturing-3dmodel+xml"/><Override PartName="/Metadata/model_settings.config" ContentType="application/xml"/><Override PartName="/Metadata/project_settings.config" ContentType="application/json"/></Types>"#.into()),
        ("_rels/.rels",format!(r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="model" Target="/3D/3dmodel.model" Type="{REL}"/></Relationships>"#)),
        ("3D/3dmodel.model",model),
        ("Metadata/model_settings.config",config),
        ("Metadata/project_settings.config",settings(p).to_string())
    ])
}
