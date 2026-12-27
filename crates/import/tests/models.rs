use anyhow::Result;
use layerwork_import::{read, Imported};
use std::{
    fs,
    io::{Cursor, Write},
};
use zip::{write::SimpleFileOptions, ZipWriter};

const START: &str = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Target="/3D/plate.model" Type="http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel" Id="root"/></Relationships>"#;
const TYPES: &str = r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
<Default Extension="model" ContentType="application/vnd.ms-package.3dmanufacturing-3dmodel+xml"/></Types>"#;
const MODEL: &str = r#"<model unit="inch" xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02"
xmlns:p="http://schemas.microsoft.com/3dmanufacturing/production/2015/06" requiredextensions="p">
<resources>
<object id="1" name="Wedge"><mesh><vertices>
<vertex x="0" y="0" z="0"/><vertex x="1" y="0" z="0"/>
<vertex x="0" y="2" z="0"/><vertex x="0" y="0" z="0.5"/>
</vertices><triangles>
<triangle v1="0" v2="2" v3="1"/><triangle v1="0" v2="1" v3="3"/>
<triangle v1="0" v2="3" v3="2"/><triangle v1="1" v2="2" v3="3"/>
</triangles></mesh></object>
<object id="2"><components><component objectid="1" transform="1 0 0 0 1 0 0 0 1 1 0 0"/></components></object>
</resources><build>
<item objectid="1" transform="-1 0 0 0 1 0 0 0 1 1 0 0"/>
<item objectid="2" transform="0 1 0 -1 0 0 0 0 1 4 1 0"/>
</build></model>"#;

fn import(model: &str, extras: &[(&str, &str)]) -> Result<Imported> {
    let mut writer = ZipWriter::new(Cursor::new(vec![]));
    for (name, content) in [
        ("_rels/.rels", START),
        ("[Content_Types].xml", TYPES),
        ("3D/plate.model", model),
    ]
    .iter()
    .chain(extras)
    {
        if *content == "SYMLINK" {
            writer.add_symlink(*name, "private", SimpleFileOptions::default())?;
        } else {
            writer.start_file(*name, SimpleFileOptions::default())?;
            writer.write_all(content.as_bytes())?;
        }
    }
    let original = writer.finish()?.into_inner();
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("Example with spaces.3MF");
    fs::write(&path, &original)?;
    let imported = read(&path, 1000.)?;
    assert_eq!(imported.bytes, original);
    Ok(imported)
}

#[test]
fn downloaded_models_use_the_local_parser_without_opening_their_filename() -> Result<()> {
    let bytes = include_bytes!("../../../fixtures/gallery/snap-in-holder.stl").to_vec();
    let name = std::path::Path::new("Downloaded.stl");
    let model = layerwork_import::read_bytes(name, bytes.clone(), 1., &Default::default())?;
    assert_eq!(model.parts[0].name, "Downloaded");
    assert_eq!(model.bytes, bytes);
    assert!(layerwork_import::read_bytes(name, bytes, 1., &true.into()).is_err());
    assert!(
        layerwork_import::read_bytes(name, b"invalid".to_vec(), 1., &Default::default()).is_err()
    );
    Ok(())
}

#[test]
fn only_the_root_model_can_supply_bounded_source_metadata() -> Result<()> {
    let root = MODEL.replace(
        "<resources>",
        r#"
        <metadata name="Designer">Taylor &amp; Jo</metadata>
        <metadata name="LicenseTerms">CC BY 4.0</metadata>
        <metadata name="Origin">https://makerworld.com/en/models/42</metadata>
        <metadata name="Description">Unrelated</metadata>
        <resources>"#,
    );
    let other = MODEL.replace(
        "<resources>",
        r#"<metadata name="Designer">Other</metadata><resources>"#,
    );
    let d = import(&root, &[("3D/Objects/sub.model", &other)])?;
    assert_eq!(d.metadata.designer, "Taylor & Jo");
    assert_eq!(d.metadata.license, "CC BY 4.0");
    assert_eq!(d.metadata.origin, "https://makerworld.com/en/models/42");
    let bad = root
        .replace("Taylor &amp; Jo", &"x".repeat(257))
        .replace("LicenseTerms", "License")
        .replace("CC BY 4.0", "line one&#10;line two");
    let d = import(&bad, &[])?;
    assert!(d.metadata.designer.is_empty() && d.metadata.license.is_empty());
    Ok(())
}

#[test]
fn transforms_components_in_declared_units_and_preserves_mirror_winding() -> Result<()> {
    let d = import(MODEL, &[])?;
    assert_eq!(d.parts.len(), 2);
    assert_eq!(d.parts[0].name, "Wedge");
    assert_eq!(d.parts[0].mesh.vertices[0], [25.4, 0., 0.]);
    assert_eq!(d.parts[0].mesh.triangles[0], [0, 1, 2]);
    assert_eq!(d.parts[1].mesh.vertices[3], [101.6, 50.8, 12.7]);
    assert_eq!(d.parts[1].mesh.vertices[2], [50.8, 50.8, 0.]);
    assert!(d.warnings.is_empty());
    Ok(())
}

#[test]
fn follows_packaged_studio_production_objects_and_reports_lost_metadata() -> Result<()> {
    let root = MODEL.replace(
        "<component objectid=",
        r#"<component p:path="/3D/Objects/item.model" objectid="#,
    );
    let separate = MODEL
        .replace("inch", "centimeter")
        .replace(r#"<triangle v1="0""#, r#"<triangle paint_color="4" v1="0""#);
    let settings = r#"<config><object id="2"><metadata key="name" value="Spacer"/><part subtype="negative_part"/></object></config>"#;
    let d = import(
        &root,
        &[
            ("3D/Objects/item.model", &separate),
            ("Metadata/model_settings.config", settings),
            ("Metadata/plate_1.gcode", "discard this"),
        ],
    )?;
    assert_eq!(d.parts[1].name, "Spacer");
    assert_eq!(d.parts[1].mesh.vertices[2], [81.6, 50.8, 0.]);
    assert!(d.warnings.iter().any(|s| s.contains("painted")));
    assert!(d.warnings.iter().any(|s| s.contains("negative")));
    assert!(d.warnings.iter().any(|s| s.contains("toolpaths")));
    Ok(())
}

#[test]
fn rejects_invalid_resources_and_unsafe_packages() {
    for bad in [
        MODEL.replace("inch", "bad"),
        MODEL.replace("</resources>",r#"<object id="3"><components><component objectid="3"/></components></object></resources>"#),
        MODEL.replace("component objectid=\"1\"", "component objectid=\"2\""),
        MODEL.replace("component objectid=\"1\"", "component objectid=\"9\""),
        MODEL.replace(
            "component objectid=",
            r#"component p:path="https://example.org/evil.model" objectid="#,
        ),
        MODEL.replace("v1=\"0\"", "v1=\"4\""),
        MODEL.replace("-1 0 0", "0 0 0"),
        MODEL.replace("-1 0 0", "NaN 0 0"),
        format!(r#"<!DOCTYPE model [<!ENTITY xxe SYSTEM "file:///restricted">]>{MODEL}"#),
        MODEL.replace(
            "</build>",
            &format!("{}</build>", r#"<item objectid="1"/>"#.repeat(512)),
        ),
    ] {
        assert!(import(&bad, &[]).is_err());
    }
    for extra in [
        ("3D/../evil", "bad"),
        ("3D/evil", "SYMLINK"),
        ("3D/Plate.model", "duplicate"),
    ] {
        assert!(import(MODEL, &[extra]).is_err());
    }
}

#[test]
fn repeated_3mf_instances_share_the_full_project_budget() -> Result<()> {
    // One mesh with 10,000 triangles, referenced once through a nested
    // component per instance. The source remains a small compressed archive.
    let mesh = MODEL
        .split_once("<triangles>")
        .unwrap()
        .1
        .split_once("</triangles>")
        .unwrap()
        .0;
    let source = MODEL.replace(mesh, &mesh.repeat(2_500));
    let build = source
        .split_once("<build>")
        .unwrap()
        .1
        .split_once("</build>")
        .unwrap()
        .0;
    let model = |count| source.replace(build, &r#"<item objectid="2"/>"#.repeat(count));
    let exact = import(&model(100), &[])?;
    assert_eq!(exact.parts.len(), 100);
    assert_eq!(
        exact
            .parts
            .iter()
            .map(|p| p.mesh.triangles.len())
            .sum::<usize>(),
        1_000_000
    );
    // Both the parent's translation and the inch scale must survive.
    assert_eq!(exact.parts[99].mesh.vertices[0], [25.4, 0., 0.]);
    assert!(import(&model(101), &[])
        .unwrap_err()
        .to_string()
        .contains("1,000,000 triangles"));
    Ok(())
}

#[test]
fn full_resolution_stl_survives_preview_without_expanding_edit_limits() -> Result<()> {
    use layerwork_domain::{Axis, Part, Shape};
    let count = 250_001u32;
    let mut bytes = vec![0u8; 84];
    bytes[80..].copy_from_slice(&count.to_le_bytes());
    let mut facet = [0u8; 50];
    facet[24..28].copy_from_slice(&2.5_f32.to_le_bytes());
    facet[40..44].copy_from_slice(&1.25_f32.to_le_bytes());
    bytes.extend_from_slice(&facet.repeat(count as usize));
    let model = layerwork_import::read_bytes(
        std::path::Path::new("Dense.stl"),
        bytes,
        2.,
        &Default::default(),
    )?;
    let mesh = model.parts.into_iter().next().unwrap().mesh;
    assert_eq!(mesh.triangles.len(), count as usize);
    assert_eq!(mesh.vertices, [[0., 0., 0.], [5., 0., 0.], [0., 2.5, 0.]]);
    let part = Part {
        id: "part".into(),
        name: "Dense".into(),
        shape: Shape::Mesh(mesh),
        material: "PLA".into(),
        placement: Default::default(),
    };
    assert!(part
        .color_bands(Axis::X, &[1.])
        .unwrap_err()
        .contains("250,000"));
    Ok(())
}

#[test]
fn explicit_stl_scale_and_source_budget() -> Result<()> {
    let model = read(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/spice-rack.stl"),
        0.5,
    )?;
    assert_eq!(
        model.parts[0]
            .mesh
            .vertices
            .iter()
            .fold(0f64, |max, v| max.max(v[0])),
        110.
    );
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("large.stp");
    fs::File::create(&path)?.set_len(layerwork_domain::MAX_STL_BYTES as u64 + 1)?;
    assert!(read(&path, 1.).unwrap_err().to_string().contains("64 MiB"));
    Ok(())
}

#[test]
fn cancellation_discards_a_request_without_poisoning_the_next() -> Result<()> {
    use std::sync::atomic::AtomicBool;
    let fixture =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/spice-rack.stl");
    let cancelled = layerwork_import::read_cancellable(&fixture, 1., &AtomicBool::new(true));
    assert_eq!(cancelled.unwrap_err().to_string(), "Import canceled");
    let imported = layerwork_import::read_cancellable(&fixture, 1., &AtomicBool::new(false))?;
    assert_eq!(imported.parts.len(), 1);
    Ok(())
}

#[test]
fn maps_3mf_instances_profiles_and_core_colors_without_running_embedded_commands() -> Result<()> {
    let settings = r#"<config>
        <object id="1"><metadata key="extruder" value="2"/></object>
        <plate><model_instance><metadata key="object_id" value="1"/></model_instance></plate>
        <plate><model_instance><metadata key="object_id" value="2"/></model_instance></plate>
    </config>"#;
    let profile = r##"{"printer_settings_id":"Example printer","print_settings_id":"Draft","filament_settings_id":["PLA","PETG"],"filament_colour":["#112233","#e4be20"],"machine_start_gcode":"ignored"}"##;
    let parsed = import(
        MODEL,
        &[
            ("Metadata/model_settings.config", settings),
            ("Metadata/project_settings.config", profile),
        ],
    )?;
    assert_eq!(
        parsed.metadata.assignments[0].color.as_deref(),
        Some("#E4BE20")
    );
    assert_eq!(parsed.metadata.assignments[1].plate, 1);
    assert_eq!(parsed.metadata.printer, "Example printer");
    assert_eq!(parsed.metadata.process, "Draft");
    assert_eq!(parsed.metadata.filament, "PLA;PETG");
    let core=MODEL.replace("<resources>",r##"<resources><basematerials id="3"><base name="Wedge" displaycolor="#10AA30FF"/></basematerials>"##).replace("name=\"Wedge\"><mesh>",r#"name="Wedge" pid="3" pindex="0"><mesh>"#);
    let parsed=import(&core,&[("Metadata/Slic3r_PE.config","; printer_settings_id = Target\n; print_settings_id = SLOW\n; filament_settings_id = PETG")])?;
    assert_eq!(
        parsed.metadata.assignments[1].color.as_deref(),
        Some("#10AA30")
    );
    assert_eq!(parsed.metadata.printer, "Target");
    assert_eq!(parsed.metadata.process, "SLOW");
    Ok(())
}
