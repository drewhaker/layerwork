//! Portable 3MF Core geometry and base materials. No printer, physical
//! slots, device instructions or slicer-specific settings are required.
use super::*;
use package::{escape, CORE, REL};
use std::fmt::Write as _;

pub struct NativePlate {
    pub number: usize,
    pub plate: Plate,
    pub attribution: Value,
}

fn files(plates: &[NativePlate]) -> Result<[(&'static str, String); 4]> {
    let first = &plates.first().context("Select a nonempty plate")?.plate;
    let mut model = format!(
        r#"<model unit="millimeter" xml:lang="en-US" xmlns="{CORE}" xmlns:lw="https://github.com/drewhaker/layerwork"><metadata name="Application">Layerwork</metadata><metadata name="lw:revision" preserve="true">{}</metadata><resources>"#,
        escape(&first.revision)
    );
    let mut build = String::from("<build>");
    let mut metadata = vec![];
    let mut next_id = 1usize;
    let mut seen = HashSet::new();
    let mut right = None;
    for NativePlate {
        number,
        plate,
        attribution,
    } in plates
    {
        ensure!(
            *number > 0
                && seen.insert(*number)
                && !plate.parts.is_empty()
                && !plate.materials.is_empty(),
            "Select distinct, populated plates"
        );
        ensure!(
            plate.project_id == first.project_id && plate.revision == first.revision,
            "Mixing project revisions is not allowed"
        );
        let palette = next_id;
        next_id += 1;
        write!(model, r#"<basematerials id="{palette}">"#)?;
        for m in &plate.materials {
            ensure!(
                valid_label(&m.name)
                    && m.color.len() == 7
                    && m.color.starts_with('#')
                    && m.color[1..].bytes().all(|c| c.is_ascii_hexdigit()),
                "Invalid 3MF material"
            );
            write!(
                model,
                r#"<base name="{}" displaycolor="{}"/>"#,
                escape(&m.name),
                m.color
            )?;
        }
        model.push_str("</basematerials>");
        // Core has one build. Keep the original coordinates on each object
        // and separate source plates with reversible item translations.
        let (lo, hi) = plate
            .parts
            .iter()
            .flat_map(|p| &p.vertices)
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| {
                (lo.min(v[0]), hi.max(v[0]))
            });
        let shift = right.map_or(0., |x: f64| x + 20. - lo);
        right = Some(hi + shift);
        let mut bindings = vec![];
        for p in &plate.parts {
            ensure!(
                valid_label(&p.name) && p.material < plate.materials.len(),
                "Invalid object name or material reference"
            );
            layerwork_domain::Mesh {
                vertices: p.vertices.clone(),
                triangles: p.triangles.clone(),
            }
            .validate()
            .map_err(anyhow::Error::msg)?;
            let id = next_id;
            next_id += 1;
            write!(
                model,
                r#"<object id="{id}" type="model" name="{}" pid="{palette}" pindex="{}"><mesh><vertices>"#,
                escape(&p.name),
                p.material
            )?;
            for [x, y, z] in &p.vertices {
                write!(model, r#"<vertex x="{x}" y="{y}" z="{z}"/>"#)?;
            }
            model.push_str("</vertices><triangles>");
            for [a, b, c] in &p.triangles {
                write!(model, r#"<triangle v1="{a}" v2="{b}" v3="{c}"/>"#)?;
            }
            model.push_str("</triangles></mesh></object>");
            write!(
                build,
                r#"<item objectid="{id}" transform="1 0 0 0 1 0 0 0 1 {shift} 0 0"/>"#
            )?;
            bindings.push(
                json!({"object":id,"part":p.id,"material":plate.materials[p.material].revision}),
            );
        }
        metadata.push(json!({"number":number,"x_offset_mm":shift,"parts":bindings,"materials":plate.materials,"sources":attribution}));
    }
    model.push_str("</resources>");
    model.push_str(&build);
    model.push_str("</build></model>");
    let metadata =
        json!({"project_id":first.project_id,"revision":first.revision,"plates":metadata});
    Ok([
        ("[Content_Types].xml",r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="model" ContentType="application/vnd.ms-package.3dmanufacturing-3dmodel+xml"/><Default Extension="json" ContentType="application/json"/></Types>"#.to_owned()),
        ("_rels/.rels",format!(r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="model" Target="/3D/3dmodel.model" Type="{REL}"/></Relationships>"#)),
        ("3D/3dmodel.model",model),
        ("Metadata/layerwork.json",metadata.to_string()),
    ])
}

pub fn write_native(
    dir: &Path,
    plates: &[NativePlate],
    before_publish: impl FnOnce(&Artifact) -> Result<()>,
) -> Result<Artifact> {
    let files = files(plates)?;
    fs::create_dir_all(dir)?;
    let dir = dir.canonicalize()?;
    let temp = tempfile::tempdir_in(&dir)?;
    let id = Uuid::new_v4().to_string();
    let name = format!("plate-{id}.3mf");
    let staging = temp.path().join(&name);
    let mut zip = ZipWriter::new(File::create_new(&staging)?);
    for (path, bytes) in &files {
        zip.start_file(
            *path,
            SimpleFileOptions::default()
                .system(zip::System::Unix)
                .compression_method(CompressionMethod::Deflated),
        )?;
        zip.write_all(bytes.as_bytes())?;
    }
    zip.finish()?.sync_all()?;
    let mut archive = zip::ZipArchive::new(open_regular(&staging)?)?;
    let mut budget = layerwork_mesh_xml::Budget::new(
        layerwork_domain::MAX_PROJECT_TRIANGLES,
        staging.metadata()?.len(),
    )?;
    for (path, expected) in files {
        let mut entry = archive.by_name(path)?;
        let size = entry.size();
        let mut actual = Vec::new();
        entry.read_to_end(&mut actual)?;
        ensure!(
            actual == expected.as_bytes(),
            "3MF verification failed for {path}"
        );
        if path.ends_with(".model") {
            let model = budget.read_model(actual.as_slice(), size)?;
            let xml = roxmltree::Document::parse(&model.xml)?;
            let count = plates.iter().map(|p| p.plate.parts.len()).sum::<usize>();
            ensure!(
                xml.descendants()
                    .filter(|n| n.has_tag_name((CORE, "item")))
                    .count()
                    == count
                    && model.vertices.len() == count
                    && model.triangles.len() == count,
                "Incomplete 3MF build"
            );
        } else {
            budget.include_file(size)?;
            if path.ends_with(".json") {
                serde_json::from_slice::<Value>(&actual)?;
            } else {
                roxmltree::Document::parse(&expected)?;
            }
        }
    }
    drop(archive);
    let sha256 = checksum(&staging)?;
    let manifest = json!({"export_id":id,"file":name,"sha256":sha256,"serializer":"layerwork-core-v1",
        "project_id":plates[0].plate.project_id,"revision":plates[0].plate.revision,
        "plates":plates.iter().map(|p|p.number).collect::<Vec<_>>()});
    finish_export(dir, temp, name, sha256, manifest, before_publish)
}
