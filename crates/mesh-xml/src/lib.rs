//! Stream the large numeric tables in 3MF models. Retain the much smaller
//! assembly XML for namespace-aware inspection, with empty table elements
//! keyed by their opening byte offset in that XML. This avoids retaining a
//! separate DOM node and three attributes for each vertex and face.
use anyhow::{bail, ensure, Context, Result};
use quick_xml::{
    events::{BytesStart, Event},
    name::ResolveResult,
    NsReader, Writer, XmlVersion,
};
use std::{
    collections::BTreeMap,
    io::{BufRead, BufReader, Read},
    str::FromStr,
};

const CORE: &[u8] = b"http://schemas.microsoft.com/3dmanufacturing/core/2015/02";
const MAX_TOKEN_BYTES: u64 = 1024 * 1024;
pub const TOO_DETAILED: &str = "This 3MF exceeds 1,000,000 triangles. Export a lower-detail model or import fewer parts at once.";

/// Only geometric data can consume the additional expansion allowance.
pub const MAX_EXPANDED_BYTES: u64 = 384 * 1024 * 1024;
const MAX_METADATA_BYTES: u64 = 64 * 1024 * 1024;
const MAX_ARCHIVE_BYTES: u64 = 64 * 1024 * 1024;
pub const TOO_LARGE: &str =
    "3MF expands beyond 384 MiB. Export fewer parts at once or simplify the model.";

pub struct Model {
    pub xml: String,
    pub vertices: BTreeMap<usize, Vec<[f64; 3]>>,
    pub triangles: BTreeMap<usize, Vec<[u32; 3]>>,
    pub painted: bool,
}

/// One budget per archive, shared by every model resource.
pub struct Budget {
    expanded: u64,
    tables: usize,
    triangles: usize,
    vertices: usize,
    metadata: u64,
}

enum Table {
    Vertices(usize, Vec<[f64; 3]>),
    Triangles(usize, Vec<[u32; 3]>),
}

fn row<T: FromStr + Copy>(
    tag: &BytesStart<'_>,
    fields: [&[u8]; 3],
    painted: &mut bool,
) -> Result<[T; 3]> {
    let mut values = [None; 3];
    for (index, attribute) in tag.attributes().enumerate() {
        ensure!(index < 64, "Too many 3MF geometry attributes");
        let attr = attribute?;
        let value = attr.normalized_value(XmlVersion::Implicit1_0)?;
        if let Some(i) = fields.iter().position(|name| *name == attr.key.as_ref()) {
            values[i] = Some(value.parse().ok().context("Invalid 3MF geometry value")?);
        } else if matches!(
            attr.key.local_name().as_ref(),
            b"pid"
                | b"p1"
                | b"p2"
                | b"p3"
                | b"paint_color"
                | b"paint_supports"
                | b"paint_seam"
                | b"mmu_segmentation"
        ) {
            *painted = true;
        }
    }
    match values {
        [Some(x), Some(y), Some(z)] => Ok([x, y, z]),
        _ => bail!("Incomplete 3MF geometry row"),
    }
}

impl Budget {
    pub fn new(max_triangles: usize, archive_bytes: u64) -> Result<Self> {
        ensure!(
            archive_bytes <= MAX_ARCHIVE_BYTES,
            "3MF exceeds 64 MiB. Export fewer parts at once or simplify the model."
        );
        Ok(Self {
            expanded: MAX_EXPANDED_BYTES,
            // A vertex and a triangle table for each of 8,192 resources.
            tables: 16_384,
            triangles: max_triangles,
            vertices: max_triangles.saturating_mul(3),
            metadata: MAX_METADATA_BYTES,
        })
    }

    /// Include every non-model entry, even if its contents are ignored.
    pub fn include_file(&mut self, bytes: u64) -> Result<()> {
        self.expanded = self.expanded.checked_sub(bytes).context(TOO_LARGE)?;
        self.include_metadata(bytes)
    }

    fn include_metadata(&mut self, bytes: u64) -> Result<()> {
        self.metadata = self
            .metadata
            .checked_sub(bytes)
            .context("3MF metadata exceeds 64 MiB")?;
        Ok(())
    }

    pub fn read_model(&mut self, source: impl Read, size: u64) -> Result<Model> {
        self.expanded = self.expanded.checked_sub(size).context(TOO_LARGE)?;
        let mut input = BufReader::new(source.take(size + 1));
        let model = self.read(&mut input)?;
        ensure!(
            input.get_ref().limit() == 1 && input.buffer().is_empty(),
            "3MF expanded size mismatch"
        );
        Ok(model)
    }

    fn read(&mut self, source: impl BufRead) -> Result<Model> {
        // An unterminated attribute or comment must not allocate the full
        // uncompressed entry before a parser event reaches the budget checks.
        let mut reader = NsReader::from_reader(source.take(MAX_TOKEN_BYTES + 1));
        reader.config_mut().expand_empty_elements = true;
        reader.config_mut().check_comments = true;
        let mut structure = Writer::new(Vec::new());
        let mut buffer = Vec::new();
        let mut vertices = BTreeMap::new();
        let mut triangles = BTreeMap::new();
        let mut painted = false;
        let mut depth = 0usize;
        let mut table: Option<Table> = None;
        let mut in_row = false;
        loop {
            buffer.clear();
            reader.get_mut().set_limit(MAX_TOKEN_BYTES + 1);
            let (namespace, event) = reader.read_resolved_event_into(&mut buffer)?;
            let core = matches!(namespace, ResolveResult::Bound(ns) if ns.as_ref() == CORE);
            ensure!(reader.get_ref().limit() > 0, "3MF XML token exceeds 1 MiB");
            match &event {
                Event::DocType(_) => bail!("Invalid 3MF XML"),
                Event::Eof => break,
                Event::Start(tag) => {
                    depth += 1;
                    ensure!(depth <= 128, "Excessive 3MF XML nesting");
                    let local = tag.local_name();
                    if let Some(table) = &mut table {
                        ensure!(core && !in_row, "Unexpected 3MF geometry data");
                        match table {
                            Table::Vertices(_, rows) => {
                                ensure!(local.as_ref() == b"vertex", "Unexpected 3MF vertex data");
                                self.vertices = self
                                    .vertices
                                    .checked_sub(1)
                                    .context("3MF vertex budget exceeded")?;
                                rows.push(row(tag, [b"x", b"y", b"z"], &mut painted)?);
                            }
                            Table::Triangles(_, rows) => {
                                ensure!(
                                    local.as_ref() == b"triangle",
                                    "Unexpected 3MF triangle data"
                                );
                                self.triangles =
                                    self.triangles.checked_sub(1).context(TOO_DETAILED)?;
                                rows.push(row(tag, [b"v1", b"v2", b"v3"], &mut painted)?);
                            }
                        }
                        in_row = true;
                        continue;
                    }
                    if core {
                        if matches!(local.as_ref(), b"vertices" | b"triangles") {
                            self.tables = self
                                .tables
                                .checked_sub(1)
                                .context("Too many 3MF geometry tables")?;
                        }
                        let offset = structure.get_ref().len();
                        table = match local.as_ref() {
                            b"vertices" => Some(Table::Vertices(offset, Vec::new())),
                            b"triangles" => Some(Table::Triangles(offset, Vec::new())),
                            _ => None,
                        };
                    }
                }
                Event::End(_) => {
                    depth = depth.checked_sub(1).context("Unexpected 3MF closing tag")?;
                    if in_row {
                        in_row = false;
                        continue;
                    }
                    match table.take() {
                        Some(Table::Vertices(key, values)) => {
                            vertices.insert(key, values);
                        }
                        Some(Table::Triangles(key, values)) => {
                            triangles.insert(key, values);
                        }
                        None => {}
                    }
                }
                Event::Text(text)
                    if table.is_some() && text.as_ref().iter().all(u8::is_ascii_whitespace) =>
                {
                    continue
                }
                Event::Comment(_) if table.is_some() => continue,
                _ if table.is_some() => bail!("Unexpected 3MF geometry data"),
                _ => {}
            }
            let before = structure.get_ref().len();
            structure.write_event(event)?;
            self.include_metadata((structure.get_ref().len() - before) as u64)?;
        }
        ensure!(depth == 0, "Incomplete 3MF XML");
        Ok(Model {
            xml: String::from_utf8(structure.into_inner())?,
            vertices,
            triangles,
            painted,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn document(rows: &str) -> String {
        format!(
            r#"<model xmlns="{}"><resources>{rows}</resources></model>"#,
            std::str::from_utf8(CORE).unwrap()
        )
    }

    #[test]
    fn prefixed_3mf_geometry_retains_offsets_and_material_warning() {
        let xml = document(&format!(
            r#"<metadata name="title">A &amp; B</metadata>
            <vertices xmlns:c="{}"><c:vertex z="1" x="-1.5" y="&#x32;"/><!-- note --></vertices>
            <triangles><triangle v3="0" v1="2" v2="1" pid="3"></triangle></triangles>
            <vertices><vertex x="1" y="0" z="3"/></vertices>"#,
            std::str::from_utf8(CORE).unwrap()
        ));
        let parsed = Budget::new(5, 0).unwrap().read(xml.as_bytes()).unwrap();
        let doc = roxmltree::Document::parse(&parsed.xml).unwrap();
        let positions = |tag: &str| {
            doc.descendants()
                .filter(|n| n.has_tag_name(tag))
                .map(|n| n.range().start)
                .collect::<Vec<_>>()
        };
        let v = positions("vertices");
        let t = positions("triangles");
        assert!(positions("vertex").is_empty() && positions("triangle").is_empty());
        assert_eq!(parsed.vertices[&v[0]], [[-1.5, 2., 1.]]);
        assert_eq!(parsed.vertices[&v[1]], [[1., 0., 3.]]);
        assert_eq!(parsed.triangles[&t[0]], [[2, 1, 0]]);
        assert!(parsed.painted);
    }

    #[test]
    fn malformed_geometry_and_unbounded_tokens_are_refused() {
        for row in [
            r#"<vertex x="0" y="0"/>"#,
            r#"<vertex x="0" x="0" y="1" z="2"/>"#,
            r#"<vertex x="0" y="1" z="no"/>"#,
            r#"<vertex x="0" y="1" z="2"><nested/></vertex>"#,
            r#"<vertex xmlns="wrong" x="0" y="1" z="2"/>"#,
            r#"<triangle v1="0" v2="1" v3="2"/>"#,
            "garbage",
        ] {
            let xml = document(&format!("<vertices>{row}</vertices>"));
            assert!(
                Budget::new(5, 0).unwrap().read(xml.as_bytes()).is_err(),
                "{row}"
            );
        }
        assert!(Budget::new(5, 0)
            .unwrap()
            .read(&b"<!DOCTYPE model><model/>"[..])
            .is_err());
        let xml = document(&format!("<!--{}-->", "x".repeat(MAX_TOKEN_BYTES as usize)));
        assert!(Budget::new(5, 0).unwrap().read(xml.as_bytes()).is_err());
    }

    #[test]
    fn all_models_and_ancillary_entries_share_one_archive_budget() {
        let xml = document(r#"<triangles><triangle v1="2" v2="1" v3="0"/></triangles>"#);
        let mut budget = Budget::new(1, 0).unwrap();
        budget.tables = 1;
        budget.read(xml.as_bytes()).unwrap();
        assert!(budget.read(document("<vertices/>").as_bytes()).is_err());
        budget.tables = 1;
        assert!(budget.read(xml.as_bytes()).is_err());
        assert!(budget.include_metadata(MAX_METADATA_BYTES).is_err());
        let xml = document(&format!(
            "<vertices>{}</vertices>",
            r#"<vertex x="0" y="1" z="2"/>"#.repeat(4)
        ));
        assert!(Budget::new(1, 0).unwrap().read(xml.as_bytes()).is_err());
    }

    #[test]
    fn archive_entry_totals_and_actual_sizes_must_agree() {
        let xml = document("");
        let size = xml.len() as u64;
        assert!(Budget::new(1, MAX_ARCHIVE_BYTES + 1).is_err());
        let mut budget = Budget::new(1, MAX_ARCHIVE_BYTES).unwrap();
        budget.read_model(xml.as_bytes(), size).unwrap();
        assert!(budget
            .read_model(xml.as_bytes(), MAX_EXPANDED_BYTES)
            .is_err());
        assert!(budget.include_file(MAX_METADATA_BYTES).is_err());
        for wrong in [size - 1, size + 1] {
            let mut budget = Budget::new(1, 0).unwrap();
            assert!(budget.read_model(xml.as_bytes(), wrong).is_err());
        }
    }
}
