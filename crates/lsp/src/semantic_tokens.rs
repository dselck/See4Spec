use see4spec_core::ir::{CompiledGraph, NodeKind};
use see4spec_core::symbols::SymbolIndex;
use serde_json::{json, Value};
use std::fs;
use std::path::Path;

pub const TOKEN_TYPES: &[&str] = &[
    "namespace",
    "class",
    "interface",
    "enumMember",
    "property",
    "string",
];

pub const TOKEN_MODIFIERS: &[&str] = &["declaration", "readonly"];

fn canonical_match(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(ca), Ok(cb)) => ca == cb,
        _ => false,
    }
}

pub fn provide_semantic_tokens_full(
    graph: &CompiledGraph,
    symbols: &SymbolIndex,
    file_path: &Path,
) -> Value {
    // (line0, col0, len, token_type, token_mods)
    let mut tokens: Vec<(usize, usize, usize, u32, u32)> = Vec::new();

    for (id, def) in &symbols.node_defs {
        if !canonical_match(&def.span.file, file_path) || def.span.len == 0 {
            continue;
        }
        let type_idx = match graph.nodes.get(id).map(|n| n.kind) {
            Some(NodeKind::System) => 0,    // namespace
            Some(NodeKind::Actor) => 2,     // interface
            _ => 1,                         // class
        };
        tokens.push((
            def.span.line.saturating_sub(1),
            def.span.col.saturating_sub(1),
            def.span.len,
            type_idx,
            1, // declaration
        ));
    }

    for (_, sp) in &symbols.node_refs {
        if !canonical_match(&sp.file, file_path) || sp.len == 0 {
            continue;
        }
        tokens.push((
            sp.line.saturating_sub(1),
            sp.col.saturating_sub(1),
            sp.len,
            1, // class
            0,
        ));
    }

    for sp in symbols.spec_defs.values() {
        if !canonical_match(&sp.file, file_path) || sp.len == 0 {
            continue;
        }
        tokens.push((
            sp.line.saturating_sub(1),
            sp.col.saturating_sub(1),
            sp.len,
            3, // enumMember
            1, // declaration
        ));
    }

    for sp in symbols.flow_defs.values() {
        if !canonical_match(&sp.file, file_path) || sp.len == 0 {
            continue;
        }
        tokens.push((
            sp.line.saturating_sub(1),
            sp.col.saturating_sub(1),
            sp.len,
            0, // namespace
            1, // declaration
        ));
    }

    for fr in &symbols.file_refs {
        if !canonical_match(&fr.span.file, file_path) || fr.span.len == 0 {
            continue;
        }
        tokens.push((
            fr.span.line.saturating_sub(1),
            fr.span.col.saturating_sub(1),
            fr.span.len,
            5, // string
            2, // readonly
        ));
    }

    tokens.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));

    let mut data: Vec<u32> = Vec::with_capacity(tokens.len() * 5);
    let mut prev_line = 0usize;
    let mut prev_start = 0usize;
    let mut prev_end = 0usize;
    let mut first = true;

    for (line, col, len, ttype, tmods) in tokens {
        if !first && line == prev_line && col < prev_end {
            // Skip overlapping span to preserve valid delta encoding
            continue;
        }
        let delta_line = (line - prev_line) as u32;
        let delta_start = if line == prev_line {
            (col - prev_start) as u32
        } else {
            col as u32
        };
        data.push(delta_line);
        data.push(delta_start);
        data.push(len as u32);
        data.push(ttype);
        data.push(tmods);

        prev_line = line;
        prev_start = col;
        prev_end = col + len;
        first = false;
    }

    json!({ "data": data })
}
