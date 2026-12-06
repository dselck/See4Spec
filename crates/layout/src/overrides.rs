use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

fn default_version() -> u32 {
    1
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LayoutOverrides {
    #[serde(default = "default_version")]
    pub v: u32,
    #[serde(default)]
    pub scopes: BTreeMap<String, ScopeLayoutOverride>,
}

impl Default for LayoutOverrides {
    fn default() -> Self {
        Self {
            v: 1,
            scopes: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct ScopeLayoutOverride {
    #[serde(default)]
    pub nodes: BTreeMap<String, NodePositionOverride>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct NodePositionOverride {
    pub x: f64,
    pub y: f64,
}

pub fn load_layout_overrides(path: &Path) -> Result<Option<LayoutOverrides>, String> {
    if !path.exists() {
        return Ok(None);
    }
    let raw = fs::read_to_string(path)
        .map_err(|e| format!("Failed to read layout file `{}`: {e}", path.display()))?;
    let parsed: LayoutOverrides = serde_json::from_str(&raw)
        .map_err(|e| format!("Invalid layout JSON in `{}`: {e}", path.display()))?;
    if parsed.v != 1 {
        return Err(format!(
            "Unsupported layout override schema version {} in `{}` (expected 1)",
            parsed.v,
            path.display()
        ));
    }
    Ok(Some(parsed))
}

pub fn save_layout_overrides(path: &Path, overrides: &LayoutOverrides) -> Result<(), String> {
    let mut cleaned = LayoutOverrides {
        v: 1,
        scopes: BTreeMap::new(),
    };
    for (scope_id, scope_ovr) in &overrides.scopes {
        if !scope_ovr.nodes.is_empty() {
            cleaned.scopes.insert(scope_id.clone(), scope_ovr.clone());
        }
    }

    if cleaned.scopes.is_empty() {
        if path.exists() {
            fs::remove_file(path)
                .map_err(|e| format!("Failed to remove empty `{}`: {e}", path.display()))?;
        }
        return Ok(());
    }

    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| {
                format!(
                    "Failed to create directory for `{}`: {e}",
                    path.display()
                )
            })?;
        }
    }

    let json = serde_json::to_string_pretty(&cleaned)
        .map_err(|e| format!("Failed to serialize layout overrides: {e}"))?;
    fs::write(path, format!("{json}\n"))
        .map_err(|e| format!("Failed to write `{}`: {e}", path.display()))
}

pub fn merge_scope_overrides(existing: &mut LayoutOverrides, incoming: LayoutOverrides) {
    existing.v = 1;
    for (scope_id, scope_ovr) in incoming.scopes {
        if scope_ovr.nodes.is_empty() {
            existing.scopes.remove(&scope_id);
        } else {
            let entry = existing.scopes.entry(scope_id).or_default();
            for (node_id, pos) in scope_ovr.nodes {
                entry.nodes.insert(node_id, pos);
            }
        }
    }
}
