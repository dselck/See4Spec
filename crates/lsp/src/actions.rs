use crate::schema_meta::closest_matches;
use see4spec_core::ir::CompiledGraph;
use see4spec_core::symbols::SymbolIndex;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

#[allow(clippy::too_many_arguments)]
pub fn provide_code_actions(
    graph: Option<&CompiledGraph>,
    symbols: Option<&SymbolIndex>,
    overlays: &HashMap<PathBuf, String>,
    workspace_root: Option<&Path>,
    params: &Value,
    uri_to_path_fn: fn(&str) -> Option<PathBuf>,
    path_to_uri_fn: fn(&Path) -> String,
) -> Value {
    let Some(doc_uri) = params
        .get("textDocument")
        .and_then(|t| t.get("uri"))
        .and_then(|u| u.as_str())
    else {
        return json!([]);
    };
    let Some(diags) = params
        .get("context")
        .and_then(|c| c.get("diagnostics"))
        .and_then(|d| d.as_array())
    else {
        return json!([]);
    };

    let mut actions = Vec::new();
    for diag in diags {
        if diag.get("source").and_then(|s| s.as_str()) != Some("see4spec") {
            continue;
        }
        let Some(range) = diag.get("range").cloned() else {
            continue;
        };
        let Some(data) = diag.get("data") else {
            continue;
        };
        let Some(kind) = data.get("kind").and_then(|k| k.as_str()) else {
            continue;
        };

        match kind {
            "unknown_key" => {
                if let (Some(bad), Some(allowed)) = (
                    data.get("bad").and_then(|v| v.as_str()),
                    data.get("allowed").and_then(|v| v.as_array()),
                ) {
                    let cands: Vec<&str> = allowed.iter().filter_map(|v| v.as_str()).collect();
                    let best = closest_matches(bad, cands.iter().copied(), 4, 3);
                    for (idx, repl) in best.into_iter().enumerate() {
                        actions.push(replace_action(
                            &format!("Replace `{bad}` with `{repl}`"),
                            idx == 0,
                            doc_uri,
                            &range,
                            repl,
                            diag,
                        ));
                    }
                }
            }
            "scalar_for_list" => {
                if let Some(val) = data.get("value").and_then(|v| v.as_str()) {
                    actions.push(replace_action(
                        &format!("Wrap in YAML list: `[{val}]`"),
                        true,
                        doc_uri,
                        &range,
                        &format!("[{val}]"),
                        diag,
                    ));
                }
            }
            "unknown_node" => {
                if let (Some(target), Some(g)) = (data.get("target").and_then(|v| v.as_str()), graph) {
                    let cands: Vec<&str> = g
                        .nodes
                        .values()
                        .filter(|n| n.auto_extracted != Some(true))
                        .map(|n| n.id.as_str())
                        .collect();
                    let best = closest_matches(target, cands, 5, 3);
                    for (idx, repl) in best.into_iter().enumerate() {
                        actions.push(replace_action(
                            &format!("Change target to `{repl}`"),
                            idx == 0,
                            doc_uri,
                            &range,
                            repl,
                            diag,
                        ));
                    }
                }
            }
            "invalid_c4_kind" => {
                if let Some(allowed) = data.get("allowed").and_then(|v| v.as_array()) {
                    let list: Vec<&str> = allowed.iter().filter_map(|v| v.as_str()).collect();
                    let is_unique = list.len() == 1;
                    for (idx, repl) in list.into_iter().take(5).enumerate() {
                        actions.push(replace_action(
                            &format!("Change kind to `{repl}`"),
                            is_unique && idx == 0,
                            doc_uri,
                            &range,
                            repl,
                            diag,
                        ));
                    }
                }
            }
            "invalid_enum" => {
                if let (Some(bad), Some(allowed)) = (
                    data.get("bad").and_then(|v| v.as_str()),
                    data.get("allowed").and_then(|v| v.as_array()),
                ) {
                    let cands: Vec<&str> = allowed.iter().filter_map(|v| v.as_str()).collect();
                    let mut best = closest_matches(bad, cands.iter().copied(), 5, 3);
                    if best.is_empty() {
                        best = cands.into_iter().take(3).collect();
                    }
                    for (idx, repl) in best.into_iter().enumerate() {
                        actions.push(replace_action(
                            &format!("Change value to `{repl}`"),
                            idx == 0,
                            doc_uri,
                            &range,
                            repl,
                            diag,
                        ));
                    }
                }
            }
            "missing_flow_edge" => {
                if let (Some(from), Some(to), Some(label), Some(syms)) = (
                    data.get("from").and_then(|v| v.as_str()),
                    data.get("to").and_then(|v| v.as_str()),
                    data.get("label").and_then(|v| v.as_str()),
                    symbols,
                ) {
                    if let Some(def) = syms.node_defs.get(from) {
                        let canon = fs::canonicalize(&def.span.file)
                            .unwrap_or_else(|_| def.span.file.clone());
                        let src = read_text(&canon, overlays);
                        if let Some((ins_range, new_text)) =
                            plan_insert_uses_edge(&src, def.span.line, to, label)
                        {
                            let target_uri = path_to_uri_fn(&canon);
                            actions.push(json!({
                                "title": format!("Add `uses: [{from} -> {to}]` edge"),
                                "kind": "quickfix",
                                "isPreferred": true,
                                "diagnostics": [diag],
                                "edit": {
                                    "changes": {
                                        target_uri: [{
                                            "range": ins_range,
                                            "newText": new_text,
                                        }]
                                    }
                                }
                            }));
                        }
                    }
                }
            }
            "empty_spec" => {
                if let Some(path) = uri_to_path_fn(doc_uri) {
                    let src = read_text(&path, overlays);
                    let spec_line0 = range["start"]["line"].as_u64().unwrap_or(0) as usize;
                    if let Some((ins_line0, prop_indent)) = find_block_insert_pos(&src, spec_line0) {
                        let ind = " ".repeat(prop_indent);
                        let scenario_text = format!(
                            "{ind}scenarios:\n{ind}  - name: Primary behavior\n{ind}    when: Operation is invoked\n{ind}    then:\n{ind}      - Returns expected result\n"
                        );
                        actions.push(json!({
                            "title": "Add Gherkin `scenarios:` scaffold",
                            "kind": "quickfix",
                            "isPreferred": true,
                            "diagnostics": [diag],
                            "edit": {
                                "changes": {
                                    doc_uri: [{
                                        "range": {
                                            "start": { "line": ins_line0, "character": 0 },
                                            "end": { "line": ins_line0, "character": 0 },
                                        },
                                        "newText": scenario_text,
                                    }]
                                }
                            }
                        }));
                        let criteria_text = format!("{ind}criteria:\n{ind}  - Enforces expected invariant\n");
                        actions.push(json!({
                            "title": "Add `criteria:` acceptance bullet",
                            "kind": "quickfix",
                            "diagnostics": [diag],
                            "edit": {
                                "changes": {
                                    doc_uri: [{
                                        "range": {
                                            "start": { "line": ins_line0, "character": 0 },
                                            "end": { "line": ins_line0, "character": 0 },
                                        },
                                        "newText": criteria_text,
                                    }]
                                }
                            }
                        }));
                    }
                }
            }
            "invalid_anchor" => {
                if let (Some(bad), Some(candidates)) = (
                    data.get("bad").and_then(|v| v.as_str()),
                    data.get("candidates").and_then(|v| v.as_array()),
                ) {
                    let has_fragment = data
                        .get("hasFragment")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(true);
                    let cands: Vec<&str> = candidates.iter().filter_map(|v| v.as_str()).collect();
                    let best = closest_matches(bad, cands, 12, 3);
                    for (idx, repl) in best.into_iter().enumerate() {
                        if has_fragment {
                            actions.push(replace_action(
                                &format!("Use Markdown heading `#{repl}`"),
                                idx == 0,
                                doc_uri,
                                &range,
                                repl,
                                diag,
                            ));
                        } else {
                            let end_pt = range["end"].clone();
                            let ins_range = json!({ "start": end_pt, "end": range["end"] });
                            actions.push(replace_action(
                                &format!("Link Markdown heading `#{repl}`"),
                                idx == 0,
                                doc_uri,
                                &ins_range,
                                &format!("#{repl}"),
                                diag,
                            ));
                        }
                    }
                }
            }
            "unimported_file" => {
                if let (Some(rel_path), Some(entry_path_str)) = (
                    data.get("relPath").and_then(|v| v.as_str()),
                    data.get("entryPath").and_then(|v| v.as_str()),
                ) {
                    let entry_path = PathBuf::from(entry_path_str);
                    let src = read_text(&entry_path, overlays);
                    let (ins_range, new_text) = plan_add_import(&src, rel_path);
                    let entry_uri = path_to_uri_fn(&entry_path);
                    actions.push(json!({
                        "title": format!("Add `{rel_path}` to `imports:`"),
                        "kind": "quickfix",
                        "isPreferred": true,
                        "diagnostics": [diag],
                        "edit": {
                            "changes": {
                                entry_uri: [{
                                    "range": ins_range,
                                    "newText": new_text,
                                }]
                            }
                        }
                    }));
                }
            }
            "missing_file" => {
                if let (Some(ref_kind), Some(raw_path), Some(resolved)) = (
                    data.get("refKind").and_then(|v| v.as_str()),
                    data.get("rawPath").and_then(|v| v.as_str()),
                    data.get("resolvedPath").and_then(|v| v.as_str()),
                ) {
                    let clean_resolved = resolved.split('#').next().unwrap_or(resolved);
                    let target_path = PathBuf::from(clean_resolved);
                    let target_uri = path_to_uri_fn(&target_path);
                    let stub = match ref_kind {
                        "import" => "nodes: []\n".to_string(),
                        "contract" => "openapi: \"3.1.0\"\ninfo:\n  title: Service Contract\n  version: \"0.1.0\"\npaths: {}\n".to_string(),
                        "spec_ref" => {
                            let section = raw_path.split('#').nth(1).unwrap_or("Overview");
                            format!("# Specification\n\n## {section}\n\n#### Scenario: Primary behavior\n- **GIVEN** precondition\n- **WHEN** action occurs\n- **THEN** observable outcome\n")
                        }
                        _ => "# Documentation\n\nOverview.\n".to_string(),
                    };
                    actions.push(json!({
                        "title": format!("Create missing file `{raw_path}`"),
                        "kind": "quickfix",
                        "diagnostics": [diag],
                        "edit": {
                            "documentChanges": [
                                {
                                    "kind": "create",
                                    "uri": target_uri,
                                    "options": { "ignoreIfExists": true }
                                },
                                {
                                    "textDocument": { "uri": target_uri, "version": null },
                                    "edits": [{
                                        "range": {
                                            "start": { "line": 0, "character": 0 },
                                            "end": { "line": 0, "character": 0 }
                                        },
                                        "newText": stub
                                    }]
                                }
                            ]
                        }
                    }));
                }
            }
            "dangling_spec" => {
                if let (Some(bad_id), Some(g)) = (data.get("specId").and_then(|v| v.as_str()), graph) {
                    let cands: Vec<&str> = g.specs.keys().map(|s| s.as_str()).collect();
                    let best = closest_matches(bad_id, cands, 5, 3);
                    let has_match = !best.is_empty();
                    for (idx, repl) in best.into_iter().enumerate() {
                        actions.push(replace_action(
                            &format!("Change `@spec` ID to `{repl}`"),
                            idx == 0,
                            doc_uri,
                            &range,
                            repl,
                            diag,
                        ));
                    }
                    if let (Some(file_path), Some(ws_root), Some(syms)) =
                        (uri_to_path_fn(doc_uri), workspace_root, symbols)
                    {
                        let canon_file =
                            fs::canonicalize(&file_path).unwrap_or_else(|_| file_path.clone());
                        let canon_ws =
                            fs::canonicalize(ws_root).unwrap_or_else(|_| ws_root.to_path_buf());
                        if let Ok(rel) = canon_file
                            .strip_prefix(&canon_ws)
                            .or_else(|_| file_path.strip_prefix(ws_root))
                        {
                            let rel_str = rel.to_string_lossy().replace('\\', "/");
                            if let Some(owner_id) =
                                see4spec_trace::find_owning_node_for_path(g, &rel_str)
                            {
                                if let Some(def) = syms.node_defs.get(&owner_id) {
                                    let canon_yaml = fs::canonicalize(&def.span.file)
                                        .unwrap_or_else(|_| def.span.file.clone());
                                    let yaml_src = read_text(&canon_yaml, overlays);
                                    if let Some((ins_range, new_text)) =
                                        plan_insert_spec(&yaml_src, def.span.line, bad_id)
                                    {
                                        let yaml_uri = path_to_uri_fn(&canon_yaml);
                                        let mut act = json!({
                                            "title": format!("Create spec `{bad_id}` under `{owner_id}`"),
                                            "kind": "quickfix",
                                            "diagnostics": [diag],
                                            "edit": {
                                                "changes": {
                                                    yaml_uri: [{
                                                        "range": ins_range,
                                                        "newText": new_text,
                                                    }]
                                                }
                                            }
                                        });
                                        if !has_match {
                                            act["isPreferred"] = json!(true);
                                        }
                                        actions.push(act);
                                    }
                                }
                            }
                        }
                    }
                    if let Some(file_path) = uri_to_path_fn(doc_uri) {
                        let src = read_text(&file_path, overlays);
                        let line0 = range["start"]["line"].as_u64().unwrap_or(0) as usize;
                        let start_c = range["start"]["character"].as_u64().unwrap_or(0) as usize;
                        if let Some(line_str) = src.lines().nth(line0) {
                            let prefix: String = line_str.chars().take(start_c).collect();
                            if let Some(at_pos) = prefix.rfind("@spec") {
                                let at_char = prefix[..at_pos].chars().count();
                                actions.push(json!({
                                    "title": "Convert accidental `@spec` prose mention to `spec`",
                                    "kind": "quickfix",
                                    "diagnostics": [diag],
                                    "edit": {
                                        "changes": {
                                            doc_uri: [{
                                                "range": {
                                                    "start": { "line": line0, "character": at_char },
                                                    "end": { "line": line0, "character": at_char + 5 }
                                                },
                                                "newText": "spec"
                                            }]
                                        }
                                    }
                                }));
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }

    Value::Array(actions)
}

fn replace_action(
    title: &str,
    preferred: bool,
    uri: &str,
    range: &Value,
    new_text: &str,
    diag: &Value,
) -> Value {
    let mut act = json!({
        "title": title,
        "kind": "quickfix",
        "diagnostics": [diag],
        "edit": {
            "changes": {
                uri: [{
                    "range": range,
                    "newText": new_text,
                }]
            }
        }
    });
    if preferred {
        act["isPreferred"] = json!(true);
    }
    act
}

fn read_text(path: &Path, overlays: &HashMap<PathBuf, String>) -> String {
    let canon = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    overlays
        .get(&canon)
        .or_else(|| overlays.get(path))
        .cloned()
        .or_else(|| fs::read_to_string(&canon).ok())
        .unwrap_or_default()
}

fn find_block_insert_pos(src: &str, start_line0: usize) -> Option<(usize, usize)> {
    let lines: Vec<&str> = src.lines().collect();
    let first = lines.get(start_line0)?;
    let trimmed = first.trim_start();
    let first_indent = first.chars().take_while(|c| *c == ' ').count();
    let prop_indent = if trimmed.starts_with('-') {
        first_indent + 2
    } else {
        first_indent
    };

    let mut last_line_in_block = start_line0;
    for (idx, line) in lines.iter().enumerate().skip(start_line0 + 1) {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        let ind = line.chars().take_while(|c| *c == ' ').count();
        if ind < prop_indent || (ind == prop_indent && t.starts_with('-')) {
            break;
        }
        last_line_in_block = idx;
    }

    Some((last_line_in_block + 1, prop_indent))
}

fn plan_insert_uses_edge(
    src: &str,
    node_id_line1: usize,
    to_id: &str,
    label: &str,
) -> Option<(Value, String)> {
    let lines: Vec<&str> = src.lines().collect();
    let id_line0 = node_id_line1.saturating_sub(1);
    let id_line = lines.get(id_line0)?;
    let raw_ind = id_line.chars().take_while(|c| *c == ' ').count();
    let prop_indent = if id_line.trim_start().starts_with("- ") {
        raw_ind + 2
    } else {
        raw_ind
    };

    let mut uses_line: Option<usize> = None;
    let mut uses_is_empty_inline = false;
    let mut uses_end_line = id_line0 + 1;
    let mut block_end_line = id_line0 + 1;

    for (idx, line) in lines.iter().enumerate().skip(id_line0 + 1) {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        let ind = line.chars().take_while(|c| *c == ' ').count();
        if ind < prop_indent || (ind == prop_indent && t.starts_with('-')) {
            break;
        }
        if ind == prop_indent {
            if let Some(after_uses) = t.strip_prefix("uses:") {
                uses_line = Some(idx);
                uses_is_empty_inline = after_uses.trim() == "[]";
                uses_end_line = idx + 1;
            }
            if (t.starts_with("children:") || t.starts_with("specs:")) && uses_line.is_none() {
                block_end_line = idx;
                break;
            }
        }
        if let Some(ul) = uses_line {
            if ind > prop_indent {
                let seen_sibling_after_uses = lines[ul + 1..idx].iter().any(|l| {
                    let lt = l.trim();
                    !lt.is_empty()
                        && !lt.starts_with('#')
                        && l.chars().take_while(|c| *c == ' ').count() == prop_indent
                });
                if !seen_sibling_after_uses {
                    uses_end_line = idx + 1;
                }
            }
        }
        block_end_line = idx + 1;
    }

    let p_ind = " ".repeat(prop_indent);
    if let Some(ul) = uses_line {
        if uses_is_empty_inline {
            let line_len = lines.get(ul).map(|l| l.chars().count()).unwrap_or(0);
            let section_text =
                format!("{p_ind}uses:\n{p_ind}  - to: {to_id}\n{p_ind}    label: {label}");
            return Some((
                json!({
                    "start": { "line": ul, "character": 0 },
                    "end": { "line": ul, "character": line_len },
                }),
                section_text,
            ));
        }
        let item_text = format!("{p_ind}  - to: {to_id}\n{p_ind}    label: {label}\n");
        return Some((
            json!({
                "start": { "line": uses_end_line, "character": 0 },
                "end": { "line": uses_end_line, "character": 0 },
            }),
            item_text,
        ));
    }

    let section_text =
        format!("{p_ind}uses:\n{p_ind}  - to: {to_id}\n{p_ind}    label: {label}\n");
    Some((
        json!({
            "start": { "line": block_end_line, "character": 0 },
            "end": { "line": block_end_line, "character": 0 },
        }),
        section_text,
    ))
}

fn plan_add_import(src: &str, rel_path: &str) -> (Value, String) {
    let lines: Vec<&str> = src.lines().collect();
    for (idx, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        if let Some(after) = trimmed.strip_prefix("imports:") {
            let base_indent = line.chars().take_while(|c| *c == ' ').count();
            if after.trim() == "[]" {
                let end_char = line.chars().count();
                return (
                    json!({
                        "start": { "line": idx, "character": 0 },
                        "end": { "line": idx, "character": end_char },
                    }),
                    format!("{}imports:\n{}  - {rel_path}", " ".repeat(base_indent), " ".repeat(base_indent)),
                );
            }
            let mut insert_line = idx + 1;
            let mut item_indent = base_indent + 2;
            for (j, next) in lines.iter().enumerate().skip(idx + 1) {
                let nt = next.trim();
                if nt.is_empty() || nt.starts_with('#') {
                    continue;
                }
                let ni = next.chars().take_while(|c| *c == ' ').count();
                if ni <= base_indent && !nt.starts_with('-') {
                    break;
                }
                if nt.starts_with('-') {
                    item_indent = ni;
                }
                insert_line = j + 1;
            }
            return (
                json!({
                    "start": { "line": insert_line, "character": 0 },
                    "end": { "line": insert_line, "character": 0 },
                }),
                format!("{}- {rel_path}\n", " ".repeat(item_indent)),
            );
        }
    }

    let end_line = lines.len();
    let prefix = if src.is_empty() || src.ends_with('\n') {
        ""
    } else {
        "\n"
    };
    (
        json!({
            "start": { "line": end_line, "character": 0 },
            "end": { "line": end_line, "character": 0 },
        }),
        format!("{prefix}imports:\n  - {rel_path}\n"),
    )
}

fn plan_insert_spec(src: &str, node_id_line1: usize, spec_id: &str) -> Option<(Value, String)> {
    let lines: Vec<&str> = src.lines().collect();
    let id_line0 = node_id_line1.saturating_sub(1);
    let id_line = lines.get(id_line0)?;
    let raw_ind = id_line.chars().take_while(|c| *c == ' ').count();
    let prop_indent = if id_line.trim_start().starts_with("- ") {
        raw_ind + 2
    } else {
        raw_ind
    };

    let mut specs_line: Option<usize> = None;
    let mut specs_is_empty_inline = false;
    let mut specs_end_line = id_line0 + 1;
    let mut block_end_line = id_line0 + 1;

    for (idx, line) in lines.iter().enumerate().skip(id_line0 + 1) {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        let ind = line.chars().take_while(|c| *c == ' ').count();
        if ind < prop_indent || (ind == prop_indent && t.starts_with('-')) {
            break;
        }
        if ind == prop_indent {
            if let Some(after_specs) = t.strip_prefix("specs:") {
                specs_line = Some(idx);
                specs_is_empty_inline = after_specs.trim() == "[]";
                specs_end_line = idx + 1;
            }
            if t.starts_with("children:") && specs_line.is_none() {
                block_end_line = idx;
                break;
            }
        }
        if let Some(sl) = specs_line {
            if ind > prop_indent {
                let seen_sibling_after_specs = lines[sl + 1..idx].iter().any(|l| {
                    let lt = l.trim();
                    !lt.is_empty()
                        && !lt.starts_with('#')
                        && l.chars().take_while(|c| *c == ' ').count() == prop_indent
                });
                if !seen_sibling_after_specs {
                    specs_end_line = idx + 1;
                }
            }
        }
        block_end_line = idx + 1;
    }

    let p_ind = " ".repeat(prop_indent);
    if let Some(sl) = specs_line {
        if specs_is_empty_inline {
            let line_len = lines.get(sl).map(|l| l.chars().count()).unwrap_or(0);
            let section_text = format!(
                "{p_ind}specs:\n{p_ind}  - id: {spec_id}\n{p_ind}    title: TODO: Describe {spec_id}\n{p_ind}    status: draft\n{p_ind}    text: TODO"
            );
            return Some((
                json!({
                    "start": { "line": sl, "character": 0 },
                    "end": { "line": sl, "character": line_len },
                }),
                section_text,
            ));
        }
        let prefix = if specs_end_line == lines.len() && !src.is_empty() && !src.ends_with('\n') {
            "\n"
        } else {
            ""
        };
        let item_text = format!(
            "{prefix}{p_ind}  - id: {spec_id}\n{p_ind}    title: TODO: Describe {spec_id}\n{p_ind}    status: draft\n{p_ind}    text: TODO\n"
        );
        return Some((
            json!({
                "start": { "line": specs_end_line, "character": 0 },
                "end": { "line": specs_end_line, "character": 0 },
            }),
            item_text,
        ));
    }

    let prefix = if block_end_line == lines.len() && !src.is_empty() && !src.ends_with('\n') {
        "\n"
    } else {
        ""
    };
    let section_text = format!(
        "{prefix}{p_ind}specs:\n{p_ind}  - id: {spec_id}\n{p_ind}    title: TODO: Describe {spec_id}\n{p_ind}    status: draft\n{p_ind}    text: TODO\n"
    );
    Some((
        json!({
            "start": { "line": block_end_line, "character": 0 },
            "end": { "line": block_end_line, "character": 0 },
        }),
        section_text,
    ))
}
