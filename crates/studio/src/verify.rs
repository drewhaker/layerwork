// The reader runs against our own freshly written package before publication.
mod config;
use super::*;
use roxmltree::{Document, Node};
use std::io::Read;
use zip::ZipArchive;
pub(super) fn children<'a, 'b>(node: Node<'a, 'b>, tag: &str) -> Vec<Node<'a, 'b>> {
    node.children().filter(|n| n.has_tag_name(tag)).collect()
}
pub(super) fn section<'a, 'b>(n: Node<'a, 'b>, s: &str) -> Result<Node<'a, 'b>> {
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
pub fn read_back(path: &Path, p: &plan::Project<'_>) -> Result<()> {
    let plan = &p.objects;
    let file = open_regular(path)?;
    let mut budget = layerwork_mesh_xml::Budget::new(1_000_000, file.metadata()?.len())?;
    let mut z = ZipArchive::new(file)?;
    ensure!(z.len() == 5, "Unexpected package entries");
    let entry = z.by_name("3D/3dmodel.model")?;
    let size = entry.size();
    let mut tables = budget.read_model(entry, size)?;
    let mut read = |name: &str| -> Result<String> {
        let mut s = String::new();
        let mut entry = z.by_name(name)?;
        budget.include_file(entry.size())?;
        entry.read_to_string(&mut s)?;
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
    let model = Document::parse(&tables.xml)?;
    let root = model.root_element();
    ensure!(
        root.attribute("unit") == Some("millimeter")
            && root.tag_name().namespace() == Some(package::CORE),
        "Invalid units or model namespace"
    );
    let objects = children(section(root, "resources")?, "object");
    let items = children(section(root, "build")?, "item");
    if Slicer::for_printer(p.printer) == Slicer::PrusaSlicer {
        return prusa::verify(
            p,
            &objects,
            &items,
            &tables,
            &read("Metadata/Slic3r_PE_model.config")?,
            &read("Metadata/Slic3r_PE.config")?,
        );
    }
    let config = read("Metadata/model_settings.config")?;
    let cfg = Document::parse(&config)?;
    let assignments = children(cfg.root_element(), "object");
    let plates = children(cfg.root_element(), "plate");
    ensure!(plates.len() == p.beds.len(), "Unexpected plate count");
    let mut instances = Vec::new();
    for (i, plate) in plates.into_iter().enumerate() {
        let items = children(plate, "model_instance");
        ensure!(
            !items.is_empty() && meta(plate, "plater_id") == Some((i + 1).to_string()),
            "Invalid or empty plate"
        );
        instances.extend(items.into_iter().map(|instance| (i, instance)));
    }
    let groups = plan.iter().filter(|o| o.members.len() > 1).count();
    ensure!(
        objects.len() == p.parts.len() + groups
            && [items.len(), assignments.len(), instances.len()]
                .iter()
                .all(|&n| n == plan.len()),
        "Inconsistent object or plate instance counts"
    );
    let mut covered = HashSet::new();
    let mut resources = std::collections::HashMap::new();
    for &node in &objects {
        let id = node.attribute("id").context("Missing resource ID")?;
        ensure!(
            resources.insert(id, node).is_none(),
            "Duplicate resource ID"
        );
    }
    for (i, object) in plan.iter().enumerate() {
        let id = object.id.to_string();
        let root = p
            .parts
            .get(object.members[0])
            .context("Missing assembly root")?;
        let (bed, instance) = instances[i];
        let [x, y] = p.beds[bed].origin;
        let transform = items[i]
            .attribute("transform")
            .unwrap_or("1 0 0 0 1 0 0 0 1 0 0 0");
        let matrix = transform
            .split_whitespace()
            .map(str::parse::<f64>)
            .collect::<Result<Vec<_>, _>>()?;
        ensure!(
            matrix == [1., 0., 0., 0., 1., 0., 0., 0., 1., x, y, 0.],
            "Invalid transform for plate {}",
            bed + 1
        );
        ensure!(
            items[i].attribute("objectid") == Some(id.as_str())
                && assignments[i].attribute("id") == Some(id.as_str())
                && meta(instance, "object_id").as_ref() == Some(&id)
                && meta(instance, "instance_id").as_deref() == Some("0")
                && meta(instance, "identify_id").as_ref() == Some(&id)
                && meta(assignments[i], "name").as_ref() == Some(&root.part.name)
                && meta(assignments[i], "extruder") == Some((root.material + 1).to_string()),
            "Broken build item, instance or object assignment"
        );
        let parts = children(assignments[i], "part");
        ensure!(
            parts.len() == object.members.len(),
            "Unexpected component count"
        );
        let components = if object.members.len() > 1 {
            let parent = resources
                .get(id.as_str())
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
                    && part.bed == bed
                    && p.beds[bed].materials.get(part.part.material) == Some(&part.material)
                    && parts[j].attribute("id") == label
                    && meta(parts[j], "extruder") == Some((part.material + 1).to_string())
                    && meta(parts[j], "name").as_ref() == Some(&part.part.name),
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
    for (i, mesh_ref) in p.parts.iter().enumerate() {
        let part = mesh_ref.part;
        ensure!(
            objects[i].attribute("id") == Some((i + 1).to_string().as_str()),
            "Incorrect mesh resource ID"
        );
        let mesh = section(objects[i], "mesh")?;
        let vertices = tables
            .vertices
            .remove(&section(mesh, "vertices")?.range().start)
            .context("Missing vertex table")?;
        let faces = tables
            .triangles
            .remove(&section(mesh, "triangles")?.range().start)
            .context("Missing triangle table")?;
        ensure!(vertices == part.vertices, "Vertex mismatch");
        ensure!(faces == part.triangles, "Face mismatch");
    }
    let settings: Value = serde_json::from_str(&read("Metadata/project_settings.config")?)?;
    config::settings_values(&settings, p)?;
    // Reject additional fields (including any unexpected script settings)
    // after independently checking what Studio would assign.
    ensure!(settings == package::settings(p), "Settings mismatch");
    Ok(())
}
