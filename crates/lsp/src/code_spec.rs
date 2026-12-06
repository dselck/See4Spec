use crate::schema_meta::closest_matches;
use see4spec_core::ir::{CompiledGraph, SpecStatus, VerifyState};
use see4spec_core::symbols::{SymbolIndex, SymbolSpan, TextEditPlan};
use see4spec_trace::{
    extract_code_spec_tags, extract_source_comments, is_supported_source_ext, CodeSpecTag,
    CodeSpecTagKind,
};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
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

fn read_text(path: &Path, overlays: &HashMap<PathBuf, String>) -> Option<String> {
    let canon = canon_or_keep(path);
    overlays
        .get(&canon)
        .or_else(|| overlays.get(path))
        .cloned()
        .or_else(|| fs::read_to_string(&canon).ok())
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        return s.to_string();
    }
    let keep = max_chars.saturating_sub(1);
    let mut out: String = s.chars().take(keep).collect();
    out.push('…');
    out
}

fn verify_icon(vs: VerifyState) -> &'static str {
    match vs {
        VerifyState::Passed => "✓",
        VerifyState::Failed => "✗",
        VerifyState::Linked => "●",
        VerifyState::Skipped => "⊘",
        VerifyState::Untraced => "○",
    }
}

fn verify_label(vs: VerifyState) -> &'static str {
    match vs {
        VerifyState::Passed => "passed",
        VerifyState::Failed => "failed",
        VerifyState::Linked => "linked",
        VerifyState::Skipped => "skipped",
        VerifyState::Untraced => "untraced",
    }
}

fn status_label(st: SpecStatus) -> &'static str {
    match st {
        SpecStatus::Draft => "draft",
        SpecStatus::Accepted => "accepted",
        SpecStatus::Deprecated => "deprecated",
    }
}

pub fn tag_at_position(
    source: &str,
    ext: &str,
    line0: usize,
    char0: usize,
) -> Option<CodeSpecTag> {
    extract_code_spec_tags(source, ext)
        .into_iter()
        .find(|t| t.line0 == line0 && char0 >= t.tag_start_col0 && char0 <= t.id_end_col0)
}

pub fn provide_code_definition(
    graph: &CompiledGraph,
    symbols: &SymbolIndex,
    source: &str,
    ext: &str,
    line0: usize,
    char0: usize,
    path_to_uri_fn: fn(&Path) -> String,
) -> Value {
    let Some(tag) = tag_at_position(source, ext, line0, char0) else {
        return Value::Null;
    };

    if let Some(sp) = symbols.spec_defs.get(&tag.spec_id) {
        let l0 = sp.line.saturating_sub(1);
        let sc = sp.col.saturating_sub(1);
        return json!({
            "uri": path_to_uri_fn(&canon_or_keep(&sp.file)),
            "range": {
                "start": { "line": l0, "character": sc },
                "end": { "line": l0, "character": sc + sp.len },
            }
        });
    }

    if let Some(sr) = graph
        .specs
        .get(&tag.spec_id)
        .and_then(|s| s.source_ref.as_ref())
    {
        if let Some(fs_path) = &sr.fs_path {
            let l0 = sr.line.unwrap_or(1).saturating_sub(1);
            return json!({
                "uri": path_to_uri_fn(&canon_or_keep(fs_path)),
                "range": {
                    "start": { "line": l0, "character": 0 },
                    "end": { "line": l0, "character": 0 },
                }
            });
        }
    }

    Value::Null
}

pub fn provide_code_hover(
    graph: &CompiledGraph,
    source: &str,
    ext: &str,
    line0: usize,
    char0: usize,
    render_spec_hover_fn: fn(&CompiledGraph, &str) -> Option<String>,
) -> Value {
    let Some(tag) = tag_at_position(source, ext, line0, char0) else {
        return Value::Null;
    };

    let range = json!({
        "start": { "line": tag.line0, "character": tag.id_start_col0 },
        "end": { "line": tag.line0, "character": tag.id_end_col0 },
    });

    if let Some(md) = render_spec_hover_fn(graph, &tag.spec_id) {
        return json!({
            "contents": {
                "kind": "markdown",
                "value": md,
            },
            "range": range,
        });
    }

    let cands: Vec<&str> = graph.specs.keys().map(|s| s.as_str()).collect();
    let best = closest_matches(&tag.spec_id, cands, 5, 3);
    let mut md = format!(
        "### Unknown Spec `{}`\n\nThis `@spec` tag does not match any specification defined in YAML or `@spec-def` blocks.",
        tag.spec_id
    );
    if !best.is_empty() {
        let joined: Vec<String> = best.into_iter().map(|b| format!("`{b}`")).collect();
        md.push_str(&format!("\n\n**Did you mean:** {}", joined.join(", ")));
    }

    json!({
        "contents": {
            "kind": "markdown",
            "value": md,
        },
        "range": range,
    })
}

fn line_cursor_offsets(source: &str, line0: usize, char0: usize) -> Option<(usize, usize)> {
    let mut starts = vec![0usize];
    for (idx, &b) in source.as_bytes().iter().enumerate() {
        if b == b'\n' {
            starts.push(idx + 1);
        }
    }
    let line_start = *starts.get(line0)?;
    let raw_end = starts.get(line0 + 1).copied().unwrap_or(source.len());
    let line_slice = source[line_start..raw_end].trim_end_matches(['\r', '\n']);
    let cursor_rel = line_slice
        .char_indices()
        .nth(char0)
        .map(|(i, _)| i)
        .unwrap_or(line_slice.len());
    Some((line_start, line_start + cursor_rel))
}

pub fn provide_code_completions(
    graph: Option<&CompiledGraph>,
    source: &str,
    ext: &str,
    line0: usize,
    char0: usize,
) -> Value {
    let Some((line_start, cursor_byte)) = line_cursor_offsets(source, line0, char0) else {
        return json!([]);
    };
    let comments = extract_source_comments(source, ext);
    let Some(comment) = comments
        .into_iter()
        .find(|c| c.start_byte <= cursor_byte && cursor_byte <= c.end_byte)
    else {
        return json!([]);
    };

    let seg_start = line_start.max(comment.start_byte);
    if cursor_byte < seg_start {
        return json!([]);
    }
    let before_cursor = &source[seg_start..cursor_byte];

    // Case A: Completing Spec ID after `@spec <partial>`
    if let Some(g) = graph {
        let mut search_pos = before_cursor.len();
        while let Some(rel_idx) = before_cursor[..search_pos].rfind("@spec") {
            let abs_at = seg_start + rel_idx;
            let boundary_ok = source[..abs_at]
                .chars()
                .next_back()
                .is_none_or(|c| !(c.is_ascii_alphanumeric() || c == '_'));
            if !boundary_ok {
                search_pos = rel_idx;
                continue;
            }
            let after_tag = &before_cursor[rel_idx + "@spec".len()..];
            if after_tag.starts_with("-def") {
                search_pos = rel_idx;
                continue;
            }
            let ws_bytes = after_tag
                .bytes()
                .take_while(|b| *b == b' ' || *b == b'\t')
                .count();
            if ws_bytes > 0 {
                let partial = &after_tag[ws_bytes..];
                if partial
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | ':' | '-'))
                {
                    let partial_abs = abs_at + "@spec".len() + ws_bytes;
                    let replace_start_col0 = source[line_start..partial_abs].chars().count();
                    let items: Vec<Value> = g
                        .specs
                        .values()
                        .map(|sp| {
                            let priority =
                                if sp.status == SpecStatus::Accepted && sp.verify_state == VerifyState::Untraced {
                                    "0"
                                } else {
                                    "1"
                                };
                            let mut doc = format!(
                                "**{}** (`{}`)\n\nTarget: `{}` · Status: `{}` · Verify: `{}`",
                                sp.title,
                                sp.id,
                                sp.target.id,
                                status_label(sp.status),
                                verify_label(sp.verify_state),
                            );
                            if let Some(txt) = &sp.text {
                                doc.push_str(&format!("\n\n{txt}"));
                            }
                            json!({
                                "label": sp.id,
                                "kind": 20, // EnumMember
                                "detail": format!(
                                    "[{} · {}] {}",
                                    status_label(sp.status),
                                    verify_label(sp.verify_state),
                                    sp.title
                                ),
                                "documentation": {
                                    "kind": "markdown",
                                    "value": doc,
                                },
                                "sortText": format!("{priority}_{}", sp.id),
                                "textEdit": {
                                    "range": {
                                        "start": { "line": line0, "character": replace_start_col0 },
                                        "end": { "line": line0, "character": char0 },
                                    },
                                    "newText": sp.id,
                                }
                            })
                        })
                        .collect();
                    return Value::Array(items);
                }
            }
            break;
        }
    }

    // Case B: Completing `@spec` / `@spec-def` directive inside comment
    let bytes = before_cursor.as_bytes();
    let mut tok_start = before_cursor.len();
    while tok_start > 0 {
        let b = bytes[tok_start - 1];
        if b.is_ascii_alphanumeric() || b == b'_' || b == b'-' {
            tok_start -= 1;
        } else {
            break;
        }
    }
    if tok_start > 0 && bytes[tok_start - 1] == b'@' {
        let at_rel = tok_start - 1;
        let abs_at = seg_start + at_rel;
        let boundary_ok = source[..abs_at]
            .chars()
            .next_back()
            .is_none_or(|c| !(c.is_ascii_alphanumeric() || c == '_'));
        if boundary_ok {
            let typed = &before_cursor[at_rel..];
            if "@spec".starts_with(typed) || "@spec-def".starts_with(typed) {
                let start_col0 = source[line_start..abs_at].chars().count();
                return json!([
                    {
                        "label": "@spec",
                        "kind": 15, // Snippet
                        "detail": "Link test or implementation to a See4Spec ID",
                        "documentation": "Links the following symbol or test to an existing specification ID (`@spec <ID>`).",
                        "insertTextFormat": 2,
                        "textEdit": {
                            "range": {
                                "start": { "line": line0, "character": start_col0 },
                                "end": { "line": line0, "character": char0 },
                            },
                            "newText": "@spec $1",
                        },
                        "command": {
                            "title": "Trigger Suggest",
                            "command": "editor.action.triggerSuggest",
                        }
                    },
                    {
                        "label": "@spec-def",
                        "kind": 15, // Snippet
                        "detail": "Define a specification inline in source code",
                        "documentation": "Defines a code-co-located specification owned by this file's component (`@spec-def <ID>: <Title>`).",
                        "insertTextFormat": 2,
                        "textEdit": {
                            "range": {
                                "start": { "line": line0, "character": start_col0 },
                                "end": { "line": line0, "character": char0 },
                            },
                            "newText": "@spec-def ${1:SPEC-ID}: ${2:Title}",
                        }
                    }
                ]);
            }
        }
    }

    json!([])
}

pub fn provide_code_lenses_for_source(
    graph: &CompiledGraph,
    symbols: &SymbolIndex,
    file_path: &Path,
    source: &str,
    ext: &str,
    workspace_root: &Path,
    path_to_uri_fn: fn(&Path) -> String,
) -> Value {
    let tags = extract_code_spec_tags(source, ext);
    if tags.is_empty() {
        return json!([]);
    }

    let doc_canon = canon_or_keep(file_path);
    let doc_uri = path_to_uri_fn(&doc_canon);
    let mut lenses = Vec::new();

    for tag in tags {
        let Some(spec) = graph.specs.get(&tag.spec_id) else {
            continue;
        };
        let range = json!({
            "start": { "line": tag.line0, "character": tag.tag_start_col0 },
            "end": { "line": tag.line0, "character": tag.id_end_col0 },
        });

        match tag.kind {
            CodeSpecTagKind::Trace => {
                let title = format!(
                    "{} {} — {}",
                    verify_icon(spec.verify_state),
                    spec.id,
                    truncate_chars(&spec.title, 56)
                );
                let target_loc = if let Some(sp) = symbols.spec_defs.get(&tag.spec_id) {
                    Some((
                        path_to_uri_fn(&canon_or_keep(&sp.file)),
                        sp.line.saturating_sub(1),
                        sp.col.saturating_sub(1),
                    ))
                } else {
                    spec.source_ref
                        .as_ref()
                        .and_then(|sr| sr.fs_path.as_ref().map(|p| (sr, p)))
                        .map(|(sr, p)| {
                            (
                                path_to_uri_fn(&canon_or_keep(p)),
                                sr.line.unwrap_or(1).saturating_sub(1),
                                0usize,
                            )
                        })
                };

                let command = if let Some((t_uri, t_line0, t_col0)) = target_loc {
                    json!({
                        "title": title,
                        "command": "see4spec.openLocation",
                        "arguments": [t_uri, t_line0, t_col0],
                    })
                } else {
                    json!({
                        "title": title,
                        "command": "",
                    })
                };
                lenses.push(json!({ "range": range, "command": command }));
            }
            CodeSpecTagKind::Def => {
                let n_traces = spec.traces.len();
                let noun = if n_traces == 1 { "test" } else { "tests" };
                let title = match spec.verify_state {
                    VerifyState::Passed => format!("✓ passed · {n_traces} {noun}"),
                    VerifyState::Failed => format!("✗ failed · {n_traces} {noun}"),
                    VerifyState::Linked => format!("● linked · {n_traces} {noun}"),
                    VerifyState::Skipped => format!("⊘ skipped · {n_traces} {noun}"),
                    VerifyState::Untraced => "○ untraced (0 tests)".to_string(),
                };
                let command = if n_traces == 1 {
                    let tr = &spec.traces[0];
                    let test_canon = canon_or_keep(&workspace_root.join(&tr.file));
                    json!({
                        "title": title,
                        "command": "see4spec.openTestLocation",
                        "arguments": [path_to_uri_fn(&test_canon), tr.line.saturating_sub(1), 0],
                    })
                } else if n_traces > 1 {
                    let locs: Vec<Value> = spec
                        .traces
                        .iter()
                        .map(|tr| {
                            let test_canon = canon_or_keep(&workspace_root.join(&tr.file));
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
                        "arguments": [doc_uri, tag.line0, tag.id_start_col0, locs],
                    })
                } else {
                    json!({
                        "title": title,
                        "command": "",
                    })
                };
                lenses.push(json!({ "range": range, "command": command }));
            }
        }
    }

    Value::Array(lenses)
}

pub fn provide_inlay_hints_for_source(
    graph: &CompiledGraph,
    source: &str,
    ext: &str,
    start_line0: usize,
    end_line0: usize,
) -> Value {
    let mut hints = Vec::new();
    for tag in extract_code_spec_tags(source, ext) {
        if tag.kind != CodeSpecTagKind::Trace || tag.line0 < start_line0 || tag.line0 > end_line0 {
            continue;
        }
        let Some(spec) = graph.specs.get(&tag.spec_id) else {
            continue;
        };
        hints.push(json!({
            "position": { "line": tag.line0, "character": tag.id_end_col0 },
            "label": format!(" — {}", truncate_chars(&spec.title, 52)),
            "kind": 1,
            "paddingLeft": true,
            "tooltip": format!("{} · {}", spec.target.id, verify_label(spec.verify_state)),
        }));
    }
    Value::Array(hints)
}

pub fn collect_spec_references(
    graph: &CompiledGraph,
    symbols: &SymbolIndex,
    spec_id: &str,
    include_decl: bool,
    workspace_root: &Path,
    overlays: &HashMap<PathBuf, String>,
    path_to_uri_fn: fn(&Path) -> String,
) -> Vec<Value> {
    let mut locs = Vec::new();
    let mut seen: HashSet<(String, usize, usize, usize)> = HashSet::new();

    if include_decl {
        if let Some(sp) = symbols.spec_defs.get(spec_id) {
            let uri = path_to_uri_fn(&canon_or_keep(&sp.file));
            let l0 = sp.line.saturating_sub(1);
            let sc = sp.col.saturating_sub(1);
            push_unique_loc(&mut locs, &mut seen, uri, l0, sc, sc + sp.len);
        }
        if let Some(fs_path) = graph
            .specs
            .get(spec_id)
            .and_then(|s| s.source_ref.as_ref())
            .and_then(|sr| sr.fs_path.as_ref())
        {
            if let Some(ext) = fs_path.extension().and_then(|e| e.to_str()) {
                if is_supported_source_ext(ext) {
                    if let Some(src) = read_text(fs_path, overlays) {
                        let uri = path_to_uri_fn(&canon_or_keep(fs_path));
                        for tag in extract_code_spec_tags(&src, ext) {
                            if tag.kind == CodeSpecTagKind::Def && tag.spec_id == spec_id {
                                push_unique_loc(
                                    &mut locs,
                                    &mut seen,
                                    uri.clone(),
                                    tag.line0,
                                    tag.id_start_col0,
                                    tag.id_end_col0,
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    if let Some(spec) = graph.specs.get(spec_id) {
        let mut trace_files: HashSet<PathBuf> = HashSet::new();
        for tr in &spec.traces {
            let abs = canon_or_keep(&workspace_root.join(&tr.file));
            let uri = path_to_uri_fn(&abs);
            let mut matched_precise = false;
            if trace_files.insert(abs.clone()) {
                if let (Some(ext), Some(src)) = (
                    abs.extension().and_then(|e| e.to_str()),
                    read_text(&abs, overlays),
                ) {
                    for tag in extract_code_spec_tags(&src, ext) {
                        if tag.kind == CodeSpecTagKind::Trace && tag.spec_id == spec_id {
                            push_unique_loc(
                                &mut locs,
                                &mut seen,
                                uri.clone(),
                                tag.line0,
                                tag.id_start_col0,
                                tag.id_end_col0,
                            );
                            matched_precise = true;
                        }
                    }
                }
            }
            if !matched_precise && tr.line > 0 {
                let l0 = tr.line.saturating_sub(1);
                let already_on_line = seen.iter().any(|(u, ln, _, _)| u == &uri && *ln == l0);
                if !already_on_line {
                    push_unique_loc(&mut locs, &mut seen, uri, l0, 0, 0);
                }
            }
        }
    }

    locs
}

fn push_unique_loc(
    locs: &mut Vec<Value>,
    seen: &mut HashSet<(String, usize, usize, usize)>,
    uri: String,
    line0: usize,
    sc: usize,
    ec: usize,
) {
    if seen.insert((uri.clone(), line0, sc, ec)) {
        locs.push(json!({
            "uri": uri,
            "range": {
                "start": { "line": line0, "character": sc },
                "end": { "line": line0, "character": ec },
            }
        }));
    }
}

fn is_valid_spec_id(s: &str) -> bool {
    !s.is_empty()
        && !s.starts_with('.')
        && !s.ends_with('.')
        && !s.contains("..")
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

pub fn plan_spec_rename(
    graph: &CompiledGraph,
    symbols: &SymbolIndex,
    old_spec_id: &str,
    new_name: &str,
    workspace_root: &Path,
    overlays: &HashMap<PathBuf, String>,
) -> Result<Vec<TextEditPlan>, String> {
    let trimmed = new_name.trim();
    if !is_valid_spec_id(trimmed) {
        return Err(format!("Invalid spec identifier `{trimmed}`"));
    }
    if trimmed == old_spec_id {
        return Ok(Vec::new());
    }
    if graph.specs.contains_key(trimmed) || symbols.spec_defs.contains_key(trimmed) {
        return Err(format!("Specification `{trimmed}` already exists"));
    }

    let mut edits = Vec::new();
    let mut seen: HashSet<(PathBuf, usize, usize)> = HashSet::new();
    let mut push_edit = |file: PathBuf, line1: usize, col1: usize, len: usize| {
        let canon = canon_or_keep(&file);
        if seen.insert((canon.clone(), line1, col1)) {
            edits.push(TextEditPlan {
                span: SymbolSpan {
                    file: canon,
                    line: line1,
                    col: col1,
                    len,
                },
                new_text: trimmed.to_string(),
            });
        }
    };

    if let Some(sp) = symbols.spec_defs.get(old_spec_id) {
        push_edit(sp.file.clone(), sp.line, sp.col, sp.len);
    }

    if let Some(fs_path) = graph
        .specs
        .get(old_spec_id)
        .and_then(|s| s.source_ref.as_ref())
        .and_then(|sr| sr.fs_path.as_ref())
    {
        if let Some(ext) = fs_path.extension().and_then(|e| e.to_str()) {
            if is_supported_source_ext(ext) {
                if let Some(src) = read_text(fs_path, overlays) {
                    for tag in extract_code_spec_tags(&src, ext) {
                        if tag.kind == CodeSpecTagKind::Def && tag.spec_id == old_spec_id {
                            push_edit(
                                fs_path.to_path_buf(),
                                tag.line0 + 1,
                                tag.id_start_col0 + 1,
                                tag.id_end_col0.saturating_sub(tag.id_start_col0),
                            );
                        }
                    }
                }
            }
        }
    }

    if let Some(spec) = graph.specs.get(old_spec_id) {
        let mut scanned_files: HashSet<PathBuf> = HashSet::new();
        for tr in &spec.traces {
            let abs = canon_or_keep(&workspace_root.join(&tr.file));
            if scanned_files.insert(abs.clone()) {
                if let (Some(ext), Some(src)) = (
                    abs.extension().and_then(|e| e.to_str()),
                    read_text(&abs, overlays),
                ) {
                    for tag in extract_code_spec_tags(&src, ext) {
                        if tag.kind == CodeSpecTagKind::Trace && tag.spec_id == old_spec_id {
                            push_edit(
                                abs.clone(),
                                tag.line0 + 1,
                                tag.id_start_col0 + 1,
                                tag.id_end_col0.saturating_sub(tag.id_start_col0),
                            );
                        }
                    }
                }
            }
        }
    }

    if edits.is_empty() {
        return Err(format!("Spec `{old_spec_id}` has no editable occurrences"));
    }

    Ok(edits)
}
