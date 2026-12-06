use crate::ast::{LoadedProject, NodeAst, SourceSpan, Spanned, SpecAst};
use crate::ir::{
    recompute_verification_rollups, CompiledDoc, CompiledGraph, EdgeContractRef, FlowStep,
    GraphEdge, GraphFacets, GraphFlow, GraphMeta, GraphNode, GraphSpec, L4Mode, NodeKind,
    NodeShape, SpecLevel, SpecScenario, SpecSourceRef, SpecTarget, SpecTargetType, ThemeConfig,
    ThemeName, VerificationRollup,
};
use crate::symbols::{
    locate_token_span, FileRefKind, FileRefSymbol, NodeDefSymbol, SymbolIndex, SymbolSpan,
};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiagnosticSeverity {
    Error,
    Warning,
}

#[derive(Debug, Clone)]
pub struct Diagnostic {
    pub code: &'static str,
    pub severity: DiagnosticSeverity,
    pub message: String,
    pub span: SourceSpan,
    pub help: Option<String>,
}

#[derive(Debug, Clone, Copy, serde::Serialize)]
pub struct DiagnosticDoc {
    pub code: &'static str,
    pub severity: &'static str,
    pub title: &'static str,
    pub summary: &'static str,
    pub remediation: &'static str,
}

/// Canonical catalog of compiler, loader, and traceability diagnostic codes.
pub const DIAGNOSTIC_DOCS: &[DiagnosticDoc] = &[
    DiagnosticDoc {
        code: "E000",
        severity: "error",
        title: "YAML syntax or unknown schema field",
        summary: "An architecture YAML file could not be parsed or contains an unknown field rejected by the schema.",
        remediation: "Check YAML indentation, quoting, and field names against `see4spec schema` or `arch/arch.schema.json`.",
    },
    DiagnosticDoc {
        code: "E001",
        severity: "error",
        title: "Missing or unreadable referenced file",
        summary: "The entrypoint (`arch/index.yaml`) or a relative `imports:`, `docs:`, `contract:`, or `spec_ref:` path does not exist or cannot be read.",
        remediation: "Verify the path relative to the YAML file declaring it, or run `see4spec init` to scaffold a starter workspace.",
    },
    DiagnosticDoc {
        code: "E002",
        severity: "error",
        title: "Circular YAML import cycle",
        summary: "Files linked via `imports:` form a direct or transitive cycle instead of a directed acyclic graph (DAG).",
        remediation: "Break the cycle so `arch/index.yaml` imports sub-files in a strict DAG.",
    },
    DiagnosticDoc {
        code: "E003",
        severity: "error",
        title: "Duplicate canonical ID",
        summary: "Two nodes, explicit relations, flows, or specifications resolve to the same canonical identifier.",
        remediation: "Rename one of the conflicting `id` values (nested nodes without `.` inherit `<parent_id>.<child_id>`).",
    },
    DiagnosticDoc {
        code: "E004",
        severity: "error",
        title: "Unresolved node reference",
        summary: "A `uses`, `relations`, or `flows[].steps` endpoint references a node ID that is not defined in the imported graph.",
        remediation: "Check spelling and canonical dot-qualified parent prefixes, or import the YAML file defining the target node.",
    },
    DiagnosticDoc {
        code: "E005",
        severity: "error",
        title: "Invalid C4 node kind or containment",
        summary: "A node uses an unknown `kind` or violates strict C4 nesting (`system -> container -> component -> code`; `actor` and `code` are leaves).",
        remediation: "Adjust `kind` or move children under the proper C4 parent level.",
    },
    DiagnosticDoc {
        code: "E006",
        severity: "error",
        title: "Invalid enum or configuration value",
        summary: "A field such as `shape`, `l4`, `source.l4_default`, `theme.default`, `spec.kind`, `spec.status`, or `contract.format` has an unsupported value.",
        remediation: "Use one of the documented enum values for that field (run `see4spec lsp` for inline completions).",
    },
    DiagnosticDoc {
        code: "W001",
        severity: "warning (error in --strict)",
        title: "Flow step missing matching topology edge",
        summary: "A step `from -> to` in `flows[].steps` has no corresponding `uses:` or `relations:` edge between those nodes (or their descendants).",
        remediation: "Add the missing architectural relationship edge or correct the flow step endpoints; `--strict` escalates `W001` to an error.",
    },
    DiagnosticDoc {
        code: "W002",
        severity: "warning",
        title: "Specification lacks body content",
        summary: "A spec declares `id` and `title` without `text`, `criteria`, `scenarios`, or a `spec_ref` Markdown/code reference.",
        remediation: "Add acceptance `criteria`, Given/When/Then `scenarios`, narrative `text`, or a `spec_ref` pointing to OpenSpec Markdown or `@spec-def`.",
    },
    DiagnosticDoc {
        code: "T001",
        severity: "error (with --check-traces)",
        title: "Dangling @spec code annotation",
        summary: "A source or test comment contains `@spec <ID>`, but `<ID>` is not defined in any imported architecture YAML or `@spec-def` block.",
        remediation: "Define the spec in `arch/` (or via `@spec-def`) or update the stale `@spec` tag in the test comment.",
    },
];

pub struct CompileOutput {
    pub graph: CompiledGraph,
    pub diagnostics: Vec<Diagnostic>,
    pub source_roots: Vec<PathBuf>,
    pub watched_paths: Vec<PathBuf>,
    pub symbols: SymbolIndex,
}

struct PendingRelation {
    explicit_id: Option<String>,
    from: String,
    from_span: SourceSpan,
    to: Spanned<String>,
    label: String,
    protocol: Option<String>,
    tags: Vec<String>,
    r#async: bool,
    contract: Option<EdgeContractRef>,
    docs: Vec<(Spanned<String>, PathBuf)>,
    specs: Vec<Spanned<SpecAst>>,
    file_dir: PathBuf,
}

struct PendingFlowStep {
    from: Spanned<String>,
    to: Spanned<String>,
    label: String,
    r#async: bool,
    note: Option<String>,
}

struct PendingFlow {
    id: String,
    name: String,
    summary: Option<String>,
    tags: Vec<String>,
    steps: Vec<PendingFlowStep>,
    specs: Vec<Spanned<SpecAst>>,
    file_dir: PathBuf,
}

pub fn compile_project(project: &LoadedProject, strict: bool) -> CompileOutput {
    let mut diagnostics = Vec::new();
    let mut watched_paths = project.watched_paths.clone();

    let mut nodes: BTreeMap<String, GraphNode> = BTreeMap::new();
    let mut edges: BTreeMap<String, GraphEdge> = BTreeMap::new();
    let mut specs: BTreeMap<String, GraphSpec> = BTreeMap::new();
    let mut flows: BTreeMap<String, GraphFlow> = BTreeMap::new();
    let mut docs: BTreeMap<String, CompiledDoc> = BTreeMap::new();
    let mut doc_path_to_id: HashMap<PathBuf, String> = HashMap::new();
    let mut symbols = SymbolIndex::default();

    let file_sources: HashMap<&Path, &str> = project
        .files
        .iter()
        .map(|lf| (lf.path.as_path(), lf.source.as_str()))
        .collect();

    let mut pending_relations: Vec<PendingRelation> = Vec::new();
    let mut pending_flows: Vec<PendingFlow> = Vec::new();

    // Extract project metadata from entrypoint (last pushed in post-order) or first file declaring `project`
    let mut meta = GraphMeta {
        id: "see4spec".to_string(),
        name: "Architecture Explorer".to_string(),
        description: None,
        generated_at: "1970-01-01T00:00:00Z".to_string(),
        theme: ThemeConfig {
            default: ThemeName::Dark,
            tokens: None,
        },
    };
    let mut source_roots: Vec<PathBuf> = Vec::new();
    let mut default_l4_mode = L4Mode::Auto;
    let mut found_project = false;

    for lf in &project.files {
        if let Some(src_cfg) = &lf.ast.source {
            if let Some(l4_def) = &src_cfg.value.l4_default {
                if let Some(parsed) = L4Mode::parse(&l4_def.value) {
                    default_l4_mode = parsed;
                } else {
                    diagnostics.push(Diagnostic {
                        code: "E006",
                        severity: DiagnosticSeverity::Error,
                        message: format!("Unknown `source.l4_default` mode `{}`", l4_def.value),
                        span: l4_def.span.clone(),
                        help: Some("Expected one of: auto, manual, off.".to_string()),
                    });
                }
            }
        }
    }

    for lf in &project.files {
        let file_dir = lf
            .path
            .parent()
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| project.base_dir.clone());

        if let Some(proj) = &lf.ast.project {
            if !found_project {
                found_project = true;
                meta.id = proj.value.id.value.clone();
                meta.name = proj.value.name.value.clone();
                meta.description = proj.value.description.as_ref().map(|d| d.value.clone());
                if let Some(th) = &proj.value.theme {
                    if let Some(def) = &th.default {
                        if let Some(parsed) = ThemeName::parse(&def.value) {
                            meta.theme.default = parsed;
                        } else {
                            diagnostics.push(Diagnostic {
                                code: "E006",
                                severity: DiagnosticSeverity::Error,
                                message: format!("Unknown theme `{}`", def.value),
                                span: def.span.clone(),
                                help: Some("Expected one of: dark, light, blueprint.".to_string()),
                            });
                        }
                    }
                    if !th.tokens.is_empty() {
                        let mut map = BTreeMap::new();
                        for (k, v) in &th.tokens {
                            map.insert(k.clone(), v.clone());
                        }
                        meta.theme.tokens = Some(map);
                    }
                }
            }
        }

        if let Some(src_cfg) = &lf.ast.source {
            for r in &src_cfg.value.roots {
                let candidate = project
                    .entry
                    .parent()
                    .and_then(|p| p.parent())
                    .unwrap_or(&file_dir)
                    .join(&r.value);
                if candidate.exists() {
                    source_roots.push(candidate);
                } else {
                    // Also check relative to the file containing `source.roots`
                    let alt = file_dir.join(&r.value);
                    if alt.exists() {
                        source_roots.push(alt);
                    } else {
                        source_roots.push(candidate);
                    }
                }
            }
        }

        for imp in &lf.ast.imports {
            let joined = file_dir.join(&imp.value);
            let target = fs::canonicalize(&joined).unwrap_or(joined);
            symbols.file_refs.push(FileRefSymbol {
                target,
                raw_path: imp.value.clone(),
                kind: FileRefKind::Import,
                span: token_span(&file_sources, &imp.span, &imp.value),
            });
        }

        for n in &lf.ast.nodes {
            collect_node(
                n,
                None,
                None,
                default_l4_mode,
                &file_dir,
                &project.base_dir,
                &file_sources,
                &mut symbols,
                &mut nodes,
                &mut specs,
                &mut docs,
                &mut doc_path_to_id,
                &mut watched_paths,
                &mut pending_relations,
                &mut diagnostics,
            );
        }

        for rel in &lf.ast.relations {
            symbols.node_refs.push((
                rel.value.from.value.clone(),
                token_span(&file_sources, &rel.value.from.span, &rel.value.from.value),
            ));
            symbols.node_refs.push((
                rel.value.to.value.clone(),
                token_span(&file_sources, &rel.value.to.span, &rel.value.to.value),
            ));

            let mut doc_refs = Vec::new();
            for d in &rel.value.docs {
                doc_refs.push((d.clone(), file_dir.clone()));
            }
            let contract = rel.value.contract.as_ref().map(|c| {
                let fs_path = validate_file_ref(
                    &c.value.path,
                    &file_dir,
                    "contract",
                    &mut watched_paths,
                    &mut diagnostics,
                );
                if let Some(ref target) = fs_path {
                    symbols.file_refs.push(FileRefSymbol {
                        target: target.clone(),
                        raw_path: c.value.path.value.clone(),
                        kind: FileRefKind::Contract,
                        span: token_span(&file_sources, &c.value.path.span, &c.value.path.value),
                    });
                }
                EdgeContractRef {
                    path: c.value.path.value.clone(),
                    format: c.value.format.as_ref().map(|f| f.value.clone()),
                    summary: c.value.summary.as_ref().map(|s| s.value.clone()),
                    preview_html: None,
                    fs_path,
                }
            });

            pending_relations.push(PendingRelation {
                explicit_id: rel.value.id.as_ref().map(|i| i.value.clone()),
                from: rel.value.from.value.clone(),
                from_span: rel.value.from.span.clone(),
                to: rel.value.to.clone(),
                label: rel.value.label.value.clone(),
                protocol: rel.value.protocol.as_ref().map(|p| p.value.clone()),
                tags: rel.value.tags.iter().map(|t| t.value.clone()).collect(),
                r#async: rel.value.r#async,
                contract,
                docs: doc_refs,
                specs: rel.value.specs.clone(),
                file_dir: file_dir.clone(),
            });
        }

        for fl in &lf.ast.flows {
            symbols.flow_defs.entry(fl.value.id.value.clone()).or_insert_with(|| {
                token_span(&file_sources, &fl.value.id.span, &fl.value.id.value)
            });
            for st in &fl.value.steps {
                symbols.node_refs.push((
                    st.value.from.value.clone(),
                    token_span(&file_sources, &st.value.from.span, &st.value.from.value),
                ));
                symbols.node_refs.push((
                    st.value.to.value.clone(),
                    token_span(&file_sources, &st.value.to.span, &st.value.to.value),
                ));
            }
            if flows.contains_key(&fl.value.id.value) {
                diagnostics.push(Diagnostic {
                    code: "E003",
                    severity: DiagnosticSeverity::Error,
                    message: format!("Duplicate flow ID `{}`", fl.value.id.value),
                    span: fl.value.id.span.clone(),
                    help: None,
                });
                continue;
            }
            pending_flows.push(PendingFlow {
                id: fl.value.id.value.clone(),
                name: fl.value.name.value.clone(),
                summary: fl.value.summary.as_ref().map(|s| s.value.clone()),
                tags: fl.value.tags.iter().map(|t| t.value.clone()).collect(),
                steps: fl
                    .value
                    .steps
                    .iter()
                    .map(|st| PendingFlowStep {
                        from: st.value.from.clone(),
                        to: st.value.to.clone(),
                        label: st.value.label.value.clone(),
                        r#async: st.value.r#async,
                        note: st.value.note.as_ref().map(|n| n.value.clone()),
                    })
                    .collect(),
                specs: fl.value.specs.clone(),
                file_dir: file_dir.clone(),
            });
        }
    }

    // Resolve edges with deterministic canonical IDs (independent of YAML ordering)
    let mut pair_counts: HashMap<(String, String), usize> = HashMap::new();
    for pr in &pending_relations {
        *pair_counts
            .entry((pr.from.clone(), pr.to.value.clone()))
            .or_insert(0) += 1;
    }

    for pr in pending_relations {
        let mut valid = true;
        if !nodes.contains_key(&pr.from) {
            diagnostics.push(Diagnostic {
                code: "E004",
                severity: DiagnosticSeverity::Error,
                message: format!("Unresolved relationship source `{}`", pr.from),
                span: pr.from_span,
                help: suggest_node_help(&pr.from, &nodes),
            });
            valid = false;
        }
        if !nodes.contains_key(&pr.to.value) {
            diagnostics.push(Diagnostic {
                code: "E004",
                severity: DiagnosticSeverity::Error,
                message: format!("Unresolved relationship target `{}`", pr.to.value),
                span: pr.to.span.clone(),
                help: suggest_node_help(&pr.to.value, &nodes),
            });
            valid = false;
        }
        if !valid {
            continue;
        }

        let edge_id = if let Some(explicit) = pr.explicit_id {
            explicit
        } else {
            let count = pair_counts
                .get(&(pr.from.clone(), pr.to.value.clone()))
                .copied()
                .unwrap_or(1);
            let base = if count <= 1 {
                format!("edge:{}->{}", pr.from, pr.to.value)
            } else {
                format!("edge:{}->{}:{}", pr.from, pr.to.value, slugify(&pr.label))
            };
            if !edges.contains_key(&base) {
                base
            } else {
                let mut n = 2usize;
                loop {
                    let cand = format!("{base}#{n}");
                    if !edges.contains_key(&cand) {
                        break cand;
                    }
                    n += 1;
                }
            }
        };

        if edges.contains_key(&edge_id) {
            diagnostics.push(Diagnostic {
                code: "E003",
                severity: DiagnosticSeverity::Error,
                message: format!("Duplicate relationship ID `{edge_id}`"),
                span: pr.to.span.clone(),
                help: None,
            });
            continue;
        }

        let mut edge_doc_ids = Vec::new();
        for (doc_sp, fdir) in &pr.docs {
            if let Some(did) = register_doc(
                doc_sp,
                fdir,
                &project.base_dir,
                &file_sources,
                &mut symbols,
                &mut docs,
                &mut doc_path_to_id,
                &mut watched_paths,
                &mut diagnostics,
            ) {
                edge_doc_ids.push(did);
            }
        }

        let mut edge_spec_ids = Vec::new();
        for sp in &pr.specs {
            if let Some(sid) = register_spec(
                sp,
                SpecLevel::Contract,
                SpecTarget {
                    r#type: SpecTargetType::Edge,
                    id: edge_id.clone(),
                },
                &pr.file_dir,
                &project.base_dir,
                &file_sources,
                &mut symbols,
                &mut specs,
                &mut docs,
                &mut doc_path_to_id,
                &mut watched_paths,
                &mut diagnostics,
            ) {
                edge_spec_ids.push(sid);
            }
        }

        edges.insert(
            edge_id.clone(),
            GraphEdge {
                id: edge_id,
                from: pr.from,
                to: pr.to.value,
                label: pr.label,
                protocol: pr.protocol,
                tags: pr.tags,
                r#async: if pr.r#async { Some(true) } else { None },
                contract: pr.contract,
                doc_ids: edge_doc_ids,
                spec_ids: edge_spec_ids,
                health: VerificationRollup::default(),
            },
        );
    }

    // Resolve flows and cross-check steps against declared edges
    for pf in pending_flows {
        let mut steps = Vec::with_capacity(pf.steps.len());
        for (idx, st) in pf.steps.iter().enumerate() {
            let from_ok = nodes.contains_key(&st.from.value);
            let to_ok = nodes.contains_key(&st.to.value);
            if !from_ok {
                diagnostics.push(Diagnostic {
                    code: "E004",
                    severity: DiagnosticSeverity::Error,
                    message: format!("Flow `{}` references unknown node `{}`", pf.id, st.from.value),
                    span: st.from.span.clone(),
                    help: suggest_node_help(&st.from.value, &nodes),
                });
            }
            if !to_ok {
                diagnostics.push(Diagnostic {
                    code: "E004",
                    severity: DiagnosticSeverity::Error,
                    message: format!("Flow `{}` references unknown node `{}`", pf.id, st.to.value),
                    span: st.to.span.clone(),
                    help: suggest_node_help(&st.to.value, &nodes),
                });
            }

            let matched_edge_id = edges
                .values()
                .find(|e| e.from == st.from.value && e.to == st.to.value)
                .map(|e| e.id.clone());

            if from_ok && to_ok && matched_edge_id.is_none() {
                diagnostics.push(Diagnostic {
                    code: "W001",
                    severity: if strict {
                        DiagnosticSeverity::Error
                    } else {
                        DiagnosticSeverity::Warning
                    },
                    message: format!(
                        "Flow `{}` step {} (`{} -> {}`) has no matching relationship in topology",
                        pf.id,
                        idx + 1,
                        st.from.value,
                        st.to.value
                    ),
                    span: st.from.span.clone(),
                    help: Some(
                        "Declare a `uses:` or `relations:` edge between those nodes.".to_string(),
                    ),
                });
            }

            steps.push(FlowStep {
                index: idx,
                from: st.from.value.clone(),
                to: st.to.value.clone(),
                edge_id: matched_edge_id,
                label: st.label.clone(),
                r#async: if st.r#async { Some(true) } else { None },
                note: st.note.clone(),
            });
        }

        let mut flow_spec_ids = Vec::new();
        for sp in &pf.specs {
            if let Some(sid) = register_spec(
                sp,
                SpecLevel::Flow,
                SpecTarget {
                    r#type: SpecTargetType::Flow,
                    id: pf.id.clone(),
                },
                &pf.file_dir,
                &project.base_dir,
                &file_sources,
                &mut symbols,
                &mut specs,
                &mut docs,
                &mut doc_path_to_id,
                &mut watched_paths,
                &mut diagnostics,
            ) {
                flow_spec_ids.push(sid);
            }
        }

        flows.insert(
            pf.id.clone(),
            GraphFlow {
                id: pf.id,
                name: pf.name,
                summary: pf.summary,
                tags: pf.tags,
                steps,
                spec_ids: flow_spec_ids,
                health: VerificationRollup::default(),
            },
        );
    }

    // Build facets
    let mut tag_set = BTreeSet::new();
    let mut kind_set = BTreeSet::new();
    let mut tech_set = BTreeSet::new();
    for n in nodes.values() {
        kind_set.insert(n.kind);
        for t in &n.tags {
            tag_set.insert(t.clone());
        }
        for tc in &n.tech {
            tech_set.insert(tc.clone());
        }
    }
    for e in edges.values() {
        for t in &e.tags {
            tag_set.insert(t.clone());
        }
    }
    for f in flows.values() {
        for t in &f.tags {
            tag_set.insert(t.clone());
        }
    }

    let mut graph = CompiledGraph {
        v: 1,
        meta,
        nodes,
        edges,
        specs,
        flows,
        docs,
        scopes: BTreeMap::new(),
        facets: GraphFacets {
            tags: tag_set.into_iter().collect(),
            kinds: kind_set.into_iter().collect(),
            tech: tech_set.into_iter().collect(),
        },
        diff: None,
    };

    recompute_verification_rollups(&mut graph);

    CompileOutput {
        graph,
        diagnostics,
        source_roots,
        watched_paths,
        symbols,
    }
}

fn token_span(file_sources: &HashMap<&Path, &str>, span: &SourceSpan, value: &str) -> SymbolSpan {
    let src = file_sources.get(span.file.as_path()).copied().unwrap_or("");
    locate_token_span(src, span, value)
}

#[allow(clippy::too_many_arguments)]
fn collect_node(
    node_ast: &Spanned<NodeAst>,
    parent_id: Option<&str>,
    parent_kind: Option<NodeKind>,
    default_l4_mode: L4Mode,
    file_dir: &Path,
    base_dir: &Path,
    file_sources: &HashMap<&Path, &str>,
    symbols: &mut SymbolIndex,
    nodes: &mut BTreeMap<String, GraphNode>,
    specs: &mut BTreeMap<String, GraphSpec>,
    docs: &mut BTreeMap<String, CompiledDoc>,
    doc_path_to_id: &mut HashMap<PathBuf, String>,
    watched_paths: &mut Vec<PathBuf>,
    pending_relations: &mut Vec<PendingRelation>,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<String> {
    let raw_id = node_ast.value.id.value.trim();
    let canonical_id = if raw_id.contains('.') || parent_id.is_none() {
        raw_id.to_string()
    } else if let Some(pid) = parent_id {
        format!("{pid}.{raw_id}")
    } else {
        raw_id.to_string()
    };

    symbols
        .node_defs
        .entry(canonical_id.clone())
        .or_insert_with(|| NodeDefSymbol {
            canonical_id: canonical_id.clone(),
            raw_id: node_ast.value.id.value.clone(),
            parent_id: parent_id.map(|p| p.to_string()),
            span: token_span(
                file_sources,
                &node_ast.value.id.span,
                &node_ast.value.id.value,
            ),
        });

    let kind = match NodeKind::parse(&node_ast.value.kind.value) {
        Some(k) => k,
        None => {
            diagnostics.push(Diagnostic {
                code: "E005",
                severity: DiagnosticSeverity::Error,
                message: format!("Invalid C4 node kind `{}`", node_ast.value.kind.value),
                span: node_ast.value.kind.span.clone(),
                help: Some("Expected one of: actor, system, container, component, code.".to_string()),
            });
            return None;
        }
    };

    if let Some(pk) = parent_kind {
        if !pk.allows_child(kind) {
            diagnostics.push(Diagnostic {
                code: "E005",
                severity: DiagnosticSeverity::Error,
                message: format!(
                    "Invalid C4 nesting: `{:?}` cannot contain `{:?}` (node `{}`)",
                    pk, kind, canonical_id
                ),
                span: node_ast.value.kind.span.clone(),
                help: Some(
                    "C4 nesting order is system -> container -> component -> code (actors cannot have children)."
                        .to_string(),
                ),
            });
        }
    }

    if nodes.contains_key(&canonical_id) {
        diagnostics.push(Diagnostic {
            code: "E003",
            severity: DiagnosticSeverity::Error,
            message: format!("Duplicate canonical node ID `{canonical_id}`"),
            span: node_ast.value.id.span.clone(),
            help: None,
        });
        return None;
    }

    let shape = match &node_ast.value.shape {
        Some(sh) => match NodeShape::parse(&sh.value) {
            Some(parsed) => parsed,
            None => {
                diagnostics.push(Diagnostic {
                    code: "E006",
                    severity: DiagnosticSeverity::Error,
                    message: format!("Invalid node shape `{}`", sh.value),
                    span: sh.span.clone(),
                    help: Some(
                        "Expected one of: box, person, database, queue, browser, cli, hex."
                            .to_string(),
                    ),
                });
                NodeShape::Box
            }
        },
        None => match kind {
            NodeKind::Actor => NodeShape::Person,
            _ => NodeShape::Box,
        },
    };

    let mut node_doc_ids = Vec::new();
    for d in &node_ast.value.docs {
        if let Some(did) = register_doc(
            d,
            file_dir,
            base_dir,
            file_sources,
            symbols,
            docs,
            doc_path_to_id,
            watched_paths,
            diagnostics,
        ) {
            node_doc_ids.push(did);
        }
    }

    let mut node_spec_ids = Vec::new();
    for sp in &node_ast.value.specs {
        if let Some(sid) = register_spec(
            sp,
            kind.as_spec_level(),
            SpecTarget {
                r#type: SpecTargetType::Node,
                id: canonical_id.clone(),
            },
            file_dir,
            base_dir,
            file_sources,
            symbols,
            specs,
            docs,
            doc_path_to_id,
            watched_paths,
            diagnostics,
        ) {
            node_spec_ids.push(sid);
        }
    }

    for iu in &node_ast.value.uses {
        symbols.node_refs.push((
            iu.value.to.value.clone(),
            token_span(file_sources, &iu.value.to.span, &iu.value.to.value),
        ));
        let contract = iu.value.contract.as_ref().map(|c| {
            let fs_path = validate_file_ref(
                &c.value.path,
                file_dir,
                "contract",
                watched_paths,
                diagnostics,
            );
            if let Some(ref target) = fs_path {
                symbols.file_refs.push(FileRefSymbol {
                    target: target.clone(),
                    raw_path: c.value.path.value.clone(),
                    kind: FileRefKind::Contract,
                    span: token_span(file_sources, &c.value.path.span, &c.value.path.value),
                });
            }
            EdgeContractRef {
                path: c.value.path.value.clone(),
                format: c.value.format.as_ref().map(|f| f.value.clone()),
                summary: c.value.summary.as_ref().map(|s| s.value.clone()),
                preview_html: None,
                fs_path,
            }
        });
        pending_relations.push(PendingRelation {
            explicit_id: None,
            from: canonical_id.clone(),
            from_span: iu.span.clone(),
            to: iu.value.to.clone(),
            label: iu.value.label.value.clone(),
            protocol: iu.value.protocol.as_ref().map(|p| p.value.clone()),
            tags: iu.value.tags.iter().map(|t| t.value.clone()).collect(),
            r#async: iu.value.r#async,
            contract,
            docs: iu
                .value
                .docs
                .iter()
                .map(|d| (d.clone(), file_dir.to_path_buf()))
                .collect(),
            specs: iu.value.specs.clone(),
            file_dir: file_dir.to_path_buf(),
        });
    }

    let l4_mode = match &node_ast.value.l4 {
        Some(m) => match L4Mode::parse(&m.value) {
            Some(parsed) => parsed,
            None => {
                diagnostics.push(Diagnostic {
                    code: "E006",
                    severity: DiagnosticSeverity::Error,
                    message: format!("Unknown `node.l4` mode `{}`", m.value),
                    span: m.span.clone(),
                    help: Some("Expected one of: auto, manual, off.".to_string()),
                });
                default_l4_mode
            }
        },
        None => default_l4_mode,
    };

    let mut child_ids = Vec::new();
    for ch in &node_ast.value.children {
        if let Some(cid) = collect_node(
            ch,
            Some(&canonical_id),
            Some(kind),
            default_l4_mode,
            file_dir,
            base_dir,
            file_sources,
            symbols,
            nodes,
            specs,
            docs,
            doc_path_to_id,
            watched_paths,
            pending_relations,
            diagnostics,
        ) {
            child_ids.push(cid);
        }
    }

    let source_list: Vec<String> = node_ast
        .value
        .source
        .iter()
        .map(|s| s.value.clone())
        .collect();

    nodes.insert(
        canonical_id.clone(),
        GraphNode {
            id: canonical_id.clone(),
            parent: parent_id.map(|p| p.to_string()),
            children: child_ids,
            kind,
            shape,
            external: if node_ast.value.external {
                Some(true)
            } else {
                None
            },
            name: node_ast.value.name.value.clone(),
            summary: node_ast.value.summary.as_ref().map(|s| s.value.clone()),
            description_html: None,
            description_markdown: node_ast.value.description.as_ref().map(|d| d.value.clone()),
            tech: node_ast.value.tech.iter().map(|t| t.value.clone()).collect(),
            tags: node_ast.value.tags.iter().map(|t| t.value.clone()).collect(),
            source: if source_list.is_empty() {
                None
            } else {
                Some(source_list)
            },
            doc_ids: node_doc_ids,
            spec_ids: node_spec_ids,
            health: VerificationRollup::default(),
            auto_extracted: None,
            l4_mode,
        },
    );

    Some(canonical_id)
}

#[allow(clippy::too_many_arguments)]
fn register_spec(
    sp: &Spanned<SpecAst>,
    level: SpecLevel,
    target: SpecTarget,
    file_dir: &Path,
    base_dir: &Path,
    file_sources: &HashMap<&Path, &str>,
    symbols: &mut SymbolIndex,
    specs: &mut BTreeMap<String, GraphSpec>,
    docs: &mut BTreeMap<String, CompiledDoc>,
    doc_path_to_id: &mut HashMap<PathBuf, String>,
    watched_paths: &mut Vec<PathBuf>,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<String> {
    let spec_id = sp.value.id.value.trim().to_string();
    if specs.contains_key(&spec_id) {
        diagnostics.push(Diagnostic {
            code: "E003",
            severity: DiagnosticSeverity::Error,
            message: format!("Duplicate specification ID `{spec_id}`"),
            span: sp.value.id.span.clone(),
            help: None,
        });
        return None;
    }

    symbols
        .spec_defs
        .entry(spec_id.clone())
        .or_insert_with(|| token_span(file_sources, &sp.value.id.span, &sp.value.id.value));

    let kind = match &sp.value.kind {
        Some(k) => match crate::ir::SpecKind::parse(&k.value) {
            Some(parsed) => parsed,
            None => {
                diagnostics.push(Diagnostic {
                    code: "E006",
                    severity: DiagnosticSeverity::Error,
                    message: format!("Unknown spec kind `{}`", k.value),
                    span: k.span.clone(),
                    help: Some(
                        "Expected one of: functional, contract, invariant, nfr, security."
                            .to_string(),
                    ),
                });
                crate::ir::SpecKind::Functional
            }
        },
        None => {
            if level == SpecLevel::Contract {
                crate::ir::SpecKind::Contract
            } else {
                crate::ir::SpecKind::Functional
            }
        }
    };

    let status = match &sp.value.status {
        Some(st) => match crate::ir::SpecStatus::parse(&st.value) {
            Some(parsed) => parsed,
            None => {
                diagnostics.push(Diagnostic {
                    code: "E006",
                    severity: DiagnosticSeverity::Error,
                    message: format!("Unknown spec status `{}`", st.value),
                    span: st.span.clone(),
                    help: Some("Expected one of: draft, accepted, deprecated.".to_string()),
                });
                crate::ir::SpecStatus::Accepted
            }
        },
        None => crate::ir::SpecStatus::Accepted,
    };

    if sp.value.text.is_none()
        && sp.value.criteria.is_empty()
        && sp.value.scenarios.is_empty()
        && sp.value.spec_ref.is_none()
    {
        diagnostics.push(Diagnostic {
            code: "W002",
            severity: DiagnosticSeverity::Warning,
            message: format!(
                "Specification `{spec_id}` has no `text`, `criteria`, `scenarios`, or `spec_ref`"
            ),
            span: sp.span.clone(),
            help: Some("Add verifiable criteria or scenarios.".to_string()),
        });
    }

    let mut doc_ids = Vec::new();
    for d in &sp.value.docs {
        if let Some(did) = register_doc(
            d,
            file_dir,
            base_dir,
            file_sources,
            symbols,
            docs,
            doc_path_to_id,
            watched_paths,
            diagnostics,
        ) {
            doc_ids.push(did);
        }
    }

    let source_ref = sp.value.spec_ref.as_ref().map(|sr| {
        let raw_path = sr.value.path.value.as_str();
        let (clean_path, anchor) = match raw_path.split_once('#') {
            Some((p, sec)) => (p, Some(sec.to_string())),
            None => (raw_path, None),
        };
        let path_spanned = Spanned::new(clean_path.to_string(), sr.value.path.span.clone());
        let fs_path = validate_file_ref(
            &path_spanned,
            file_dir,
            "spec_ref",
            watched_paths,
            diagnostics,
        );
        if let Some(ref canon) = fs_path {
            symbols.file_refs.push(FileRefSymbol {
                target: canon.clone(),
                raw_path: sr.value.path.value.clone(),
                kind: FileRefKind::SpecRef,
                span: token_span(file_sources, &sr.value.path.span, &sr.value.path.value),
            });
        }
        let section = sr
            .value
            .section
            .as_ref()
            .map(|s| s.value.clone())
            .or(anchor);
        SpecSourceRef {
            path: clean_path.to_string(),
            line: sr.value.line,
            section,
            symbol: sr.value.symbol.as_ref().map(|s| s.value.clone()),
            fs_path,
        }
    });

    let criteria: Vec<String> = sp
        .value
        .criteria
        .iter()
        .map(|c| c.value.clone())
        .collect();
    let scenarios: Vec<SpecScenario> = sp
        .value
        .scenarios
        .iter()
        .map(|sc| SpecScenario {
            name: sc.value.name.value.clone(),
            given: if sc.value.given.is_empty() {
                None
            } else {
                Some(sc.value.given.iter().map(|g| g.value.clone()).collect())
            },
            when: sc.value.when.as_ref().map(|w| w.value.clone()),
            then: sc.value.then.iter().map(|t| t.value.clone()).collect(),
        })
        .collect();

    specs.insert(
        spec_id.clone(),
        GraphSpec {
            id: spec_id.clone(),
            title: sp.value.title.value.clone(),
            kind,
            status,
            level,
            target,
            text: sp.value.text.as_ref().map(|t| t.value.clone()),
            criteria: if criteria.is_empty() {
                None
            } else {
                Some(criteria)
            },
            scenarios: if scenarios.is_empty() {
                None
            } else {
                Some(scenarios)
            },
            doc_ids,
            source_ref,
            traces: Vec::new(),
            verify_state: crate::ir::VerifyState::Untraced,
        },
    );

    Some(spec_id)
}

fn validate_file_ref(
    rel: &Spanned<String>,
    file_dir: &Path,
    label: &str,
    watched_paths: &mut Vec<PathBuf>,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<PathBuf> {
    let target = file_dir.join(&rel.value);
    match fs::canonicalize(&target) {
        Ok(canon) => {
            watched_paths.push(canon.clone());
            Some(canon)
        }
        Err(_) => {
            diagnostics.push(Diagnostic {
                code: "E001",
                severity: DiagnosticSeverity::Error,
                message: format!("Missing {label} file `{}`", rel.value),
                span: rel.span.clone(),
                help: Some(format!("Resolved path `{}` does not exist.", target.display())),
            });
            None
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn register_doc(
    doc_ref: &Spanned<String>,
    file_dir: &Path,
    base_dir: &Path,
    file_sources: &HashMap<&Path, &str>,
    symbols: &mut SymbolIndex,
    docs: &mut BTreeMap<String, CompiledDoc>,
    doc_path_to_id: &mut HashMap<PathBuf, String>,
    watched_paths: &mut Vec<PathBuf>,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<String> {
    let canon = validate_file_ref(doc_ref, file_dir, "docs", watched_paths, diagnostics)?;
    symbols.file_refs.push(FileRefSymbol {
        target: canon.clone(),
        raw_path: doc_ref.value.clone(),
        kind: FileRefKind::Doc,
        span: token_span(file_sources, &doc_ref.span, &doc_ref.value),
    });
    if let Some(existing) = doc_path_to_id.get(&canon) {
        return Some(existing.clone());
    }

    let raw = match fs::read_to_string(&canon) {
        Ok(s) => s,
        Err(err) => {
            diagnostics.push(Diagnostic {
                code: "E001",
                severity: DiagnosticSeverity::Error,
                message: format!("Cannot read doc `{}`: {err}", doc_ref.value),
                span: doc_ref.span.clone(),
                help: None,
            });
            return None;
        }
    };

    let title = raw
        .lines()
        .find_map(|line| line.strip_prefix("# ").map(|t| t.trim().to_string()))
        .unwrap_or_else(|| {
            canon
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("Document")
                .to_string()
        });

    let rel_display = canon
        .strip_prefix(base_dir)
        .unwrap_or(&canon)
        .to_string_lossy()
        .replace('\\', "/");

    let doc_id = format!("doc:{}", docs.len() + 1);
    doc_path_to_id.insert(canon.clone(), doc_id.clone());
    docs.insert(
        doc_id.clone(),
        CompiledDoc {
            id: doc_id.clone(),
            title,
            path: rel_display,
            fs_path: canon,
            html: raw, // Raw markdown initially; crates/bundle compiles & sanitizes to HTML
        },
    );

    Some(doc_id)
}

fn suggest_node_help(target: &str, nodes: &BTreeMap<String, GraphNode>) -> Option<String> {
    let mut best: Option<(&str, usize)> = None;
    for id in nodes.keys() {
        let d = edit_distance(target, id);
        if d <= 4 && best.is_none_or(|(_, bd)| d < bd) {
            best = Some((id.as_str(), d));
        }
    }
    best.map(|(cand, _)| format!("Did you mean `{cand}`?"))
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

fn slugify(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev_dash = false;
    for ch in s.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    if out.is_empty() {
        "rel".to_string()
    } else {
        out
    }
}
