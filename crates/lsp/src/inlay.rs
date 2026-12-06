use see4spec_core::ir::{CompiledGraph, NodeKind};
use see4spec_core::symbols::SymbolIndex;
use serde_json::{json, Value};
use std::fs;
use std::path::Path;

fn canonical_match(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(ca), Ok(cb)) => ca == cb,
        _ => false,
    }
}

fn kind_label(kind: NodeKind) -> &'static str {
    match kind {
        NodeKind::Actor => "actor",
        NodeKind::System => "system",
        NodeKind::Container => "container",
        NodeKind::Component => "component",
        NodeKind::Code => "code",
    }
}

pub fn provide_inlay_hints(
    graph: &CompiledGraph,
    symbols: &SymbolIndex,
    file_path: &Path,
    start_line0: usize,
    end_line0: usize,
) -> Value {
    let mut entries: Vec<(usize, usize, Value)> = Vec::new();

    for def in symbols.node_defs.values() {
        if !canonical_match(&def.span.file, file_path) {
            continue;
        }
        if def.parent_id.is_some() && !def.raw_id.contains('.') {
            let line0 = def.span.line.saturating_sub(1);
            if line0 < start_line0 || line0 > end_line0 {
                continue;
            }
            let char0 = def.span.col.saturating_sub(1) + def.span.len;
            entries.push((
                line0,
                char0,
                json!({
                    "position": { "line": line0, "character": char0 },
                    "label": format!(" → {}", def.canonical_id),
                    "kind": 1, // Type
                    "paddingLeft": true,
                }),
            ));
        }
    }

    for (target_id, sp) in &symbols.node_refs {
        if !canonical_match(&sp.file, file_path) {
            continue;
        }
        let line0 = sp.line.saturating_sub(1);
        if line0 < start_line0 || line0 > end_line0 {
            continue;
        }
        if let Some(node) = graph.nodes.get(target_id) {
            let char0 = sp.col.saturating_sub(1) + sp.len;
            entries.push((
                line0,
                char0,
                json!({
                    "position": { "line": line0, "character": char0 },
                    "label": format!(" ({}: {})", kind_label(node.kind), node.name),
                    "kind": 2, // Parameter
                    "paddingLeft": true,
                }),
            ));
        }
    }

    entries.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    Value::Array(entries.into_iter().map(|(_, _, v)| v).collect())
}
