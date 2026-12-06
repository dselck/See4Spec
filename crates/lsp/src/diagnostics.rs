use crate::schema_meta::allowed_child_kinds;
use see4spec_core::ir::{CompiledGraph, NodeKind, SpecStatus, VerifyState};
use see4spec_core::loader::LoadDiagnostic;
use see4spec_core::symbols::{FileRefKind, SymbolIndex};
use see4spec_core::validate::{Diagnostic, DiagnosticSeverity};
use see4spec_trace::{list_markdown_headings, TraceScanReport};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct LintConfig {
    pub check_traces: bool,
    pub warn_unimported_files: bool,
    pub warn_untraced_accepted: bool,
}

pub fn compute_token_range(source: &str, line1: usize, col1: usize) -> (usize, usize, usize) {
    let line0 = line1.saturating_sub(1);
    let start_char0 = col1.saturating_sub(1);
    let Some(line_str) = source.lines().nth(line0) else {
        return (line0, start_char0, start_char0 + 1);
    };
    let chars: Vec<char> = line_str.chars().collect();
    if start_char0 >= chars.len() {
        return (line0, start_char0, start_char0 + 1);
    }

    let first = chars[start_char0];
    if first == '"' || first == '\'' {
        let quote = first;
        let mut idx = start_char0 + 1;
        let mut escaped = false;
        while idx < chars.len() {
            let c = chars[idx];
            if quote == '"' && escaped {
                escaped = false;
            } else if quote == '"' && c == '\\' {
                escaped = true;
            } else if c == quote {
                idx += 1;
                break;
            }
            idx += 1;
        }
        return (line0, start_char0, idx.max(start_char0 + 1));
    }

    let rest: String = chars[start_char0..].iter().collect();
    let is_path_like = rest.starts_with("./")
        || rest.starts_with("../")
        || rest.starts_with('/')
        || rest.contains('/');

    let mut idx = start_char0;
    while idx < chars.len() {
        let c = chars[idx];
        let stop = c.is_whitespace()
            || matches!(c, ':' | ',' | ']' | '}' | '[' | '{')
            || (c == '#' && !is_path_like);
        if stop {
            break;
        }
        idx += 1;
    }

    (line0, start_char0, idx.max(start_char0 + 1))
}

fn read_source_cached(
    file: &Path,
    overlays: &HashMap<PathBuf, String>,
    disk_cache: &mut HashMap<PathBuf, String>,
) -> String {
    let canon = fs::canonicalize(file).unwrap_or_else(|_| file.to_path_buf());
    if let Some(s) = overlays.get(&canon).or_else(|| overlays.get(file)) {
        return s.clone();
    }
    if let Some(s) = disk_cache.get(&canon) {
        return s.clone();
    }
    let text = fs::read_to_string(&canon).unwrap_or_default();
    disk_cache.insert(canon, text.clone());
    text
}

fn lsp_range_json(line0: usize, start_char0: usize, end_char0: usize) -> Value {
    json!({
        "start": { "line": line0, "character": start_char0 },
        "end": { "line": line0, "character": end_char0 },
    })
}

fn extract_backticked(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(open) = rest.find('`') {
        let after = &rest[open + 1..];
        if let Some(close) = after.find('`') {
            out.push(&after[..close]);
            rest = &after[close + 1..];
        } else {
            break;
        }
    }
    out
}

fn parse_expected_one_of(help: Option<&str>) -> Vec<String> {
    let Some(h) = help else {
        return Vec::new();
    };
    if let Some(idx) = h.find("Expected one of:") {
        let tail = h[idx + "Expected one of:".len()..].trim();
        return tail
            .trim_end_matches('.')
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
    }
    if let Some(idx) = h.find("Allowed keys:") {
        let tail = h[idx + "Allowed keys:".len()..].trim();
        return tail
            .trim_end_matches('.')
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
    }
    Vec::new()
}

pub fn load_diag_to_lsp(
    d: &LoadDiagnostic,
    overlays: &HashMap<PathBuf, String>,
    disk_cache: &mut HashMap<PathBuf, String>,
    path_to_uri_fn: fn(&Path) -> String,
) -> (String, Value) {
    let canon = fs::canonicalize(&d.span.file).unwrap_or_else(|_| d.span.file.clone());
    let uri = path_to_uri_fn(&canon);
    let src = read_source_cached(&canon, overlays, disk_cache);
    let (line0, start_c, end_c) = compute_token_range(&src, d.span.line, d.span.col);

    let mut msg = d.message.clone();
    if let Some(help) = &d.help {
        msg.push_str(&format!("\nHelp: {help}"));
    }

    let tokens = extract_backticked(&d.message);
    let data = if d.code == "E000" && d.message.starts_with("Unknown field `") {
        let allowed = parse_expected_one_of(d.help.as_deref());
        tokens.first().map(|bad| {
            json!({
                "kind": "unknown_key",
                "bad": bad,
                "allowed": allowed,
            })
        })
    } else if d.code == "E000" && d.message.starts_with("Expected YAML list for ") {
        d.help
            .as_deref()
            .and_then(|h| extract_backticked(h).first().copied())
            .and_then(|ex| ex.strip_prefix('[').and_then(|s| s.strip_suffix(']')))
            .map(|scalar| {
                json!({
                    "kind": "scalar_for_list",
                    "value": scalar,
                })
            })
    } else if d.code == "E001" && d.message.starts_with("Missing imported file `") {
        tokens.first().map(|raw_path| {
            let parent = canon.parent().unwrap_or_else(|| Path::new("."));
            let target = parent.join(raw_path);
            json!({
                "kind": "missing_file",
                "refKind": "import",
                "rawPath": raw_path,
                "resolvedPath": target.to_string_lossy(),
            })
        })
    } else {
        None
    };

    let mut diag = json!({
        "range": lsp_range_json(line0, start_c, end_c),
        "severity": 1,
        "code": d.code,
        "source": "see4spec",
        "message": msg,
    });
    if let Some(dt) = data {
        diag["data"] = dt;
    }
    (uri, diag)
}

pub fn compile_diag_to_lsp(
    d: &Diagnostic,
    graph: &CompiledGraph,
    overlays: &HashMap<PathBuf, String>,
    disk_cache: &mut HashMap<PathBuf, String>,
    path_to_uri_fn: fn(&Path) -> String,
) -> (String, Value) {
    let canon = fs::canonicalize(&d.span.file).unwrap_or_else(|_| d.span.file.clone());
    let uri = path_to_uri_fn(&canon);
    let src = read_source_cached(&canon, overlays, disk_cache);
    let (line0, start_c, end_c) = compute_token_range(&src, d.span.line, d.span.col);
    let sev = match d.severity {
        DiagnosticSeverity::Error => 1,
        DiagnosticSeverity::Warning => 2,
    };

    let mut msg = d.message.clone();
    if let Some(help) = &d.help {
        msg.push_str(&format!("\nHelp: {help}"));
    }

    let tokens = extract_backticked(&d.message);
    let data = match d.code {
        "E001" => {
            let resolved = d
                .help
                .as_deref()
                .and_then(|h| extract_backticked(h).first().map(|s| s.to_string()))
                .or_else(|| {
                    tokens.first().map(|raw| {
                        canon
                            .parent()
                            .unwrap_or_else(|| Path::new("."))
                            .join(raw)
                            .to_string_lossy()
                            .to_string()
                    })
                });
            let ref_kind = if d.message.contains(" doc ") {
                "doc"
            } else if d.message.contains(" contract ") {
                "contract"
            } else if d.message.contains(" spec_ref ") {
                "spec_ref"
            } else {
                "import"
            };
            tokens.first().zip(resolved).map(|(raw, res)| {
                json!({
                    "kind": "missing_file",
                    "refKind": ref_kind,
                    "rawPath": raw,
                    "resolvedPath": res,
                })
            })
        }
        "E004" => tokens.last().map(|target| {
            json!({
                "kind": "unknown_node",
                "target": target,
            })
        }),
        "E005" => {
            if d.message.starts_with("Invalid C4 node kind `") {
                tokens.first().map(|bad| {
                    json!({
                        "kind": "invalid_c4_kind",
                        "bad": bad,
                        "allowed": parse_expected_one_of(d.help.as_deref()),
                    })
                })
            } else if d.message.starts_with("Invalid C4 nesting:") && tokens.len() >= 2 {
                let parent_lower = tokens[0].to_ascii_lowercase();
                let bad_lower = tokens[1].to_ascii_lowercase();
                let allowed: Vec<&str> = allowed_child_kinds(Some(&parent_lower))
                    .iter()
                    .map(|e| e.value)
                    .collect();
                Some(json!({
                    "kind": "invalid_c4_kind",
                    "bad": bad_lower,
                    "allowed": allowed,
                }))
            } else {
                None
            }
        }
        "E006" => tokens.first().map(|bad| {
            json!({
                "kind": "invalid_enum",
                "bad": bad,
                "allowed": parse_expected_one_of(d.help.as_deref()),
            })
        }),
        "W001" => {
            // Format: Flow `<flow_id>` step <1-based> (`<from> -> <to>`) has no matching ...
            let flow_id = tokens.first().copied();
            let step_arrow = tokens.get(1).copied();
            let step_idx0 = d
                .message
                .split(" step ")
                .nth(1)
                .and_then(|s| s.split_whitespace().next())
                .and_then(|n| n.parse::<usize>().ok())
                .map(|n| n.saturating_sub(1));
            step_arrow.and_then(|arrow| arrow.split_once(" -> ")).map(|(from, to)| {
                let label = flow_id
                    .and_then(|fid| graph.flows.get(fid))
                    .and_then(|f| step_idx0.and_then(|i| f.steps.get(i)))
                    .map(|st| st.label.clone())
                    .unwrap_or_else(|| "Calls".to_string());
                json!({
                    "kind": "missing_flow_edge",
                    "from": from,
                    "to": to,
                    "label": label,
                })
            })
        }
        "W002" => tokens.first().map(|spec_id| {
            json!({
                "kind": "empty_spec",
                "specId": spec_id,
            })
        }),
        _ => None,
    };

    let mut diag = json!({
        "range": lsp_range_json(line0, start_c, end_c),
        "severity": sev,
        "code": d.code,
        "source": "see4spec",
        "message": msg,
    });
    if let Some(dt) = data {
        diag["data"] = dt;
    }
    (uri, diag)
}

#[allow(clippy::too_many_arguments)]
pub fn collect_see4spec_lints(
    graph: &CompiledGraph,
    symbols: &SymbolIndex,
    trace_report: &TraceScanReport,
    watched_paths: &[PathBuf],
    entry: &Path,
    workspace_root: &Path,
    overlays: &HashMap<PathBuf, String>,
    lint_cfg: &LintConfig,
    find_spec_tag_cols_fn: fn(&str, &str) -> Vec<usize>,
    path_to_uri_fn: fn(&Path) -> String,
    per_uri: &mut BTreeMap<String, Vec<Value>>,
) {
    let mut disk_cache: HashMap<PathBuf, String> = HashMap::new();

    // 1. T001: Dangling `@spec <ID>` references in code/test files
    if lint_cfg.check_traces {
        for d in &trace_report.dangling {
            let abs = fs::canonicalize(workspace_root.join(&d.file))
                .unwrap_or_else(|_| workspace_root.join(&d.file));
            let uri = path_to_uri_fn(&abs);
            let src = read_source_cached(&abs, overlays, &mut disk_cache);
            let line0 = d.line.saturating_sub(1);
            let col1 = if d.col > 0 {
                d.col
            } else {
                src.lines()
                    .nth(line0)
                    .and_then(|line_text| {
                        find_spec_tag_cols_fn(line_text, &d.spec_id).into_iter().next()
                    })
                    .unwrap_or(1)
            };
            let start_c = col1.saturating_sub(1);
            let end_c = start_c + d.spec_id.chars().count().max(1);
            per_uri.entry(uri).or_default().push(json!({
                "range": lsp_range_json(line0, start_c, end_c),
                "severity": 1,
                "code": "T001",
                "source": "see4spec",
                "message": format!("Dangling `@spec {}` in `{}:{}` ({}) — specification ID does not exist", d.spec_id, d.file, d.line, d.symbol),
                "data": {
                    "kind": "dangling_spec",
                    "specId": d.spec_id,
                },
            }));
        }
    }

    // 2. W003: Unresolved `#section-slug` anchors in `spec_ref`
    for spec in graph.specs.values() {
        let Some(sr) = &spec.source_ref else {
            continue;
        };
        let (Some(fs_path), Some(section)) = (&sr.fs_path, &sr.section) else {
            continue;
        };
        let is_md = fs_path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("md") || e.eq_ignore_ascii_case("markdown"));
        if !is_md {
            continue;
        }
        let Ok(md_raw) = fs::read_to_string(fs_path) else {
            continue;
        };
        let headings = list_markdown_headings(&md_raw);
        let want_slug = section_slug(section);
        let matched = headings
            .iter()
            .any(|h| h.slug == want_slug || h.title.eq_ignore_ascii_case(section));
        if !matched {
            let candidates: Vec<String> = headings.into_iter().map(|h| h.slug).collect();
            let fr_span = symbols
                .file_refs
                .iter()
                .find(|fr| fr.kind == FileRefKind::SpecRef && paths_match(&fr.target, fs_path));
            if let Some(fr) = fr_span {
                let canon = fs::canonicalize(&fr.span.file).unwrap_or_else(|_| fr.span.file.clone());
                let uri = path_to_uri_fn(&canon);
                let line0 = fr.span.line.saturating_sub(1);
                let (start_c, end_c, has_fragment) = if let Some(hash_idx) = fr.raw_path.find('#') {
                    let hash_chars = fr.raw_path[..hash_idx].chars().count();
                    let base = fr.span.col.saturating_sub(1);
                    (
                        base + hash_chars + 1,
                        base + fr.span.len.max(hash_chars + 2),
                        true,
                    )
                } else {
                    let base = fr.span.col.saturating_sub(1);
                    (base, base + fr.span.len.max(1), false)
                };
                per_uri.entry(uri).or_default().push(json!({
                    "range": lsp_range_json(line0, start_c, end_c.max(start_c + 1)),
                    "severity": 2,
                    "code": "W003",
                    "source": "see4spec",
                    "message": format!(
                        "Specification `{}` references missing Markdown section `#{}` in `{}`",
                        spec.id, section, sr.path
                    ),
                    "data": {
                        "kind": "invalid_anchor",
                        "bad": section,
                        "hasFragment": has_fragment,
                        "candidates": candidates,
                    },
                }));
            }
        }
    }

    // 3. W004: Open YAML files inside `arch/` that are not imported by `arch/index.yaml`
    if lint_cfg.warn_unimported_files {
        let entry_canon = fs::canonicalize(entry).unwrap_or_else(|_| entry.to_path_buf());
        if let Some(arch_dir) = entry_canon.parent() {
            let watched_canon: HashSet<PathBuf> = watched_paths
                .iter()
                .map(|p| fs::canonicalize(p).unwrap_or_else(|_| p.clone()))
                .collect();
            let contracts_dir = arch_dir.join("contracts");
            for (open_path, text) in overlays {
                let canon = fs::canonicalize(open_path).unwrap_or_else(|_| open_path.clone());
                let is_yaml = canon
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("yaml") || e.eq_ignore_ascii_case("yml"));
                if !is_yaml || !canon.starts_with(arch_dir) || watched_canon.contains(&canon) {
                    continue;
                }
                if canon.starts_with(&contracts_dir) {
                    continue;
                }
                let trimmed = text.trim_start();
                if trimmed.starts_with("openapi:") || trimmed.starts_with("asyncapi:") {
                    continue;
                }
                if let Ok(rel) = canon.strip_prefix(arch_dir) {
                    let rel_str = format!("./{}", rel.to_string_lossy().replace('\\', "/"));
                    let first_len = text.lines().next().map(|l| l.chars().count()).unwrap_or(1).max(1);
                    per_uri.entry(path_to_uri_fn(&canon)).or_default().push(json!({
                        "range": lsp_range_json(0, 0, first_len),
                        "severity": 2,
                        "code": "W004",
                        "source": "see4spec",
                        "message": format!(
                            "YAML file `{}` is inside `arch/` but not imported from `{}` (`imports:` is explicit in See4Spec)",
                            rel_str,
                            entry_canon.file_name().and_then(|n| n.to_str()).unwrap_or("index.yaml")
                        ),
                        "data": {
                            "kind": "unimported_file",
                            "relPath": rel_str,
                            "entryPath": entry_canon.to_string_lossy(),
                        },
                    }));
                }
            }
        }
    }

    // 4. W005: Overlapping `source:` paths declared across sibling components
    let mut seen_component_sources: HashMap<String, String> = HashMap::new();
    for node in graph.nodes.values() {
        if node.kind != NodeKind::Component || node.auto_extracted == Some(true) {
            continue;
        }
        let Some(sources) = &node.source else {
            continue;
        };
        for raw_src in sources {
            let norm = raw_src.trim().trim_end_matches('/').replace('\\', "/");
            if norm.is_empty() {
                continue;
            }
            if let Some(prev_node) = seen_component_sources.get(&norm) {
                if prev_node != &node.id {
                    if let Some(def) = symbols.node_defs.get(&node.id) {
                        let canon = fs::canonicalize(&def.span.file)
                            .unwrap_or_else(|_| def.span.file.clone());
                        let line0 = def.span.line.saturating_sub(1);
                        let start_c = def.span.col.saturating_sub(1);
                        let end_c = start_c + def.span.len.max(1);
                        per_uri.entry(path_to_uri_fn(&canon)).or_default().push(json!({
                            "range": lsp_range_json(line0, start_c, end_c),
                            "severity": 2,
                            "code": "W005",
                            "source": "see4spec",
                            "message": format!(
                                "Component `{}` shares identical `source:` path `{}` with `{}` (ambiguous L4 code ownership)",
                                node.id, norm, prev_node
                            ),
                        }));
                    }
                }
            } else {
                seen_component_sources.insert(norm, node.id.clone());
            }
        }
    }

    // 5. I001: Accepted YAML specs with zero `@spec` test traces
    if lint_cfg.check_traces && lint_cfg.warn_untraced_accepted {
        for spec in graph.specs.values() {
            if spec.status == SpecStatus::Accepted && spec.verify_state == VerifyState::Untraced {
                if let Some(sp) = symbols.spec_defs.get(&spec.id) {
                    let canon = fs::canonicalize(&sp.file).unwrap_or_else(|_| sp.file.clone());
                    let line0 = sp.line.saturating_sub(1);
                    let start_c = sp.col.saturating_sub(1);
                    let end_c = start_c + sp.len.max(1);
                    per_uri.entry(path_to_uri_fn(&canon)).or_default().push(json!({
                        "range": lsp_range_json(line0, start_c, end_c),
                        "severity": 3, // Information
                        "code": "I001",
                        "source": "see4spec",
                        "message": format!(
                            "Accepted spec `{}` has no linked `@spec {}` test traces yet (consider `status: draft` or add a traced test)",
                            spec.id, spec.id
                        ),
                        "data": {
                            "kind": "untraced_accepted",
                            "specId": spec.id,
                        },
                    }));
                }
            }
        }
    }
}

fn section_slug(s: &str) -> String {
    let mut out = String::new();
    let mut prev_dash = false;
    for ch in s.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if (ch.is_whitespace() || ch == '-' || ch == '_') && !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    out
}

fn paths_match(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(ca), Ok(cb)) => ca == cb,
        _ => false,
    }
}
