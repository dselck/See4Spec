use crate::schema_meta::{
    allowed_child_kinds, keys_for_scope, EnumSpec, ObjectScope, BOOLEANS, CONTRACT_FORMATS,
    L4_MODES, NODE_SHAPES, SPEC_KINDS, SPEC_STATUSES, THEMES,
};
use crate::yaml_ctx::{analyze_cursor, CursorContext, CursorKind};
use see4spec_core::ir::{CompiledGraph, NodeKind};
use see4spec_trace::list_markdown_headings;
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

pub fn provide_completions(
    graph: Option<&CompiledGraph>,
    file_path: &Path,
    text: &str,
    line0: usize,
    char0: usize,
    workspace_root: &Path,
) -> Value {
    let ctx = analyze_cursor(text, line0, char0);
    let mut items = Vec::new();
    let file_dir = file_path.parent().unwrap_or(workspace_root);

    match &ctx.cursor {
        CursorKind::MappingKey { prefix } => {
            add_key_completions(&ctx, line0, prefix, &mut items);
            if ctx.existing_keys.is_empty() && prefix.is_empty() {
                add_block_templates(&ctx, line0, &mut items);
            }
        }
        CursorKind::MappingValue { key, prefix } => {
            add_value_completions(
                graph,
                file_dir,
                workspace_root,
                text,
                &ctx,
                line0,
                key,
                prefix,
                &mut items,
            );
        }
        CursorKind::SequenceItem { list_key, prefix } => {
            add_sequence_item_completions(
                graph,
                file_path,
                file_dir,
                workspace_root,
                &ctx,
                line0,
                list_key,
                prefix,
                &mut items,
            );
        }
    }

    Value::Array(items)
}

fn text_edit(line0: usize, start_char: usize, end_char: usize, new_text: &str) -> Value {
    json!({
        "range": {
            "start": { "line": line0, "character": start_char },
            "end": { "line": line0, "character": end_char },
        },
        "newText": new_text,
    })
}

fn add_key_completions(
    ctx: &CursorContext,
    line0: usize,
    prefix: &str,
    items: &mut Vec<Value>,
) {
    let p_lower = prefix.to_ascii_lowercase();
    for spec in keys_for_scope(&ctx.scope) {
        if ctx.existing_keys.contains(spec.name) {
            continue;
        }
        if !p_lower.is_empty() && !spec.name.to_ascii_lowercase().contains(&p_lower) {
            continue;
        }
        let sort_prefix = if spec.required { "0" } else { "1" };
        let detail = if spec.required {
            format!("{} (required · {})", spec.detail, spec.value_type)
        } else {
            format!("{} ({})", spec.detail, spec.value_type)
        };
        let insert = spec.snippet.unwrap_or(spec.name);
        let format = if spec.snippet.is_some() { 2 } else { 1 };
        items.push(json!({
            "label": spec.name,
            "kind": 10, // Property
            "detail": detail,
            "documentation": { "kind": "markdown", "value": spec.doc },
            "sortText": format!("{sort_prefix}_{}", spec.name),
            "insertTextFormat": format,
            "textEdit": text_edit(line0, ctx.replace_start_char, ctx.replace_end_char, insert),
        }));
    }
}

fn add_block_templates(ctx: &CursorContext, line0: usize, items: &mut Vec<Value>) {
    let templates: Vec<(&str, String, &str)> = match &ctx.scope {
        ObjectScope::Node { parent_kind } => {
            let default_kind = match parent_kind.as_deref() {
                Some("system") => "container",
                Some("container") => "component",
                Some("component") => "code",
                _ => "container",
            };
            vec![(
                "template: node",
                format!(
                    "id: ${{1:node_id}}\nkind: {default_kind}\nname: ${{2:Node Name}}\nsummary: ${{3:Responsibility summary}}"
                ),
                "Insert C4 node block template",
            )]
        }
        ObjectScope::Spec => vec![
            (
                "template: scenario spec",
                "id: ${1:SPEC-01}\ntitle: ${2:Behavior title}\nkind: ${3:functional}\nstatus: ${4:draft}\nscenarios:\n  - name: ${5:Scenario name}\n    when: ${6:Trigger condition}\n    then:\n      - ${7:Observable outcome}".to_string(),
                "Insert Gherkin scenario specification template",
            ),
            (
                "template: spec_ref (OpenSpec)",
                "id: ${1:SPEC-01}\ntitle: ${2:Requirement title}\nkind: ${3:contract}\nstatus: ${4:draft}\nspec_ref:\n  path: ../${5:specs/feature.md#section}".to_string(),
                "Insert Markdown-hydrated OpenSpec spec template",
            ),
        ],
        ObjectScope::InlineUse => vec![(
            "template: uses edge",
            "to: ${1:target_id}\nlabel: ${2:Calls}\nprotocol: ${3:HTTP/JSON}".to_string(),
            "Insert relationship edge template",
        )],
        ObjectScope::Relation => vec![(
            "template: relation",
            "from: ${1:source_id}\nto: ${2:target_id}\nlabel: ${3:Calls}\nprotocol: ${4:HTTP/JSON}".to_string(),
            "Insert top-level relation template",
        )],
        ObjectScope::Scenario => vec![(
            "template: scenario",
            "name: ${1:Scenario name}\ngiven:\n  - ${2:Precondition}\nwhen: ${3:Action}\nthen:\n  - ${4:Assertion}".to_string(),
            "Insert Given/When/Then scenario template",
        )],
        ObjectScope::Flow => vec![(
            "template: flow",
            "id: ${1:flow-id}\nname: ${2:Flow Name}\nsteps:\n  - from: ${3:source}\n    to: ${4:target}\n    label: ${5:Step}".to_string(),
            "Insert flow definition template",
        )],
        ObjectScope::FlowStep => vec![(
            "template: flow step",
            "from: ${1:source_id}\nto: ${2:target_id}\nlabel: ${3:Step action}".to_string(),
            "Insert flow step template",
        )],
        _ => Vec::new(),
    };

    for (idx, (label, snippet, desc)) in templates.into_iter().enumerate() {
        items.push(json!({
            "label": label,
            "kind": 15, // Snippet
            "detail": desc,
            "sortText": format!("2_{idx}_{label}"),
            "insertTextFormat": 2,
            "textEdit": text_edit(line0, ctx.replace_start_char, ctx.replace_end_char, &snippet),
        }));
    }
}

#[allow(clippy::too_many_arguments)]
fn add_value_completions(
    graph: Option<&CompiledGraph>,
    file_dir: &Path,
    workspace_root: &Path,
    text: &str,
    ctx: &CursorContext,
    line0: usize,
    key: &str,
    prefix: &str,
    items: &mut Vec<Value>,
) {
    match key {
        "kind" => match &ctx.scope {
            ObjectScope::Spec => emit_enums(SPEC_KINDS, 14, ctx, line0, prefix, items),
            ObjectScope::Node { parent_kind } => {
                let choices = allowed_child_kinds(parent_kind.as_deref());
                emit_enums(choices, 14, ctx, line0, prefix, items);
            }
            _ => {}
        },
        "status" if ctx.scope == ObjectScope::Spec => {
            emit_enums(SPEC_STATUSES, 14, ctx, line0, prefix, items);
        }
        "shape" => emit_enums(NODE_SHAPES, 13, ctx, line0, prefix, items),
        "l4" | "l4_default" => emit_enums(L4_MODES, 12, ctx, line0, prefix, items),
        "format" if ctx.scope == ObjectScope::Contract => {
            emit_enums(CONTRACT_FORMATS, 12, ctx, line0, prefix, items);
        }
        "default" if ctx.scope == ObjectScope::ProjectTheme => {
            emit_enums(THEMES, 13, ctx, line0, prefix, items);
        }
        "external" | "async" => emit_enums(BOOLEANS, 14, ctx, line0, prefix, items),
        "version" if ctx.scope == ObjectScope::Root => {
            let inside_quotes = text
                .lines()
                .nth(line0)
                .and_then(|l| l.chars().nth(ctx.replace_start_char.saturating_sub(1)))
                .is_some_and(|c| c == '"' || c == '\'');
            let val = if inside_quotes { "1" } else { "\"1\"" };
            items.push(json!({
                "label": val,
                "kind": 12,
                "detail": "See4Spec YAML format version",
                "textEdit": text_edit(line0, ctx.replace_start_char, ctx.replace_end_char, val),
            }));
        }
        "to" | "from" => {
            if let Some(g) = graph {
                add_node_target_completions(g, ctx, line0, key, prefix, items);
            }
        }
        "protocol" => {
            add_protocol_completions(graph, ctx, line0, prefix, items);
        }
        "path" => match ctx.scope {
            ObjectScope::Contract => {
                add_fs_path_completions(
                    file_dir,
                    file_dir,
                    None,
                    &["yaml", "yml", "json", "proto", "graphql", "md", "markdown"],
                    ctx.replace_start_char,
                    ctx.replace_end_char,
                    line0,
                    prefix,
                    items,
                );
            }
            ObjectScope::SpecRef => {
                if let Some((file_part, anchor_prefix)) = prefix.split_once('#') {
                    let md_path = file_dir.join(file_part);
                    if let Ok(md_raw) = fs::read_to_string(&md_path) {
                        let anchor_start_char =
                            ctx.replace_start_char + file_part.chars().count();
                        let ap_lower = anchor_prefix.to_ascii_lowercase();
                        for h in list_markdown_headings(&md_raw) {
                            if !ap_lower.is_empty() && !h.slug.contains(&ap_lower) {
                                continue;
                            }
                            let label = format!("#{}", h.slug);
                            items.push(json!({
                                "label": label,
                                "filterText": format!("{file_part}#{slug}", slug = h.slug),
                                "kind": 18, // Reference
                                "detail": format!("Line {}: {}", h.line, h.title),
                                "textEdit": text_edit(line0, anchor_start_char, ctx.replace_end_char, &label),
                            }));
                        }
                    }
                } else {
                    add_fs_path_completions(
                        file_dir,
                        file_dir,
                        None,
                        &["md", "markdown"],
                        ctx.replace_start_char,
                        ctx.replace_end_char,
                        line0,
                        prefix,
                        items,
                    );
                }
            }
            _ => {}
        },
        "section" if ctx.scope == ObjectScope::SpecRef => {
            if let Some(raw_path) = ctx.sibling_values.get("path") {
                let clean = raw_path.split('#').next().unwrap_or(raw_path);
                let md_path = file_dir.join(clean);
                if let Ok(md_raw) = fs::read_to_string(&md_path) {
                    let p_lower = prefix.to_ascii_lowercase();
                    for h in list_markdown_headings(&md_raw) {
                        if !p_lower.is_empty() && !h.slug.contains(&p_lower) {
                            continue;
                        }
                        items.push(json!({
                            "label": h.slug,
                            "kind": 18,
                            "detail": format!("Line {}: {}", h.line, h.title),
                            "textEdit": text_edit(line0, ctx.replace_start_char, ctx.replace_end_char, &h.slug),
                        }));
                    }
                }
            }
        }
        _ => {
            let _ = workspace_root;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn add_sequence_item_completions(
    graph: Option<&CompiledGraph>,
    current_file: &Path,
    file_dir: &Path,
    workspace_root: &Path,
    ctx: &CursorContext,
    line0: usize,
    list_key: &str,
    prefix: &str,
    items: &mut Vec<Value>,
) {
    match list_key {
        "imports" => {
            add_fs_path_completions(
                file_dir,
                file_dir,
                Some(current_file),
                &["yaml", "yml"],
                ctx.replace_start_char,
                ctx.replace_end_char,
                line0,
                prefix,
                items,
            );
        }
        "docs" => {
            add_fs_path_completions(
                file_dir,
                file_dir,
                None,
                &["md", "markdown"],
                ctx.replace_start_char,
                ctx.replace_end_char,
                line0,
                prefix,
                items,
            );
        }
        "source" | "roots" => {
            add_fs_path_completions(
                workspace_root,
                workspace_root,
                None,
                &["rs", "ts", "tsx", "js", "jsx", "mjs", "py", "go", "md"],
                ctx.replace_start_char,
                ctx.replace_end_char,
                line0,
                prefix,
                items,
            );
        }
        "tags" => {
            if let Some(g) = graph {
                let p_lower = prefix.to_ascii_lowercase();
                for tag in &g.facets.tags {
                    if p_lower.is_empty() || tag.to_ascii_lowercase().contains(&p_lower) {
                        items.push(json!({
                            "label": tag,
                            "kind": 12,
                            "detail": "Existing architecture tag",
                            "textEdit": text_edit(line0, ctx.replace_start_char, ctx.replace_end_char, tag),
                        }));
                    }
                }
            }
        }
        "tech" => {
            let mut pool: BTreeSet<String> = BTreeSet::new();
            if let Some(g) = graph {
                for t in &g.facets.tech {
                    pool.insert(t.clone());
                }
            }
            for common in ["Rust", "TypeScript", "Python", "Go", "PostgreSQL", "Redis", "HTTP/JSON", "gRPC"] {
                pool.insert(common.to_string());
            }
            let p_lower = prefix.to_ascii_lowercase();
            for tech in pool {
                if p_lower.is_empty() || tech.to_ascii_lowercase().contains(&p_lower) {
                    items.push(json!({
                        "label": tech,
                        "kind": 12,
                        "detail": "Technology badge",
                        "textEdit": text_edit(line0, ctx.replace_start_char, ctx.replace_end_char, &tech),
                    }));
                }
            }
        }
        _ => {}
    }
}

fn emit_enums(
    list: &[EnumSpec],
    lsp_kind: u64,
    ctx: &CursorContext,
    line0: usize,
    prefix: &str,
    items: &mut Vec<Value>,
) {
    let p_lower = prefix.to_ascii_lowercase();
    for entry in list {
        if !p_lower.is_empty() && !entry.value.to_ascii_lowercase().contains(&p_lower) {
            continue;
        }
        items.push(json!({
            "label": entry.value,
            "kind": lsp_kind,
            "detail": entry.detail,
            "documentation": { "kind": "markdown", "value": entry.doc },
            "textEdit": text_edit(line0, ctx.replace_start_char, ctx.replace_end_char, entry.value),
        }));
    }
}

fn add_node_target_completions(
    graph: &CompiledGraph,
    ctx: &CursorContext,
    line0: usize,
    key: &str,
    prefix: &str,
    items: &mut Vec<Value>,
) {
    let p_lower = prefix.to_ascii_lowercase();
    let from_sibling = if ctx.scope == ObjectScope::FlowStep && key == "to" {
        ctx.sibling_values.get("from").map(|s| s.as_str())
    } else {
        None
    };

    for node in graph.nodes.values() {
        if node.auto_extracted == Some(true) {
            continue;
        }
        if !p_lower.is_empty()
            && !node.id.to_ascii_lowercase().contains(&p_lower)
            && !node.name.to_ascii_lowercase().contains(&p_lower)
        {
            continue;
        }

        let matched_edge = from_sibling.and_then(|from_id| {
            graph
                .edges
                .values()
                .find(|e| e.from == from_id && e.to == node.id)
        });

        let (sort_text, detail) = if let Some(edge) = matched_edge {
            (
                format!("0_{}", node.id),
                format!(
                    "✓ edge: {} — {} ({})",
                    edge.label,
                    node.name,
                    kind_label(node.kind)
                ),
            )
        } else {
            (
                format!("1_{}", node.id),
                format!("{} ({})", node.name, kind_label(node.kind)),
            )
        };

        items.push(json!({
            "label": node.id,
            "kind": 7,
            "detail": detail,
            "documentation": node.summary.clone().unwrap_or_default(),
            "sortText": sort_text,
            "textEdit": text_edit(line0, ctx.replace_start_char, ctx.replace_end_char, &node.id),
        }));
    }
}

fn add_protocol_completions(
    graph: Option<&CompiledGraph>,
    ctx: &CursorContext,
    line0: usize,
    prefix: &str,
    items: &mut Vec<Value>,
) {
    let mut seen: BTreeSet<String> = BTreeSet::new();
    if let Some(g) = graph {
        for e in g.edges.values() {
            if let Some(p) = &e.protocol {
                if !p.trim().is_empty() {
                    seen.insert(p.clone());
                }
            }
        }
    }
    for def in [
        "HTTPS",
        "HTTP/JSON",
        "gRPC",
        "SQL",
        "GraphQL",
        "Kafka",
        "CLI",
        "Rust API",
        "MCP / JSON-RPC",
    ] {
        seen.insert(def.to_string());
    }
    let p_lower = prefix.to_ascii_lowercase();
    for proto in seen {
        if p_lower.is_empty() || proto.to_ascii_lowercase().contains(&p_lower) {
            items.push(json!({
                "label": proto,
                "kind": 12,
                "detail": "Relationship protocol",
                "textEdit": text_edit(line0, ctx.replace_start_char, ctx.replace_end_char, &proto),
            }));
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn add_fs_path_completions(
    base_dir: &Path,
    display_root: &Path,
    exclude_file: Option<&Path>,
    extensions: &[&str],
    replace_start_char: usize,
    replace_end_char: usize,
    line0: usize,
    prefix: &str,
    items: &mut Vec<Value>,
) {
    let _ = display_root;
    let (dir_prefix, name_prefix) = match prefix.rfind('/') {
        Some(idx) => (&prefix[..=idx], &prefix[idx + 1..]),
        None => ("", prefix),
    };

    let search_dir = if dir_prefix.is_empty() {
        base_dir.to_path_buf()
    } else {
        base_dir.join(dir_prefix)
    };
    let Ok(entries) = fs::read_dir(&search_dir) else {
        return;
    };

    let name_lower = name_prefix.to_ascii_lowercase();
    let excl_canon = exclude_file.and_then(|p| fs::canonicalize(p).ok());

    let mut collected: Vec<(bool, String)> = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(fname) = entry.file_name().to_str().map(|s| s.to_string()) else {
            continue;
        };
        if matches!(
            fname.as_str(),
            ".git" | "target" | "node_modules" | "dist" | ".skills-eval" | ".DS_Store"
        ) || fname.starts_with('.')
        {
            continue;
        }
        if !name_lower.is_empty() && !fname.to_ascii_lowercase().contains(&name_lower) {
            continue;
        }
        let is_dir = path.is_dir();
        if !is_dir {
            if let Some(ref ex) = excl_canon {
                if fs::canonicalize(&path).ok().as_ref() == Some(ex) {
                    continue;
                }
            }
            let ext_ok = path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| extensions.iter().any(|want| e.eq_ignore_ascii_case(want)));
            if !ext_ok {
                continue;
            }
        }
        collected.push((is_dir, fname));
    }

    // Also allow `./` or `../` navigation if prefix is empty or `.`
    if prefix.is_empty() || prefix == "." {
        items.push(json!({
            "label": "../",
            "kind": 19,
            "detail": "Parent directory",
            "sortText": "0_../",
            "textEdit": text_edit(line0, replace_start_char, replace_end_char, "../"),
        }));
    }

    collected.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    for (is_dir, fname) in collected.into_iter().take(40) {
        let full = if is_dir {
            format!("{dir_prefix}{fname}/")
        } else {
            format!("{dir_prefix}{fname}")
        };
        let kind = if is_dir { 19 } else { 17 }; // Folder vs File
        let detail = if is_dir { "Directory" } else { "File" };
        items.push(json!({
            "label": full,
            "kind": kind,
            "detail": detail,
            "sortText": format!("{}_{}", if is_dir { "0" } else { "1" }, full),
            "textEdit": text_edit(line0, replace_start_char, replace_end_char, &full),
        }));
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
