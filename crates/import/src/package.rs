//! Read a bounded subset of Open Packaging Conventions into memory.
//! No archive path is ever resolved against the filesystem.
use anyhow::{ensure, Context, Result};
use layerwork_mesh_xml::{Budget, Model};
use roxmltree::{Document, ParsingOptions};
use std::{
    collections::{BTreeMap, HashSet},
    io::{Cursor, Read},
};
use zip::ZipArchive;

const MAX_ENTRIES: usize = 1024;
const MODEL_REL: &str = "http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel";

fn safe_path(path: &str) -> Result<()> {
    ensure!(
        path.len() <= 512
            && !path.contains(['\\', ':', '\0', '%'])
            && path.split('/').all(|s| !matches!(s, "" | "." | "..")),
        "Unsafe or unsupported 3MF part path"
    );
    Ok(())
}

pub fn target(path: &str) -> Result<&str> {
    let path = path.strip_prefix('/').unwrap_or(path);
    safe_path(path)?;
    ensure!(path.ends_with(".model"), "Expected a packaged 3MF model");
    Ok(path)
}

pub fn xml(text: &str) -> Result<Document<'_>> {
    // roxmltree reserves space from these character counts before parsing.
    ensure!(
        text.matches('<').count() <= 1_100_000 && text.matches('=').count() <= 3_200_000,
        "3MF XML exceeds the element or attribute budget"
    );
    Document::parse_with_options(
        text,
        ParsingOptions {
            allow_dtd: false,
            nodes_limit: 2_200_000,
        },
    )
    .context("Invalid 3MF XML")
}

pub struct Package {
    pub root: String,
    pub models: BTreeMap<String, Model>,
    pub settings: Option<String>,
    pub profile: Option<String>,
}

impl Package {
    pub fn read(bytes: &[u8], warnings: &mut Vec<String>) -> Result<Self> {
        // The library reserves memory for the claimed ZIP64 entry count when
        // opening the archive. ZIP64 isn't needed within these import limits.
        let footer = bytes
            .windows(4)
            .rposition(|p| p == b"PK\x05\x06")
            .context("Missing 3MF package footer")?;
        ensure!(
            footer < 20 || &bytes[footer - 20..footer - 16] != b"PK\x06\x07",
            "ZIP64 packages are unsupported"
        );
        let mut zip = ZipArchive::new(Cursor::new(bytes)).context("Invalid 3MF archive")?;
        ensure!(zip.len() <= MAX_ENTRIES, "3MF exceeds 1,024 entries");
        zip.validate_header_consistency()
            .context("Inconsistent 3MF archive headers")?;
        let mut names = HashSet::new();
        let mut models = BTreeMap::new();
        let mut settings = None;
        let mut profile = None;
        let mut root = None;
        let mut content_types = false;
        let mut budget = Budget::new(layerwork_domain::MAX_TRIANGLES, bytes.len() as u64)?;
        let mut ignored = false;

        for index in 0..zip.len() {
            let entry = zip.by_index(index)?;
            let name = entry.name()?.into_owned();
            safe_path(name.strip_suffix('/').unwrap_or(&name))?;
            ensure!(
                names.insert(name.to_ascii_lowercase()),
                "Duplicate 3MF package path"
            );
            let file_type = entry.unix_mode().unwrap_or(0) & 0o170000;
            ensure!(
                matches!(file_type, 0 | 0o100000 | 0o040000),
                "3MF contains a link or special file"
            );
            let size = entry.size();
            if name.ends_with(".model") {
                let model = budget.read_model(entry, size)?;
                models.insert(name, model);
                continue;
            }
            budget.include_file(size)?;
            let optional = matches!(
                name.as_str(),
                "Metadata/project_settings.config"
                    | "Metadata/Slic3r_PE.config"
                    | "Metadata/Slic3r_PE_model.config"
            );
            if optional && size > 1024 * 1024 {
                warnings
                    .push("Large optional slicer metadata skipped. Verify all mappings.".into());
                continue;
            }
            if !optional
                && !matches!(
                    name.as_str(),
                    "_rels/.rels" | "[Content_Types].xml" | "Metadata/model_settings.config"
                )
            {
                ignored |= !entry.is_dir();
                continue;
            }
            let mut data = String::new();
            let actual = match entry.take(size + 1).read_to_string(&mut data) {
                Ok(actual) => actual,
                Err(e) if optional && e.kind() == std::io::ErrorKind::InvalidData => {
                    warnings.push(
                        "Unreadable optional slicer metadata skipped. Verify all mappings.".into(),
                    );
                    continue;
                }
                Err(e) => return Err(e.into()),
            };
            ensure!(actual as u64 == size, "3MF expanded size mismatch");
            match name.as_str() {
                "_rels/.rels" => {
                    let document = xml(&data)?;
                    for rel in document.root_element().children().filter(|n| {
                        n.has_tag_name("Relationship") && n.attribute("Type") == Some(MODEL_REL)
                    }) {
                        ensure!(root.is_none(), "Ambiguous 3MF start model");
                        ensure!(
                            rel.attribute("TargetMode").unwrap_or("Internal") == "Internal",
                            "External 3MF model links are unsupported"
                        );
                        root = Some(
                            target(
                                rel.attribute("Target")
                                    .context("Missing 3MF start target")?,
                            )?
                            .to_string(),
                        );
                    }
                }
                "[Content_Types].xml" => {
                    content_types = xml(&data)?.root_element().children().any(|n| {
                        n.attribute("ContentType")
                            == Some("application/vnd.ms-package.3dmanufacturing-3dmodel+xml")
                    });
                }
                "Metadata/model_settings.config" => settings = Some(data),
                "Metadata/Slic3r_PE_model.config" => {
                    settings.get_or_insert(data);
                }
                "Metadata/Slic3r_PE.config" | "Metadata/project_settings.config" => {
                    profile = Some(data)
                }
                _ => unreachable!("all other package entries were handled before reading text"),
            }
        }
        ensure!(content_types, "Missing 3MF model content type");
        let root = root.context("Missing 3MF start relationship")?;
        ensure!(models.contains_key(&root), "3MF start model not found");
        if ignored || settings.is_some() || profile.is_some() {
            warnings.push("Review mapped names, colors and plate layout. Slicer presets, hooks and toolpaths remain only in the original.".into());
        }
        Ok(Self {
            root,
            models,
            settings,
            profile,
        })
    }
}
