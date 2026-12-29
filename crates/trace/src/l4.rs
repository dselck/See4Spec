use see4spec_core::ir::{
    rebuild_facets, CompiledGraph, GraphNode, L4Mode, NodeKind, NodeShape, VerificationRollup,
};
use ignore::WalkBuilder;
use std::collections::HashSet;
use std::fs;
use std::path::Path;
use tree_sitter::{Node, Parser};

const MAX_L4_PER_COMPONENT: usize = 12;

#[derive(Debug, Clone)]
struct ExtractedSymbol {
    name: String,
    kind_label: &'static str,
    priority: u8, // 0 = type/struct/trait/class/interface, 1 = function
    language: &'static str,
    rel_file: String,
    line: usize,
}

/// @spec-def TRC-L4-01: Auto-extract Level 4 code nodes from component source roots
/// KIND: functional
/// WHEN L3 components have `l4: auto` (the default) and `source:` paths
/// THEN Tree-sitter extracts up to 12 exported/public types and functions as L4 Code nodes (types prioritized over functions)
/// THEN Excludes test files/functions (`#[test]`, `test_*`, `Test*`) while preserving manual L4 overrides
pub fn extract_l4_nodes(graph: &mut CompiledGraph, workspace_root: &Path) -> usize {
    let component_ids: Vec<(String, Vec<String>)> = graph
        .nodes
        .values()
        .filter(|n| n.kind == NodeKind::Component && n.l4_mode == L4Mode::Auto)
        .filter_map(|n| {
            n.source
                .as_ref()
                .filter(|s| !s.is_empty())
                .map(|s| (n.id.clone(), s.clone()))
        })
        .collect();

    let mut total_inserted = 0usize;

    for (comp_id, sources) in component_ids {
        let mut extracted: Vec<ExtractedSymbol> = Vec::new();
        let mut seen_files = HashSet::new();

        for src_entry in sources {
            let target = workspace_root.join(&src_entry);
            if !target.exists() {
                continue;
            }
            for entry in WalkBuilder::new(&target).build().flatten() {
                let path = entry.path();
                if !path.is_file() {
                    continue;
                }
                let Ok(canon) = fs::canonicalize(path) else {
                    continue;
                };
                if !seen_files.insert(canon.clone()) {
                    continue;
                }
                let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
                    continue;
                };
                // Skip obvious test files for L4 structure extraction
                let fname = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
                if fname.ends_with(".test.ts")
                    || fname.ends_with(".test.tsx")
                    || fname.ends_with(".test.js")
                    || fname.ends_with(".test.mjs")
                    || fname.ends_with(".spec.ts")
                    || fname.ends_with(".spec.tsx")
                    || fname.ends_with(".spec.js")
                    || fname.ends_with(".spec.mjs")
                    || fname.ends_with("_test.go")
                    || fname.starts_with("test_")
                {
                    continue;
                }

                let Ok(code) = fs::read_to_string(&canon) else {
                    continue;
                };
                let rel = canon
                    .strip_prefix(workspace_root)
                    .unwrap_or(&canon)
                    .to_string_lossy()
                    .replace('\\', "/");

                extract_symbols_from_file(&code, ext, &rel, &mut extracted);
            }
        }

        // Deduplicate by name, prioritize types over functions, sort deterministically
        extracted.sort_by(|a, b| {
            a.priority
                .cmp(&b.priority)
                .then_with(|| a.rel_file.cmp(&b.rel_file))
                .then_with(|| a.line.cmp(&b.line))
        });

        let mut used_names = HashSet::new();
        let mut kept = Vec::new();
        for sym in extracted {
            if used_names.insert(sym.name.clone()) {
                kept.push(sym);
                if kept.len() >= MAX_L4_PER_COMPONENT {
                    break;
                }
            }
        }

        for sym in kept {
            let slug = slugify_ident(&sym.name);
            let child_id = format!("{comp_id}.{slug}");
            if graph.nodes.contains_key(&child_id) {
                continue; // Do not overwrite manually authored L4 child
            }

            let node = GraphNode {
                id: child_id.clone(),
                parent: Some(comp_id.clone()),
                children: Vec::new(),
                kind: NodeKind::Code,
                shape: NodeShape::Hex,
                external: None,
                name: sym.name.clone(),
                summary: Some(format!("{} in {}:{}", sym.kind_label, sym.rel_file, sym.line)),
                description_html: None,
                description_markdown: None,
                tech: vec![sym.language.to_string(), sym.kind_label.to_string()],
                tags: Vec::new(),
                source: Some(vec![format!("{}:{}", sym.rel_file, sym.line)]),
                doc_ids: Vec::new(),
                spec_ids: Vec::new(),
                health: VerificationRollup::default(),
                auto_extracted: Some(true),
                l4_mode: L4Mode::Off,
            };
            graph.nodes.insert(child_id.clone(), node);
            if let Some(parent) = graph.nodes.get_mut(&comp_id) {
                if !parent.children.contains(&child_id) {
                    parent.children.push(child_id);
                }
            }
            total_inserted += 1;
        }
    }

    if total_inserted > 0 {
        rebuild_facets(graph);
    }

    total_inserted
}

fn extract_symbols_from_file(
    code: &str,
    ext: &str,
    rel_file: &str,
    out: &mut Vec<ExtractedSymbol>,
) {
    match ext.to_ascii_lowercase().as_str() {
        "rs" => extract_rust_symbols(code, rel_file, out),
        "ts" | "mts" | "js" | "mjs" => extract_ts_symbols(code, false, rel_file, out),
        "tsx" | "jsx" => extract_ts_symbols(code, true, rel_file, out),
        "py" => extract_python_symbols(code, rel_file, out),
        "go" => extract_go_symbols(code, rel_file, out),
        _ => {}
    }
}

fn extract_rust_symbols(code: &str, rel_file: &str, out: &mut Vec<ExtractedSymbol>) {
    let mut parser = Parser::new();
    if parser
        .set_language(&tree_sitter_rust::LANGUAGE.into())
        .is_err()
    {
        return;
    }
    let Some(tree) = parser.parse(code, None) else {
        return;
    };
    let bytes = code.as_bytes();
    let root = tree.root_node();

    for i in 0..root.named_child_count() {
        let Some(node) = root.named_child(i) else {
            continue;
        };
        if !has_rust_pub_visibility(node, bytes) {
            continue;
        }
        let (kind_label, priority) = match node.kind() {
            "struct_item" => ("struct", 0),
            "enum_item" => ("enum", 0),
            "trait_item" => ("trait", 0),
            "function_item" => {
                if has_rust_test_attr(node, bytes) {
                    continue;
                }
                ("fn", 1)
            }
            _ => continue,
        };
        if let Some(name_node) = node.child_by_field_name("name") {
            if let Ok(name) = name_node.utf8_text(bytes) {
                out.push(ExtractedSymbol {
                    name: name.to_string(),
                    kind_label,
                    priority,
                    language: "Rust",
                    rel_file: rel_file.to_string(),
                    line: node.start_position().row + 1,
                });
            }
        }
    }
}

fn has_rust_pub_visibility(node: Node, bytes: &[u8]) -> bool {
    for i in 0..node.named_child_count() {
        if let Some(ch) = node.named_child(i) {
            if ch.kind() == "visibility_modifier" {
                return ch
                    .utf8_text(bytes)
                    .map(|t| t.starts_with("pub"))
                    .unwrap_or(false);
            }
        }
    }
    false
}

fn has_rust_test_attr(node: Node, bytes: &[u8]) -> bool {
    let mut prev = node.prev_named_sibling();
    while let Some(n) = prev {
        if n.kind() == "attribute_item" {
            if let Ok(txt) = n.utf8_text(bytes) {
                if txt.contains("test") {
                    return true;
                }
            }
            prev = n.prev_named_sibling();
        } else {
            break;
        }
    }
    false
}

fn extract_ts_symbols(code: &str, tsx: bool, rel_file: &str, out: &mut Vec<ExtractedSymbol>) {
    let mut parser = Parser::new();
    let lang = if tsx {
        tree_sitter_typescript::LANGUAGE_TSX.into()
    } else {
        tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into()
    };
    if parser.set_language(&lang).is_err() {
        return;
    }
    let Some(tree) = parser.parse(code, None) else {
        return;
    };
    let bytes = code.as_bytes();
    let root = tree.root_node();

    for i in 0..root.named_child_count() {
        let Some(node) = root.named_child(i) else {
            continue;
        };
        if node.kind() != "export_statement" {
            continue;
        }
        let Some(decl) = node.child_by_field_name("declaration").or_else(|| node.named_child(0))
        else {
            continue;
        };
        match decl.kind() {
            "class_declaration" => push_ts_named(decl, "class", 0, bytes, rel_file, out),
            "interface_declaration" => push_ts_named(decl, "interface", 0, bytes, rel_file, out),
            "type_alias_declaration" => push_ts_named(decl, "type", 0, bytes, rel_file, out),
            "function_declaration" => push_ts_named(decl, "fn", 1, bytes, rel_file, out),
            "lexical_declaration" => {
                if let Some(var_decl) = decl.named_child(0) {
                    if let Some(name_node) = var_decl.child_by_field_name("name") {
                        if let Ok(name) = name_node.utf8_text(bytes) {
                            out.push(ExtractedSymbol {
                                name: name.to_string(),
                                kind_label: "const",
                                priority: 1,
                                language: "TypeScript",
                                rel_file: rel_file.to_string(),
                                line: decl.start_position().row + 1,
                            });
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

fn push_ts_named(
    decl: Node,
    kind_label: &'static str,
    priority: u8,
    bytes: &[u8],
    rel_file: &str,
    out: &mut Vec<ExtractedSymbol>,
) {
    if let Some(name_node) = decl.child_by_field_name("name") {
        if let Ok(name) = name_node.utf8_text(bytes) {
            out.push(ExtractedSymbol {
                name: name.to_string(),
                kind_label,
                priority,
                language: "TypeScript",
                rel_file: rel_file.to_string(),
                line: decl.start_position().row + 1,
            });
        }
    }
}

fn extract_python_symbols(code: &str, rel_file: &str, out: &mut Vec<ExtractedSymbol>) {
    let mut parser = Parser::new();
    if parser
        .set_language(&tree_sitter_python::LANGUAGE.into())
        .is_err()
    {
        return;
    }
    let Some(tree) = parser.parse(code, None) else {
        return;
    };
    let bytes = code.as_bytes();
    let root = tree.root_node();

    for i in 0..root.named_child_count() {
        let Some(node) = root.named_child(i) else {
            continue;
        };
        let target = if node.kind() == "decorated_definition" {
            node.named_child(node.named_child_count().saturating_sub(1))
        } else {
            Some(node)
        };
        let Some(decl) = target else { continue };
        let (kind_label, priority) = match decl.kind() {
            "class_definition" => ("class", 0),
            "function_definition" => ("def", 1),
            _ => continue,
        };
        if let Some(name_node) = decl.child_by_field_name("name") {
            if let Ok(name) = name_node.utf8_text(bytes) {
                if name.starts_with('_') || name.starts_with("test_") {
                    continue;
                }
                out.push(ExtractedSymbol {
                    name: name.to_string(),
                    kind_label,
                    priority,
                    language: "Python",
                    rel_file: rel_file.to_string(),
                    line: decl.start_position().row + 1,
                });
            }
        }
    }
}

fn extract_go_symbols(code: &str, rel_file: &str, out: &mut Vec<ExtractedSymbol>) {
    let mut parser = Parser::new();
    if parser
        .set_language(&tree_sitter_go::LANGUAGE.into())
        .is_err()
    {
        return;
    }
    let Some(tree) = parser.parse(code, None) else {
        return;
    };
    let bytes = code.as_bytes();
    let root = tree.root_node();

    for i in 0..root.named_child_count() {
        let Some(node) = root.named_child(i) else {
            continue;
        };
        match node.kind() {
            "function_declaration" => {
                if let Some(name_node) = node.child_by_field_name("name") {
                    if let Ok(name) = name_node.utf8_text(bytes) {
                        if name.starts_with(|c: char| c.is_ascii_uppercase())
                            && !name.starts_with("Test")
                        {
                            out.push(ExtractedSymbol {
                                name: name.to_string(),
                                kind_label: "func",
                                priority: 1,
                                language: "Go",
                                rel_file: rel_file.to_string(),
                                line: node.start_position().row + 1,
                            });
                        }
                    }
                }
            }
            "type_declaration" => {
                for j in 0..node.named_child_count() {
                    if let Some(spec) = node.named_child(j) {
                        if spec.kind() == "type_spec" {
                            if let Some(name_node) = spec.child_by_field_name("name") {
                                if let Ok(name) = name_node.utf8_text(bytes) {
                                    if name.starts_with(|c: char| c.is_ascii_uppercase()) {
                                        out.push(ExtractedSymbol {
                                            name: name.to_string(),
                                            kind_label: "type",
                                            priority: 0,
                                            language: "Go",
                                            rel_file: rel_file.to_string(),
                                            line: spec.start_position().row + 1,
                                        });
                                    }
                                }
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

fn slugify_ident(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if !out.ends_with('_') && !out.is_empty() {
            out.push('_');
        }
    }
    if out.is_empty() {
        "symbol".to_string()
    } else {
        out
    }
}
