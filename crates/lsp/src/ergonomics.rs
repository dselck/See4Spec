use crate::code_spec::tag_at_position;
use crate::symbols_nav::compute_yaml_block_bounds;
use see4spec_core::ir::{CompiledGraph, GraphEdge, NodeKind};
use see4spec_core::symbols::{SymbolHit, SymbolIndex, SymbolSpan};
use see4spec_trace::{extract_code_spec_tags, CodeSpecTagKind};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

fn canon_or_keep(path: &Path) -> PathBuf {
    if let Ok(c) = fs::canonicalize(path) {
        return c;
    }
    if let (Some(parent), Some(name)) = (path.parent(), path.file_name()) {
        if let Ok(cp) = fs::canonicalize(parent) {
            return cp.join(name);
        }
    }
    path.to_path_buf()
}

fn canonical_match(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    canon_or_keep(a) == canon_or_keep(b)
}

fn read_text(path: &Path, overlays: &HashMap<PathBuf, String>) -> String {
    let canon = canon_or_keep(path);
    overlays
        .get(&canon)
        .or_else(|| overlays.get(path))
        .cloned()
        .or_else(|| fs::read_to_string(&canon).ok())
        .unwrap_or_default()
}

fn span_to_range_json(sp: &SymbolSpan) -> Value {
    let line0 = sp.line.saturating_sub(1);
    let sc = sp.col.saturating_sub(1);
    json!({
        "start": { "line": line0, "character": sc },
        "end": { "line": line0, "character": sc + sp.len.max(1) },
    })
}

fn node_symbol_kind(kind: NodeKind) -> u64 {
    match kind {
        NodeKind::System => 2,    // Module
        NodeKind::Container => 4, // Package
        NodeKind::Component => 5, // Class
        NodeKind::Actor => 11,    // Interface
        NodeKind::Code => 12,     // Function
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

pub fn provide_yaml_highlights(
    symbols: &SymbolIndex,
    file_path: &Path,
    line0: usize,
    char0: usize,
) -> Value {
    let Some((hit, _)) = symbols.symbol_at(file_path, line0 + 1, char0 + 1) else {
        return json!([]);
    };

    // (line0, start_col0, end_col0, kind: Write=3, Read=2)
    let mut entries: Vec<(usize, usize, usize, u64)> = Vec::new();
    let mut seen: HashSet<(usize, usize, usize)> = HashSet::new();

    let mut push_span = |sp: &SymbolSpan, hl_kind: u64| {
        if !canonical_match(&sp.file, file_path) {
            return;
        }
        let l0 = sp.line.saturating_sub(1);
        let sc = sp.col.saturating_sub(1);
        let ec = sc + sp.len.max(1);
        if seen.insert((l0, sc, ec)) {
            entries.push((l0, sc, ec, hl_kind));
        }
    };

    match hit {
        SymbolHit::NodeDef(id) | SymbolHit::NodeRef(id) => {
            if let Some(def) = symbols.node_defs.get(&id) {
                push_span(&def.span, 3);
            }
            for (ref_id, sp) in &symbols.node_refs {
                if ref_id == &id {
                    push_span(sp, 2);
                }
            }
        }
        SymbolHit::SpecDef(id) => {
            if let Some(sp) = symbols.spec_defs.get(&id) {
                push_span(sp, 3);
            }
        }
        SymbolHit::FlowDef(id) => {
            if let Some(sp) = symbols.flow_defs.get(&id) {
                push_span(sp, 3);
            }
        }
        SymbolHit::FileRef(target) => {
            for fr in &symbols.file_refs {
                if canonical_match(&fr.target, &target) {
                    push_span(&fr.span, 2);
                }
            }
        }
    }

    entries.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    Value::Array(
        entries
            .into_iter()
            .map(|(l0, sc, ec, hl_kind)| {
                json!({
                    "range": {
                        "start": { "line": l0, "character": sc },
                        "end": { "line": l0, "character": ec },
                    },
                    "kind": hl_kind,
                })
            })
            .collect(),
    )
}

pub fn provide_code_highlights(source: &str, ext: &str, line0: usize, char0: usize) -> Value {
    let Some(cur) = tag_at_position(source, ext, line0, char0) else {
        return json!([]);
    };

    let tags = extract_code_spec_tags(source, ext);
    let mut entries: Vec<(usize, usize, usize, u64)> = Vec::new();
    let mut seen: HashSet<(usize, usize, usize)> = HashSet::new();

    for t in tags {
        if t.spec_id != cur.spec_id {
            continue;
        }
        let hl_kind = match t.kind {
            CodeSpecTagKind::Def => 3,   // Write
            CodeSpecTagKind::Trace => 2, // Read
        };
        if seen.insert((t.line0, t.id_start_col0, t.id_end_col0)) {
            entries.push((t.line0, t.id_start_col0, t.id_end_col0, hl_kind));
        }
    }

    entries.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    Value::Array(
        entries
            .into_iter()
            .map(|(l0, sc, ec, hl_kind)| {
                json!({
                    "range": {
                        "start": { "line": l0, "character": sc },
                        "end": { "line": l0, "character": ec },
                    },
                    "kind": hl_kind,
                })
            })
            .collect(),
    )
}

pub fn provide_folding_ranges(symbols: &SymbolIndex, file_path: &Path, text: &str) -> Value {
    let lines: Vec<&str> = text.lines().collect();
    if lines.is_empty() {
        return json!([]);
    }

    let mut ranges: Vec<(usize, usize, &'static str)> = Vec::new();
    let mut seen: HashSet<(usize, usize)> = HashSet::new();
    let mut push_range = |start0: usize, end0: usize, kind: &'static str| {
        if end0 > start0 && seen.insert((start0, end0)) {
            ranges.push((start0, end0, kind));
        }
    };

    // 1. YAML entities in this file (nodes, specs, flows)
    for def in symbols.node_defs.values() {
        if canonical_match(&def.span.file, file_path) {
            let (s, e) = compute_yaml_block_bounds(&lines, def.span.line.saturating_sub(1));
            push_range(s, e, "region");
        }
    }
    for sp in symbols.spec_defs.values().chain(symbols.flow_defs.values()) {
        if canonical_match(&sp.file, file_path) {
            let (s, e) = compute_yaml_block_bounds(&lines, sp.line.saturating_sub(1));
            push_range(s, e, "region");
        }
    }

    // 2. YAML mapping sections & multiline block scalars
    for (idx, line) in lines.iter().enumerate() {
        let trimmed = line.trim_start();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with("- ") {
            continue;
        }
        let Some((key_raw, val_raw)) = trimmed.split_once(':') else {
            continue;
        };
        let key = key_raw.trim();
        if key.is_empty()
            || !key
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        {
            continue;
        }
        let val = val_raw.trim();
        let opens_block = val.is_empty()
            || val.starts_with('#')
            || val == "|"
            || val == "|-"
            || val == ">"
            || val == ">-";
        if !opens_block {
            continue;
        }
        let key_indent = line.chars().take_while(|c| *c == ' ').count();
        let mut end0 = idx;
        for (j, next) in lines.iter().enumerate().skip(idx + 1) {
            let nt = next.trim();
            if nt.is_empty() || nt.starts_with('#') {
                continue;
            }
            let ind = next.chars().take_while(|c| *c == ' ').count();
            if ind < key_indent || (ind == key_indent && !(nt.starts_with("- ") || nt == "-")) {
                break;
            }
            end0 = j;
        }
        push_range(idx, end0, "region");
    }

    // 3. Contiguous `#` comment blocks
    let mut comment_start: Option<usize> = None;
    let mut comment_end = 0usize;
    for (idx, line) in lines.iter().enumerate() {
        if line.trim_start().starts_with('#') {
            if comment_start.is_none() {
                comment_start = Some(idx);
            }
            comment_end = idx;
        } else if let Some(cs) = comment_start.take() {
            push_range(cs, comment_end, "comment");
        }
    }
    if let Some(cs) = comment_start {
        push_range(cs, comment_end, "comment");
    }

    ranges.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    Value::Array(
        ranges
            .into_iter()
            .map(|(s, e, kind)| {
                json!({
                    "startLine": s,
                    "endLine": e,
                    "kind": kind,
                })
            })
            .collect(),
    )
}

fn build_call_hierarchy_item(
    graph: &CompiledGraph,
    symbols: &SymbolIndex,
    node_id: &str,
    detail_override: Option<String>,
    overlays: &HashMap<PathBuf, String>,
    path_to_uri_fn: fn(&Path) -> String,
) -> Option<Value> {
    let node = graph.nodes.get(node_id)?;
    let def = symbols.node_defs.get(node_id)?;
    let text = read_text(&def.span.file, overlays);
    let lines: Vec<&str> = text.lines().collect();
    let sel_line0 = def.span.line.saturating_sub(1);
    let sel_start_col = def.span.col.saturating_sub(1);
    let sel_end_col = sel_start_col + def.span.len.max(1);
    let (block_start0, block_end0) = compute_yaml_block_bounds(&lines, sel_line0);
    let full_start_line = block_start0.min(sel_line0);
    let full_end_line = block_end0.max(sel_line0);
    let full_end_col = lines
        .get(full_end_line)
        .map(|l| l.chars().count())
        .unwrap_or(sel_end_col)
        .max(if full_end_line == sel_line0 {
            sel_end_col
        } else {
            0
        });
    let detail =
        detail_override.unwrap_or_else(|| format!("{} · {}", kind_label(node.kind), node.name));

    Some(json!({
        "name": node.id,
        "detail": detail,
        "kind": node_symbol_kind(node.kind),
        "uri": path_to_uri_fn(&canon_or_keep(&def.span.file)),
        "range": {
            "start": { "line": full_start_line, "character": 0 },
            "end": { "line": full_end_line, "character": full_end_col },
        },
        "selectionRange": {
            "start": { "line": sel_line0, "character": sel_start_col },
            "end": { "line": sel_line0, "character": sel_end_col },
        },
        "data": { "nodeId": node.id },
    }))
}

pub fn prepare_call_hierarchy(
    graph: &CompiledGraph,
    symbols: &SymbolIndex,
    file_path: &Path,
    line0: usize,
    char0: usize,
    overlays: &HashMap<PathBuf, String>,
    path_to_uri_fn: fn(&Path) -> String,
) -> Value {
    let Some((hit, _)) = symbols.symbol_at(file_path, line0 + 1, char0 + 1) else {
        return Value::Null;
    };
    let node_id = match hit {
        SymbolHit::NodeDef(id) | SymbolHit::NodeRef(id) => id,
        _ => return Value::Null,
    };
    match build_call_hierarchy_item(graph, symbols, &node_id, None, overlays, path_to_uri_fn) {
        Some(item) => json!([item]),
        None => Value::Null,
    }
}

fn edge_call_ranges(
    symbols: &SymbolIndex,
    caller_id: &str,
    callee_id: &str,
    overlays: &HashMap<PathBuf, String>,
) -> Vec<Value> {
    let Some(caller_def) = symbols.node_defs.get(caller_id) else {
        return Vec::new();
    };
    let text = read_text(&caller_def.span.file, overlays);
    let lines: Vec<&str> = text.lines().collect();
    let (block_start0, block_end0) =
        compute_yaml_block_bounds(&lines, caller_def.span.line.saturating_sub(1));

    let mut ranges: Vec<Value> = symbols
        .node_refs
        .iter()
        .filter(|(ref_id, sp)| {
            ref_id == callee_id && canonical_match(&sp.file, &caller_def.span.file) && {
                let l0 = sp.line.saturating_sub(1);
                l0 >= block_start0 && l0 <= block_end0
            }
        })
        .map(|(_, sp)| span_to_range_json(sp))
        .collect();

    if ranges.is_empty() {
        ranges.push(span_to_range_json(&caller_def.span));
    }
    ranges
}

fn joined_edge_labels(edges: &[&GraphEdge]) -> String {
    let mut labels = Vec::new();
    for e in edges {
        if !e.label.is_empty() && !labels.iter().any(|l| l == &e.label) {
            labels.push(e.label.clone());
        }
    }
    labels.join(", ")
}

pub fn incoming_calls(
    graph: &CompiledGraph,
    symbols: &SymbolIndex,
    item: &Value,
    overlays: &HashMap<PathBuf, String>,
    path_to_uri_fn: fn(&Path) -> String,
) -> Value {
    let Some(target_id) = item
        .get("data")
        .and_then(|d| d.get("nodeId"))
        .and_then(|v| v.as_str())
        .or_else(|| item.get("name").and_then(|v| v.as_str()))
    else {
        return json!([]);
    };

    let mut grouped: BTreeMap<String, Vec<&GraphEdge>> = BTreeMap::new();
    for e in graph.edges.values() {
        if e.to == target_id {
            grouped.entry(e.from.clone()).or_default().push(e);
        }
    }

    let mut out = Vec::new();
    for (caller_id, edges) in grouped {
        let Some(caller_node) = graph.nodes.get(&caller_id) else {
            continue;
        };
        let labels = joined_edge_labels(&edges);
        let detail = if labels.is_empty() {
            format!("{} · {}", kind_label(caller_node.kind), caller_node.name)
        } else {
            format!(
                "{} · {} — {}",
                kind_label(caller_node.kind),
                caller_node.name,
                labels
            )
        };
        let Some(from_item) = build_call_hierarchy_item(
            graph,
            symbols,
            &caller_id,
            Some(detail),
            overlays,
            path_to_uri_fn,
        ) else {
            continue;
        };
        let from_ranges = edge_call_ranges(symbols, &caller_id, target_id, overlays);
        out.push(json!({
            "from": from_item,
            "fromRanges": from_ranges,
        }));
    }

    Value::Array(out)
}

pub fn outgoing_calls(
    graph: &CompiledGraph,
    symbols: &SymbolIndex,
    item: &Value,
    overlays: &HashMap<PathBuf, String>,
    path_to_uri_fn: fn(&Path) -> String,
) -> Value {
    let Some(caller_id) = item
        .get("data")
        .and_then(|d| d.get("nodeId"))
        .and_then(|v| v.as_str())
        .or_else(|| item.get("name").and_then(|v| v.as_str()))
    else {
        return json!([]);
    };

    let mut grouped: BTreeMap<String, Vec<&GraphEdge>> = BTreeMap::new();
    for e in graph.edges.values() {
        if e.from == caller_id {
            grouped.entry(e.to.clone()).or_default().push(e);
        }
    }

    let mut out = Vec::new();
    for (callee_id, edges) in grouped {
        let Some(callee_node) = graph.nodes.get(&callee_id) else {
            continue;
        };
        let labels = joined_edge_labels(&edges);
        let detail = if labels.is_empty() {
            format!("{} · {}", kind_label(callee_node.kind), callee_node.name)
        } else {
            format!(
                "{} · {} — {}",
                kind_label(callee_node.kind),
                callee_node.name,
                labels
            )
        };
        let Some(to_item) = build_call_hierarchy_item(
            graph,
            symbols,
            &callee_id,
            Some(detail),
            overlays,
            path_to_uri_fn,
        ) else {
            continue;
        };
        let from_ranges = edge_call_ranges(symbols, caller_id, &callee_id, overlays);
        out.push(json!({
            "to": to_item,
            "fromRanges": from_ranges,
        }));
    }

    Value::Array(out)
}
