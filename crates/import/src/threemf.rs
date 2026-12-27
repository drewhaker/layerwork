use crate::{
    package::{target, xml, Package},
    ImportedPart, Metadata, MAX_PARTS,
};
use anyhow::{bail, ensure, Context, Result};
use layerwork_domain::{Mesh, MAX_TRIANGLES};
use layerwork_mesh_xml::TOO_DETAILED;
use roxmltree::Node;
use std::collections::{BTreeMap, BTreeSet};

const CORE: &str = "http://schemas.microsoft.com/3dmanufacturing/core/2015/02";
const PRODUCTION: &str = "http://schemas.microsoft.com/3dmanufacturing/production/2015/06";
const MAX_REFERENCES: usize = 8192;
const MAX_DEPTH: usize = 24;
type Key = (String, u32);

struct Instance {
    key: Key,
    matrix: [f64; 12],
    mirrored: bool,
}

struct Object {
    name: Option<String>,
    geometry: Geometry,
    color: Option<String>,
}

enum Geometry {
    Mesh(Mesh),
    Assembly(Vec<Instance>),
}

fn attribute<'a>(node: Node<'a, '_>, name: &str) -> Result<&'a str> {
    node.attribute(name)
        .with_context(|| format!("Missing 3MF {name}"))
}

fn id(node: Node<'_, '_>, name: &str) -> Result<u32> {
    let id = attribute(node, name)?.parse()?;
    ensure!(id > 0, "3MF resource IDs must be positive");
    Ok(id)
}

fn unit_mm(unit: &str) -> Result<f64> {
    Ok(match unit {
        "micron" => 0.001,
        "millimeter" => 1.,
        "centimeter" => 10.,
        "inch" => 25.4,
        "foot" => 304.8,
        "meter" => 1000.,
        _ => bail!("Unknown 3MF length unit"),
    })
}

fn child<'a>(parent: Node<'a, 'a>, tag: &str) -> Result<Node<'a, 'a>> {
    let mut matches = parent.children().filter(|n| n.has_tag_name((CORE, tag)));
    let node = matches
        .next()
        .with_context(|| format!("Missing 3MF {tag}"))?;
    ensure!(matches.next().is_none(), "Duplicate 3MF {tag}");
    Ok(node)
}

impl Instance {
    fn read(node: Node<'_, '_>, path: &str, scale: f64) -> Result<Self> {
        let file = node
            .attribute((PRODUCTION, "path"))
            .map(target)
            .transpose()?
            .unwrap_or(path);
        let key = (file.to_string(), id(node, "objectid")?);
        let mut matrix = [1., 0., 0., 0., 1., 0., 0., 0., 1., 0., 0., 0.];
        if let Some(values) = node.attribute("transform") {
            let mut words = values.split_ascii_whitespace();
            for v in &mut matrix {
                *v = words
                    .next()
                    .context("Incomplete 3MF transform")?
                    .parse::<f64>()?;
            }
            ensure!(
                words.next().is_none() && matrix.iter().all(|v| v.is_finite()),
                "Invalid 3MF transform"
            );
            for v in &mut matrix[9..] {
                *v *= scale;
            }
        }
        let [a, b, c, d, e, f, g, h, i, ..] = matrix;
        let determinant = a * (e * i - f * h) - b * (d * i - f * g) + c * (d * h - e * g);
        ensure!(
            determinant.is_finite() && determinant != 0.,
            "Singular 3MF transform"
        );
        Ok(Self {
            key,
            matrix,
            mirrored: determinant < 0.,
        })
    }

    fn apply(&self, mesh: &mut Mesh) {
        // 3MF transforms use row vectors. Nested instances are applied from
        // the innermost component out to its parent and finally the build item.
        let m = self.matrix;
        for vertex in &mut mesh.vertices {
            let [x, y, z] = *vertex;
            *vertex = std::array::from_fn(|i| x * m[i] + y * m[i + 3] + z * m[i + 6] + m[i + 9]);
        }
        if self.mirrored {
            for triangle in &mut mesh.triangles {
                triangle.swap(1, 2);
            }
        }
    }
}

fn mesh(
    node: Node<'_, '_>,
    scale: f64,
    vertices: &mut BTreeMap<usize, Vec<[f64; 3]>>,
    triangles: &mut BTreeMap<usize, Vec<[u32; 3]>>,
) -> Result<Mesh> {
    let mut vertices = vertices
        .remove(&child(node, "vertices")?.range().start)
        .context("Missing 3MF vertices")?;
    let triangles = triangles
        .remove(&child(node, "triangles")?.range().start)
        .context("Missing 3MF triangles")?;
    if scale != 1. {
        for coordinate in vertices.iter_mut().flatten() {
            *coordinate *= scale;
        }
    }
    let mesh = Mesh {
        vertices,
        triangles,
    };
    mesh.validate().map_err(anyhow::Error::msg)?;
    Ok(mesh)
}

fn label(name: &str) -> Result<String> {
    ensure!(
        name.len() <= 512 && !name.chars().any(char::is_control),
        "Invalid 3MF object name"
    );
    Ok(name.trim().to_string())
}

fn studio_names(
    settings: Option<&str>,
    warnings: &mut BTreeSet<&str>,
) -> Result<BTreeMap<u32, String>> {
    let mut names = BTreeMap::new();
    let Some(settings) = settings else {
        return Ok(names);
    };
    let doc = xml(settings)?;
    let root = doc.root_element();
    if root.descendants().any(|n| {
        n.has_tag_name("part") && n.attribute("subtype").is_some_and(|v| v != "normal_part")
    }) {
        warnings.insert("Studio modifiers and negative volumes lose their special roles. Inspect or remove these meshes before printing.");
    }
    for obj in root.children().filter(|n| n.has_tag_name("object")) {
        if let Some(name) = obj
            .children()
            .find(|n| n.attribute("key") == Some("name"))
            .and_then(|n| n.attribute("value"))
        {
            names.insert(id(obj, "id")?, label(name)?);
        }
    }
    Ok(names)
}

#[derive(Default)]
struct Assembly {
    objects: BTreeMap<Key, Object>,
    items: Vec<Instance>,
    warnings: BTreeSet<&'static str>,
}

#[derive(Clone, Copy)]
struct Footprint {
    depth: usize,
    parts: usize,
    triangles: usize,
}

fn read_metadata(model: Node<'_, '_>, metadata: &mut Metadata) {
    for node in model
        .children()
        .filter(|n| n.has_tag_name((CORE, "metadata")))
    {
        let (field, max) = match node.attribute("name") {
            Some("Designer") => (&mut metadata.designer, 256),
            Some("LicenseTerms" | "License") => (&mut metadata.license, 512),
            Some("Origin" | "Source") => (&mut metadata.origin, 4096),
            Some("Version" | "Revision") => (&mut metadata.version, 128),
            _ => continue,
        };
        if let Some(value) = node.text().map(str::trim) {
            if field.is_empty() && value.len() <= max && !value.chars().any(char::is_control) {
                value.clone_into(field);
            }
        }
    }
}

impl Assembly {
    fn load(&mut self, files: &mut Package, metadata: &mut Metadata) -> Result<()> {
        let names = studio_names(files.settings.as_deref(), &mut self.warnings)?;
        let mut references = MAX_REFERENCES;
        for (path, data) in &mut files.models {
            let document = xml(&data.xml)?;
            let model = document.root_element();
            ensure!(
                model.has_tag_name((CORE, "model")),
                "Invalid 3MF root element"
            );
            let scale = unit_mm(model.attribute("unit").unwrap_or("millimeter"))?;
            if path == &files.root {
                read_metadata(model, metadata);
            }
            for prefix in model
                .attribute("requiredextensions")
                .unwrap_or_default()
                .split_ascii_whitespace()
            {
                if model.lookup_namespace_uri(Some(prefix)) != Some(PRODUCTION) {
                    self.warnings.insert("A required 3MF extension is unsupported. Only the available base geometry can be converted.");
                }
            }
            if data.painted
                || model.descendants().any(|n| {
                    n.attributes().any(|a| {
                        matches!(
                            a.name(),
                            "pid"
                                | "p1"
                                | "p2"
                                | "p3"
                                | "paint_color"
                                | "paint_supports"
                                | "paint_seam"
                                | "mmu_segmentation"
                        )
                    })
                })
            {
                self.warnings.insert("Only solid object colors can be mapped. Check material assignments, painted faces and painted supports.");
            }
            let mut instance = |node| {
                references = references
                    .checked_sub(1)
                    .context("Too many 3MF component references")?;
                Instance::read(node, path, scale)
            };
            let resources = child(model, "resources")?;
            let mut colors = BTreeMap::new();
            for group in resources.children().filter(|n| {
                n.is_element() && matches!(n.tag_name().name(), "basematerials" | "colorgroup")
            }) {
                let Some(group_id) = group.attribute("id") else {
                    continue;
                };
                for (position, entry) in group.children().filter(Node::is_element).enumerate() {
                    if let Some(rgb) = entry
                        .attribute("displaycolor")
                        .or_else(|| entry.attribute("color"))
                        .and_then(crate::mappings::color)
                    {
                        colors.insert((group_id, position), rgb);
                    }
                }
            }
            for object in resources
                .children()
                .filter(|n| n.has_tag_name((CORE, "object")))
            {
                ensure!(
                    self.objects.len() < MAX_REFERENCES,
                    "Too many 3MF resources"
                );
                let number = id(object, "id")?;
                let mut name = object.attribute("name").map(label).transpose()?;
                if name.is_none() && path == &files.root {
                    name = names.get(&number).cloned();
                }
                if object.attribute("type").unwrap_or("model") != "model" {
                    self.warnings.insert("Support and auxiliary objects become ordinary meshes. Review which parts to keep.");
                }
                let geometry = if object.children().any(|c| c.has_tag_name((CORE, "mesh"))) {
                    ensure!(
                        !object
                            .children()
                            .any(|c| c.has_tag_name((CORE, "components"))),
                        "Ambiguous 3MF object"
                    );
                    Geometry::Mesh(mesh(
                        child(object, "mesh")?,
                        scale,
                        &mut data.vertices,
                        &mut data.triangles,
                    )?)
                } else {
                    let components = child(object, "components")?
                        .children()
                        .filter(|n| n.has_tag_name((CORE, "component")))
                        .map(&mut instance)
                        .collect::<Result<Vec<_>>>()?;
                    ensure!(!components.is_empty(), "Empty 3MF component list");
                    Geometry::Assembly(components)
                };
                let color = object.attribute("pid").and_then(|pid| {
                    let index = object.attribute("pindex").unwrap_or("0").parse().ok()?;
                    colors.get(&(pid, index)).cloned()
                });
                let previous = self.objects.insert(
                    (path.clone(), number),
                    Object {
                        name,
                        geometry,
                        color,
                    },
                );
                ensure!(previous.is_none(), "Duplicate 3MF object ID");
            }
            if path == &files.root {
                for item in child(model, "build")?
                    .children()
                    .filter(|n| n.has_tag_name((CORE, "item")))
                {
                    if matches!(item.attribute("printable"), Some("false" | "0")) {
                        self.warnings.insert("The source includes non-printable objects. They become ordinary meshes.");
                    }
                    self.items.push(instance(item)?);
                }
            }
        }
        ensure!(!self.items.is_empty(), "No 3MF build items");
        Ok(())
    }

    // Check *placed* counts before cloning any meshes. A single resource
    // can occur in many nested components. Saturating arithmetic preserves
    // the budget check even for a small graph with exponentially many leaves.
    fn check_references<'a>(
        &'a self,
        key: &'a Key,
        levels_left: usize,
        cache: &mut BTreeMap<&'a Key, Option<Footprint>>,
    ) -> Result<Footprint> {
        ensure!(levels_left > 0, "Excessive 3MF nesting");
        if let Some(known) = cache.get(key) {
            let size = known.context("Recursive 3MF component")?;
            ensure!(size.depth <= levels_left, "Excessive 3MF nesting");
            return Ok(size);
        }
        cache.insert(key, None);
        let object = self
            .objects
            .get(key)
            .context("Missing 3MF object or component")?;
        let mut size = Footprint {
            depth: 1,
            parts: 0,
            triangles: 0,
        };
        match &object.geometry {
            Geometry::Mesh(mesh) => {
                size.parts = 1;
                size.triangles = mesh.triangles.len();
            }
            Geometry::Assembly(children) => {
                for child in children {
                    let child = self.check_references(&child.key, levels_left - 1, cache)?;
                    size.depth = size.depth.max(1 + child.depth);
                    size.parts = size.parts.saturating_add(child.parts);
                    size.triangles = size.triangles.saturating_add(child.triangles);
                }
            }
        }
        cache.insert(key, Some(size));
        Ok(size)
    }

    fn preflight(&self) -> Result<()> {
        let mut cache = BTreeMap::new();
        // Validate even resources not placed on the build plate.
        for key in self.objects.keys() {
            self.check_references(key, MAX_DEPTH, &mut cache)?;
        }
        let mut parts = MAX_PARTS;
        let mut triangles = MAX_TRIANGLES;
        for item in &self.items {
            let used = self.check_references(&item.key, MAX_DEPTH, &mut cache)?;
            parts = parts
                .checked_sub(used.parts)
                .context("3MF exceeds 512 parts")?;
            triangles = triangles
                .checked_sub(used.triangles)
                .context(TOO_DETAILED)?;
        }
        Ok(())
    }

    fn expand(
        &self,
        item: &Instance,
        parts: &mut Vec<ImportedPart>,
        assignments: &mut Vec<crate::Assignment>,
        assigned: &crate::Assignment,
    ) -> Result<()> {
        let object = self
            .objects
            .get(&item.key)
            .context("Missing 3MF object or component")?;
        let mut current = assigned.clone();
        if object.color.is_some() {
            current.color.clone_from(&object.color);
        }
        let start = parts.len();
        match &object.geometry {
            Geometry::Assembly(children) => {
                for child in children {
                    self.expand(child, parts, assignments, &current)?;
                }
            }
            Geometry::Mesh(mesh) => {
                let name = object
                    .name
                    .clone()
                    .unwrap_or_else(|| format!("Object {}", item.key.1));
                assignments.push(current);
                parts.push(ImportedPart {
                    name,
                    mesh: mesh.clone(),
                });
            }
        }
        for part in &mut parts[start..] {
            item.apply(&mut part.mesh);
        }
        if parts.len() == start + 1 {
            if let Some(name) = &object.name {
                parts[start].name.clone_from(name);
            }
        }
        Ok(())
    }
}

pub fn parse(
    bytes: &[u8],
    warnings: &mut Vec<String>,
    metadata: &mut Metadata,
) -> Result<Vec<ImportedPart>> {
    let mut files = Package::read(bytes, warnings)?;
    let mut assembly = Assembly::default();
    assembly.load(&mut files, metadata)?;
    let layout = crate::mappings::Layout::read(
        files.settings.as_deref(),
        files.profile.as_deref(),
        metadata,
        &mut assembly.warnings,
    )?;
    drop(files);
    assembly.preflight()?;
    let mut parts = Vec::new();
    let mut instances = BTreeMap::new();
    let mut missing = false;
    for item in &assembly.items {
        let index = instances.entry(item.key.1).or_insert(0usize);
        let plate = layout.plate(item.key.1, *index);
        *index += 1;
        missing |= plate.is_none();
        let assigned = crate::Assignment {
            plate: plate.unwrap_or(0),
            color: layout.colors.get(&item.key.1).cloned(),
        };
        assembly.expand(item, &mut parts, &mut metadata.assignments, &assigned)?;
    }
    if missing && layout.multiple {
        for assignment in &mut metadata.assignments {
            assignment.plate = 0;
        }
        assembly.warnings.insert(
            "Ambiguous multi-plate layout combined on one plate. Check placements before printing.",
        );
    }
    for part in &parts {
        part.mesh.validate().map_err(anyhow::Error::msg)?;
    }
    warnings.extend(assembly.warnings.into_iter().map(String::from));
    Ok(parts)
}
