// The reader runs against our own freshly written package before publication.
use super::*;
use roxmltree::{Document, Node};
use std::io::Read;
use zip::ZipArchive;
fn children<'a, 'b>(node: Node<'a, 'b>, tag: &str) -> Vec<Node<'a, 'b>> {
    node.children().filter(|n| n.has_tag_name(tag)).collect()
}
fn section<'a, 'b>(n: Node<'a, 'b>, s: &str) -> Result<Node<'a, 'b>> {
    children(n, s)
        .into_iter()
        .next()
        .with_context(|| format!("Missing {s}"))
}
fn meta(n: Node<'_, '_>, key: &str) -> Option<String> {
    children(n, "metadata")
        .iter()
        .find(|v| v.attribute("key") == Some(key))?
        .attribute("value")
        .map(str::to_owned)
}
pub fn read_back(
    path: &Path,
    p: &Plate,
    options: Option<&ExportSettings>,
    plan: &[settings::BuildObject],
) -> Result<()> {
    let mut z = ZipArchive::new(File::open(path)?)?;
    ensure!(z.len() == 5, "Unexpected package entries");
    let mut read = |name: &str| -> Result<String> {
        let mut s = String::new();
        z.by_name(name)?.read_to_string(&mut s)?;
        Ok(s)
    };
    let types = read("[Content_Types].xml")?;
    ensure!(
        Document::parse(&types)?
            .descendants()
            .any(|n| n.attribute("Extension") == Some("model")),
        "Missing model content type"
    );
    let rel = read("_rels/.rels")?;
    ensure!(
        Document::parse(&rel)?
            .descendants()
            .any(|n| n.attribute("Target") == Some("/3D/3dmodel.model")
                && n.attribute("Type") == Some(package::REL)),
        "Missing model relationship"
    );
    let xml = read("3D/3dmodel.model")?;
    let model = Document::parse(&xml)?;
    let root = model.root_element();
    ensure!(
        root.attribute("unit") == Some("millimeter")
            && root.tag_name().namespace() == Some(package::CORE),
        "Invalid units or model namespace"
    );
    let objects = children(section(root, "resources")?, "object");
    let items = children(section(root, "build")?, "item");
    let config = read("Metadata/model_settings.config")?;
    let cfg = Document::parse(&config)?;
    let assignments = children(cfg.root_element(), "object");
    let instances = children(section(cfg.root_element(), "plate")?, "model_instance");
    let groups = plan.iter().filter(|o| o.members.len() > 1).count();
    ensure!(
        objects.len() == p.parts.len() + groups
            && [items.len(), assignments.len(), instances.len()]
                .iter()
                .all(|&n| n == plan.len()),
        "Inconsistent object or plate instance counts"
    );
    let mut covered = HashSet::new();
    for (i, object) in plan.iter().enumerate() {
        let id = object.id.to_string();
        let root = p
            .parts
            .get(object.members[0])
            .context("Missing assembly root")?;
        ensure!(
            items[i].attribute("objectid") == Some(id.as_str())
                && assignments[i].attribute("id") == Some(id.as_str())
                && meta(instances[i], "object_id").as_ref() == Some(&id)
                && meta(instances[i], "instance_id").as_deref() == Some("0")
                && meta(assignments[i], "extruder") == Some((root.material + 1).to_string()),
            "Broken build item, instance or object assignment"
        );
        let parts = children(assignments[i], "part");
        ensure!(
            parts.len() == object.members.len(),
            "Unexpected component count"
        );
        let components = if object.members.len() > 1 {
            let parent = objects[p.parts.len()..]
                .iter()
                .find(|n| n.attribute("id") == Some(id.as_str()))
                .context("Missing multipart object")?;
            let links = children(section(*parent, "components")?, "component");
            ensure!(links.len() == parts.len(), "Broken multipart assembly");
            links
        } else {
            vec![]
        };
        for (j, &index) in object.members.iter().enumerate() {
            let mesh_id = (index + 1).to_string();
            let label = Some(mesh_id.as_str());
            let part = p.parts.get(index).context("Unknown part assignment")?;
            ensure!(
                covered.insert(index)
                    && parts[j].attribute("id") == label
                    && meta(parts[j], "extruder") == Some((part.material + 1).to_string())
                    && meta(parts[j], "name").as_ref() == Some(&part.name),
                "Missing or duplicate part or incorrect extruder assignment"
            );
            if let Some(link) = components.get(j) {
                ensure!(
                    link.attribute("objectid") == label && link.attribute("transform").is_none(),
                    "Unexpected component transform or resource ID"
                );
            } else {
                ensure!(id == mesh_id, "Broken single-part object reference");
            }
        }
    }
    ensure!(
        covered.len() == p.parts.len(),
        "Incomplete plate membership"
    );
    for (i, part) in p.parts.iter().enumerate() {
        ensure!(
            objects[i].attribute("id") == Some((i + 1).to_string().as_str()),
            "Incorrect mesh resource ID"
        );
        let mesh = section(objects[i], "mesh")?;
        let vertices = children(section(mesh, "vertices")?, "vertex");
        let faces = children(section(mesh, "triangles")?, "triangle");
        ensure!(
            vertices.len() == part.vertices.len() && faces.len() == part.triangles.len(),
            "Geometry count mismatch"
        );
        for (n, v) in vertices.iter().zip(&part.vertices) {
            for (axis, val) in ["x", "y", "z"].iter().zip(v) {
                ensure!(
                    n.attribute(*axis).and_then(|s| s.parse::<f64>().ok()) == Some(*val),
                    "Vertex mismatch"
                );
            }
        }
        for (n, f) in faces.iter().zip(&part.triangles) {
            for (axis, val) in ["v1", "v2", "v3"].iter().zip(f) {
                ensure!(
                    n.attribute(*axis).and_then(|s| s.parse::<u32>().ok()) == Some(*val),
                    "Face mismatch"
                );
            }
        }
    }
    let settings: Value = serde_json::from_str(&read("Metadata/project_settings.config")?)?;
    ensure!(
        settings == package::settings(p, options),
        "Settings mismatch"
    );
    for (key, value) in settings
        .as_object()
        .context("Expected a Studio settings object")?
    {
        if key.starts_with("filament_")
            || key.starts_with("nozzle_temperature")
            || key.starts_with("textured_plate_temp")
            || key.starts_with("fan_")
        {
            ensure!(
                value
                    .as_array()
                    .is_some_and(|v| v.len() == p.materials.len()),
                "Per-material array length mismatch for {key}"
            );
        }
    }
    Ok(())
}
