use see4spec_core::ir::{CompiledGraph, NodeKind, SpecTargetType};
use see4spec_core::symbols::{SymbolIndex, SymbolSpan};
use serde_json::{json, Value};
use std::collections::HashMap;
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

fn node_symbol_kind(kind: NodeKind) -> u64 {
    match kind {
        NodeKind::System => 2,     // Module
        NodeKind::Container => 4,  // Package
        NodeKind::Component => 5,  // Class
        NodeKind::Actor => 11,     // Interface
        NodeKind::Code => 12,      // Function
    }
}

pub fn compute_yaml_block_bounds(lines: &[&str], def_line0: usize) -> (usize, usize) {
    let Some(def_line) = lines.get(def_line0) else {
        return (def_line0, def_line0);
    };
    let def_trimmed = def_line.trim_start();
    let def_indent = def_line.chars().take_while(|c| *c == ' ').count();

    let (start_line0, prop_indent) = if def_trimmed.starts_with("- ") || def_trimmed == "-" {
        (def_line0, def_indent + 2)
    } else {
        // Walk upward to find owning `- ` line if `id:` wasn't the first property
        let mut s = def_line0;
        let mut idx = def_line0;
        while idx > 0 {
            idx -= 1;
            let l = lines[idx];
            let lt = l.trim();
            if lt.is_empty() || lt.starts_with('#') {
                continue;
            }
            let ind = l.chars().take_while(|c| *c == ' ').count();
            if ind < def_indent {
                if ind + 2 == def_indent && (lt.starts_with("- ") || lt == "-") {
                    s = idx;
                }
                break;
            }
            if ind == def_indent && (lt.starts_with("- ") || lt == "-") {
                s = idx;
                break;
            }
        }
        (s, def_indent)
    };

    let mut last_line0 = def_line0;
    for (idx, line) in lines.iter().enumerate().skip(def_line0 + 1) {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        let ind = line.chars().take_while(|c| *c == ' ').count();
        if ind < prop_indent || (ind == prop_indent && (t.starts_with("- ") || t == "-")) {
            break;
        }
        last_line0 = idx;
    }

    (start_line0, last_line0)
}

fn build_symbol_json(
    name: &str,
    detail: &str,
    kind: u64,
    span: &SymbolSpan,
    lines: &[&str],
    children: Vec<Value>,
) -> Value {
    let sel_line0 = span.line.saturating_sub(1);
    let sel_start_col = span.col.saturating_sub(1);
    let sel_end_col = sel_start_col + span.len.max(1);

    let (block_start0, block_end0) = compute_yaml_block_bounds(lines, sel_line0);
    let full_start_line = block_start0.min(sel_line0);
    let full_end_line = block_end0.max(sel_line0);
    let full_start_col = 0;
    let line_end_chars = lines
        .get(full_end_line)
        .map(|l| l.chars().count())
        .unwrap_or(sel_end_col);
    let full_end_col = if full_end_line == sel_line0 {
        line_end_chars.max(sel_end_col)
    } else {
        line_end_chars
    };

    let mut obj = json!({
        "name": name,
        "detail": detail,
        "kind": kind,
        "range": {
            "start": { "line": full_start_line, "character": full_start_col },
            "end": { "line": full_end_line, "character": full_end_col },
        },
        "selectionRange": {
            "start": { "line": sel_line0, "character": sel_start_col },
            "end": { "line": sel_line0, "character": sel_end_col },
        },
    });
    if !children.is_empty() {
        obj["children"] = Value::Array(children);
    }
    obj
}

fn sym_start_line(v: &Value) -> u64 {
    v["selectionRange"]["start"]["line"].as_u64().unwrap_or(0)
}

pub fn provide_document_symbols(
    graph: &CompiledGraph,
    symbols: &SymbolIndex,
    file_path: &Path,
    text: &str,
) -> Value {
    let lines: Vec<&str> = text
        .split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
        .collect();

    let file_nodes: HashMap<String, &see4spec_core::symbols::NodeDefSymbol> = symbols
        .node_defs
        .iter()
        .filter(|(_, def)| canonical_match(&def.span.file, file_path))
        .map(|(id, def)| (id.clone(), def))
        .collect();

    let file_flows: HashMap<String, &SymbolSpan> = symbols
        .flow_defs
        .iter()
        .filter(|(_, sp)| canonical_match(&sp.file, file_path))
        .map(|(id, sp)| (id.clone(), sp))
        .collect();

    let mut specs_by_node: HashMap<String, Vec<Value>> = HashMap::new();
    let mut specs_by_flow: HashMap<String, Vec<Value>> = HashMap::new();
    let mut top_level: Vec<Value> = Vec::new();

    for (spec_id, sp) in &symbols.spec_defs {
        if !canonical_match(&sp.file, file_path) {
            continue;
        }
        let detail = graph
            .specs
            .get(spec_id)
            .map(|s| s.title.as_str())
            .unwrap_or("Spec");
        let sym = build_symbol_json(spec_id, detail, 14, sp, &lines, Vec::new());

        if let Some(g_spec) = graph.specs.get(spec_id) {
            match g_spec.target.r#type {
                SpecTargetType::Node if file_nodes.contains_key(&g_spec.target.id) => {
                    specs_by_node
                        .entry(g_spec.target.id.clone())
                        .or_default()
                        .push(sym);
                    continue;
                }
                SpecTargetType::Flow if file_flows.contains_key(&g_spec.target.id) => {
                    specs_by_flow
                        .entry(g_spec.target.id.clone())
                        .or_default()
                        .push(sym);
                    continue;
                }
                _ => {}
            }
        }
        top_level.push(sym);
    }

    let mut children_by_parent: HashMap<String, Vec<String>> = HashMap::new();
    let mut root_node_ids: Vec<String> = Vec::new();
    for (id, def) in &file_nodes {
        if let Some(pid) = &def.parent_id {
            if file_nodes.contains_key(pid) {
                children_by_parent
                    .entry(pid.clone())
                    .or_default()
                    .push(id.clone());
                continue;
            }
        }
        root_node_ids.push(id.clone());
    }

    fn build_node_tree(
        node_id: &str,
        graph: &CompiledGraph,
        file_nodes: &HashMap<String, &see4spec_core::symbols::NodeDefSymbol>,
        children_by_parent: &HashMap<String, Vec<String>>,
        specs_by_node: &HashMap<String, Vec<Value>>,
        lines: &[&str],
    ) -> Option<Value> {
        let def = file_nodes.get(node_id)?;
        let (display_name, kind_u64, detail) = if let Some(gn) = graph.nodes.get(node_id) {
            (
                gn.id.as_str(),
                node_symbol_kind(gn.kind),
                gn.name.as_str(),
            )
        } else {
            (def.canonical_id.as_str(), 5, "Node")
        };

        let mut children = Vec::new();
        if let Some(child_ids) = children_by_parent.get(node_id) {
            for cid in child_ids {
                if let Some(child_sym) = build_node_tree(
                    cid,
                    graph,
                    file_nodes,
                    children_by_parent,
                    specs_by_node,
                    lines,
                ) {
                    children.push(child_sym);
                }
            }
        }
        if let Some(node_specs) = specs_by_node.get(node_id) {
            children.extend(node_specs.iter().cloned());
        }
        children.sort_by_key(sym_start_line);

        Some(build_symbol_json(
            display_name,
            detail,
            kind_u64,
            &def.span,
            lines,
            children,
        ))
    }

    for nid in root_node_ids {
        if let Some(tree) = build_node_tree(
            &nid,
            graph,
            &file_nodes,
            &children_by_parent,
            &specs_by_node,
            &lines,
        ) {
            top_level.push(tree);
        }
    }

    for (flow_id, sp) in file_flows {
        let detail = graph
            .flows
            .get(&flow_id)
            .map(|f| f.name.as_str())
            .unwrap_or("Flow");
        let mut children = specs_by_flow.remove(&flow_id).unwrap_or_default();
        children.sort_by_key(sym_start_line);
        top_level.push(build_symbol_json(
            &flow_id,
            detail,
            24,
            sp,
            &lines,
            children,
        ));
    }

    top_level.sort_by_key(sym_start_line);
    Value::Array(top_level)
}

pub fn provide_workspace_symbols(
    graph: &CompiledGraph,
    symbols: &SymbolIndex,
    query: &str,
    path_to_uri_fn: fn(&Path) -> String,
) -> Value {
    let q = query.trim().to_ascii_lowercase();
    let mut results: Vec<(u8, String, Value)> = Vec::new();

    for (id, def) in &symbols.node_defs {
        let gnode = graph.nodes.get(id);
        let title = gnode.map(|n| n.name.as_str()).unwrap_or(def.raw_id.as_str());
        let summary = gnode.and_then(|n| n.summary.as_deref()).unwrap_or("");
        let matches = q.is_empty()
            || id.to_ascii_lowercase().contains(&q)
            || title.to_ascii_lowercase().contains(&q)
            || summary.to_ascii_lowercase().contains(&q);
        if !matches {
            continue;
        }
        let rank = if id.to_ascii_lowercase().starts_with(&q) {
            0
        } else {
            1
        };
        let kind = gnode.map(|n| node_symbol_kind(n.kind)).unwrap_or(5);
        let canon = fs::canonicalize(&def.span.file).unwrap_or_else(|_| def.span.file.clone());
        let line0 = def.span.line.saturating_sub(1);
        let start_c = def.span.col.saturating_sub(1);
        let mut sym = json!({
            "name": format!("{id} — {title}"),
            "kind": kind,
            "location": {
                "uri": path_to_uri_fn(&canon),
                "range": {
                    "start": { "line": line0, "character": start_c },
                    "end": { "line": line0, "character": start_c + def.span.len },
                }
            }
        });
        if let Some(pid) = &def.parent_id {
            sym["containerName"] = json!(pid);
        }
        results.push((rank, id.clone(), sym));
    }

    for (spec_id, sp) in &symbols.spec_defs {
        let gspec = graph.specs.get(spec_id);
        let title = gspec.map(|s| s.title.as_str()).unwrap_or("");
        let matches = q.is_empty()
            || spec_id.to_ascii_lowercase().contains(&q)
            || title.to_ascii_lowercase().contains(&q);
        if !matches {
            continue;
        }
        let rank = if spec_id.to_ascii_lowercase().starts_with(&q) {
            0
        } else {
            1
        };
        let canon = fs::canonicalize(&sp.file).unwrap_or_else(|_| sp.file.clone());
        let line0 = sp.line.saturating_sub(1);
        let start_c = sp.col.saturating_sub(1);
        let mut sym = json!({
            "name": format!("{spec_id} — {title}"),
            "kind": 14,
            "location": {
                "uri": path_to_uri_fn(&canon),
                "range": {
                    "start": { "line": line0, "character": start_c },
                    "end": { "line": line0, "character": start_c + sp.len },
                }
            }
        });
        if let Some(gs) = gspec {
            sym["containerName"] = json!(gs.target.id);
        }
        results.push((rank, spec_id.clone(), sym));
    }

    for (flow_id, sp) in &symbols.flow_defs {
        let gflow = graph.flows.get(flow_id);
        let name = gflow.map(|f| f.name.as_str()).unwrap_or("");
        let matches = q.is_empty()
            || flow_id.to_ascii_lowercase().contains(&q)
            || name.to_ascii_lowercase().contains(&q);
        if !matches {
            continue;
        }
        let rank = if flow_id.to_ascii_lowercase().starts_with(&q) {
            0
        } else {
            1
        };
        let canon = fs::canonicalize(&sp.file).unwrap_or_else(|_| sp.file.clone());
        let line0 = sp.line.saturating_sub(1);
        let start_c = sp.col.saturating_sub(1);
        results.push((
            rank,
            flow_id.clone(),
            json!({
                "name": format!("{flow_id} — {name}"),
                "kind": 24,
                "location": {
                    "uri": path_to_uri_fn(&canon),
                    "range": {
                        "start": { "line": line0, "character": start_c },
                        "end": { "line": line0, "character": start_c + sp.len },
                    }
                }
            }),
        ));
    }

    results.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    let items: Vec<Value> = results.into_iter().take(100).map(|(_, _, v)| v).collect();
    Value::Array(items)
}
