//! The ChatGPT adapter counts the instructions and compact request together.
//! Shrink whole entries before serialization; never cut a JSON string in half.
use super::*;

pub(super) const MAX_TEXT: usize = 128 * 1024 - INSTRUCTIONS.len();

/// Notes, imported part names and Git titles are not controlled by Layerwork.
/// Suppress suspicious optional fields rather than blocking every later chat.
fn scrub(data: &mut Value, limited: &mut bool) {
    match data {
        Value::String(s) if !s.is_empty() && bounded(s, 16 * 1024).is_err() => {
            *data = Value::Null;
            *limited = true;
        }
        Value::Object(fields) => fields.values_mut().for_each(|v| scrub(v, limited)),
        Value::Array(values) => values.iter_mut().for_each(|v| scrub(v, limited)),
        _ => {}
    }
}

/// Account for the comma only when at least one sibling remains.
fn shorten(rows: &mut Value, floor: usize, excess: &mut usize) -> Result<()> {
    if let Some(values) = rows.as_array_mut() {
        while *excess > 0 && values.len() > floor {
            let last = values.pop().unwrap();
            let bytes = serde_json::to_vec(&last)?.len() + usize::from(!values.is_empty());
            *excess = excess.saturating_sub(bytes);
        }
    }
    Ok(())
}

pub(super) fn fit(data: &mut Value) -> Result<()> {
    // Initially the omission counter holds the total number of exchanges,
    // including any too large or unsafe to include in the candidate list.
    let total = data["conversation_omitted"].as_u64().unwrap();
    let mut limited = total > data["conversation"].as_array().unwrap().len() as u64;
    for key in [
        "project",
        "materials",
        "tests",
        "history",
        "comparison",
        "available_colors",
    ] {
        if let Some(value) = data.get_mut(key) {
            scrub(value, &mut limited);
        }
    }
    data["context_limited"] = json!(limited);
    let mut excess = serde_json::to_vec(data)?.len().saturating_sub(MAX_TEXT);
    if excess > 0 {
        data["context_limited"] = json!(true);
        // Keep the selected part even when it is last on a very large plate.
        // Restore the original relative order when compaction is finished.
        let selected = data["project"]["selected_id"].clone();
        let parts = data["project"]["parts"].as_array_mut().unwrap();
        let position = parts.iter().position(|part| part["id"] == selected);
        if let Some(index) = position {
            parts[..=index].rotate_right(1);
        }
        data["conversation"].as_array_mut().unwrap().reverse();
        shorten(&mut data["conversation"], 1, &mut excess)?;
        // First reduce only very long lists. Most projects fit in full.
        // Prefer the active plate to older turns or comparison details.
        for floor in [128, 32, 8, 2, 1, 0] {
            if let Some(old) = data.get_mut("comparison") {
                shorten(&mut old["parts"], floor, &mut excess)?;
            }
            for plate in data["project"]["other_plates"]
                .as_array_mut()
                .unwrap()
                .iter_mut()
                .rev()
            {
                shorten(&mut plate["parts"], floor, &mut excess)?;
                shorten(&mut plate["fit"]["conflicts"], floor, &mut excess)?;
                shorten(&mut plate["fit"]["warnings"], floor, &mut excess)?;
            }
            shorten(&mut data["conversation"], floor, &mut excess)?;
            for key in ["commits", "tags", "branches"] {
                shorten(&mut data["history"][key], floor, &mut excess)?;
            }
            shorten(&mut data["tests"], floor, &mut excess)?;
            for key in ["tests", "links", "profiles"] {
                if let Some(rows) = data["materials"].get_mut(key) {
                    shorten(rows, floor, &mut excess)?;
                }
            }
            if let Some(colors) = data.get_mut("available_colors") {
                shorten(colors, floor, &mut excess)?;
            }
            for key in ["conflicts", "warnings"] {
                shorten(&mut data["project"]["fit"][key], floor, &mut excess)?;
            }
            shorten(&mut data["project"]["parts"], floor.max(1), &mut excess)?;
            if excess == 0 {
                break;
            }
        }
        data["conversation"].as_array_mut().unwrap().reverse();
        if let Some(index) = position {
            let parts = data["project"]["parts"].as_array_mut().unwrap();
            let kept = (index + 1).min(parts.len());
            parts[..kept].rotate_left(1);
        }
    }
    data["conversation_omitted"] =
        json!(total.saturating_sub(data["conversation"].as_array().unwrap().len() as u64));
    Ok(())
}
