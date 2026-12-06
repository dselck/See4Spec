use see4spec_core::ir::{
    recompute_verification_rollups, GraphSpec, SpecKind, SpecScenario, SpecSourceRef, SpecStatus,
    SpecTarget, SpecTargetType, VerifyState,
};
use ignore::WalkBuilder;
use regex::Regex;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use tree_sitter::{Node, Parser};

struct ParsedSpecBlock {
    id: String,
    title: String,
    kind: Option<SpecKind>,
    text: Option<String>,
    criteria: Vec<String>,
    scenarios: Vec<SpecScenario>,
    line: usize,
}

/// Hydrates external `spec_ref:` Markdown files (OpenSpec / Spec Kit format)
/// and imports `@spec-def <ID>: <Title>` blocks from source code comments.
pub fn hydrate_and_import_specs(
    graph: &mut see4spec_core::ir::CompiledGraph,
    roots: &[PathBuf],
    workspace_root: &Path,
) -> usize {
    hydrate_and_import_specs_with_overlays(graph, roots, workspace_root, &HashMap::new())
}

/// Overlay-aware variant of [`hydrate_and_import_specs`] for live LSP editing.
pub fn hydrate_and_import_specs_with_overlays(
    graph: &mut see4spec_core::ir::CompiledGraph,
    roots: &[PathBuf],
    workspace_root: &Path,
    overlays: &HashMap<PathBuf, String>,
) -> usize {
    let mut changed = 0usize;

    // 1. Hydrate `spec_ref` Markdown files
    let spec_ids: Vec<String> = graph.specs.keys().cloned().collect();
    for sid in spec_ids {
        let Some(sr) = graph.specs.get(&sid).and_then(|s| s.source_ref.clone()) else {
            continue;
        };
        let Some(fs_path) = sr.fs_path.as_ref() else {
            continue;
        };
        if !fs_path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("md") || e.eq_ignore_ascii_case("markdown"))
        {
            continue;
        }
        let canon_fs = fs::canonicalize(fs_path).unwrap_or_else(|_| fs_path.clone());
        let Ok(raw) = overlays
            .get(&canon_fs)
            .or_else(|| overlays.get(fs_path))
            .cloned()
            .ok_or(())
            .or_else(|_| fs::read_to_string(&canon_fs))
        else {
            continue;
        };
        let slice = if let Some(sec) = &sr.section {
            extract_markdown_section(&raw, sec).unwrap_or(raw.as_str())
        } else {
            raw.as_str()
        };
        let (text, criteria, scenarios) = parse_openspec_markdown(slice);
        if let Some(spec) = graph.specs.get_mut(&sid) {
            if spec.text.is_none() && text.is_some() {
                spec.text = text;
                changed += 1;
            }
            if spec.criteria.is_none() && !criteria.is_empty() {
                spec.criteria = Some(criteria);
                changed += 1;
            }
            if spec.scenarios.is_none() && !scenarios.is_empty() {
                spec.scenarios = Some(scenarios);
                changed += 1;
            }
        }
    }

    // 2. Scan source roots for `@spec-def <ID>: <Title>` blocks in code comments
    let canon_ws = fs::canonicalize(workspace_root).unwrap_or_else(|_| workspace_root.to_path_buf());
    let canon_roots: Vec<PathBuf> = roots
        .iter()
        .map(|r| fs::canonicalize(r).unwrap_or_else(|_| r.clone()))
        .collect();
    let mut seen_files = HashSet::new();

    let mut import_source_file = |canon: &Path, ext: &str, src: &str| {
        let rel = canon
            .strip_prefix(&canon_ws)
            .or_else(|_| canon.strip_prefix(workspace_root))
            .unwrap_or(canon)
            .to_string_lossy()
            .replace('\\', "/");

        let blocks = extract_spec_def_blocks(src, ext);
        for blk in blocks {
            if let Some(existing) = graph.specs.get_mut(&blk.id) {
                if existing.text.is_none() && blk.text.is_some() {
                    existing.text = blk.text;
                }
                if existing.criteria.is_none() && !blk.criteria.is_empty() {
                    existing.criteria = Some(blk.criteria);
                }
                if existing.scenarios.is_none() && !blk.scenarios.is_empty() {
                    existing.scenarios = Some(blk.scenarios);
                }
                if existing.source_ref.is_none() {
                    existing.source_ref = Some(SpecSourceRef {
                        path: rel.clone(),
                        line: Some(blk.line),
                        section: None,
                        symbol: None,
                        fs_path: Some(canon.to_path_buf()),
                    });
                }
                changed += 1;
            } else if let Some(target_node_id) = find_owning_node_for_path(graph, &rel) {
                let level = graph.nodes[&target_node_id].kind.as_spec_level();
                let new_spec = GraphSpec {
                    id: blk.id.clone(),
                    title: blk.title,
                    kind: blk.kind.unwrap_or(SpecKind::Functional),
                    status: SpecStatus::Accepted,
                    level,
                    target: SpecTarget {
                        r#type: SpecTargetType::Node,
                        id: target_node_id.clone(),
                    },
                    text: blk.text,
                    criteria: if blk.criteria.is_empty() {
                        None
                    } else {
                        Some(blk.criteria)
                    },
                    scenarios: if blk.scenarios.is_empty() {
                        None
                    } else {
                        Some(blk.scenarios)
                    },
                    doc_ids: Vec::new(),
                    source_ref: Some(SpecSourceRef {
                        path: rel.clone(),
                        line: Some(blk.line),
                        section: None,
                        symbol: None,
                        fs_path: Some(canon.to_path_buf()),
                    }),
                    traces: Vec::new(),
                    verify_state: VerifyState::Untraced,
                };
                graph.specs.insert(blk.id.clone(), new_spec);
                if let Some(node) = graph.nodes.get_mut(&target_node_id) {
                    if !node.spec_ids.contains(&blk.id) {
                        node.spec_ids.push(blk.id.clone());
                    }
                }
                changed += 1;
            }
        }
    };

    let is_spec_def_ext = |ext: &str| {
        matches!(
            ext.to_ascii_lowercase().as_str(),
            "rs" | "ts" | "tsx" | "js" | "mjs" | "jsx" | "py" | "go"
        )
    };

    for root in roots {
        if !root.exists() {
            continue;
        }
        for entry in WalkBuilder::new(root).build().flatten() {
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
            if !is_spec_def_ext(ext) {
                continue;
            }
            let src = if let Some(ov) = overlays.get(&canon).or_else(|| overlays.get(path)) {
                ov.clone()
            } else if let Ok(disk) = fs::read_to_string(&canon) {
                disk
            } else {
                continue;
            };
            import_source_file(&canon, ext, &src);
        }
    }

    // Also include unsaved overlays for files not yet on disk under any source root
    for (ov_path, src) in overlays {
        let canon = fs::canonicalize(ov_path).unwrap_or_else(|_| ov_path.clone());
        if !seen_files.insert(canon.clone()) {
            continue;
        }
        let Some(ext) = canon.extension().and_then(|e| e.to_str()) else {
            continue;
        };
        if !is_spec_def_ext(ext) {
            continue;
        }
        if !canon_roots.iter().any(|r| canon.starts_with(r)) {
            continue;
        }
        import_source_file(&canon, ext, src);
    }

    if changed > 0 {
        recompute_verification_rollups(graph);
    }

    changed
}

pub fn find_owning_node_for_path(
    graph: &see4spec_core::ir::CompiledGraph,
    rel_path: &str,
) -> Option<String> {
    let mut best: Option<(usize, String)> = None;
    for node in graph.nodes.values() {
        let Some(sources) = &node.source else {
            continue;
        };
        for src in sources {
            let norm = src.trim_end_matches('/');
            if rel_path == norm || rel_path.starts_with(&format!("{norm}/")) {
                let score = norm.len();
                if best.as_ref().is_none_or(|(b, _)| score > *b) {
                    best = Some((score, node.id.clone()));
                }
            }
        }
    }
    best.map(|(_, id)| id)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarkdownHeading {
    pub slug: String,
    pub title: String,
    pub line: usize, // 1-based
    pub level: usize,
}

pub fn list_markdown_headings(md: &str) -> Vec<MarkdownHeading> {
    let mut out = Vec::new();
    let mut in_fence = false;
    for (idx, raw) in md.lines().enumerate() {
        let trimmed = raw.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence || !trimmed.starts_with('#') {
            continue;
        }
        let hashes = trimmed.chars().take_while(|&c| c == '#').count();
        if hashes == 0 || hashes > 6 {
            continue;
        }
        let rest = &trimmed[hashes..];
        if !rest.starts_with(' ') && !rest.starts_with('\t') {
            continue;
        }
        let title = rest.trim().trim_end_matches('#').trim().to_string();
        if title.is_empty() {
            continue;
        }
        let slug = heading_slug(&title);
        if !slug.is_empty() {
            out.push(MarkdownHeading {
                slug,
                title,
                line: idx + 1,
                level: hashes,
            });
        }
    }
    out
}

fn heading_slug(s: &str) -> String {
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

fn extract_markdown_section<'a>(md: &'a str, target_section: &str) -> Option<&'a str> {
    let want_slug = heading_slug(target_section);
    let mut start_offset: Option<usize> = None;
    let mut start_level: usize = 0;
    let mut offset = 0usize;

    for line in md.split_inclusive('\n') {
        let trimmed = line.trim_start();
        if trimmed.starts_with('#') {
            let hashes = trimmed.chars().take_while(|&c| c == '#').count();
            let title = trimmed[hashes..].trim();
            if let Some(st) = start_offset {
                if hashes <= start_level {
                    return Some(&md[st..offset]);
                }
            } else if heading_slug(title) == want_slug || title.eq_ignore_ascii_case(target_section)
            {
                start_offset = Some(offset + line.len());
                start_level = hashes;
            }
        }
        offset += line.len();
    }

    start_offset.map(|st| &md[st..])
}

fn parse_openspec_markdown(md: &str) -> (Option<String>, Vec<String>, Vec<SpecScenario>) {
    let mut narrative = Vec::new();
    let mut criteria = Vec::new();
    let mut scenarios = Vec::new();

    let mut current_scenario: Option<SpecScenario> = None;
    let mut last_clause: Option<&'static str> = None;

    for raw_line in md.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }

        if let Some(rest) = strip_heading_prefix(line) {
            if let Some(sc_name) = rest
                .strip_prefix("Scenario:")
                .or_else(|| rest.strip_prefix("scenario:"))
            {
                if let Some(prev) = current_scenario.take() {
                    if !prev.then.is_empty() {
                        scenarios.push(prev);
                    }
                }
                current_scenario = Some(SpecScenario {
                    name: sc_name.trim().to_string(),
                    given: None,
                    when: None,
                    then: Vec::new(),
                });
                last_clause = None;
                continue;
            }
        }

        let bullet = line
            .strip_prefix("- ")
            .or_else(|| line.strip_prefix("* "))
            .map(|s| s.trim());

        if let Some(sc) = current_scenario.as_mut() {
            if let Some(b) = bullet {
                let clean = b.replace("**", "");
                let upper = clean.to_ascii_uppercase();
                if let Some(rest) = strip_kw(&clean, &upper, "GIVEN") {
                    sc.given.get_or_insert_with(Vec::new).push(rest);
                    last_clause = Some("GIVEN");
                } else if let Some(rest) = strip_kw(&clean, &upper, "WHEN") {
                    sc.when = Some(rest);
                    last_clause = Some("WHEN");
                } else if let Some(rest) = strip_kw(&clean, &upper, "THEN") {
                    sc.then.push(rest);
                    last_clause = Some("THEN");
                } else if let Some(rest) = strip_kw(&clean, &upper, "AND") {
                    match last_clause {
                        Some("GIVEN") => sc.given.get_or_insert_with(Vec::new).push(rest),
                        Some("WHEN") => {
                            let merged = match &sc.when {
                                Some(w) => format!("{w}; {rest}"),
                                None => rest,
                            };
                            sc.when = Some(merged);
                        }
                        _ => sc.then.push(rest),
                    }
                } else {
                    sc.then.push(clean);
                }
                continue;
            }
        } else if let Some(b) = bullet {
            criteria.push(b.to_string());
        } else if !line.starts_with('#') {
            narrative.push(line.to_string());
        }
    }

    if let Some(prev) = current_scenario {
        if !prev.then.is_empty() {
            scenarios.push(prev);
        }
    }

    let text = if narrative.is_empty() {
        None
    } else {
        Some(narrative.join(" "))
    };
    (text, criteria, scenarios)
}

fn strip_heading_prefix(line: &str) -> Option<&str> {
    if !line.starts_with('#') {
        return None;
    }
    let hashes = line.chars().take_while(|&c| c == '#').count();
    Some(line[hashes..].trim())
}

fn strip_kw(orig: &str, upper: &str, kw: &str) -> Option<String> {
    if upper.starts_with(kw) {
        let rest = &orig[kw.len()..];
        if rest.is_empty() || rest.starts_with(' ') || rest.starts_with(':') {
            return Some(rest.trim_start_matches([':', ' ']).trim().to_string());
        }
    }
    None
}

fn extract_spec_def_blocks(src: &str, ext: &str) -> Vec<ParsedSpecBlock> {
    let mut parser = Parser::new();
    let lang = match ext.to_ascii_lowercase().as_str() {
        "rs" => tree_sitter_rust::LANGUAGE.into(),
        "ts" | "mts" | "js" | "mjs" => tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
        "tsx" | "jsx" => tree_sitter_typescript::LANGUAGE_TSX.into(),
        "py" => tree_sitter_python::LANGUAGE.into(),
        "go" => tree_sitter_go::LANGUAGE.into(),
        _ => return Vec::new(),
    };
    if parser.set_language(&lang).is_err() {
        return Vec::new();
    }
    let Some(tree) = parser.parse(src, None) else {
        return Vec::new();
    };

    let bytes = src.as_bytes();
    let mut comments: Vec<(usize, String)> = Vec::new();
    collect_comments(tree.root_node(), bytes, &mut comments);
    comments.sort_by_key(|(line, _)| *line);

    // Group contiguous comment lines into blocks
    let mut blocks: Vec<(usize, Vec<String>)> = Vec::new();
    for (line, raw_text) in comments {
        for (offset, subline) in raw_text.lines().enumerate() {
            let lno = line + offset;
            let cleaned = clean_comment_line(subline);
            if let Some((last_start, ref mut lines)) = blocks.last_mut() {
                if lno <= *last_start + lines.len() + 1 {
                    lines.push(cleaned);
                    continue;
                }
            }
            blocks.push((lno, vec![cleaned]));
        }
    }

    let head_re = Regex::new(r"^@spec-def\s+([A-Za-z0-9][A-Za-z0-9_.:-]*)\s*:\s*(.+)$").unwrap();
    let mut parsed = Vec::new();

    for (start_line, lines) in blocks {
        let Some(first_idx) = lines.iter().position(|l| head_re.is_match(l.trim())) else {
            continue;
        };
        let Some(cap) = head_re.captures(lines[first_idx].trim()) else {
            continue;
        };
        let id = cap[1].to_string();
        let title = cap[2].trim().to_string();

        let mut kind = None;
        let mut given = Vec::new();
        let mut when = None;
        let mut then = Vec::new();
        let mut plain = Vec::new();

        for l in &lines[first_idx + 1..] {
            let t = l.trim();
            if t.is_empty() {
                continue;
            }
            if head_re.is_match(t) {
                break;
            }
            let upper = t.to_ascii_uppercase();
            if let Some(k) = strip_kw(t, &upper, "KIND") {
                kind = SpecKind::parse(&k);
            } else if let Some(g) = strip_kw(t, &upper, "GIVEN") {
                given.push(g);
            } else if let Some(w) = strip_kw(t, &upper, "WHEN") {
                when = Some(w);
            } else if let Some(th) = strip_kw(t, &upper, "THEN") {
                then.push(th);
            } else {
                plain.push(t.to_string());
            }
        }

        let scenarios = if !then.is_empty() {
            vec![SpecScenario {
                name: title.clone(),
                given: if given.is_empty() { None } else { Some(given) },
                when,
                then,
            }]
        } else {
            Vec::new()
        };

        let text = if plain.is_empty() {
            None
        } else {
            Some(plain.join(" "))
        };

        parsed.push(ParsedSpecBlock {
            id,
            title,
            kind,
            text,
            criteria: Vec::new(),
            scenarios,
            line: start_line + first_idx,
        });
    }

    parsed
}

fn collect_comments(root: Node, bytes: &[u8], out: &mut Vec<(usize, String)>) {
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        if matches!(node.kind(), "line_comment" | "block_comment" | "comment") {
            if let Ok(txt) = node.utf8_text(bytes) {
                out.push((node.start_position().row + 1, txt.to_string()));
            }
        }
        for i in (0..node.child_count()).rev() {
            if let Some(ch) = node.child(i) {
                stack.push(ch);
            }
        }
    }
}

fn clean_comment_line(line: &str) -> String {
    let t = line.trim();
    let stripped = t
        .strip_prefix("///")
        .or_else(|| t.strip_prefix("//"))
        .or_else(|| t.strip_prefix("/*"))
        .or_else(|| t.strip_prefix('*'))
        .or_else(|| t.strip_prefix('#'))
        .unwrap_or(t);
    stripped.trim_end_matches("*/").trim().to_string()
}
