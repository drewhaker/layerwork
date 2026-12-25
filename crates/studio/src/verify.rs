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
pub fn read_back(path: &Path, p: &Plate) -> Result<()> {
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
    ensure!(
        [
            objects.len(),
            items.len(),
            assignments.len(),
            instances.len()
        ]
        .iter()
        .all(|&n| n == p.parts.len()),
        "Inconsistent object or plate instance counts"
    );
    for (i, part) in p.parts.iter().enumerate() {
        let id = (i + 1).to_string();
        let s = Some(id.as_str());
        ensure!(
            objects[i].attribute("id") == s
                && items[i].attribute("objectid") == s
                && assignments[i].attribute("id") == s
                && meta(instances[i], "object_id").as_deref() == s,
            "Broken object reference"
        );
        ensure!(
            meta(assignments[i], "extruder") == Some((part.material + 1).to_string()),
            "Material mismatch"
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
    ensure!(settings == package::settings(p), "Settings mismatch");
    Ok(())
}
