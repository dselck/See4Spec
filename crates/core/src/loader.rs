use crate::ast::{
    ArchFileAst, ContractRefAst, FlowAst, FlowStepAst, InlineUseAst, LoadedFile, LoadedProject,
    NodeAst, ProjectAst, RelationAst, ScenarioAst, SourceConfigAst, SourceSpan, Spanned, SpecAst,
    SpecRefAst, ThemeAst,
};
use marked_yaml::{parse_yaml, types::MarkedMappingNode, LoadError, Node as YamlNode};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct LoadDiagnostic {
    pub code: &'static str,
    pub message: String,
    pub span: SourceSpan,
    pub help: Option<String>,
}

#[derive(Debug, Clone)]
pub struct TolerantLoadResult {
    pub project: Option<LoadedProject>,
    pub diagnostics: Vec<LoadDiagnostic>,
}

pub fn load_project(entry: &Path) -> Result<LoadedProject, Vec<LoadDiagnostic>> {
    load_project_with_overlays(entry, &HashMap::new())
}

pub fn load_project_with_overlays(
    entry: &Path,
    overlays: &HashMap<PathBuf, String>,
) -> Result<LoadedProject, Vec<LoadDiagnostic>> {
    let res = load_project_tolerant(entry, overlays);
    if !res.diagnostics.is_empty() {
        return Err(res.diagnostics);
    }
    res.project.ok_or(res.diagnostics)
}

pub fn load_project_tolerant(
    entry: &Path,
    overlays: &HashMap<PathBuf, String>,
) -> TolerantLoadResult {
    let norm_overlays: HashMap<PathBuf, String> = overlays
        .iter()
        .map(|(k, v)| (canonicalize_or_abs(k).unwrap_or_else(|_| k.clone()), v.clone()))
        .collect();

    let abs_entry = match canonicalize_or_overlay(entry, &norm_overlays) {
        Ok(p) => p,
        Err(msg) => {
            return TolerantLoadResult {
                project: None,
                diagnostics: vec![LoadDiagnostic {
                    code: "E001",
                    message: format!("Cannot open entrypoint `{}`: {}", entry.display(), msg),
                    span: SourceSpan::unknown(entry.to_path_buf()),
                    help: Some("Run `see4spec init` or pass `--entry <path>`.".to_string()),
                }],
            };
        }
    };

    let base_dir = abs_entry
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."));

    let mut stack: Vec<PathBuf> = Vec::new();
    let mut visited: HashSet<PathBuf> = HashSet::new();
    let mut files: Vec<LoadedFile> = Vec::new();
    let mut watched_paths: Vec<PathBuf> = Vec::new();
    let mut diagnostics: Vec<LoadDiagnostic> = Vec::new();

    load_recursive(
        &abs_entry,
        None,
        &norm_overlays,
        &mut stack,
        &mut visited,
        &mut files,
        &mut watched_paths,
        &mut diagnostics,
    );

    let project = if files.is_empty() {
        None
    } else {
        Some(LoadedProject {
            entry: abs_entry,
            files,
            watched_paths,
            base_dir,
        })
    };

    TolerantLoadResult {
        project,
        diagnostics,
    }
}

fn canonicalize_or_abs(path: &Path) -> Result<PathBuf, std::io::Error> {
    fs::canonicalize(path)
}

fn canonicalize_or_overlay(
    path: &Path,
    overlays: &HashMap<PathBuf, String>,
) -> Result<PathBuf, std::io::Error> {
    match fs::canonicalize(path) {
        Ok(canon) => Ok(canon),
        Err(err) => {
            if overlays.contains_key(path) {
                Ok(path.to_path_buf())
            } else {
                Err(err)
            }
        }
    }
}

fn load_error_span(err: &LoadError, file: &Path) -> SourceSpan {
    let marker = match err {
        LoadError::TopLevelMustBeMapping(m)
        | LoadError::TopLevelMustBeSequence(m)
        | LoadError::UnexpectedAnchor(m)
        | LoadError::MappingKeyMustBeScalar(m)
        | LoadError::UnexpectedTag(m)
        | LoadError::ScanError(m, _) => Some(*m),
        _ => None,
    };
    match marker {
        Some(m) => SourceSpan {
            file: file.to_path_buf(),
            line: m.line(),
            col: m.column(),
        },
        None => SourceSpan::unknown(file.to_path_buf()),
    }
}

#[allow(clippy::too_many_arguments)]
fn load_recursive(
    path: &Path,
    import_span: Option<SourceSpan>,
    overlays: &HashMap<PathBuf, String>,
    stack: &mut Vec<PathBuf>,
    visited: &mut HashSet<PathBuf>,
    files: &mut Vec<LoadedFile>,
    watched_paths: &mut Vec<PathBuf>,
    diagnostics: &mut Vec<LoadDiagnostic>,
) {
    let canon = match canonicalize_or_overlay(path, overlays) {
        Ok(p) => p,
        Err(err) => {
            diagnostics.push(LoadDiagnostic {
                code: "E001",
                message: format!("Missing imported file `{}`: {}", path.display(), err),
                span: import_span.unwrap_or_else(|| SourceSpan::unknown(path.to_path_buf())),
                help: Some("Verify the relative path under `imports:`.".to_string()),
            });
            return;
        }
    };

    if let Some(cycle_idx) = stack.iter().position(|p| p == &canon) {
        let mut chain: Vec<String> = stack[cycle_idx..]
            .iter()
            .map(|p| p.display().to_string())
            .collect();
        chain.push(canon.display().to_string());
        diagnostics.push(LoadDiagnostic {
            code: "E002",
            message: format!("Circular file import detected: {}", chain.join(" -> ")),
            span: import_span.unwrap_or_else(|| SourceSpan::unknown(canon.clone())),
            help: Some("Break the `imports:` cycle so architecture files form a DAG.".to_string()),
        });
        return;
    }

    if visited.contains(&canon) {
        return;
    }

    let source = match overlays.get(&canon) {
        Some(text) => text.clone(),
        None => match fs::read_to_string(&canon) {
            Ok(s) => s,
            Err(err) => {
                diagnostics.push(LoadDiagnostic {
                    code: "E001",
                    message: format!("Failed to read `{}`: {}", canon.display(), err),
                    span: import_span.unwrap_or_else(|| SourceSpan::unknown(canon)),
                    help: None,
                });
                return;
            }
        },
    };

    let root = match parse_yaml(0, &source) {
        Ok(node) => node,
        Err(err) => {
            diagnostics.push(LoadDiagnostic {
                code: "E000",
                message: format!("YAML syntax error: {err}"),
                span: load_error_span(&err, &canon),
                help: Some("Check YAML indentation and syntax.".to_string()),
            });
            return;
        }
    };

    let Some(ast) = decode_arch_file(&root, &canon, diagnostics) else {
        return;
    };

    stack.push(canon.clone());
    watched_paths.push(canon.clone());

    let parent_dir = canon
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."));

    for imp in &ast.imports {
        let target = parent_dir.join(&imp.value);
        load_recursive(
            &target,
            Some(imp.span.clone()),
            overlays,
            stack,
            visited,
            files,
            watched_paths,
            diagnostics,
        );
    }

    stack.pop();
    visited.insert(canon.clone());
    files.push(LoadedFile {
        path: canon,
        source,
        ast,
    });
}

fn node_span(node: &YamlNode, file: &Path) -> SourceSpan {
    let sp = node.span();
    match sp.start() {
        Some(m) => SourceSpan {
            file: file.to_path_buf(),
            line: m.line(),
            col: m.column(),
        },
        None => SourceSpan::unknown(file.to_path_buf()),
    }
}

fn err_at(file: &Path, node: &YamlNode, msg: impl Into<String>) -> LoadDiagnostic {
    LoadDiagnostic {
        code: "E000",
        message: msg.into(),
        span: node_span(node, file),
        help: None,
    }
}

fn as_mapping<'a>(
    node: &'a YamlNode,
    file: &Path,
    ctx: &str,
) -> Result<&'a MarkedMappingNode, LoadDiagnostic> {
    node.as_mapping()
        .ok_or_else(|| err_at(file, node, format!("Expected YAML mapping for {ctx}")))
}

fn as_str_spanned(
    node: &YamlNode,
    file: &Path,
    ctx: &str,
) -> Result<Spanned<String>, LoadDiagnostic> {
    let scalar = node
        .as_scalar()
        .ok_or_else(|| err_at(file, node, format!("Expected scalar string for {ctx}")))?;
    Ok(Spanned::new(
        scalar.as_str().to_string(),
        node_span(node, file),
    ))
}

fn as_bool(node: &YamlNode, file: &Path, ctx: &str) -> Result<bool, LoadDiagnostic> {
    let scalar = node
        .as_scalar()
        .ok_or_else(|| err_at(file, node, format!("Expected boolean for {ctx}")))?;
    scalar
        .as_bool()
        .ok_or_else(|| err_at(file, node, format!("Expected true/false boolean for {ctx}")))
}

fn as_usize(node: &YamlNode, file: &Path, ctx: &str) -> Result<usize, LoadDiagnostic> {
    let scalar = node
        .as_scalar()
        .ok_or_else(|| err_at(file, node, format!("Expected integer for {ctx}")))?;
    scalar
        .as_str()
        .trim()
        .parse::<usize>()
        .map_err(|_| err_at(file, node, format!("Expected positive integer for {ctx}")))
}

fn as_str_vec(
    node: &YamlNode,
    file: &Path,
    ctx: &str,
) -> Result<Vec<Spanned<String>>, LoadDiagnostic> {
    let Some(seq) = node.as_sequence() else {
        let mut diag = err_at(file, node, format!("Expected YAML list for {ctx}"));
        if let Some(scalar) = node.as_scalar() {
            diag.help = Some(format!(
                "Wrap scalar in a YAML list, e.g. `[{}]`.",
                scalar.as_str()
            ));
        }
        return Err(diag);
    };
    let mut out = Vec::with_capacity(seq.len());
    for item in seq.iter() {
        out.push(as_str_spanned(item, file, ctx)?);
    }
    Ok(out)
}

fn get_field<'a>(map: &'a MarkedMappingNode, key: &str) -> Option<&'a YamlNode> {
    map.get(key)
}

fn edit_distance(a: &str, b: &str) -> usize {
    let a_bytes = a.as_bytes();
    let b_bytes = b.as_bytes();
    let mut dp: Vec<usize> = (0..=b_bytes.len()).collect();
    for (i, &ca) in a_bytes.iter().enumerate() {
        let mut prev = dp[0];
        dp[0] = i + 1;
        for (j, &cb) in b_bytes.iter().enumerate() {
            let tmp = dp[j + 1];
            dp[j + 1] = if ca == cb {
                prev
            } else {
                1 + prev.min(dp[j]).min(dp[j + 1])
            };
            prev = tmp;
        }
    }
    dp[b_bytes.len()]
}

fn suggest_key_hint<'a>(key: &str, allowed: &[&'a str]) -> Option<&'a str> {
    let alias = match key {
        "target" => Some("to"),
        "via" => Some("protocol"),
        "type" => Some("kind"),
        "spec" => Some("specs"),
        "child" => Some("children"),
        "edge" | "edges" => Some("relations"),
        "desc" => Some("description"),
        _ => None,
    };
    if let Some(a) = alias {
        if let Some(&found) = allowed.iter().find(|&&k| k == a) {
            return Some(found);
        }
    }
    let mut best: Option<(&'a str, usize)> = None;
    for &cand in allowed {
        let d = edit_distance(key, cand);
        if d <= 3 && best.is_none_or(|(_, bd)| d < bd) {
            best = Some((cand, d));
        }
    }
    best.map(|(c, _)| c)
}

fn check_unknown_keys(
    map: &MarkedMappingNode,
    allowed: &[&str],
    file: &Path,
    ctx: &str,
    errs: &mut Vec<LoadDiagnostic>,
) {
    for (k, _) in map.iter() {
        let key = k.as_str();
        if !allowed.contains(&key) {
            let help = if let Some(suggestion) = suggest_key_hint(key, allowed) {
                format!(
                    "Did you mean `{suggestion}`? Allowed keys: {}",
                    allowed.join(", ")
                )
            } else {
                format!("Allowed keys: {}", allowed.join(", "))
            };
            errs.push(LoadDiagnostic {
                code: "E000",
                message: format!("Unknown field `{key}` in {ctx}"),
                span: SourceSpan {
                    file: file.to_path_buf(),
                    line: k.span().start().map(|m| m.line()).unwrap_or(1),
                    col: k.span().start().map(|m| m.column()).unwrap_or(1),
                },
                help: Some(help),
            });
        }
    }
}

fn decode_arch_file(
    root: &YamlNode,
    file: &Path,
    errs: &mut Vec<LoadDiagnostic>,
) -> Option<ArchFileAst> {
    let map = match as_mapping(root, file, "architecture file root") {
        Ok(m) => m,
        Err(e) => {
            errs.push(e);
            return None;
        }
    };

    check_unknown_keys(
        map,
        &[
            "version",
            "project",
            "source",
            "imports",
            "nodes",
            "relations",
            "flows",
        ],
        file,
        "file root",
        errs,
    );

    let mut ast = ArchFileAst::default();

    if let Some(v) = get_field(map, "version") {
        match as_str_spanned(v, file, "version") {
            Ok(s) => ast.version = Some(s),
            Err(e) => errs.push(e),
        }
    }

    if let Some(p) = get_field(map, "project") {
        ast.project = decode_project(p, file, errs);
    }

    if let Some(s) = get_field(map, "source") {
        ast.source = decode_source(s, file, errs);
    }

    if let Some(imps) = get_field(map, "imports") {
        match as_str_vec(imps, file, "imports") {
            Ok(v) => ast.imports = v,
            Err(e) => errs.push(e),
        }
    }

    if let Some(nodes) = get_field(map, "nodes") {
        match nodes.as_sequence() {
            Some(seq) => {
                for item in seq.iter() {
                    if let Some(n) = decode_node(item, file, errs) {
                        if !n.value.id.value.trim().is_empty() {
                            ast.nodes.push(n);
                        }
                    }
                }
            }
            None => errs.push(err_at(file, nodes, "Expected YAML list for `nodes`")),
        }
    }

    if let Some(rels) = get_field(map, "relations") {
        match rels.as_sequence() {
            Some(seq) => {
                for item in seq.iter() {
                    if let Some(r) = decode_relation(item, file, errs) {
                        if !r.value.from.value.trim().is_empty()
                            && !r.value.to.value.trim().is_empty()
                        {
                            ast.relations.push(r);
                        }
                    }
                }
            }
            None => errs.push(err_at(file, rels, "Expected YAML list for `relations`")),
        }
    }

    if let Some(flows) = get_field(map, "flows") {
        match flows.as_sequence() {
            Some(seq) => {
                for item in seq.iter() {
                    if let Some(f) = decode_flow(item, file, errs) {
                        if !f.value.id.value.trim().is_empty() {
                            ast.flows.push(f);
                        }
                    }
                }
            }
            None => errs.push(err_at(file, flows, "Expected YAML list for `flows`")),
        }
    }

    Some(ast)
}

fn decode_project(
    node: &YamlNode,
    file: &Path,
    errs: &mut Vec<LoadDiagnostic>,
) -> Option<Spanned<ProjectAst>> {
    let map = match as_mapping(node, file, "project") {
        Ok(m) => m,
        Err(e) => {
            errs.push(e);
            return None;
        }
    };
    check_unknown_keys(
        map,
        &["id", "name", "description", "theme"],
        file,
        "project",
        errs,
    );

    let id = match get_field(map, "id") {
        Some(n) => as_str_spanned(n, file, "project.id").unwrap_or_else(|e| {
            errs.push(e);
            Spanned::new(String::new(), node_span(node, file))
        }),
        None => {
            errs.push(err_at(file, node, "Missing required field `project.id`"));
            Spanned::new(String::new(), node_span(node, file))
        }
    };

    let name = match get_field(map, "name") {
        Some(n) => as_str_spanned(n, file, "project.name").unwrap_or_else(|e| {
            errs.push(e);
            Spanned::new(String::new(), node_span(node, file))
        }),
        None => {
            errs.push(err_at(file, node, "Missing required field `project.name`"));
            Spanned::new(String::new(), node_span(node, file))
        }
    };

    let description = match get_field(map, "description") {
        Some(n) => match as_str_spanned(n, file, "project.description") {
            Ok(s) => Some(s),
            Err(e) => {
                errs.push(e);
                None
            }
        },
        None => None,
    };

    let theme = get_field(map, "theme").and_then(|n| decode_theme(n, file, errs));

    Some(Spanned::new(
        ProjectAst {
            id,
            name,
            description,
            theme,
        },
        node_span(node, file),
    ))
}

fn decode_theme(
    node: &YamlNode,
    file: &Path,
    errs: &mut Vec<LoadDiagnostic>,
) -> Option<ThemeAst> {
    let map = match as_mapping(node, file, "project.theme") {
        Ok(m) => m,
        Err(e) => {
            errs.push(e);
            return None;
        }
    };
    check_unknown_keys(map, &["default", "tokens"], file, "project.theme", errs);
    let mut out = ThemeAst::default();
    if let Some(d) = get_field(map, "default") {
        match as_str_spanned(d, file, "project.theme.default") {
            Ok(s) => out.default = Some(s),
            Err(e) => errs.push(e),
        }
    }
    if let Some(t) = get_field(map, "tokens") {
        match as_mapping(t, file, "project.theme.tokens") {
            Ok(tm) => {
                for (k, v) in tm.iter() {
                    match as_str_spanned(v, file, "theme token value") {
                        Ok(vs) => out.tokens.push((k.as_str().to_string(), vs.value)),
                        Err(e) => errs.push(e),
                    }
                }
            }
            Err(e) => errs.push(e),
        }
    }
    Some(out)
}

fn decode_source(
    node: &YamlNode,
    file: &Path,
    errs: &mut Vec<LoadDiagnostic>,
) -> Option<Spanned<SourceConfigAst>> {
    let map = match as_mapping(node, file, "source") {
        Ok(m) => m,
        Err(e) => {
            errs.push(e);
            return None;
        }
    };
    check_unknown_keys(map, &["roots", "l4_default"], file, "source", errs);
    let mut cfg = SourceConfigAst::default();
    if let Some(r) = get_field(map, "roots") {
        match as_str_vec(r, file, "source.roots") {
            Ok(v) => cfg.roots = v,
            Err(e) => errs.push(e),
        }
    }
    if let Some(l4) = get_field(map, "l4_default") {
        match as_str_spanned(l4, file, "source.l4_default") {
            Ok(s) => cfg.l4_default = Some(s),
            Err(e) => errs.push(e),
        }
    }
    Some(Spanned::new(cfg, node_span(node, file)))
}

fn decode_node(
    node: &YamlNode,
    file: &Path,
    errs: &mut Vec<LoadDiagnostic>,
) -> Option<Spanned<NodeAst>> {
    let map = match as_mapping(node, file, "node") {
        Ok(m) => m,
        Err(e) => {
            errs.push(e);
            return None;
        }
    };
    check_unknown_keys(
        map,
        &[
            "id",
            "kind",
            "shape",
            "external",
            "l4",
            "name",
            "summary",
            "description",
            "tech",
            "tags",
            "source",
            "docs",
            "uses",
            "specs",
            "children",
        ],
        file,
        "node",
        errs,
    );

    let span = node_span(node, file);
    let id = req_str(map, "id", file, node, "node.id", errs);
    let kind = req_str(map, "kind", file, node, "node.kind", errs);
    let name = req_str(map, "name", file, node, "node.name", errs);
    let shape = opt_str(map, "shape", file, "node.shape", errs);
    let l4 = opt_str(map, "l4", file, "node.l4", errs);
    let summary = opt_str(map, "summary", file, "node.summary", errs);
    let description = opt_str(map, "description", file, "node.description", errs);

    let external = match get_field(map, "external") {
        Some(n) => as_bool(n, file, "node.external").unwrap_or_else(|e| {
            errs.push(e);
            false
        }),
        None => false,
    };

    let tech = opt_str_vec(map, "tech", file, "node.tech", errs);
    let tags = opt_str_vec(map, "tags", file, "node.tags", errs);
    let source = opt_str_vec(map, "source", file, "node.source", errs);
    let docs = opt_str_vec(map, "docs", file, "node.docs", errs);

    let mut uses = Vec::new();
    if let Some(u) = get_field(map, "uses") {
        match u.as_sequence() {
            Some(seq) => {
                for item in seq.iter() {
                    if let Some(iu) = decode_inline_use(item, file, errs) {
                        if !iu.value.to.value.trim().is_empty() {
                            uses.push(iu);
                        }
                    }
                }
            }
            None => errs.push(err_at(file, u, "Expected list for `node.uses`")),
        }
    }

    let specs = decode_specs_field(map, file, "node.specs", errs);

    let mut children = Vec::new();
    if let Some(ch) = get_field(map, "children") {
        match ch.as_sequence() {
            Some(seq) => {
                for item in seq.iter() {
                    if let Some(c) = decode_node(item, file, errs) {
                        if !c.value.id.value.trim().is_empty() {
                            children.push(c);
                        }
                    }
                }
            }
            None => errs.push(err_at(file, ch, "Expected list for `node.children`")),
        }
    }

    Some(Spanned::new(
        NodeAst {
            id,
            kind,
            shape,
            external,
            l4,
            name,
            summary,
            description,
            tech,
            tags,
            source,
            docs,
            uses,
            specs,
            children,
        },
        span,
    ))
}

fn decode_inline_use(
    node: &YamlNode,
    file: &Path,
    errs: &mut Vec<LoadDiagnostic>,
) -> Option<Spanned<InlineUseAst>> {
    let map = match as_mapping(node, file, "uses item") {
        Ok(m) => m,
        Err(e) => {
            errs.push(e);
            return None;
        }
    };
    check_unknown_keys(
        map,
        &[
            "to", "label", "protocol", "tags", "async", "contract", "docs", "specs",
        ],
        file,
        "uses item",
        errs,
    );
    let span = node_span(node, file);
    let to = req_str(map, "to", file, node, "uses.to", errs);
    let label = req_str(map, "label", file, node, "uses.label", errs);
    let protocol = opt_str(map, "protocol", file, "uses.protocol", errs);
    let tags = opt_str_vec(map, "tags", file, "uses.tags", errs);
    let r#async = match get_field(map, "async") {
        Some(n) => as_bool(n, file, "uses.async").unwrap_or_else(|e| {
            errs.push(e);
            false
        }),
        None => false,
    };
    let contract = get_field(map, "contract")
        .and_then(|n| decode_contract(n, file, errs))
        .filter(|c| !c.value.path.value.trim().is_empty());
    let docs = opt_str_vec(map, "docs", file, "uses.docs", errs);
    let specs = decode_specs_field(map, file, "uses.specs", errs);

    Some(Spanned::new(
        InlineUseAst {
            to,
            label,
            protocol,
            tags,
            r#async,
            contract,
            docs,
            specs,
        },
        span,
    ))
}

fn decode_relation(
    node: &YamlNode,
    file: &Path,
    errs: &mut Vec<LoadDiagnostic>,
) -> Option<Spanned<RelationAst>> {
    let map = match as_mapping(node, file, "relation") {
        Ok(m) => m,
        Err(e) => {
            errs.push(e);
            return None;
        }
    };
    check_unknown_keys(
        map,
        &[
            "id", "from", "to", "label", "protocol", "tags", "async", "contract", "docs", "specs",
        ],
        file,
        "relation",
        errs,
    );
    let span = node_span(node, file);
    let id = opt_str(map, "id", file, "relation.id", errs);
    let from = req_str(map, "from", file, node, "relation.from", errs);
    let to = req_str(map, "to", file, node, "relation.to", errs);
    let label = req_str(map, "label", file, node, "relation.label", errs);
    let protocol = opt_str(map, "protocol", file, "relation.protocol", errs);
    let tags = opt_str_vec(map, "tags", file, "relation.tags", errs);
    let r#async = match get_field(map, "async") {
        Some(n) => as_bool(n, file, "relation.async").unwrap_or_else(|e| {
            errs.push(e);
            false
        }),
        None => false,
    };
    let contract = get_field(map, "contract")
        .and_then(|n| decode_contract(n, file, errs))
        .filter(|c| !c.value.path.value.trim().is_empty());
    let docs = opt_str_vec(map, "docs", file, "relation.docs", errs);
    let specs = decode_specs_field(map, file, "relation.specs", errs);

    Some(Spanned::new(
        RelationAst {
            id,
            from,
            to,
            label,
            protocol,
            tags,
            r#async,
            contract,
            docs,
            specs,
        },
        span,
    ))
}

fn decode_contract(
    node: &YamlNode,
    file: &Path,
    errs: &mut Vec<LoadDiagnostic>,
) -> Option<Spanned<ContractRefAst>> {
    let map = match as_mapping(node, file, "contract") {
        Ok(m) => m,
        Err(e) => {
            errs.push(e);
            return None;
        }
    };
    check_unknown_keys(
        map,
        &["path", "format", "summary"],
        file,
        "contract",
        errs,
    );
    let span = node_span(node, file);
    let path = req_str(map, "path", file, node, "contract.path", errs);
    let format = opt_str(map, "format", file, "contract.format", errs);
    let summary = opt_str(map, "summary", file, "contract.summary", errs);
    Some(Spanned::new(
        ContractRefAst {
            path,
            format,
            summary,
        },
        span,
    ))
}

fn decode_specs_field(
    map: &MarkedMappingNode,
    file: &Path,
    ctx: &str,
    errs: &mut Vec<LoadDiagnostic>,
) -> Vec<Spanned<SpecAst>> {
    let mut out = Vec::new();
    if let Some(sp) = get_field(map, "specs") {
        match sp.as_sequence() {
            Some(seq) => {
                for item in seq.iter() {
                    if let Some(s) = decode_spec(item, file, errs) {
                        if !s.value.id.value.trim().is_empty() {
                            out.push(s);
                        }
                    }
                }
            }
            None => errs.push(err_at(file, sp, format!("Expected list for `{ctx}`"))),
        }
    }
    out
}

fn decode_spec(
    node: &YamlNode,
    file: &Path,
    errs: &mut Vec<LoadDiagnostic>,
) -> Option<Spanned<SpecAst>> {
    let map = match as_mapping(node, file, "spec") {
        Ok(m) => m,
        Err(e) => {
            errs.push(e);
            return None;
        }
    };
    check_unknown_keys(
        map,
        &[
            "id",
            "title",
            "kind",
            "status",
            "text",
            "criteria",
            "scenarios",
            "docs",
            "spec_ref",
        ],
        file,
        "spec",
        errs,
    );
    let span = node_span(node, file);
    let id = req_str(map, "id", file, node, "spec.id", errs);
    let title = req_str(map, "title", file, node, "spec.title", errs);
    let kind = opt_str(map, "kind", file, "spec.kind", errs);
    let status = opt_str(map, "status", file, "spec.status", errs);
    let text = opt_str(map, "text", file, "spec.text", errs);
    let criteria = opt_str_vec(map, "criteria", file, "spec.criteria", errs);
    let docs = opt_str_vec(map, "docs", file, "spec.docs", errs);

    let mut scenarios = Vec::new();
    if let Some(sc) = get_field(map, "scenarios") {
        match sc.as_sequence() {
            Some(seq) => {
                for item in seq.iter() {
                    if let Some(s) = decode_scenario(item, file, errs) {
                        scenarios.push(s);
                    }
                }
            }
            None => errs.push(err_at(file, sc, "Expected list for `spec.scenarios`")),
        }
    }

    let spec_ref = get_field(map, "spec_ref")
        .and_then(|n| decode_spec_ref(n, file, errs))
        .filter(|sr| !sr.value.path.value.trim().is_empty());

    Some(Spanned::new(
        SpecAst {
            id,
            title,
            kind,
            status,
            text,
            criteria,
            scenarios,
            docs,
            spec_ref,
        },
        span,
    ))
}

fn decode_spec_ref(
    node: &YamlNode,
    file: &Path,
    errs: &mut Vec<LoadDiagnostic>,
) -> Option<Spanned<SpecRefAst>> {
    let map = match as_mapping(node, file, "spec_ref") {
        Ok(m) => m,
        Err(e) => {
            errs.push(e);
            return None;
        }
    };
    check_unknown_keys(
        map,
        &["path", "line", "section", "symbol"],
        file,
        "spec_ref",
        errs,
    );
    let span = node_span(node, file);
    let path = req_str(map, "path", file, node, "spec_ref.path", errs);
    let line = match get_field(map, "line") {
        Some(n) => match as_usize(n, file, "spec_ref.line") {
            Ok(l) => Some(l),
            Err(e) => {
                errs.push(e);
                None
            }
        },
        None => None,
    };
    let section = opt_str(map, "section", file, "spec_ref.section", errs);
    let symbol = opt_str(map, "symbol", file, "spec_ref.symbol", errs);
    Some(Spanned::new(
        SpecRefAst {
            path,
            line,
            section,
            symbol,
        },
        span,
    ))
}

fn decode_scenario(
    node: &YamlNode,
    file: &Path,
    errs: &mut Vec<LoadDiagnostic>,
) -> Option<Spanned<ScenarioAst>> {
    let map = match as_mapping(node, file, "scenario") {
        Ok(m) => m,
        Err(e) => {
            errs.push(e);
            return None;
        }
    };
    check_unknown_keys(
        map,
        &["name", "given", "when", "then"],
        file,
        "scenario",
        errs,
    );
    let span = node_span(node, file);
    let name = req_str(map, "name", file, node, "scenario.name", errs);
    let given = opt_str_vec(map, "given", file, "scenario.given", errs);
    let when = opt_str(map, "when", file, "scenario.when", errs);
    let then = opt_str_vec(map, "then", file, "scenario.then", errs);
    Some(Spanned::new(
        ScenarioAst {
            name,
            given,
            when,
            then,
        },
        span,
    ))
}

fn decode_flow(
    node: &YamlNode,
    file: &Path,
    errs: &mut Vec<LoadDiagnostic>,
) -> Option<Spanned<FlowAst>> {
    let map = match as_mapping(node, file, "flow") {
        Ok(m) => m,
        Err(e) => {
            errs.push(e);
            return None;
        }
    };
    check_unknown_keys(
        map,
        &["id", "name", "summary", "tags", "steps", "specs"],
        file,
        "flow",
        errs,
    );
    let span = node_span(node, file);
    let id = req_str(map, "id", file, node, "flow.id", errs);
    let name = req_str(map, "name", file, node, "flow.name", errs);
    let summary = opt_str(map, "summary", file, "flow.summary", errs);
    let tags = opt_str_vec(map, "tags", file, "flow.tags", errs);

    let mut steps = Vec::new();
    if let Some(st) = get_field(map, "steps") {
        match st.as_sequence() {
            Some(seq) => {
                for item in seq.iter() {
                    if let Some(s) = decode_flow_step(item, file, errs) {
                        if !s.value.from.value.trim().is_empty()
                            && !s.value.to.value.trim().is_empty()
                        {
                            steps.push(s);
                        }
                    }
                }
            }
            None => errs.push(err_at(file, st, "Expected list for `flow.steps`")),
        }
    }

    let specs = decode_specs_field(map, file, "flow.specs", errs);

    Some(Spanned::new(
        FlowAst {
            id,
            name,
            summary,
            tags,
            steps,
            specs,
        },
        span,
    ))
}

fn decode_flow_step(
    node: &YamlNode,
    file: &Path,
    errs: &mut Vec<LoadDiagnostic>,
) -> Option<Spanned<FlowStepAst>> {
    let map = match as_mapping(node, file, "flow step") {
        Ok(m) => m,
        Err(e) => {
            errs.push(e);
            return None;
        }
    };
    check_unknown_keys(
        map,
        &["from", "to", "label", "async", "note"],
        file,
        "flow step",
        errs,
    );
    let span = node_span(node, file);
    let from = req_str(map, "from", file, node, "step.from", errs);
    let to = req_str(map, "to", file, node, "step.to", errs);
    let label = req_str(map, "label", file, node, "step.label", errs);
    let r#async = match get_field(map, "async") {
        Some(n) => as_bool(n, file, "step.async").unwrap_or_else(|e| {
            errs.push(e);
            false
        }),
        None => false,
    };
    let note = opt_str(map, "note", file, "step.note", errs);
    Some(Spanned::new(
        FlowStepAst {
            from,
            to,
            label,
            r#async,
            note,
        },
        span,
    ))
}

fn req_str(
    map: &MarkedMappingNode,
    key: &str,
    file: &Path,
    parent_node: &YamlNode,
    ctx: &str,
    errs: &mut Vec<LoadDiagnostic>,
) -> Spanned<String> {
    match get_field(map, key) {
        Some(n) => as_str_spanned(n, file, ctx).unwrap_or_else(|e| {
            errs.push(e);
            Spanned::new(String::new(), node_span(n, file))
        }),
        None => {
            errs.push(err_at(
                file,
                parent_node,
                format!("Missing required field `{ctx}`"),
            ));
            Spanned::new(String::new(), node_span(parent_node, file))
        }
    }
}

fn opt_str(
    map: &MarkedMappingNode,
    key: &str,
    file: &Path,
    ctx: &str,
    errs: &mut Vec<LoadDiagnostic>,
) -> Option<Spanned<String>> {
    get_field(map, key).and_then(|n| match as_str_spanned(n, file, ctx) {
        Ok(s) => Some(s),
        Err(e) => {
            errs.push(e);
            None
        }
    })
}

fn opt_str_vec(
    map: &MarkedMappingNode,
    key: &str,
    file: &Path,
    ctx: &str,
    errs: &mut Vec<LoadDiagnostic>,
) -> Vec<Spanned<String>> {
    match get_field(map, key) {
        Some(n) => match as_str_vec(n, file, ctx) {
            Ok(v) => v,
            Err(e) => {
                errs.push(e);
                Vec::new()
            }
        },
        None => Vec::new(),
    }
}
