use see4spec_core::symbols::{FileRefKind, SymbolIndex};
use see4spec_trace::list_markdown_headings;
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

fn section_slug(s: &str) -> String {
    let mut out = String::new();
    let mut prev_dash = false;
    for ch in s.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if (ch.is_whitespace() || ch == '-' || ch == '_') && !prev_dash && !out.is_empty()
        {
            out.push('-');
            prev_dash = true;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    out
}

pub fn provide_document_links(
    symbols: &SymbolIndex,
    file_path: &Path,
    text: &str,
    workspace_root: &Path,
    path_to_uri_fn: fn(&Path) -> String,
) -> Value {
    let mut links = Vec::new();

    for fr in &symbols.file_refs {
        if !canonical_match(&fr.span.file, file_path) {
            continue;
        }
        let line0 = fr.span.line.saturating_sub(1);
        let start_c = fr.span.col.saturating_sub(1);
        let end_c = start_c + fr.span.len.max(1);

        let canon = fs::canonicalize(&fr.target).unwrap_or_else(|_| fr.target.clone());
        let mut target_uri = path_to_uri_fn(&canon);
        let mut tooltip = format!("Open {}", fr.raw_path);

        if fr.kind == FileRefKind::SpecRef {
            if let Some((_, slug)) = fr.raw_path.split_once('#') {
                if let Ok(md_raw) = fs::read_to_string(&canon) {
                    let want = section_slug(slug);
                    if let Some(h) = list_markdown_headings(&md_raw)
                        .into_iter()
                        .find(|h| h.slug == want || h.title.eq_ignore_ascii_case(slug.trim()))
                    {
                        target_uri.push_str(&format!("#L{}", h.line));
                        tooltip = format!("Open {} at `{}` (line {})", fr.raw_path, h.title, h.line);
                    }
                }
            }
        }

        links.push(json!({
            "range": {
                "start": { "line": line0, "character": start_c },
                "end": { "line": line0, "character": end_c },
            },
            "target": target_uri,
            "tooltip": tooltip,
        }));
    }

    // Also emit clickable links for existing files declared in `source:` and `roots:`
    scan_source_file_links(text, workspace_root, path_to_uri_fn, &mut links);

    Value::Array(links)
}

fn scan_source_file_links(
    text: &str,
    workspace_root: &Path,
    path_to_uri_fn: fn(&Path) -> String,
    links: &mut Vec<Value>,
) {
    let mut active_list_indent: Option<usize> = None;

    for (line0, raw) in text.lines().enumerate() {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let indent = raw.chars().take_while(|c| *c == ' ').count();

        if let Some(owner_indent) = active_list_indent {
            if indent <= owner_indent && !trimmed.starts_with('-') {
                active_list_indent = None;
            } else if let Some(rest) = trimmed.strip_prefix('-').map(|s| s.trim_start()) {
                let raw_no_comment = rest.split('#').next().unwrap_or(rest).trim();
                let clean = unquote(raw_no_comment);
                if !clean.is_empty() {
                    if let Some(col_byte) = raw.find(clean) {
                        let start_c = raw[..col_byte].chars().count();
                        let end_c = start_c + clean.chars().count();
                        push_if_existing_file(
                            workspace_root,
                            clean,
                            line0,
                            start_c,
                            end_c,
                            path_to_uri_fn,
                            links,
                        );
                    }
                }
                continue;
            }
        }

        for list_key in ["source:", "roots:"] {
            if let Some(after) = trimmed.strip_prefix(list_key) {
                let after_trim = after.trim();
                if after_trim.is_empty() {
                    active_list_indent = Some(indent);
                } else if let Some(inner) = after_trim.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
                    let bracket_byte = raw.find('[').unwrap_or(0);
                    let mut search_from = bracket_byte + 1;
                    for part in inner.split(',') {
                        let clean = unquote(part.trim());
                        if !clean.is_empty() {
                            if let Some(rel) = raw[search_from..].find(clean) {
                                let abs = search_from + rel;
                                let start_c = raw[..abs].chars().count();
                                let end_c = start_c + clean.chars().count();
                                search_from = abs + clean.len();
                                push_if_existing_file(
                                    workspace_root,
                                    clean,
                                    line0,
                                    start_c,
                                    end_c,
                                    path_to_uri_fn,
                                    links,
                                );
                            }
                        }
                    }
                }
                break;
            }
        }
    }
}

fn push_if_existing_file(
    workspace_root: &Path,
    rel_path: &str,
    line0: usize,
    start_c: usize,
    end_c: usize,
    path_to_uri_fn: fn(&Path) -> String,
    links: &mut Vec<Value>,
) {
    let candidate = workspace_root.join(rel_path);
    if let Ok(canon) = fs::canonicalize(&candidate) {
        if canon.is_file() {
            links.push(json!({
                "range": {
                    "start": { "line": line0, "character": start_c },
                    "end": { "line": line0, "character": end_c },
                },
                "target": path_to_uri_fn(&canon),
                "tooltip": format!("Open source file `{rel_path}`"),
            }));
        }
    }
}

fn unquote(s: &str) -> &str {
    if s.len() >= 2
        && ((s.starts_with('"') && s.ends_with('"')) || (s.starts_with('\'') && s.ends_with('\'')))
    {
        &s[1..s.len() - 1]
    } else {
        s
    }
}
