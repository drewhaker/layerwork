//! Read only descriptive fields from slicer profiles. No embedded settings,
//! machine commands, filesystem paths or external references are activated.
use crate::{package::xml, Metadata};
use anyhow::Result;
use roxmltree::Node;
use std::collections::{BTreeMap, BTreeSet};

pub fn color(value: &str) -> Option<String> {
    let digits = value.strip_prefix('#')?;
    (matches!(digits.len(), 6 | 8) && digits.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| format!("#{}", digits[..6].to_ascii_uppercase()))
}

fn display(value: &str) -> String {
    let value = value.trim().trim_matches('"');
    if value.len() <= 512
        && !value
            .chars()
            .any(|c| c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
    {
        value.to_string()
    } else {
        String::new()
    }
}

fn palette(profile: &str, meta: &mut Metadata) -> Vec<Option<String>> {
    let mut values = BTreeMap::new();
    let fields = [
        "printer_settings_id",
        "printer_model",
        "filament_settings_id",
        "filament_type",
        "print_settings_id",
        "filament_colour",
        "filament_color",
    ];
    if profile.trim_start().starts_with('{') {
        if let Ok(map) = serde_json::from_str::<serde_json::Value>(profile) {
            for field in fields {
                if let Some(value) = map.get(field) {
                    let value = if let Some(list) = value.as_array() {
                        list.iter()
                            .take(64)
                            .filter_map(|v| v.as_str())
                            .collect::<Vec<_>>()
                            .join(";")
                    } else {
                        value.as_str().unwrap_or_default().to_string()
                    };
                    values.insert(field, value);
                }
            }
        }
    } else {
        for line in profile.lines() {
            let Some((key, value)) = line.trim_start_matches(';').trim().split_once('=') else {
                continue;
            };
            if fields.contains(&key.trim()) {
                values.insert(key.trim(), value.trim().to_string());
            }
        }
    }
    let read = |keys: &[&str]| {
        keys.iter()
            .find_map(|k| values.get(k).map(|v| display(v)).filter(|s| !s.is_empty()))
            .unwrap_or_default()
    };
    meta.printer = read(&["printer_settings_id", "printer_model"]);
    meta.filament = read(&["filament_settings_id", "filament_type"]);
    meta.process = read(&["print_settings_id"]);
    read(&["filament_colour", "filament_color"])
        .split(';')
        .take(64)
        .map(|v| color(v.trim_matches('"')))
        .collect()
}

fn attr<'a>(node: Node<'a, '_>, key: &str) -> Option<&'a str> {
    node.children()
        .find(|c| c.has_tag_name("metadata") && c.attribute("key") == Some(key))?
        .attribute("value")
}

#[derive(Default)]
pub struct Layout {
    plates: BTreeMap<(u32, usize), usize>,
    pub colors: BTreeMap<u32, String>,
    pub multiple: bool,
}

impl Layout {
    pub fn plate(&self, id: u32, instance: usize) -> Option<usize> {
        self.plates.get(&(id, instance)).copied()
    }
    pub fn read(
        settings: Option<&str>,
        profile: Option<&str>,
        meta: &mut Metadata,
        warnings: &mut BTreeSet<&'static str>,
    ) -> Result<Self> {
        let mut layout = Self::default();
        let swatches = palette(profile.unwrap_or_default(), meta);
        let Some(settings) = settings else {
            return Ok(layout);
        };
        let doc = xml(settings)?;
        let root = doc.root_element();
        if root.descendants().any(|node| {
            matches!(node.attribute("key"), Some("modifier" | "volume_type"))
                && !matches!(
                    node.attribute("value"),
                    Some("0" | "ModelPart" | "model_part")
                )
        }) {
            warnings.insert(
                "Unsupported slicer modifiers may appear as printable geometry. Inspect each part.",
            );
        }
        for obj in root.children().filter(|n| n.has_tag_name("object")) {
            let Some(id) = obj.attribute("id").and_then(|s| s.parse().ok()) else {
                continue;
            };
            let extruder = attr(obj, "extruder")
                .and_then(|s| s.parse::<usize>().ok())
                .unwrap_or(1);
            if let Some(Some(rgb)) = swatches.get(extruder.saturating_sub(1)) {
                layout.colors.insert(id, rgb.clone());
            }
        }
        let mut invalid = false;
        for (index, plate) in root
            .children()
            .filter(|n| n.has_tag_name("plate"))
            .enumerate()
        {
            layout.multiple |= index > 0;
            for item in plate
                .children()
                .filter(|n| n.has_tag_name("model_instance"))
            {
                let id = attr(item, "object_id").and_then(|s| s.parse().ok());
                let instance = attr(item, "instance_id").unwrap_or("0").parse().ok();
                if let (Some(id), Some(instance)) = (id, instance) {
                    invalid |= layout.plates.insert((id, instance), index).is_some();
                } else {
                    invalid = true;
                }
            }
        }
        if invalid {
            layout.plates.clear();
        }
        Ok(layout)
    }
}
