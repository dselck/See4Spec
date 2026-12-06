use see4spec_core::ir::{CompiledGraph, VerifyState};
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

pub fn provide_code_lenses(
    graph: &CompiledGraph,
    symbols: &SymbolIndex,
    file_path: &Path,
    workspace_root: &Path,
    path_to_uri_fn: fn(&Path) -> String,
) -> Value {
    let mut lenses = Vec::new();
    let doc_canon = fs::canonicalize(file_path).unwrap_or_else(|_| file_path.to_path_buf());
    let doc_uri = path_to_uri_fn(&doc_canon);

    for (id, def) in &symbols.node_defs {
        if !canonical_match(&def.span.file, file_path) {
            continue;
        }
        let in_count = graph.edges.values().filter(|e| &e.to == id).count();
        let out_count = graph.edges.values().filter(|e| &e.from == id).count();
        let health = graph.nodes.get(id).map(|n| &n.health);

        let title = if let Some(h) = health.filter(|h| h.total > 0) {
            let traced = h.total.saturating_sub(h.untraced);
            format!("{in_count} in · {out_count} out · {traced}/{} specs traced", h.total)
        } else {
            format!("{in_count} in · {out_count} out")
        };

        let line0 = def.span.line.saturating_sub(1);
        let col0 = def.span.col.saturating_sub(1);
        let refs: Vec<Value> = symbols
            .references_for_node(id, false)
            .into_iter()
            .map(|sp| {
                let c = fs::canonicalize(&sp.file).unwrap_or_else(|_| sp.file.clone());
                json!({
                    "uri": path_to_uri_fn(&c),
                    "line": sp.line.saturating_sub(1),
                    "character": sp.col.saturating_sub(1),
                })
            })
            .collect();

        lenses.push(json!({
            "range": {
                "start": { "line": line0, "character": col0 },
                "end": { "line": line0, "character": col0 + def.span.len.max(1) },
            },
            "command": {
                "title": title,
                "command": "see4spec.showReferences",
                "arguments": [doc_uri, line0, col0, refs],
            }
        }));
    }

    for (spec_id, sp) in &symbols.spec_defs {
        if !canonical_match(&sp.file, file_path) {
            continue;
        }
        let Some(spec) = graph.specs.get(spec_id) else {
            continue;
        };

        let n_traces = spec.traces.len();
        let noun = if n_traces == 1 { "test" } else { "tests" };
        let title = match spec.verify_state {
            VerifyState::Passed => format!("✓ passed · {n_traces} {noun}"),
            VerifyState::Failed => format!("✗ failed · {n_traces} {noun}"),
            VerifyState::Linked => format!("● linked · {n_traces} {noun}"),
            VerifyState::Skipped => format!("⊘ skipped · {n_traces} {noun}"),
            VerifyState::Untraced => "○ untraced (0 tests)".to_string(),
        };

        let line0 = sp.line.saturating_sub(1);
        let col0 = sp.col.saturating_sub(1);

        let command = if n_traces == 1 {
            let tr = &spec.traces[0];
            let abs = workspace_root.join(&tr.file);
            let test_canon = fs::canonicalize(&abs).unwrap_or(abs);
            let test_uri = path_to_uri_fn(&test_canon);
            let t_line0 = tr.line.saturating_sub(1);
            json!({
                "title": title,
                "command": "see4spec.openTestLocation",
                "arguments": [test_uri, t_line0, 0],
            })
        } else if n_traces > 1 {
            let locs: Vec<Value> = spec
                .traces
                .iter()
                .map(|tr| {
                    let abs = workspace_root.join(&tr.file);
                    let test_canon = fs::canonicalize(&abs).unwrap_or(abs);
                    json!({
                        "uri": path_to_uri_fn(&test_canon),
                        "line": tr.line.saturating_sub(1),
                        "character": 0,
                    })
                })
                .collect();
            json!({
                "title": title,
                "command": "see4spec.showReferences",
                "arguments": [doc_uri, line0, col0, locs],
            })
        } else {
            json!({
                "title": title,
                "command": "",
            })
        };

        lenses.push(json!({
            "range": {
                "start": { "line": line0, "character": col0 },
                "end": { "line": line0, "character": col0 + sp.len.max(1) },
            },
            "command": command,
        }));
    }

    Value::Array(lenses)
}
