pub mod actions;
pub mod code_spec;
pub mod completion;
pub mod diagnostics;
pub mod ergonomics;
pub mod inlay;
pub mod lenses;
pub mod links;
pub mod schema_meta;
pub mod semantic_tokens;
pub mod symbols_nav;
pub mod yaml_ctx;

use see4spec_core::ir::{
    CompiledGraph, NodeKind, SpecKind, SpecStatus, VerificationRollup, VerifyState,
};
use see4spec_core::loader::load_project_tolerant;
use see4spec_core::symbols::{FileRefKind, SymbolHit, SymbolIndex, SymbolSpan};
use see4spec_core::validate::compile_project;
use see4spec_trace::{
    hydrate_and_import_specs_with_overlays, ingest_results, is_supported_source_ext,
    list_markdown_headings, scan_traces_with_overlays,
};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct LspConfig {
    pub entry: PathBuf,
    pub results: Vec<PathBuf>,
    pub strict: bool,
    pub check_traces: bool,
    pub warn_unimported_files: bool,
    pub warn_untraced_accepted: bool,
    pub code_lens: bool,
    pub inlay_hints: bool,
    pub code_annotations: bool,
}

impl LspConfig {
    pub fn new(entry: PathBuf, results: Vec<PathBuf>) -> Self {
        Self {
            entry,
            results,
            strict: false,
            check_traces: true,
            warn_unimported_files: true,
            warn_untraced_accepted: true,
            code_lens: true,
            inlay_hints: true,
            code_annotations: true,
        }
    }
}

struct CompiledSnapshot {
    graph: CompiledGraph,
    symbols: SymbolIndex,
    watched_paths: Vec<PathBuf>,
    source_roots: Vec<PathBuf>,
    workspace_root: PathBuf,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct LspPosition {
    line: usize,
    character: usize,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct LspRange {
    start: LspPosition,
    end: LspPosition,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct LspLocation {
    uri: String,
    range: LspRange,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct LspTextEdit {
    range: LspRange,
    new_text: String,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct WorkspaceStatus {
    loaded: bool,
    nodes: usize,
    edges: usize,
    flows: usize,
    specs: VerificationRollup,
    dangling_traces: usize,
    errors: usize,
    warnings: usize,
}

struct LspServer {
    config: LspConfig,
    overlays: HashMap<PathBuf, String>,
    published_uris: HashSet<String>,
    last_valid: Option<CompiledSnapshot>,
    last_status: WorkspaceStatus,
    shutdown_requested: bool,
}

pub fn serve_lsp<R: BufRead, W: Write>(
    mut reader: R,
    mut writer: W,
    config: LspConfig,
) -> io::Result<()> {
    let mut server = LspServer {
        config,
        overlays: HashMap::new(),
        published_uris: HashSet::new(),
        last_valid: None,
        last_status: WorkspaceStatus::default(),
        shutdown_requested: false,
    };

    while let Some(msg) = read_lsp_message(&mut reader)? {
        let id = msg.get("id").cloned();
        let method = msg
            .get("method")
            .and_then(|m| m.as_str())
            .unwrap_or("")
            .to_string();
        let params = msg.get("params").cloned().unwrap_or(Value::Null);

        if method == "exit" {
            break;
        }

        if let Some(req_id) = id {
            let response = server.handle_request(req_id, &method, &params);
            write_lsp_message(&mut writer, &response)?;
        } else {
            server.handle_notification(&method, &params, &mut writer)?;
        }
    }

    Ok(())
}

impl LspServer {
    fn handle_request(&mut self, id: Value, method: &str, params: &Value) -> Value {
        if self.shutdown_requested && method != "exit" {
            return rpc_error(id, -32600, "Server is shutting down");
        }
        match method {
            "initialize" => {
                if let Some(opts) = params.get("initializationOptions") {
                    self.apply_settings(opts);
                }
                rpc_ok(
                    id,
                    json!({
                        "serverInfo": {
                            "name": "see4spec-lsp",
                            "version": env!("CARGO_PKG_VERSION"),
                        },
                        "capabilities": {
                            "textDocumentSync": 1,
                            "definitionProvider": true,
                            "referencesProvider": true,
                            "hoverProvider": true,
                            "documentSymbolProvider": true,
                            "workspaceSymbolProvider": true,
                            "documentLinkProvider": {
                                "resolveProvider": false
                            },
                            "codeLensProvider": {
                                "resolveProvider": false
                            },
                            "inlayHintProvider": true,
                            "semanticTokensProvider": {
                                "legend": {
                                    "tokenTypes": semantic_tokens::TOKEN_TYPES,
                                    "tokenModifiers": semantic_tokens::TOKEN_MODIFIERS,
                                },
                                "full": true
                            },
                            "documentHighlightProvider": true,
                            "foldingRangeProvider": true,
                            "callHierarchyProvider": true,
                            "completionProvider": {
                                "triggerCharacters": [":", " ", ".", "/", "#", "-", "[", "@"]
                            },
                            "codeActionProvider": {
                                "codeActionKinds": ["quickfix"]
                            },
                            "renameProvider": {
                                "prepareProvider": true
                            }
                        }
                    }),
                )
            }
            "shutdown" => {
                self.shutdown_requested = true;
                rpc_ok(id, Value::Null)
            }
            "textDocument/definition" => rpc_ok(id, self.handle_definition(params)),
            "textDocument/references" => rpc_ok(id, self.handle_references(params)),
            "textDocument/hover" => rpc_ok(id, self.handle_hover(params)),
            "textDocument/documentSymbol" => rpc_ok(id, self.handle_document_symbol(params)),
            "workspace/symbol" => rpc_ok(id, self.handle_workspace_symbol(params)),
            "textDocument/documentLink" => rpc_ok(id, self.handle_document_link(params)),
            "textDocument/codeLens" => rpc_ok(id, self.handle_code_lens(params)),
            "textDocument/inlayHint" => rpc_ok(id, self.handle_inlay_hint(params)),
            "textDocument/semanticTokens/full" => rpc_ok(id, self.handle_semantic_tokens_full(params)),
            "textDocument/documentHighlight" => rpc_ok(id, self.handle_document_highlight(params)),
            "textDocument/foldingRange" => rpc_ok(id, self.handle_folding_range(params)),
            "textDocument/prepareCallHierarchy" => {
                rpc_ok(id, self.handle_prepare_call_hierarchy(params))
            }
            "callHierarchy/incomingCalls" => rpc_ok(id, self.handle_incoming_calls(params)),
            "callHierarchy/outgoingCalls" => rpc_ok(id, self.handle_outgoing_calls(params)),
            "see4spec/status" => {
                rpc_ok(id, serde_json::to_value(&self.last_status).unwrap_or(Value::Null))
            }
            "textDocument/completion" => rpc_ok(id, self.handle_completion(params)),
            "textDocument/codeAction" => rpc_ok(id, self.handle_code_action(params)),
            "textDocument/prepareRename" => rpc_ok(id, self.handle_prepare_rename(params)),
            "textDocument/rename" => match self.handle_rename(params) {
                Ok(edit) => rpc_ok(id, edit),
                Err(msg) => rpc_error(id, -32602, &msg),
            },
            _ => rpc_error(id, -32601, &format!("Method not found: {method}")),
        }
    }

    fn handle_notification<W: Write>(
        &mut self,
        method: &str,
        params: &Value,
        writer: &mut W,
    ) -> io::Result<()> {
        match method {
            "initialized" => {
                self.refresh_and_publish(writer)?;
            }
            "textDocument/didOpen" => {
                if let Some(td) = params.get("textDocument") {
                    if let (Some(uri), Some(text)) = (
                        td.get("uri").and_then(|u| u.as_str()),
                        td.get("text").and_then(|t| t.as_str()),
                    ) {
                        if let Some(path) = uri_to_path(uri) {
                            self.overlays.insert(canon_or_keep(&path), text.to_string());
                            self.refresh_and_publish(writer)?;
                        }
                    }
                }
            }
            "textDocument/didChange" => {
                if let (Some(uri), Some(changes)) = (
                    params
                        .get("textDocument")
                        .and_then(|t| t.get("uri"))
                        .and_then(|u| u.as_str()),
                    params.get("contentChanges").and_then(|c| c.as_array()),
                ) {
                    if let (Some(path), Some(last)) = (uri_to_path(uri), changes.last()) {
                        if let Some(text) = last.get("text").and_then(|t| t.as_str()) {
                            self.overlays.insert(canon_or_keep(&path), text.to_string());
                            self.refresh_and_publish(writer)?;
                        }
                    }
                }
            }
            "textDocument/didSave" => {
                if let Some(uri) = params
                    .get("textDocument")
                    .and_then(|t| t.get("uri"))
                    .and_then(|u| u.as_str())
                {
                    if let Some(path) = uri_to_path(uri) {
                        let key = canon_or_keep(&path);
                        if let Some(text) = params.get("text").and_then(|t| t.as_str()) {
                            self.overlays.insert(key, text.to_string());
                        } else {
                            self.overlays.remove(&key);
                        }
                        self.refresh_and_publish(writer)?;
                    }
                }
            }
            "textDocument/didClose" => {
                if let Some(uri) = params
                    .get("textDocument")
                    .and_then(|t| t.get("uri"))
                    .and_then(|u| u.as_str())
                {
                    if let Some(path) = uri_to_path(uri) {
                        self.overlays.remove(&canon_or_keep(&path));
                        self.refresh_and_publish(writer)?;
                    }
                }
            }
            "workspace/didChangeWatchedFiles" => {
                self.refresh_and_publish(writer)?;
            }
            "workspace/didChangeConfiguration" => {
                if let Some(settings) = params.get("settings") {
                    let section = settings.get("see4spec").unwrap_or(settings);
                    self.apply_settings(section);
                }
                self.refresh_and_publish(writer)?;
            }
            _ => {}
        }
        Ok(())
    }

    fn apply_settings(&mut self, settings: &Value) {
        if let Some(v) = settings.get("strict").and_then(|v| v.as_bool()) {
            self.config.strict = v;
        }
        if let Some(v) = settings.get("checkTraces").and_then(|v| v.as_bool()) {
            self.config.check_traces = v;
        }
        if let Some(v) = settings
            .get("warnUnimportedFiles")
            .and_then(|v| v.as_bool())
        {
            self.config.warn_unimported_files = v;
        }
        if let Some(v) = settings
            .get("warnUntracedAccepted")
            .and_then(|v| v.as_bool())
        {
            self.config.warn_untraced_accepted = v;
        }
        if let Some(v) = settings.get("codeLens").and_then(|v| v.as_bool()) {
            self.config.code_lens = v;
        }
        if let Some(v) = settings.get("inlayHints").and_then(|v| v.as_bool()) {
            self.config.inlay_hints = v;
        }
        if let Some(v) = settings.get("codeAnnotations").and_then(|v| v.as_bool()) {
            self.config.code_annotations = v;
        }
        if let Some(arr) = settings.get("results").and_then(|v| v.as_array()) {
            let root = self.resolve_workspace_root();
            self.config.results = arr
                .iter()
                .filter_map(|v| v.as_str())
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .map(|s| {
                    let p = PathBuf::from(s);
                    if p.is_absolute() {
                        p
                    } else {
                        root.join(p)
                    }
                })
                .collect();
        }
    }

    fn is_arch_yaml(&self, path: &Path) -> bool {
        let canon = canon_or_keep(path);
        let is_yaml = canon
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("yaml") || e.eq_ignore_ascii_case("yml"));
        if !is_yaml {
            return false;
        }
        let entry_canon = canon_or_keep(&self.config.entry);
        if let Some(arch_dir) = entry_canon.parent() {
            if canon.starts_with(arch_dir) {
                return true;
            }
        }
        self.last_valid.as_ref().is_some_and(|snap| {
            snap.watched_paths
                .iter()
                .any(|wp| canon_or_keep(wp) == canon)
        })
    }

    fn is_source_code(&self, path: &Path) -> bool {
        let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
            return false;
        };
        if !is_supported_source_ext(ext) {
            return false;
        }
        let canon = canon_or_keep(path);
        let ws_root = self
            .last_valid
            .as_ref()
            .map(|s| s.workspace_root.clone())
            .unwrap_or_else(|| self.resolve_workspace_root());
        if canon.starts_with(&ws_root) {
            return true;
        }
        self.last_valid
            .as_ref()
            .is_some_and(|s| s.source_roots.iter().any(|r| canon.starts_with(r)))
    }

    fn resolve_workspace_root(&self) -> PathBuf {
        let entry_abs = canon_or_keep(&self.config.entry);
        let root = entry_abs
            .parent()
            .and_then(|p| p.parent())
            .or_else(|| entry_abs.parent())
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
        canon_or_keep(&root)
    }

    fn refresh_and_publish<W: Write>(&mut self, writer: &mut W) -> io::Result<()> {
        let mut per_uri: BTreeMap<String, Vec<Value>> = BTreeMap::new();
        let mut disk_cache: HashMap<PathBuf, String> = HashMap::new();

        let tolerant = load_project_tolerant(&self.config.entry, &self.overlays);
        for err in &tolerant.diagnostics {
            let (uri, diag) =
                diagnostics::load_diag_to_lsp(err, &self.overlays, &mut disk_cache, path_to_uri);
            per_uri.entry(uri).or_default().push(diag);
        }

        if let Some(loaded) = tolerant.project {
            let mut compiled = compile_project(&loaded, self.config.strict);
            let workspace_root = self.resolve_workspace_root();
            let roots = if compiled.source_roots.is_empty() {
                vec![workspace_root.clone()]
            } else {
                compiled
                    .source_roots
                    .iter()
                    .map(|r| canon_or_keep(r))
                    .collect()
            };

            hydrate_and_import_specs_with_overlays(
                &mut compiled.graph,
                &roots,
                &workspace_root,
                &self.overlays,
            );
            let trace_report = scan_traces_with_overlays(
                &mut compiled.graph,
                &roots,
                &workspace_root,
                &self.overlays,
            );
            if !self.config.results.is_empty() {
                let _ = ingest_results(&mut compiled.graph, &self.config.results);
            }

            for diag in &compiled.diagnostics {
                let (uri, lsp_diag) = diagnostics::compile_diag_to_lsp(
                    diag,
                    &compiled.graph,
                    &self.overlays,
                    &mut disk_cache,
                    path_to_uri,
                );
                per_uri.entry(uri).or_default().push(lsp_diag);
            }

            let lint_cfg = diagnostics::LintConfig {
                check_traces: self.config.check_traces,
                warn_unimported_files: self.config.warn_unimported_files,
                warn_untraced_accepted: self.config.warn_untraced_accepted,
            };
            diagnostics::collect_see4spec_lints(
                &compiled.graph,
                &compiled.symbols,
                &trace_report,
                &compiled.watched_paths,
                &self.config.entry,
                &workspace_root,
                &self.overlays,
                &lint_cfg,
                find_spec_tag_cols_in_line,
                path_to_uri,
                &mut per_uri,
            );

            let mut rollup = VerificationRollup::default();
            for s in compiled.graph.specs.values() {
                rollup.add_state(s.verify_state);
            }
            let nodes = compiled.graph.nodes.len();
            let edges = compiled.graph.edges.len();
            let flows = compiled.graph.flows.len();
            let dangling_traces = trace_report.dangling.len();

            self.last_valid = Some(CompiledSnapshot {
                graph: compiled.graph,
                symbols: compiled.symbols,
                watched_paths: compiled.watched_paths,
                source_roots: roots,
                workspace_root,
            });

            let (errors, warnings) = count_diag_severities(&per_uri);
            self.last_status = WorkspaceStatus {
                loaded: true,
                nodes,
                edges,
                flows,
                specs: rollup,
                dangling_traces,
                errors,
                warnings,
            };
        } else {
            let (errors, warnings) = count_diag_severities(&per_uri);
            self.last_status.loaded = false;
            self.last_status.errors = errors;
            self.last_status.warnings = warnings;
        }

        // Clear previously published URIs that now have zero diagnostics
        let mut next_published = HashSet::new();
        for uri in per_uri.keys() {
            next_published.insert(uri.clone());
        }
        let stale: Vec<String> = self
            .published_uris
            .difference(&next_published)
            .cloned()
            .collect();

        for (uri, diags) in per_uri {
            write_lsp_message(
                writer,
                &json!({
                    "jsonrpc": "2.0",
                    "method": "textDocument/publishDiagnostics",
                    "params": {
                        "uri": uri,
                        "diagnostics": diags,
                    }
                }),
            )?;
        }
        for uri in stale {
            write_lsp_message(
                writer,
                &json!({
                    "jsonrpc": "2.0",
                    "method": "textDocument/publishDiagnostics",
                    "params": {
                        "uri": uri,
                        "diagnostics": [],
                    }
                }),
            )?;
        }

        self.published_uris = next_published;
        Ok(())
    }

    fn lookup_symbol(&self, params: &Value) -> Option<(SymbolHit, SymbolSpan)> {
        let snap = self.last_valid.as_ref()?;
        let (path, line, col) = extract_doc_position(params)?;
        if !self.is_arch_yaml(&path) {
            return None;
        }
        snap.symbols.symbol_at(&path, line + 1, col + 1)
    }

    fn handle_definition(&self, params: &Value) -> Value {
        let Some(snap) = self.last_valid.as_ref() else {
            return Value::Null;
        };
        if self.config.code_annotations {
            if let Some((path, line0, char0)) = extract_doc_position(params) {
                if self.is_source_code(&path) {
                    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
                    let text = self.read_doc_text(&path);
                    return code_spec::provide_code_definition(
                        &snap.graph,
                        &snap.symbols,
                        &text,
                        ext,
                        line0,
                        char0,
                        path_to_uri,
                    );
                }
            }
        }
        let Some((hit, _)) = self.lookup_symbol(params) else {
            return Value::Null;
        };

        let loc = match hit {
            SymbolHit::NodeDef(id) | SymbolHit::NodeRef(id) => snap
                .symbols
                .node_defs
                .get(&id)
                .map(|def| span_to_location(&def.span)),
            SymbolHit::FileRef(target) => {
                let mut line0 = 0usize;
                if let Some((path, cur_line0, cur_col0)) = extract_doc_position(params) {
                    let line1 = cur_line0 + 1;
                    let col1 = cur_col0 + 1;
                    if let Some(fr) = snap.symbols.file_refs.iter().find(|fr| {
                        fr.span.line == line1
                            && col1 >= fr.span.col
                            && col1 <= fr.span.col + fr.span.len
                            && canon_or_keep(&fr.span.file) == canon_or_keep(&path)
                    }) {
                        if fr.kind == FileRefKind::SpecRef {
                            if let Some((_, slug)) = fr.raw_path.split_once('#') {
                                line0 = resolve_markdown_anchor_line0(&target, slug).unwrap_or(0);
                            }
                        }
                    }
                }
                Some(LspLocation {
                    uri: path_to_uri(&canon_or_keep(&target)),
                    range: LspRange {
                        start: LspPosition {
                            line: line0,
                            character: 0,
                        },
                        end: LspPosition {
                            line: line0,
                            character: 0,
                        },
                    },
                })
            }
            SymbolHit::SpecDef(id) => {
                if let Some(sr) = snap
                    .graph
                    .specs
                    .get(&id)
                    .and_then(|s| s.source_ref.as_ref())
                {
                    if let Some(fs_path) = &sr.fs_path {
                        let line0 = sr
                            .line
                            .map(|l| l.saturating_sub(1))
                            .or_else(|| {
                                sr.section
                                    .as_deref()
                                    .and_then(|sec| resolve_markdown_anchor_line0(fs_path, sec))
                            })
                            .unwrap_or(0);
                        Some(LspLocation {
                            uri: path_to_uri(&canon_or_keep(fs_path)),
                            range: LspRange {
                                start: LspPosition {
                                    line: line0,
                                    character: 0,
                                },
                                end: LspPosition {
                                    line: line0,
                                    character: 0,
                                },
                            },
                        })
                    } else {
                        snap.symbols.spec_defs.get(&id).map(span_to_location)
                    }
                } else {
                    snap.symbols.spec_defs.get(&id).map(span_to_location)
                }
            }
            SymbolHit::FlowDef(id) => snap.symbols.flow_defs.get(&id).map(span_to_location),
        };

        match loc {
            Some(l) => serde_json::to_value(l).unwrap_or(Value::Null),
            None => Value::Null,
        }
    }

    fn handle_references(&self, params: &Value) -> Value {
        let Some(snap) = self.last_valid.as_ref() else {
            return json!([]);
        };
        let include_decl = params
            .get("context")
            .and_then(|c| c.get("includeDeclaration"))
            .and_then(|v| v.as_bool())
            .unwrap_or(true);

        if self.config.code_annotations {
            if let Some((path, line0, char0)) = extract_doc_position(params) {
                if self.is_source_code(&path) {
                    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
                    let text = self.read_doc_text(&path);
                    let Some(tag) = code_spec::tag_at_position(&text, ext, line0, char0) else {
                        return json!([]);
                    };
                    if !snap.graph.specs.contains_key(&tag.spec_id) {
                        return json!([]);
                    }
                    return Value::Array(code_spec::collect_spec_references(
                        &snap.graph,
                        &snap.symbols,
                        &tag.spec_id,
                        include_decl,
                        &snap.workspace_root,
                        &self.overlays,
                        path_to_uri,
                    ));
                }
            }
        }

        let Some((hit, _)) = self.lookup_symbol(params) else {
            return json!([]);
        };

        let mut locs: Vec<LspLocation> = Vec::new();
        match hit {
            SymbolHit::NodeDef(id) | SymbolHit::NodeRef(id) => {
                for sp in snap.symbols.references_for_node(&id, include_decl) {
                    locs.push(span_to_location(&sp));
                }
            }
            SymbolHit::SpecDef(id) => {
                return Value::Array(code_spec::collect_spec_references(
                    &snap.graph,
                    &snap.symbols,
                    &id,
                    include_decl,
                    &snap.workspace_root,
                    &self.overlays,
                    path_to_uri,
                ));
            }
            SymbolHit::FlowDef(id) => {
                if include_decl {
                    if let Some(sp) = snap.symbols.flow_defs.get(&id) {
                        locs.push(span_to_location(sp));
                    }
                }
            }
            SymbolHit::FileRef(_) => {}
        }

        serde_json::to_value(locs).unwrap_or_else(|_| json!([]))
    }

    fn handle_hover(&self, params: &Value) -> Value {
        if self.config.code_annotations {
            if let (Some(snap), Some((path, line0, char0))) =
                (self.last_valid.as_ref(), extract_doc_position(params))
            {
                if self.is_source_code(&path) {
                    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
                    let text = self.read_doc_text(&path);
                    return code_spec::provide_code_hover(
                        &snap.graph,
                        &text,
                        ext,
                        line0,
                        char0,
                        render_spec_hover,
                    );
                }
            }
        }

        if let Some((hit, span)) = self.lookup_symbol(params) {
            if let Some(snap) = self.last_valid.as_ref() {
                let md = match hit {
                    SymbolHit::NodeDef(id) | SymbolHit::NodeRef(id) => {
                        render_node_hover(&snap.graph, &id)
                    }
                    SymbolHit::SpecDef(id) => render_spec_hover(&snap.graph, &id),
                    SymbolHit::FlowDef(id) => render_flow_hover(&snap.graph, &id),
                    SymbolHit::FileRef(target) => Some(format!(
                        "**File Reference**\n\nResolved target: `{}`\n\nExists: `{}`",
                        target.display(),
                        target.exists()
                    )),
                };
                if let Some(value) = md {
                    return json!({
                        "contents": {
                            "kind": "markdown",
                            "value": value,
                        },
                        "range": span_to_range(&span),
                    });
                }
            }
        }

        let Some((path, line0, char0)) = extract_doc_position(params) else {
            return Value::Null;
        };
        if !self.is_arch_yaml(&path) {
            return Value::Null;
        }
        let text = self.read_doc_text(&path);
        hover_schema_at_cursor(&text, line0, char0).unwrap_or(Value::Null)
    }

    fn handle_completion(&self, params: &Value) -> Value {
        let Some((path, line0, char0)) = extract_doc_position(params) else {
            return json!([]);
        };
        if self.config.code_annotations && self.is_source_code(&path) {
            let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
            let text = self.read_doc_text(&path);
            let graph = self.last_valid.as_ref().map(|s| &s.graph);
            return code_spec::provide_code_completions(graph, &text, ext, line0, char0);
        }
        if !self.is_arch_yaml(&path) {
            return json!([]);
        }

        let key = canon_or_keep(&path);
        let text = self.read_doc_text(&key);
        let workspace_root = self
            .last_valid
            .as_ref()
            .map(|s| s.workspace_root.clone())
            .unwrap_or_else(|| self.resolve_workspace_root());
        let graph = self.last_valid.as_ref().map(|s| &s.graph);

        completion::provide_completions(graph, &key, &text, line0, char0, &workspace_root)
    }

    fn handle_code_action(&self, params: &Value) -> Value {
        let graph = self.last_valid.as_ref().map(|s| &s.graph);
        let symbols = self.last_valid.as_ref().map(|s| &s.symbols);
        let ws_root = self
            .last_valid
            .as_ref()
            .map(|s| s.workspace_root.clone())
            .unwrap_or_else(|| self.resolve_workspace_root());
        actions::provide_code_actions(
            graph,
            symbols,
            &self.overlays,
            Some(ws_root.as_path()),
            params,
            uri_to_path,
            path_to_uri,
        )
    }

    fn read_doc_text(&self, path: &Path) -> String {
        let key = canon_or_keep(path);
        self.overlays
            .get(&key)
            .cloned()
            .or_else(|| fs::read_to_string(&key).ok())
            .unwrap_or_default()
    }

    fn handle_document_symbol(&self, params: &Value) -> Value {
        let Some(snap) = self.last_valid.as_ref() else {
            return json!([]);
        };
        let Some(uri) = params
            .get("textDocument")
            .and_then(|t| t.get("uri"))
            .and_then(|u| u.as_str())
        else {
            return json!([]);
        };
        let Some(path) = uri_to_path(uri) else {
            return json!([]);
        };
        if !self.is_arch_yaml(&path) {
            return json!([]);
        }
        let text = self.read_doc_text(&path);
        symbols_nav::provide_document_symbols(&snap.graph, &snap.symbols, &path, &text)
    }

    fn handle_workspace_symbol(&self, params: &Value) -> Value {
        let Some(snap) = self.last_valid.as_ref() else {
            return json!([]);
        };
        let query = params
            .get("query")
            .and_then(|v| v.as_str())
            .unwrap_or_default();
        symbols_nav::provide_workspace_symbols(&snap.graph, &snap.symbols, query, path_to_uri)
    }

    fn handle_document_link(&self, params: &Value) -> Value {
        let Some(snap) = self.last_valid.as_ref() else {
            return json!([]);
        };
        let Some(uri) = params
            .get("textDocument")
            .and_then(|t| t.get("uri"))
            .and_then(|u| u.as_str())
        else {
            return json!([]);
        };
        let Some(path) = uri_to_path(uri) else {
            return json!([]);
        };
        if !self.is_arch_yaml(&path) {
            return json!([]);
        }
        let text = self.read_doc_text(&path);
        links::provide_document_links(
            &snap.symbols,
            &path,
            &text,
            &snap.workspace_root,
            path_to_uri,
        )
    }

    fn handle_code_lens(&self, params: &Value) -> Value {
        if !self.config.code_lens {
            return json!([]);
        }
        let Some(snap) = self.last_valid.as_ref() else {
            return json!([]);
        };
        let Some(uri) = params
            .get("textDocument")
            .and_then(|t| t.get("uri"))
            .and_then(|u| u.as_str())
        else {
            return json!([]);
        };
        let Some(path) = uri_to_path(uri) else {
            return json!([]);
        };
        if self.config.code_annotations && self.is_source_code(&path) {
            let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
            let text = self.read_doc_text(&path);
            return code_spec::provide_code_lenses_for_source(
                &snap.graph,
                &snap.symbols,
                &path,
                &text,
                ext,
                &snap.workspace_root,
                path_to_uri,
            );
        }
        if !self.is_arch_yaml(&path) {
            return json!([]);
        }
        lenses::provide_code_lenses(
            &snap.graph,
            &snap.symbols,
            &path,
            &snap.workspace_root,
            path_to_uri,
        )
    }

    fn handle_inlay_hint(&self, params: &Value) -> Value {
        if !self.config.inlay_hints {
            return json!([]);
        }
        let Some(snap) = self.last_valid.as_ref() else {
            return json!([]);
        };
        let Some(uri) = params
            .get("textDocument")
            .and_then(|t| t.get("uri"))
            .and_then(|u| u.as_str())
        else {
            return json!([]);
        };
        let Some(path) = uri_to_path(uri) else {
            return json!([]);
        };
        let start_line0 = params
            .get("range")
            .and_then(|r| r.get("start"))
            .and_then(|s| s.get("line"))
            .and_then(|l| l.as_u64())
            .unwrap_or(0) as usize;
        let end_line0 = params
            .get("range")
            .and_then(|r| r.get("end"))
            .and_then(|e| e.get("line"))
            .and_then(|l| l.as_u64())
            .unwrap_or(usize::MAX as u64) as usize;
        if self.config.code_annotations && self.is_source_code(&path) {
            let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
            let text = self.read_doc_text(&path);
            return code_spec::provide_inlay_hints_for_source(
                &snap.graph,
                &text,
                ext,
                start_line0,
                end_line0,
            );
        }
        if !self.is_arch_yaml(&path) {
            return json!([]);
        }
        inlay::provide_inlay_hints(&snap.graph, &snap.symbols, &path, start_line0, end_line0)
    }

    fn handle_semantic_tokens_full(&self, params: &Value) -> Value {
        let Some(snap) = self.last_valid.as_ref() else {
            return json!({ "data": [] });
        };
        let Some(uri) = params
            .get("textDocument")
            .and_then(|t| t.get("uri"))
            .and_then(|u| u.as_str())
        else {
            return json!({ "data": [] });
        };
        let Some(path) = uri_to_path(uri) else {
            return json!({ "data": [] });
        };
        if !self.is_arch_yaml(&path) {
            return json!({ "data": [] });
        }
        semantic_tokens::provide_semantic_tokens_full(&snap.graph, &snap.symbols, &path)
    }

    fn handle_document_highlight(&self, params: &Value) -> Value {
        let Some((path, line0, char0)) = extract_doc_position(params) else {
            return json!([]);
        };
        if self.config.code_annotations && self.is_source_code(&path) {
            let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
            let text = self.read_doc_text(&path);
            return ergonomics::provide_code_highlights(&text, ext, line0, char0);
        }
        let Some(snap) = self.last_valid.as_ref() else {
            return json!([]);
        };
        if !self.is_arch_yaml(&path) {
            return json!([]);
        }
        ergonomics::provide_yaml_highlights(&snap.symbols, &path, line0, char0)
    }

    fn handle_folding_range(&self, params: &Value) -> Value {
        let Some(snap) = self.last_valid.as_ref() else {
            return json!([]);
        };
        let Some(uri) = params
            .get("textDocument")
            .and_then(|t| t.get("uri"))
            .and_then(|u| u.as_str())
        else {
            return json!([]);
        };
        let Some(path) = uri_to_path(uri) else {
            return json!([]);
        };
        if !self.is_arch_yaml(&path) {
            return json!([]);
        }
        let text = self.read_doc_text(&path);
        ergonomics::provide_folding_ranges(&snap.symbols, &path, &text)
    }

    fn handle_prepare_call_hierarchy(&self, params: &Value) -> Value {
        let Some(snap) = self.last_valid.as_ref() else {
            return Value::Null;
        };
        let Some((path, line0, char0)) = extract_doc_position(params) else {
            return Value::Null;
        };
        if !self.is_arch_yaml(&path) {
            return Value::Null;
        }
        ergonomics::prepare_call_hierarchy(
            &snap.graph,
            &snap.symbols,
            &path,
            line0,
            char0,
            &self.overlays,
            path_to_uri,
        )
    }

    fn handle_incoming_calls(&self, params: &Value) -> Value {
        let Some(snap) = self.last_valid.as_ref() else {
            return json!([]);
        };
        let Some(item) = params.get("item") else {
            return json!([]);
        };
        ergonomics::incoming_calls(
            &snap.graph,
            &snap.symbols,
            item,
            &self.overlays,
            path_to_uri,
        )
    }

    fn handle_outgoing_calls(&self, params: &Value) -> Value {
        let Some(snap) = self.last_valid.as_ref() else {
            return json!([]);
        };
        let Some(item) = params.get("item") else {
            return json!([]);
        };
        ergonomics::outgoing_calls(
            &snap.graph,
            &snap.symbols,
            item,
            &self.overlays,
            path_to_uri,
        )
    }

    fn handle_prepare_rename(&self, params: &Value) -> Value {
        if let Some((hit, span)) = self.lookup_symbol(params) {
            let placeholder = match hit {
                SymbolHit::NodeDef(id) => self
                    .last_valid
                    .as_ref()
                    .and_then(|s| s.symbols.node_defs.get(&id))
                    .map(|d| d.raw_id.clone())
                    .unwrap_or(id),
                SymbolHit::NodeRef(id) | SymbolHit::SpecDef(id) | SymbolHit::FlowDef(id) => id,
                SymbolHit::FileRef(_) => return Value::Null,
            };
            return json!({
                "range": span_to_range(&span),
                "placeholder": placeholder,
            });
        }

        if self.config.code_annotations {
            if let (Some(snap), Some((path, line0, char0))) =
                (self.last_valid.as_ref(), extract_doc_position(params))
            {
                if self.is_source_code(&path) {
                    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
                    let text = self.read_doc_text(&path);
                    if let Some(tag) = code_spec::tag_at_position(&text, ext, line0, char0) {
                        if snap.graph.specs.contains_key(&tag.spec_id) {
                            return json!({
                                "range": {
                                    "start": { "line": tag.line0, "character": tag.id_start_col0 },
                                    "end": { "line": tag.line0, "character": tag.id_end_col0 },
                                },
                                "placeholder": tag.spec_id,
                            });
                        }
                    }
                }
            }
        }

        Value::Null
    }

    fn handle_rename(&self, params: &Value) -> Result<Value, String> {
        let snap = self
            .last_valid
            .as_ref()
            .ok_or_else(|| "Architecture model has not loaded yet".to_string())?;
        let new_name = params
            .get("newName")
            .and_then(|v| v.as_str())
            .ok_or_else(|| "Missing `newName`".to_string())?;

        let edits = if let Some((hit, _)) = self.lookup_symbol(params) {
            if let SymbolHit::SpecDef(ref old_spec_id) = hit {
                code_spec::plan_spec_rename(
                    &snap.graph,
                    &snap.symbols,
                    old_spec_id,
                    new_name,
                    &snap.workspace_root,
                    &self.overlays,
                )?
            } else {
                snap.symbols.plan_rename(&hit, new_name)?
            }
        } else if self.config.code_annotations {
            let (path, line0, char0) = extract_doc_position(params)
                .ok_or_else(|| "No renameable symbol under cursor".to_string())?;
            if !self.is_source_code(&path) {
                return Err("No renameable symbol under cursor".to_string());
            }
            let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
            let text = self.read_doc_text(&path);
            let tag = code_spec::tag_at_position(&text, ext, line0, char0)
                .ok_or_else(|| "No renameable symbol under cursor".to_string())?;
            if !snap.graph.specs.contains_key(&tag.spec_id) {
                return Err(format!("Unknown spec `{}` cannot be renamed", tag.spec_id));
            }
            code_spec::plan_spec_rename(
                &snap.graph,
                &snap.symbols,
                &tag.spec_id,
                new_name,
                &snap.workspace_root,
                &self.overlays,
            )?
        } else {
            return Err("No renameable symbol under cursor".to_string());
        };

        let mut changes: BTreeMap<String, Vec<LspTextEdit>> = BTreeMap::new();
        for e in edits {
            let uri = path_to_uri(&canon_or_keep(&e.span.file));
            changes.entry(uri).or_default().push(LspTextEdit {
                range: span_to_range(&e.span),
                new_text: e.new_text,
            });
        }

        Ok(json!({ "changes": changes }))
    }
}

fn find_spec_tag_cols_in_line(line: &str, spec_id: &str) -> Vec<usize> {
    let mut cols = Vec::new();
    let mut offset = 0usize;
    while let Some(rel) = line[offset..].find("@spec") {
        let tag_start = offset + rel;
        let after_tag = &line[tag_start + "@spec".len()..];
        // Ignore `@spec-def`
        if after_tag.starts_with("-def") {
            offset = tag_start + 5;
            continue;
        }
        let ws_bytes = after_tag
            .char_indices()
            .find(|&(_, ch)| !ch.is_whitespace() && ch != ':')
            .map(|(idx, _)| idx)
            .unwrap_or(after_tag.len());
        let id_slice = &after_tag[ws_bytes..];
        if let Some(after_id) = id_slice.strip_prefix(spec_id) {
            let boundary_ok = after_id
                .chars()
                .next()
                .is_none_or(|c| !(c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.'));
            if boundary_ok {
                let abs_byte = tag_start + "@spec".len() + ws_bytes;
                let col1 = line[..abs_byte].chars().count() + 1;
                cols.push(col1);
            }
        }
        offset = tag_start + 5;
    }
    cols
}

fn render_node_hover(graph: &CompiledGraph, id: &str) -> Option<String> {
    let n = graph.nodes.get(id)?;
    let mut out = format!("### {} (`{}`)\n\n", n.name, n.id);
    out.push_str(&format!("- **Kind:** `{}`", kind_label(n.kind)));
    if !n.tech.is_empty() {
        out.push_str(&format!(" · **Tech:** {}", n.tech.join(", ")));
    }
    out.push('\n');
    if let Some(summary) = &n.summary {
        out.push_str(&format!("\n{summary}\n"));
    }
    if n.health.total > 0 {
        out.push_str(&format!(
            "\n**Verification:** {} total ({} passed, {} linked, {} failed, {} untraced)\n",
            n.health.total, n.health.passed, n.health.linked, n.health.failed, n.health.untraced
        ));
    }
    let out_edges: Vec<String> = graph
        .edges
        .values()
        .filter(|e| e.from == n.id)
        .map(|e| format!("`-> {}`: {}", e.to, e.label))
        .collect();
    if !out_edges.is_empty() {
        out.push_str("\n**Outbound:**\n");
        for e in out_edges {
            out.push_str(&format!("- {e}\n"));
        }
    }
    if !n.spec_ids.is_empty() {
        out.push_str(&format!("\n**Specs:** {}\n", n.spec_ids.join(", ")));
    }
    Some(out)
}

fn spec_kind_label(k: SpecKind) -> &'static str {
    match k {
        SpecKind::Functional => "functional",
        SpecKind::Invariant => "invariant",
        SpecKind::Contract => "contract",
        SpecKind::Security => "security",
        SpecKind::Nfr => "nfr",
    }
}

fn spec_status_label(st: SpecStatus) -> &'static str {
    match st {
        SpecStatus::Draft => "draft",
        SpecStatus::Accepted => "accepted",
        SpecStatus::Deprecated => "deprecated",
    }
}

fn render_spec_hover(graph: &CompiledGraph, id: &str) -> Option<String> {
    let s = graph.specs.get(id)?;
    let mut out = format!("### `{}` — {}\n\n", s.id, s.title);
    let target_desc = graph
        .nodes
        .get(&s.target.id)
        .map(|n| format!("`{}` ({})", s.target.id, n.name))
        .unwrap_or_else(|| format!("`{}`", s.target.id));
    out.push_str(&format!(
        "- **Status:** `{}` · **Kind:** `{}`\n- **Verify State:** `{}`\n- **Target:** {} (`{:?}`)\n",
        spec_status_label(s.status),
        spec_kind_label(s.kind),
        verify_label(s.verify_state),
        target_desc,
        s.level
    ));
    if let Some(sr) = &s.source_ref {
        if let Some(line) = sr.line {
            out.push_str(&format!("- **Source Ref:** `{}:{}`\n", sr.path, line));
        } else if let Some(sec) = &sr.section {
            out.push_str(&format!("- **Source Ref:** `{}#{}`\n", sr.path, sec));
        } else {
            out.push_str(&format!("- **Source Ref:** `{}`\n", sr.path));
        }
    }
    if let Some(txt) = &s.text {
        out.push_str(&format!("\n{txt}\n"));
    }
    if let Some(crit) = &s.criteria {
        out.push_str("\n**Criteria:**\n");
        for c in crit {
            out.push_str(&format!("- {c}\n"));
        }
    }
    if let Some(scenarios) = &s.scenarios {
        for sc in scenarios {
            out.push_str(&format!("\n#### Scenario: {}\n", sc.name));
            if let Some(given) = &sc.given {
                for g in given {
                    out.push_str(&format!("- **GIVEN** {g}\n"));
                }
            }
            if let Some(when) = &sc.when {
                out.push_str(&format!("- **WHEN** {when}\n"));
            }
            for th in &sc.then {
                out.push_str(&format!("- **THEN** {th}\n"));
            }
        }
    }
    if !s.traces.is_empty() {
        out.push_str("\n**Linked Tests:**\n");
        for tr in &s.traces {
            out.push_str(&format!("- `{}:{}` — `{}`\n", tr.file, tr.line, tr.symbol));
        }
    }
    Some(out)
}

fn render_flow_hover(graph: &CompiledGraph, id: &str) -> Option<String> {
    let f = graph.flows.get(id)?;
    let mut out = format!("### Flow: {} (`{}`)\n\n", f.name, f.id);
    if let Some(summary) = &f.summary {
        out.push_str(&format!("{summary}\n\n"));
    }
    for st in &f.steps {
        out.push_str(&format!(
            "{}. `{}` -> `{}` — {}\n",
            st.index + 1,
            st.from,
            st.to,
            st.label
        ));
    }
    Some(out)
}

fn resolve_markdown_anchor_line0(fs_path: &Path, section: &str) -> Option<usize> {
    let raw = fs::read_to_string(fs_path).ok()?;
    let mut want = String::new();
    let mut prev_dash = false;
    for ch in section.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            want.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if (ch.is_whitespace() || ch == '-' || ch == '_') && !prev_dash && !want.is_empty()
        {
            want.push('-');
            prev_dash = true;
        }
    }
    while want.ends_with('-') {
        want.pop();
    }
    list_markdown_headings(&raw)
        .into_iter()
        .find(|h| h.slug == want || h.title.eq_ignore_ascii_case(section.trim()))
        .map(|h| h.line.saturating_sub(1))
}

fn hover_schema_at_cursor(text: &str, line0: usize, char0: usize) -> Option<Value> {
    let line_str = text.lines().nth(line0)?;
    let chars: Vec<char> = line_str.chars().collect();
    if chars.is_empty() {
        return None;
    }
    let is_tok = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-';
    let mut pos = char0.min(chars.len());
    if pos == chars.len() || !is_tok(chars[pos]) {
        if pos > 0 && is_tok(chars[pos - 1]) {
            pos -= 1;
        } else {
            return None;
        }
    }
    let mut start = pos;
    while start > 0 && is_tok(chars[start - 1]) {
        start -= 1;
    }
    let mut end = pos + 1;
    while end < chars.len() && is_tok(chars[end]) {
        end += 1;
    }
    let token: String = chars[start..end].iter().collect();
    if token.is_empty() {
        return None;
    }

    let ctx = yaml_ctx::analyze_cursor(text, line0, start);
    let md = match &ctx.cursor {
        yaml_ctx::CursorKind::MappingKey { .. } => {
            let ks = schema_meta::find_key_spec(&ctx.scope, &token)?;
            let req_label = if ks.required { "required" } else { "optional" };
            format!(
                "### `{}` (`{}`) · *{}*\n\n{}\n\n{}",
                ks.name, ks.value_type, req_label, ks.detail, ks.doc
            )
        }
        yaml_ctx::CursorKind::MappingValue { key, .. } => {
            let es = schema_meta::find_enum_spec(&ctx.scope, key, &token)?;
            format!("### `{}` — {}\n\n{}", es.value, es.detail, es.doc)
        }
        yaml_ctx::CursorKind::SequenceItem { .. } => return None,
    };

    Some(json!({
        "contents": {
            "kind": "markdown",
            "value": md,
        },
        "range": {
            "start": { "line": line0, "character": start },
            "end": { "line": line0, "character": end },
        }
    }))
}

fn count_diag_severities(per_uri: &BTreeMap<String, Vec<Value>>) -> (usize, usize) {
    let mut errors = 0usize;
    let mut warnings = 0usize;
    for diags in per_uri.values() {
        for d in diags {
            match d.get("severity").and_then(|s| s.as_u64()) {
                Some(1) => errors += 1,
                Some(2) => warnings += 1,
                _ => {}
            }
        }
    }
    (errors, warnings)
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

fn verify_label(vs: VerifyState) -> &'static str {
    match vs {
        VerifyState::Untraced => "untraced",
        VerifyState::Linked => "linked",
        VerifyState::Passed => "passed",
        VerifyState::Failed => "failed",
        VerifyState::Skipped => "skipped",
    }
}

fn span_to_range(sp: &SymbolSpan) -> LspRange {
    let line0 = sp.line.saturating_sub(1);
    let start_col0 = sp.col.saturating_sub(1);
    LspRange {
        start: LspPosition {
            line: line0,
            character: start_col0,
        },
        end: LspPosition {
            line: line0,
            character: start_col0 + sp.len,
        },
    }
}

fn span_to_location(sp: &SymbolSpan) -> LspLocation {
    LspLocation {
        uri: path_to_uri(&canon_or_keep(&sp.file)),
        range: span_to_range(sp),
    }
}

fn extract_doc_position(params: &Value) -> Option<(PathBuf, usize, usize)> {
    let uri = params
        .get("textDocument")
        .and_then(|t| t.get("uri"))
        .and_then(|u| u.as_str())?;
    let pos = params.get("position")?;
    let line = pos.get("line")?.as_u64()? as usize;
    let character = pos.get("character")?.as_u64()? as usize;
    let path = uri_to_path(uri)?;
    Some((path, line, character))
}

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

pub fn path_to_uri(path: &Path) -> String {
    let raw = path.to_string_lossy().replace('\\', "/");
    let mut encoded = String::with_capacity(raw.len() + 8);
    if raw.starts_with('/') {
        encoded.push_str("file://");
    } else {
        encoded.push_str("file:///");
    }
    for &b in raw.as_bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/' | b':' => {
                encoded.push(b as char);
            }
            _ => encoded.push_str(&format!("%{b:02X}")),
        }
    }
    encoded
}

pub fn uri_to_path(uri: &str) -> Option<PathBuf> {
    let stripped = uri.strip_prefix("file://")?;
    let mut bytes = Vec::with_capacity(stripped.len());
    let raw = stripped.as_bytes();
    let mut i = 0;
    while i < raw.len() {
        if raw[i] == b'%' && i + 2 < raw.len() {
            if let Ok(hex) = std::str::from_utf8(&raw[i + 1..i + 3]) {
                if let Ok(val) = u8::from_str_radix(hex, 16) {
                    bytes.push(val);
                    i += 3;
                    continue;
                }
            }
        }
        bytes.push(raw[i]);
        i += 1;
    }
    let decoded = String::from_utf8(bytes).ok()?;
    Some(PathBuf::from(decoded))
}

pub fn read_lsp_message<R: BufRead>(reader: &mut R) -> io::Result<Option<Value>> {
    let mut content_length: Option<usize> = None;
    loop {
        let mut line = String::new();
        let n = reader.read_line(&mut line)?;
        if n == 0 {
            return Ok(None);
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            break;
        }
        if let Some((k, v)) = trimmed.split_once(':') {
            if k.eq_ignore_ascii_case("Content-Length") {
                content_length = v.trim().parse::<usize>().ok();
            }
        }
    }
    let len = content_length
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "Missing Content-Length header"))?;
    let mut buf = vec![0u8; len];
    reader.read_exact(&mut buf)?;
    let val = serde_json::from_slice(&buf)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, format!("Invalid JSON: {e}")))?;
    Ok(Some(val))
}

pub fn write_lsp_message<W: Write>(writer: &mut W, payload: &Value) -> io::Result<()> {
    let body = serde_json::to_string(payload)?;
    write!(writer, "Content-Length: {}\r\n\r\n{}", body.len(), body)?;
    writer.flush()
}

fn rpc_ok(id: Value, result: Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": result,
    })
}

fn rpc_error(id: Value, code: i64, message: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {
            "code": code,
            "message": message,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    use tempfile::tempdir;

    fn frame_msg(val: Value) -> Vec<u8> {
        let mut buf = Vec::new();
        write_lsp_message(&mut buf, &val).unwrap();
        buf
    }

    fn decode_all_messages(bytes: &[u8]) -> Vec<Value> {
        let mut cur = Cursor::new(bytes);
        let mut out = Vec::new();
        while let Ok(Some(msg)) = read_lsp_message(&mut cur) {
            out.push(msg);
        }
        out
    }

    // @spec LSP-DIAG-01
    // @spec FLOW-LSP-01
    // @spec EDGE-LSP-01
    #[test]
    fn publishes_live_diagnostics_for_unsaved_yaml_overlays_and_clears_on_fix() {
        let dir = tempdir().unwrap();
        let arch = dir.path().join("arch");
        fs::create_dir_all(&arch).unwrap();
        let entry = arch.join("index.yaml");
        let valid_yaml = r#"version: "1"
project:
  id: demo
  name: Demo
nodes:
  - id: web
    kind: container
    name: Web
    uses:
      - to: api
        label: Calls
  - id: api
    kind: container
    name: API
"#;
        fs::write(&entry, valid_yaml).unwrap();
        let uri = path_to_uri(&canon_or_keep(&entry));

        let broken_yaml = valid_yaml.replace("to: api", "to: missing_target");

        let mut input = Vec::new();
        input.extend(frame_msg(json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {}
        })));
        input.extend(frame_msg(json!({
            "jsonrpc": "2.0",
            "method": "initialized",
            "params": {}
        })));
        input.extend(frame_msg(json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didOpen",
            "params": {
                "textDocument": { "uri": uri, "version": 1, "text": valid_yaml }
            }
        })));
        input.extend(frame_msg(json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didChange",
            "params": {
                "textDocument": { "uri": uri, "version": 2 },
                "contentChanges": [{ "text": broken_yaml }]
            }
        })));
        input.extend(frame_msg(json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didChange",
            "params": {
                "textDocument": { "uri": uri, "version": 3 },
                "contentChanges": [{ "text": valid_yaml }]
            }
        })));
        input.extend(frame_msg(json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "shutdown"
        })));
        input.extend(frame_msg(json!({
            "jsonrpc": "2.0",
            "method": "exit"
        })));

        let mut output = Vec::new();
        serve_lsp(
            Cursor::new(input),
            &mut output,
            LspConfig::new(entry.clone(), vec![]),
        )
        .unwrap();

        let msgs = decode_all_messages(&output);
        let pub_diags: Vec<&Value> = msgs
            .iter()
            .filter(|m| m.get("method").and_then(|v| v.as_str()) == Some("textDocument/publishDiagnostics"))
            .collect();

        // Must emit an E004 diagnostic referencing `missing_target` on line index 9 (1-based line 10)
        assert!(pub_diags.iter().any(|m| {
            m["params"]["diagnostics"]
                .as_array()
                .is_some_and(|arr| {
                    arr.iter().any(|d| {
                        d["code"] == "E004"
                            && d["message"].as_str().unwrap_or("").contains("missing_target")
                            && d["range"]["start"]["line"] == 9
                    })
                })
        }));

        // Final diagnostics notification for the file must clear diagnostics to `[]`
        let last_diag = pub_diags.last().unwrap();
        assert_eq!(last_diag["params"]["diagnostics"].as_array().unwrap().len(), 0);
    }

    // @spec LSP-NAV-01
    #[test]
    fn provides_definition_references_hover_completion_and_multi_file_rename() {
        let dir = tempdir().unwrap();
        let arch = dir.path().join("arch");
        let src = dir.path().join("src");
        fs::create_dir_all(&arch).unwrap();
        fs::create_dir_all(&src).unwrap();

        let entry = arch.join("index.yaml");
        let sys = arch.join("systems.yaml");
        let rust_test = src.join("lib.rs");

        let index_src = r#"version: "1"
project:
  id: demo
  name: Demo
source:
  roots:
    - ../src
imports:
  - ./systems.yaml
nodes:
  - id: user
    kind: actor
    name: User
    uses:
      - to: plat.api
        label: Calls API
"#;
        let sys_src = r#"nodes:
  - id: plat
    kind: system
    name: Platform
    children:
      - id: api
        kind: container
        name: API Service
        tech: [Rust, HTTP]
        specs:
          - id: DEMO-01
            title: Returns HTTP 200
            text: Healthcheck always returns 200 OK
"#;
        let test_src = "// @spec DEMO-01\n#[test]\nfn verifies_health() {}\n";

        fs::write(&entry, index_src).unwrap();
        fs::write(&sys, sys_src).unwrap();
        fs::write(&rust_test, test_src).unwrap();

        let entry_uri = path_to_uri(&canon_or_keep(&entry));
        let sys_uri = path_to_uri(&canon_or_keep(&sys));
        let test_uri = path_to_uri(&canon_or_keep(&rust_test));

        // index.yaml:
        // line 8 (0-based): `  - ./systems.yaml` (char 6 = inside `./systems.yaml`)
        // line 14 (0-based): `      - to: plat.api` (char 13 = inside `plat.api`)
        // systems.yaml:
        // line 5 (0-based): `      - id: api` (def of plat.api, char 12)
        // line 10 (0-based): `          - id: DEMO-01` (def of DEMO-01, char 17)
        let mut input = Vec::new();
        input.extend(frame_msg(json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {} })));
        input.extend(frame_msg(json!({ "jsonrpc": "2.0", "method": "initialized", "params": {} })));

        // 2: definition on `to: plat.api`
        input.extend(frame_msg(json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "textDocument/definition",
            "params": { "textDocument": { "uri": entry_uri }, "position": { "line": 14, "character": 14 } }
        })));
        // 3: definition on import `./systems.yaml`
        input.extend(frame_msg(json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "textDocument/definition",
            "params": { "textDocument": { "uri": entry_uri }, "position": { "line": 8, "character": 8 } }
        })));
        // 4: hover on `DEMO-01`
        input.extend(frame_msg(json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "textDocument/hover",
            "params": { "textDocument": { "uri": sys_uri }, "position": { "line": 10, "character": 17 } }
        })));
        // 5: references on `plat.api` def
        input.extend(frame_msg(json!({
            "jsonrpc": "2.0",
            "id": 5,
            "method": "textDocument/references",
            "params": {
                "textDocument": { "uri": sys_uri },
                "position": { "line": 5, "character": 13 },
                "context": { "includeDeclaration": true }
            }
        })));
        // 6: completion on `to:` line
        input.extend(frame_msg(json!({
            "jsonrpc": "2.0",
            "id": 6,
            "method": "textDocument/completion",
            "params": { "textDocument": { "uri": entry_uri }, "position": { "line": 14, "character": 12 } }
        })));
        // 7: rename `plat.api` -> `gateway`
        input.extend(frame_msg(json!({
            "jsonrpc": "2.0",
            "id": 7,
            "method": "textDocument/rename",
            "params": {
                "textDocument": { "uri": entry_uri },
                "position": { "line": 14, "character": 14 },
                "newName": "gateway"
            }
        })));
        // 8: rename `DEMO-01` -> `DEMO-99` (updates YAML + Rust source trace tag)
        input.extend(frame_msg(json!({
            "jsonrpc": "2.0",
            "id": 8,
            "method": "textDocument/rename",
            "params": {
                "textDocument": { "uri": sys_uri },
                "position": { "line": 10, "character": 17 },
                "newName": "DEMO-99"
            }
        })));
        input.extend(frame_msg(json!({ "jsonrpc": "2.0", "id": 9, "method": "shutdown" })));
        input.extend(frame_msg(json!({ "jsonrpc": "2.0", "method": "exit" })));

        let mut output = Vec::new();
        serve_lsp(
            Cursor::new(input),
            &mut output,
            LspConfig::new(entry.clone(), vec![]),
        )
        .unwrap();

        let msgs = decode_all_messages(&output);
        let resp = |id: u64| {
            msgs.iter()
                .find(|m| m.get("id").and_then(|v| v.as_u64()) == Some(id))
                .unwrap()
        };

        // 2: jumped to systems.yaml line 5
        assert_eq!(resp(2)["result"]["uri"], sys_uri);
        assert_eq!(resp(2)["result"]["range"]["start"]["line"], 5);

        // 3: jumped to imported systems.yaml line 0
        assert_eq!(resp(3)["result"]["uri"], sys_uri);
        assert_eq!(resp(3)["result"]["range"]["start"]["line"], 0);

        // 4: hover includes spec title and traced test symbol
        let hover_md = resp(4)["result"]["contents"]["value"].as_str().unwrap();
        assert!(hover_md.contains("Returns HTTP 200"));
        assert!(hover_md.contains("verifies_health"));

        // 5: references finds both systems.yaml def and index.yaml ref
        let refs = resp(5)["result"].as_array().unwrap();
        assert_eq!(refs.len(), 2);

        // 6: completions contain `plat.api`
        let comp = resp(6)["result"].as_array().unwrap();
        assert!(comp.iter().any(|c| c["label"] == "plat.api"));

        // 7: rename `plat.api` -> updates both index.yaml (`plat.gateway`) and systems.yaml (`gateway`)
        let r7 = &resp(7)["result"]["changes"];
        assert_eq!(r7[&entry_uri][0]["newText"], "plat.gateway");
        assert_eq!(r7[&sys_uri][0]["newText"], "gateway");

        // 8: rename `DEMO-01` -> updates both systems.yaml and src/lib.rs trace comment
        let r8 = &resp(8)["result"]["changes"];
        assert_eq!(r8[&sys_uri][0]["newText"], "DEMO-99");
        assert_eq!(r8[&test_uri][0]["newText"], "DEMO-99");
    }

    // @spec LSP-COMP-01
    #[test]
    fn context_aware_completions_respect_spec_kinds_c4_hierarchy_anchors_and_scoping() {
        let dir = tempdir().unwrap();
        let arch = dir.path().join("arch");
        let specs_dir = arch.join("specs");
        let wf_dir = dir.path().join(".github").join("workflows");
        fs::create_dir_all(&specs_dir).unwrap();
        fs::create_dir_all(&wf_dir).unwrap();

        let entry = arch.join("index.yaml");
        let spec_md = specs_dir.join("refunds.md");
        let workflow_yml = wf_dir.join("ci.yml");

        fs::write(
            &spec_md,
            "# Refunds\n\n## Idempotent Refunds\n\nDetails.\n\n## Partial Capture\n\nMore.\n",
        )
        .unwrap();
        fs::write(&workflow_yml, "name: CI\non: [push]\n").unwrap();

        let index_src = r#"version: "1"
project:
  id: shop
  name: Shop
nodes:
  - id: sys
    kind: system
    name: Platform
    children:
      - id: api
        kind: container
        name: API
        uses:
          - to: sys.db
            label: Queries
        specs:
          - id: PAY-01
            title: Charge
            kind: 
            spec_ref:
              path: ./specs/refunds.md#
      - id: db
        kind: container
        name: DB
      - id: draft_child
        kind: 
        name: Draft
      - id: cache
        kind: container
        name: Cache
flows:
  - id: checkout
    name: Checkout
    steps:
      - from: sys.api
        to: 
        label: Store
  - id: empty_step_flow
    name: Draft Flow
    steps:
      - 
"#;
        fs::write(&entry, index_src).unwrap();
        let entry_uri = path_to_uri(&canon_or_keep(&entry));
        let wf_uri = path_to_uri(&canon_or_keep(&workflow_yml));

        let mut input = Vec::new();
        input.extend(frame_msg(json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {} })));
        input.extend(frame_msg(json!({ "jsonrpc": "2.0", "method": "initialized", "params": {} })));

        // 2: `kind:` inside `specs:` (line 18) -> functional, security, etc. (NOT actor/container)
        input.extend(frame_msg(json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "textDocument/completion",
            "params": { "textDocument": { "uri": entry_uri }, "position": { "line": 18, "character": 18 } }
        })));
        // 3: `path: ./specs/refunds.md#` (line 20) -> Markdown headings `#idempotent-refunds`, `#partial-capture`
        input.extend(frame_msg(json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "textDocument/completion",
            "params": { "textDocument": { "uri": entry_uri }, "position": { "line": 20, "character": 39 } }
        })));
        // 4: `kind:` inside `system` children on `draft_child` (line 25) -> ONLY `container`
        input.extend(frame_msg(json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "textDocument/completion",
            "params": { "textDocument": { "uri": entry_uri }, "position": { "line": 25, "character": 14 } }
        })));
        // 5: `FlowStep` `to:` with sibling `from: sys.api` (line 35) -> boosts `sys.db` (`0_sys.db`) above `sys.cache` (`1_sys.cache`)
        input.extend(frame_msg(json!({
            "jsonrpc": "2.0",
            "id": 5,
            "method": "textDocument/completion",
            "params": { "textDocument": { "uri": entry_uri }, "position": { "line": 35, "character": 12 } }
        })));
        // 6: Key completions in fresh flow step (`line 40`: `      - `) -> includes `from`, `to`, `label`
        input.extend(frame_msg(json!({
            "jsonrpc": "2.0",
            "id": 6,
            "method": "textDocument/completion",
            "params": { "textDocument": { "uri": entry_uri }, "position": { "line": 40, "character": 8 } }
        })));
        // 7: Key completions on existing `sys` node -> excludes already present `id`/`kind`/`name`/`children`
        // Cursor at end of line 8 `    children:` -> let's test line 7 `    name: Platform`? Wait: open overlay with blank line at indent 4!
        let modified_src = index_src.replace("    name: Platform\n", "    name: Platform\n    \n");
        input.extend(frame_msg(json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didOpen",
            "params": { "textDocument": { "uri": entry_uri, "version": 1, "text": modified_src } }
        })));
        input.extend(frame_msg(json!({
            "jsonrpc": "2.0",
            "id": 7,
            "method": "textDocument/completion",
            "params": { "textDocument": { "uri": entry_uri }, "position": { "line": 8, "character": 4 } }
        })));
        // 8: Unrelated workflow YAML outside `arch/` -> empty completions `[]`
        input.extend(frame_msg(json!({
            "jsonrpc": "2.0",
            "id": 8,
            "method": "textDocument/completion",
            "params": { "textDocument": { "uri": wf_uri }, "position": { "line": 0, "character": 0 } }
        })));

        input.extend(frame_msg(json!({ "jsonrpc": "2.0", "id": 9, "method": "shutdown" })));
        input.extend(frame_msg(json!({ "jsonrpc": "2.0", "method": "exit" })));

        let mut output = Vec::new();
        serve_lsp(
            Cursor::new(input),
            &mut output,
            LspConfig::new(entry.clone(), vec![]),
        )
        .unwrap();

        let msgs = decode_all_messages(&output);
        let resp = |id: u64| {
            msgs.iter()
                .find(|m| m.get("id").and_then(|v| v.as_u64()) == Some(id))
                .unwrap()
        };

        let spec_kinds = resp(2)["result"].as_array().unwrap();
        assert!(spec_kinds.iter().any(|c| c["label"] == "security"));
        assert!(!spec_kinds.iter().any(|c| c["label"] == "container"));

        let anchors = resp(3)["result"].as_array().unwrap();
        assert!(anchors.iter().any(|c| c["label"] == "#idempotent-refunds"));
        assert!(anchors.iter().any(|c| c["label"] == "#partial-capture"));

        let child_kinds = resp(4)["result"].as_array().unwrap();
        assert_eq!(child_kinds.len(), 1);
        assert_eq!(child_kinds[0]["label"], "container");

        let flow_targets = resp(5)["result"].as_array().unwrap();
        let db_item = flow_targets.iter().find(|c| c["label"] == "sys.db").unwrap();
        let cache_item = flow_targets.iter().find(|c| c["label"] == "sys.cache").unwrap();
        assert_eq!(db_item["sortText"], "0_sys.db");
        assert_eq!(cache_item["sortText"], "1_sys.cache");

        let step_keys = resp(6)["result"].as_array().unwrap();
        assert!(step_keys.iter().any(|c| c["label"] == "from"));
        assert!(step_keys.iter().any(|c| c["label"] == "to"));

        let node_keys = resp(7)["result"].as_array().unwrap();
        assert!(!node_keys.iter().any(|c| c["label"] == "id"));
        assert!(!node_keys.iter().any(|c| c["label"] == "kind"));
        assert!(node_keys.iter().any(|c| c["label"] == "summary"));
        assert!(node_keys.iter().any(|c| c["label"] == "tech"));

        let unrelated = resp(8)["result"].as_array().unwrap();
        assert!(unrelated.is_empty());
    }

    // @spec LSP-FIX-01
    // @spec EDGE-LSP-01
    #[test]
    fn fault_tolerant_full_token_diagnostics_see4spec_lints_and_quick_fixes() {
        let dir = tempdir().unwrap();
        let arch = dir.path().join("arch");
        let specs_dir = arch.join("specs");
        let src = dir.path().join("src");
        fs::create_dir_all(&specs_dir).unwrap();
        fs::create_dir_all(&src).unwrap();

        let entry = arch.join("index.yaml");
        let extra = arch.join("extra.yaml");
        let spec_md = specs_dir.join("auth.md");
        let rust_test = src.join("lib.rs");

        fs::write(&spec_md, "# Auth\n\n## Rate Limiting\n\n- WHEN > 5 -> 429\n").unwrap();
        fs::write(&extra, "nodes:\n  - id: orphan\n    kind: container\n    name: Orphan\n").unwrap();
        fs::write(
            &rust_test,
            "// @spec AUTH-RTAE-01\n#[test]\nfn test_rate() {}\n",
        )
        .unwrap();

        let index_src = r#"version: "1"
project:
  id: demo
  name: Demo
source:
  roots: [../src]
nodes:
  - id: web
    kind: container
    name: Web
    bogus_key: oops
    uses:
      - to: apii
        label: Calls
  - id: api
    kind: container
    name: API
    children:
      - id: comp_a
        kind: component
        name: Comp A
        source: [../src/shared]
      - id: comp_b
        kind: component
        name: Comp B
        source: [../src/shared]
    specs:
      - id: AUTH-RATE-01
        title: Rate limit
        spec_ref:
          path: ./specs/auth.md#rate-limting
      - id: EMPTY-01
        title: Empty spec
flows:
  - id: main
    name: Main
    steps:
      - from: web
        to: api
        label: Forwards request
"#;
        fs::write(&entry, index_src).unwrap();

        let entry_uri = path_to_uri(&canon_or_keep(&entry));
        let extra_uri = path_to_uri(&canon_or_keep(&extra));
        let rust_uri = path_to_uri(&canon_or_keep(&rust_test));
        let extra_src = fs::read_to_string(&extra).unwrap();

        let mut input = Vec::new();
        input.extend(frame_msg(json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {} })));
        input.extend(frame_msg(json!({ "jsonrpc": "2.0", "method": "initialized", "params": {} })));
        // Open extra.yaml so W004 unimported-file check triggers on open arch/ YAML
        input.extend(frame_msg(json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didOpen",
            "params": { "textDocument": { "uri": extra_uri, "version": 1, "text": extra_src } }
        })));
        // 2: Toggle strict: true -> W001 escalates from Warning (2) to Error (1)
        input.extend(frame_msg(json!({
            "jsonrpc": "2.0",
            "method": "workspace/didChangeConfiguration",
            "params": { "settings": { "see4spec": { "strict": true } } }
        })));

        // Pre-construct diagnostic objects matching published locations for codeAction verification:
        // E004 on `apii` -> line 12, col 12..16 ("apii" has len 4)
        // W001 on `web` -> line 28, col 14..17
        // W002 on EMPTY-01 -> line 22
        // W003 on `rate-limting` -> line 21
        // W004 on extra.yaml -> line 0
        // T001 on rust `AUTH-RTAE-01` -> line 0, col 9..21
        let e004_diag = json!({
            "range": { "start": { "line": 12, "character": 12 }, "end": { "line": 12, "character": 16 } },
            "severity": 1,
            "code": "E004",
            "source": "see4spec",
            "message": "Unknown target `apii`",
            "data": { "kind": "unknown_node", "target": "apii" }
        });
        let w001_diag = json!({
            "range": { "start": { "line": 28, "character": 14 }, "end": { "line": 28, "character": 17 } },
            "severity": 1,
            "code": "W001",
            "source": "see4spec",
            "message": "Missing edge",
            "data": { "kind": "missing_flow_edge", "from": "web", "to": "api", "label": "Forwards request" }
        });
        let w002_diag = json!({
            "range": { "start": { "line": 22, "character": 8 }, "end": { "line": 22, "character": 9 } },
            "severity": 2,
            "code": "W002",
            "source": "see4spec",
            "message": "Empty spec",
            "data": { "kind": "empty_spec", "specId": "EMPTY-01" }
        });
        let w003_diag = json!({
            "range": { "start": { "line": 21, "character": 33 }, "end": { "line": 21, "character": 45 } },
            "severity": 2,
            "code": "W003",
            "source": "see4spec",
            "message": "Missing anchor",
            "data": { "kind": "invalid_anchor", "bad": "rate-limting", "hasFragment": true, "candidates": ["rate-limiting"] }
        });
        let w004_diag = json!({
            "range": { "start": { "line": 0, "character": 0 }, "end": { "line": 0, "character": 6 } },
            "severity": 2,
            "code": "W004",
            "source": "see4spec",
            "message": "Unimported",
            "data": { "kind": "unimported_file", "relPath": "./extra.yaml", "entryPath": entry.to_string_lossy() }
        });
        let t001_diag = json!({
            "range": { "start": { "line": 0, "character": 9 }, "end": { "line": 0, "character": 21 } },
            "severity": 1,
            "code": "T001",
            "source": "see4spec",
            "message": "Dangling spec",
            "data": { "kind": "dangling_spec", "specId": "AUTH-RTAE-01" }
        });

        input.extend(frame_msg(json!({
            "jsonrpc": "2.0",
            "id": 10,
            "method": "textDocument/codeAction",
            "params": {
                "textDocument": { "uri": entry_uri },
                "range": e004_diag["range"],
                "context": { "diagnostics": [e004_diag, w001_diag, w002_diag, w003_diag] }
            }
        })));
        input.extend(frame_msg(json!({
            "jsonrpc": "2.0",
            "id": 11,
            "method": "textDocument/codeAction",
            "params": {
                "textDocument": { "uri": extra_uri },
                "range": w004_diag["range"],
                "context": { "diagnostics": [w004_diag] }
            }
        })));
        input.extend(frame_msg(json!({
            "jsonrpc": "2.0",
            "id": 12,
            "method": "textDocument/codeAction",
            "params": {
                "textDocument": { "uri": rust_uri },
                "range": t001_diag["range"],
                "context": { "diagnostics": [t001_diag] }
            }
        })));

        input.extend(frame_msg(json!({ "jsonrpc": "2.0", "id": 13, "method": "shutdown" })));
        input.extend(frame_msg(json!({ "jsonrpc": "2.0", "method": "exit" })));

        let mut output = Vec::new();
        serve_lsp(
            Cursor::new(input),
            &mut output,
            LspConfig::new(entry.clone(), vec![]),
        )
        .unwrap();

        let msgs = decode_all_messages(&output);
        let pub_diags: Vec<&Value> = msgs
            .iter()
            .filter(|m| m.get("method").and_then(|v| v.as_str()) == Some("textDocument/publishDiagnostics"))
            .collect();

        // Fault-tolerant: E000 (`bogus_key` full 9-char span) AND E004 (`apii` full 4-char span) BOTH published together!
        let last_entry_diags = pub_diags
            .iter()
            .rev()
            .find(|m| m["params"]["uri"] == entry_uri)
            .unwrap()["params"]["diagnostics"]
            .as_array()
            .unwrap();

        let e000 = last_entry_diags.iter().find(|d| d["code"] == "E000").unwrap();
        assert_eq!(
            e000["range"]["end"]["character"].as_u64().unwrap()
                - e000["range"]["start"]["character"].as_u64().unwrap(),
            "bogus_key".len() as u64
        );

        let e004 = last_entry_diags.iter().find(|d| d["code"] == "E004").unwrap();
        assert_eq!(
            e004["range"]["end"]["character"].as_u64().unwrap()
                - e004["range"]["start"]["character"].as_u64().unwrap(),
            "apii".len() as u64
        );

        // Strict toggle made W001 severity 1 (Error)
        let w001 = last_entry_diags.iter().find(|d| d["code"] == "W001").unwrap();
        assert_eq!(w001["severity"], 1);
        assert!(last_entry_diags.iter().any(|d| d["code"] == "W002"));
        assert!(last_entry_diags.iter().any(|d| d["code"] == "W003"));
        assert!(last_entry_diags.iter().any(|d| d["code"] == "W005"));
        assert!(last_entry_diags.iter().any(|d| d["code"] == "I001"));

        // W004 published on extra.yaml
        let last_extra_diags = pub_diags
            .iter()
            .rev()
            .find(|m| m["params"]["uri"] == extra_uri)
            .unwrap()["params"]["diagnostics"]
            .as_array()
            .unwrap();
        assert!(last_extra_diags.iter().any(|d| d["code"] == "W004"));

        // T001 published on Rust file URI with exact spec ID span
        let last_rust_diags = pub_diags
            .iter()
            .rev()
            .find(|m| m["params"]["uri"] == rust_uri)
            .unwrap()["params"]["diagnostics"]
            .as_array()
            .unwrap();
        let t001 = last_rust_diags.iter().find(|d| d["code"] == "T001").unwrap();
        assert_eq!(
            t001["range"]["end"]["character"].as_u64().unwrap()
                - t001["range"]["start"]["character"].as_u64().unwrap(),
            "AUTH-RTAE-01".len() as u64
        );

        let resp = |id: u64| {
            msgs.iter()
                .find(|m| m.get("id").and_then(|v| v.as_u64()) == Some(id))
                .unwrap()
        };

        // CodeAction quick fixes for YAML
        let yaml_actions = resp(10)["result"].as_array().unwrap();
        assert!(yaml_actions.iter().any(|a| a["title"].as_str().unwrap().contains("Change target to `api`")));
        assert!(yaml_actions.iter().any(|a| a["title"].as_str().unwrap().contains("Add `uses: [web -> api]` edge")));
        assert!(yaml_actions.iter().any(|a| a["title"].as_str().unwrap().contains("Add Gherkin `scenarios:` scaffold")));
        assert!(yaml_actions.iter().any(|a| a["title"].as_str().unwrap().contains("Use Markdown heading `#rate-limiting`")));

        // W004 quick fix adds ./extra.yaml into index.yaml
        let w004_actions = resp(11)["result"].as_array().unwrap();
        assert!(w004_actions.iter().any(|a| a["title"].as_str().unwrap().contains("Add `./extra.yaml` to `imports:`")));

        // T001 quick fixes offer closest spec ID + prose conversion
        let rust_actions = resp(12)["result"].as_array().unwrap();
        assert!(rust_actions.iter().any(|a| a["title"].as_str().unwrap().contains("Change `@spec` ID to `AUTH-RATE-01`")));
        assert!(rust_actions.iter().any(|a| a["title"].as_str().unwrap().contains("Convert accidental `@spec` prose mention")));
    }

    // @spec LSP-ERG-01
    #[test]
    fn provides_symbols_schema_hover_links_codelens_inlay_hints_and_semantic_tokens() {
        let dir = tempdir().unwrap();
        let arch = dir.path().join("arch");
        let specs_dir = arch.join("specs");
        let src = dir.path().join("src");
        let wf_dir = dir.path().join(".github").join("workflows");
        fs::create_dir_all(&specs_dir).unwrap();
        fs::create_dir_all(&src).unwrap();
        fs::create_dir_all(&wf_dir).unwrap();

        let entry = arch.join("index.yaml");
        let sys = arch.join("systems.yaml");
        let auth_md = specs_dir.join("auth.md");
        let api_rs = src.join("api.rs");
        let wf_yml = wf_dir.join("ci.yml");

        fs::write(&auth_md, "# Auth\n\n## Rate Limiting\n\nMust return 429.\n").unwrap();
        fs::write(&api_rs, "// @spec DEMO-01\n#[test]\nfn check_rate() {}\n").unwrap();
        fs::write(&wf_yml, "name: CI\non: [push]\n").unwrap();

        let index_src = r#"version: "1"
project:
  id: demo
  name: Demo
source:
  roots: [src]
imports:
  - ./systems.yaml
nodes:
  - id: user
    kind: actor
    name: User
    uses:
      - to: plat.api
        label: Calls API
"#;
        let sys_src = r#"nodes:
  - id: plat
    kind: system
    name: Platform
    children:
      - id: api
        kind: container
        name: API Service
        source:
          - src/api.rs
        specs:
          - id: DEMO-01
            title: Returns HTTP 200
            kind: security
            status: draft
            spec_ref:
              path: ./specs/auth.md#rate-limiting
          - id: DEMO-02
            title: Untraced draft spec
            status: draft
            text: Placeholder
"#;
        fs::write(&entry, index_src).unwrap();
        fs::write(&sys, sys_src).unwrap();

        let entry_uri = path_to_uri(&canon_or_keep(&entry));
        let sys_uri = path_to_uri(&canon_or_keep(&sys));
        let auth_uri = path_to_uri(&canon_or_keep(&auth_md));
        let api_uri = path_to_uri(&canon_or_keep(&api_rs));
        let wf_uri = path_to_uri(&canon_or_keep(&wf_yml));

        let mut input = Vec::new();
        input.extend(frame_msg(json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {} })));
        input.extend(frame_msg(json!({ "jsonrpc": "2.0", "method": "initialized", "params": {} })));

        // 2: documentSymbol on systems.yaml
        input.extend(frame_msg(json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "textDocument/documentSymbol",
            "params": { "textDocument": { "uri": sys_uri } }
        })));
        // 3: workspace/symbol query `"DEMO"`
        input.extend(frame_msg(json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "workspace/symbol",
            "params": { "query": "DEMO" }
        })));
        // 4: workspace/symbol query `"API"`
        input.extend(frame_msg(json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "workspace/symbol",
            "params": { "query": "API" }
        })));
        // 5: Schema-key hover on `spec_ref:` (line 15, char 14)
        input.extend(frame_msg(json!({
            "jsonrpc": "2.0",
            "id": 5,
            "method": "textDocument/hover",
            "params": { "textDocument": { "uri": sys_uri }, "position": { "line": 15, "character": 14 } }
        })));
        // 6: Enum hover on `security` (line 13, char 20)
        input.extend(frame_msg(json!({
            "jsonrpc": "2.0",
            "id": 6,
            "method": "textDocument/hover",
            "params": { "textDocument": { "uri": sys_uri }, "position": { "line": 13, "character": 20 } }
        })));
        // 7: Enum hover on `draft` (line 14, char 21)
        input.extend(frame_msg(json!({
            "jsonrpc": "2.0",
            "id": 7,
            "method": "textDocument/hover",
            "params": { "textDocument": { "uri": sys_uri }, "position": { "line": 14, "character": 21 } }
        })));
        // 8: definition on `./specs/auth.md#rate-limiting` (line 16, char 25) -> jumps to `## Rate Limiting` (line 2)
        input.extend(frame_msg(json!({
            "jsonrpc": "2.0",
            "id": 8,
            "method": "textDocument/definition",
            "params": { "textDocument": { "uri": sys_uri }, "position": { "line": 16, "character": 25 } }
        })));
        // 9: documentLink on index.yaml (`./systems.yaml`) and systems.yaml (`./specs/auth.md#rate-limiting` + `src/api.rs`)
        input.extend(frame_msg(json!({
            "jsonrpc": "2.0",
            "id": 9,
            "method": "textDocument/documentLink",
            "params": { "textDocument": { "uri": entry_uri } }
        })));
        input.extend(frame_msg(json!({
            "jsonrpc": "2.0",
            "id": 10,
            "method": "textDocument/documentLink",
            "params": { "textDocument": { "uri": sys_uri } }
        })));
        // 11: codeLens on systems.yaml
        input.extend(frame_msg(json!({
            "jsonrpc": "2.0",
            "id": 11,
            "method": "textDocument/codeLens",
            "params": { "textDocument": { "uri": sys_uri } }
        })));
        // 12: inlayHint on index.yaml and systems.yaml
        input.extend(frame_msg(json!({
            "jsonrpc": "2.0",
            "id": 12,
            "method": "textDocument/inlayHint",
            "params": {
                "textDocument": { "uri": sys_uri },
                "range": { "start": { "line": 0, "character": 0 }, "end": { "line": 30, "character": 0 } }
            }
        })));
        input.extend(frame_msg(json!({
            "jsonrpc": "2.0",
            "id": 13,
            "method": "textDocument/inlayHint",
            "params": {
                "textDocument": { "uri": entry_uri },
                "range": { "start": { "line": 0, "character": 0 }, "end": { "line": 30, "character": 0 } }
            }
        })));
        // 14: semanticTokens/full on systems.yaml
        input.extend(frame_msg(json!({
            "jsonrpc": "2.0",
            "id": 14,
            "method": "textDocument/semanticTokens/full",
            "params": { "textDocument": { "uri": sys_uri } }
        })));
        // 15..19: Unrelated YAML outside `arch/` returns empty results
        input.extend(frame_msg(json!({
            "jsonrpc": "2.0",
            "id": 15,
            "method": "textDocument/documentSymbol",
            "params": { "textDocument": { "uri": wf_uri } }
        })));
        input.extend(frame_msg(json!({
            "jsonrpc": "2.0",
            "id": 16,
            "method": "textDocument/documentLink",
            "params": { "textDocument": { "uri": wf_uri } }
        })));
        input.extend(frame_msg(json!({
            "jsonrpc": "2.0",
            "id": 17,
            "method": "textDocument/codeLens",
            "params": { "textDocument": { "uri": wf_uri } }
        })));
        input.extend(frame_msg(json!({
            "jsonrpc": "2.0",
            "id": 18,
            "method": "textDocument/inlayHint",
            "params": {
                "textDocument": { "uri": wf_uri },
                "range": { "start": { "line": 0, "character": 0 }, "end": { "line": 10, "character": 0 } }
            }
        })));
        input.extend(frame_msg(json!({
            "jsonrpc": "2.0",
            "id": 19,
            "method": "textDocument/semanticTokens/full",
            "params": { "textDocument": { "uri": wf_uri } }
        })));

        // Toggle codeLens: false & inlayHints: false via didChangeConfiguration
        input.extend(frame_msg(json!({
            "jsonrpc": "2.0",
            "method": "workspace/didChangeConfiguration",
            "params": { "settings": { "see4spec": { "codeLens": false, "inlayHints": false } } }
        })));
        input.extend(frame_msg(json!({
            "jsonrpc": "2.0",
            "id": 20,
            "method": "textDocument/codeLens",
            "params": { "textDocument": { "uri": sys_uri } }
        })));
        input.extend(frame_msg(json!({
            "jsonrpc": "2.0",
            "id": 21,
            "method": "textDocument/inlayHint",
            "params": {
                "textDocument": { "uri": sys_uri },
                "range": { "start": { "line": 0, "character": 0 }, "end": { "line": 30, "character": 0 } }
            }
        })));

        input.extend(frame_msg(json!({ "jsonrpc": "2.0", "id": 22, "method": "shutdown" })));
        input.extend(frame_msg(json!({ "jsonrpc": "2.0", "method": "exit" })));

        let mut output = Vec::new();
        serve_lsp(
            Cursor::new(input),
            &mut output,
            LspConfig::new(entry.clone(), vec![]),
        )
        .unwrap();

        let msgs = decode_all_messages(&output);
        let resp = |id: u64| {
            msgs.iter()
                .find(|m| m.get("id").and_then(|v| v.as_u64()) == Some(id))
                .unwrap()
        };

        // 2: Hierarchical DocumentSymbol `plat` -> `plat.api` -> `DEMO-01`
        let doc_syms = resp(2)["result"].as_array().unwrap();
        let plat = doc_syms.iter().find(|s| s["name"] == "plat").unwrap();
        assert!(plat["range"]["start"]["line"].as_u64().unwrap() <= plat["selectionRange"]["start"]["line"].as_u64().unwrap());
        assert!(plat["range"]["end"]["line"].as_u64().unwrap() >= plat["selectionRange"]["end"]["line"].as_u64().unwrap());
        let api_sym = plat["children"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["name"] == "plat.api")
            .unwrap();
        let demo_sym = api_sym["children"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["name"] == "DEMO-01")
            .unwrap();
        assert_eq!(demo_sym["kind"], 14);

        // 3 & 4: Workspace symbols
        let ws_demo = resp(3)["result"].as_array().unwrap();
        assert!(ws_demo.iter().any(|s| s["name"].as_str().unwrap().starts_with("DEMO-01")));
        let ws_api = resp(4)["result"].as_array().unwrap();
        assert!(ws_api.iter().any(|s| s["name"].as_str().unwrap().starts_with("plat.api")));

        // 5, 6, 7: Schema-key and enum hovers
        assert!(resp(5)["result"]["contents"]["value"].as_str().unwrap().contains("spec_ref"));
        assert!(resp(6)["result"]["contents"]["value"].as_str().unwrap().contains("security"));
        assert!(resp(7)["result"]["contents"]["value"].as_str().unwrap().contains("draft"));

        // 8: `#rate-limiting` definition jumps directly to heading line 2 (`## Rate Limiting`)
        assert_eq!(resp(8)["result"]["uri"], auth_uri);
        assert_eq!(resp(8)["result"]["range"]["start"]["line"], 2);

        // 9 & 10: Document links (`./systems.yaml`, `./specs/auth.md#rate-limiting` -> `#L3`, and `src/api.rs`)
        let idx_links = resp(9)["result"].as_array().unwrap();
        assert!(idx_links.iter().any(|l| l["target"] == sys_uri));
        let sys_links = resp(10)["result"].as_array().unwrap();
        assert!(sys_links.iter().any(|l| l["target"] == format!("{auth_uri}#L3")));
        assert!(sys_links.iter().any(|l| l["target"] == api_uri));

        // 11: CodeLens badges + commands
        let lenses = resp(11)["result"].as_array().unwrap();
        let demo1_lens = lenses
            .iter()
            .find(|l| l["command"]["title"].as_str().unwrap().contains("linked"))
            .unwrap();
        assert_eq!(demo1_lens["command"]["title"], "● linked · 1 test");
        assert_eq!(demo1_lens["command"]["command"], "see4spec.openTestLocation");
        assert!(lenses
            .iter()
            .any(|l| l["command"]["title"] == "○ untraced (0 tests)"));
        assert!(lenses
            .iter()
            .any(|l| l["command"]["title"].as_str().unwrap().contains("1 in · 0 out · 1/2 specs traced")));

        // 12 & 13: Inlay hints
        let sys_hints = resp(12)["result"].as_array().unwrap();
        assert!(sys_hints.iter().any(|h| h["label"] == " → plat.api"));
        let entry_hints = resp(13)["result"].as_array().unwrap();
        assert!(entry_hints.iter().any(|h| h["label"] == " (container: API Service)"));

        // 14: Semantic tokens (multiple of 5 and non-empty)
        let sem_data = resp(14)["result"]["data"].as_array().unwrap();
        assert!(!sem_data.is_empty());
        assert_eq!(sem_data.len() % 5, 0);

        // 15..19: Non-arch YAML gating
        assert!(resp(15)["result"].as_array().unwrap().is_empty());
        assert!(resp(16)["result"].as_array().unwrap().is_empty());
        assert!(resp(17)["result"].as_array().unwrap().is_empty());
        assert!(resp(18)["result"].as_array().unwrap().is_empty());
        assert!(resp(19)["result"]["data"].as_array().unwrap().is_empty());

        // 20 & 21: Config toggles suppress CodeLens & InlayHints
        assert!(resp(20)["result"].as_array().unwrap().is_empty());
        assert!(resp(21)["result"].as_array().unwrap().is_empty());
    }

    // @spec LSP-CODE-01
    // @spec FLOW-LSP-01
    #[test]
    fn provides_bidirectional_code_spec_navigation_completion_hover_rename_lenses_hints_and_live_overlays() {
        let dir = tempdir().unwrap();
        let arch = dir.path().join("arch");
        let src = dir.path().join("src");
        fs::create_dir_all(&arch).unwrap();
        fs::create_dir_all(&src).unwrap();

        let entry = arch.join("index.yaml");
        let sys = arch.join("systems.yaml");
        let rs_file = src.join("api.rs");
        let py_file = src.join("test_api.py");
        let ts_file = src.join("api.test.ts");

        let index_src = r#"version: "1"
project:
  id: demo
  name: Demo
source:
  roots:
    - ../src
imports:
  - ./systems.yaml
nodes:
  - id: user
    kind: actor
    name: User
    uses:
      - to: plat.api
        label: Calls API
"#;
        let sys_src = r#"nodes:
  - id: plat
    kind: system
    name: Platform
    children:
      - id: api
        kind: container
        name: API Service
        source:
          - src
        specs:
          - id: DEMO-01
            title: Enforce API token expiry
            kind: security
            status: accepted
            text: Expired bearer tokens return 401
            scenarios:
              - name: Expired JWT
                given:
                  - a bearer token older than 1 hour
                when: client requests GET /v1/orders
                then:
                  - returns HTTP 401
          - id: DEMO-TODO
            title: Implement idempotency key header
            kind: functional
            status: accepted
            text: Reject duplicate writes
"#;
        let rs_src = [
            "pub fn sample() { let s = \"@spec DEMO-01\"; let _ = s; }",
            "/// @spec-def CODE-01: Local code rate limiter",
            "/// KIND: invariant",
            "/// GIVEN active client window",
            "/// WHEN requests exceed limit",
            "/// THEN returns HTTP 429",
            "pub fn rate_limit() {}",
            "// @spec DEMO-01",
            "// @spec CODE-01",
            "#[test]",
            "fn tests_api_spec() {}",
        ]
        .join("\n");

        let py_src = "# @spec DEMO-01\ndef test_py_token():\n    assert True\n";
        let ts_src = "// @spec DEMO-01\nit(\"checks ts token\", () => {});\n";

        fs::write(&entry, index_src).unwrap();
        fs::write(&sys, sys_src).unwrap();
        fs::write(&rs_file, &rs_src).unwrap();
        fs::write(&py_file, py_src).unwrap();
        fs::write(&ts_file, ts_src).unwrap();

        let sys_uri = path_to_uri(&canon_or_keep(&sys));
        let rs_uri = path_to_uri(&canon_or_keep(&rs_file));
        let py_uri = path_to_uri(&canon_or_keep(&py_file));
        let ts_uri = path_to_uri(&canon_or_keep(&ts_file));

        let mut input = Vec::new();
        input.extend(frame_msg(json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {} })));
        input.extend(frame_msg(json!({ "jsonrpc": "2.0", "method": "initialized", "params": {} })));

        // 2: definition from Rust trace tag DEMO-01 (line 7, char 11) -> systems.yaml
        input.extend(frame_msg(json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "textDocument/definition",
            "params": { "textDocument": { "uri": rs_uri }, "position": { "line": 7, "character": 11 } }
        })));
        // 3: definition from Rust trace tag CODE-01 (line 8, char 11) -> inline def on line 1
        input.extend(frame_msg(json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "textDocument/definition",
            "params": { "textDocument": { "uri": rs_uri }, "position": { "line": 8, "character": 11 } }
        })));
        // 4: definition inside string literal (line 0, char 34) -> null
        input.extend(frame_msg(json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "textDocument/definition",
            "params": { "textDocument": { "uri": rs_uri }, "position": { "line": 0, "character": 34 } }
        })));
        // 5: hover on Python trace tag DEMO-01 (line 0, char 10) -> full Markdown spec hover
        input.extend(frame_msg(json!({
            "jsonrpc": "2.0",
            "id": 5,
            "method": "textDocument/hover",
            "params": { "textDocument": { "uri": py_uri }, "position": { "line": 0, "character": 10 } }
        })));
        // 6: hover inside string literal -> null
        input.extend(frame_msg(json!({
            "jsonrpc": "2.0",
            "id": 6,
            "method": "textDocument/hover",
            "params": { "textDocument": { "uri": rs_uri }, "position": { "line": 0, "character": 34 } }
        })));
        // 7: references from TypeScript trace tag DEMO-01 -> YAML + rs + py + ts
        input.extend(frame_msg(json!({
            "jsonrpc": "2.0",
            "id": 7,
            "method": "textDocument/references",
            "params": {
                "textDocument": { "uri": ts_uri },
                "position": { "line": 0, "character": 11 },
                "context": { "includeDeclaration": true }
            }
        })));
        // Open temporary completion buffer with partial prefix and directive
        let rs_comp = format!("{rs_src}\n// @spec D\n// @sp");
        input.extend(frame_msg(json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didOpen",
            "params": { "textDocument": { "uri": rs_uri, "version": 1, "text": rs_comp } }
        })));
        // 8: completion after prefix D (line 11, char 10) -> untraced DEMO-TODO sorts first
        input.extend(frame_msg(json!({
            "jsonrpc": "2.0",
            "id": 8,
            "method": "textDocument/completion",
            "params": { "textDocument": { "uri": rs_uri }, "position": { "line": 11, "character": 10 } }
        })));
        // 9: completion after `@sp` (line 12, char 6) -> trace & def directive snippets
        input.extend(frame_msg(json!({
            "jsonrpc": "2.0",
            "id": 9,
            "method": "textDocument/completion",
            "params": { "textDocument": { "uri": rs_uri }, "position": { "line": 12, "character": 6 } }
        })));
        // 10: completion inside normal Rust code / string literal -> []
        input.extend(frame_msg(json!({
            "jsonrpc": "2.0",
            "id": 10,
            "method": "textDocument/completion",
            "params": { "textDocument": { "uri": rs_uri }, "position": { "line": 0, "character": 36 } }
        })));
        // Revert to clean rs_src before CodeLens, hints, and rename
        input.extend(frame_msg(json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didChange",
            "params": {
                "textDocument": { "uri": rs_uri, "version": 2 },
                "contentChanges": [{ "text": rs_src }]
            }
        })));
        // 11: codeLens on Rust file
        input.extend(frame_msg(json!({
            "jsonrpc": "2.0",
            "id": 11,
            "method": "textDocument/codeLens",
            "params": { "textDocument": { "uri": rs_uri } }
        })));
        // 12: inlayHint on Rust file
        input.extend(frame_msg(json!({
            "jsonrpc": "2.0",
            "id": 12,
            "method": "textDocument/inlayHint",
            "params": {
                "textDocument": { "uri": rs_uri },
                "range": { "start": { "line": 0, "character": 0 }, "end": { "line": 20, "character": 0 } }
            }
        })));
        // 13: prepareRename from Python trace tag DEMO-01
        input.extend(frame_msg(json!({
            "jsonrpc": "2.0",
            "id": 13,
            "method": "textDocument/prepareRename",
            "params": { "textDocument": { "uri": py_uri }, "position": { "line": 0, "character": 10 } }
        })));
        // 14: rename DEMO-01 -> DEMO-02 initiated from Rust trace tag
        input.extend(frame_msg(json!({
            "jsonrpc": "2.0",
            "id": 14,
            "method": "textDocument/rename",
            "params": {
                "textDocument": { "uri": rs_uri },
                "position": { "line": 7, "character": 11 },
                "newName": "DEMO-02"
            }
        })));
        // 15: rename CODE-01 -> CODE-02 initiated from Rust trace tag
        input.extend(frame_msg(json!({
            "jsonrpc": "2.0",
            "id": 15,
            "method": "textDocument/rename",
            "params": {
                "textDocument": { "uri": rs_uri },
                "position": { "line": 8, "character": 11 },
                "newName": "CODE-02"
            }
        })));

        // Live overlay on api.rs adding a dangling trace tag for BRAND-NEW-01
        let rs_dangling = format!("{rs_src}\n// @spec BRAND-NEW-01\n#[test]\nfn test_brand_new() {{}}\n");
        input.extend(frame_msg(json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didChange",
            "params": {
                "textDocument": { "uri": rs_uri, "version": 3 },
                "contentChanges": [{ "text": rs_dangling }]
            }
        })));
        // 16: codeAction on `T001` for `BRAND-NEW-01` -> offers "Create spec `BRAND-NEW-01` under `plat.api`"
        input.extend(frame_msg(json!({
            "jsonrpc": "2.0",
            "id": 16,
            "method": "textDocument/codeAction",
            "params": {
                "textDocument": { "uri": rs_uri },
                "range": { "start": { "line": 11, "character": 9 }, "end": { "line": 11, "character": 21 } },
                "context": {
                    "diagnostics": [{
                        "source": "see4spec",
                        "code": "T001",
                        "range": { "start": { "line": 11, "character": 9 }, "end": { "line": 11, "character": 21 } },
                        "data": { "kind": "dangling_spec", "specId": "BRAND-NEW-01" }
                    }]
                }
            }
        })));
        // Revert api.rs overlay -> clears `T001`
        input.extend(frame_msg(json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didChange",
            "params": {
                "textDocument": { "uri": rs_uri, "version": 4 },
                "contentChanges": [{ "text": rs_src }]
            }
        })));

        // Disable codeAnnotations -> source-code LSP returns null / [], YAML hover still active
        input.extend(frame_msg(json!({
            "jsonrpc": "2.0",
            "method": "workspace/didChangeConfiguration",
            "params": { "settings": { "see4spec": { "codeAnnotations": false } } }
        })));
        input.extend(frame_msg(json!({
            "jsonrpc": "2.0",
            "id": 17,
            "method": "textDocument/hover",
            "params": { "textDocument": { "uri": rs_uri }, "position": { "line": 7, "character": 11 } }
        })));
        input.extend(frame_msg(json!({
            "jsonrpc": "2.0",
            "id": 18,
            "method": "textDocument/completion",
            "params": { "textDocument": { "uri": rs_uri }, "position": { "line": 7, "character": 10 } }
        })));
        input.extend(frame_msg(json!({
            "jsonrpc": "2.0",
            "id": 19,
            "method": "textDocument/codeLens",
            "params": { "textDocument": { "uri": rs_uri } }
        })));
        input.extend(frame_msg(json!({
            "jsonrpc": "2.0",
            "id": 20,
            "method": "textDocument/inlayHint",
            "params": {
                "textDocument": { "uri": rs_uri },
                "range": { "start": { "line": 0, "character": 0 }, "end": { "line": 20, "character": 0 } }
            }
        })));
        input.extend(frame_msg(json!({
            "jsonrpc": "2.0",
            "id": 21,
            "method": "textDocument/hover",
            "params": { "textDocument": { "uri": sys_uri }, "position": { "line": 11, "character": 17 } }
        })));

        input.extend(frame_msg(json!({ "jsonrpc": "2.0", "id": 22, "method": "shutdown" })));
        input.extend(frame_msg(json!({ "jsonrpc": "2.0", "method": "exit" })));

        let mut output = Vec::new();
        serve_lsp(
            Cursor::new(input),
            &mut output,
            LspConfig::new(entry, vec![]),
        )
        .unwrap();

        let msgs = decode_all_messages(&output);
        let resp = |id: u64| {
            msgs.iter()
                .find(|m| m.get("id").and_then(|v| v.as_u64()) == Some(id))
                .unwrap()
        };

        // 2 & 3 & 4: Definitions
        assert_eq!(resp(2)["result"]["uri"], sys_uri);
        assert_eq!(resp(2)["result"]["range"]["start"]["line"], 11);
        assert_eq!(resp(3)["result"]["uri"], rs_uri);
        assert_eq!(resp(3)["result"]["range"]["start"]["line"], 1);
        assert!(resp(4)["result"].is_null());

        // 5 & 6: Hover
        let py_hover = resp(5)["result"]["contents"]["value"].as_str().unwrap();
        assert!(py_hover.contains("Enforce API token expiry"));
        assert!(py_hover.contains("Scenario: Expired JWT"));
        assert!(py_hover.contains("returns HTTP 401"));
        assert!(resp(6)["result"].is_null());

        // 7: References from TypeScript includes YAML def + Rust + Python + TypeScript
        let refs = resp(7)["result"].as_array().unwrap();
        assert_eq!(refs.len(), 4);
        assert!(refs.iter().any(|l| l["uri"] == sys_uri));
        assert!(refs.iter().any(|l| l["uri"] == rs_uri && l["range"]["start"]["line"] == 7));
        assert!(refs.iter().any(|l| l["uri"] == py_uri && l["range"]["start"]["character"] == 8));
        assert!(refs.iter().any(|l| l["uri"] == ts_uri));

        // 8, 9, 10: Completions
        let comp8 = resp(8)["result"].as_array().unwrap();
        let todo_item = comp8.iter().find(|c| c["label"] == "DEMO-TODO").unwrap();
        assert!(todo_item["sortText"].as_str().unwrap().starts_with("0_"));
        assert_eq!(todo_item["textEdit"]["range"]["start"]["character"], 9);
        assert_eq!(todo_item["textEdit"]["range"]["end"]["character"], 10);

        let comp9 = resp(9)["result"].as_array().unwrap();
        assert!(comp9.iter().any(|c| c["label"] == "@spec"));
        assert!(comp9.iter().any(|c| c["label"] == "@spec-def"));
        assert!(resp(10)["result"].as_array().unwrap().is_empty());

        // 11: CodeLens for `@spec` (openLocation) & `@spec-def` (openTestLocation)
        let lenses11 = resp(11)["result"].as_array().unwrap();
        let trace_lens = lenses11
            .iter()
            .find(|l| l["command"]["command"] == "see4spec.openLocation"
                && l["command"]["title"].as_str().unwrap().contains("DEMO-01"))
            .unwrap();
        assert_eq!(trace_lens["command"]["arguments"][0], sys_uri);
        assert!(lenses11
            .iter()
            .any(|l| l["command"]["command"] == "see4spec.openTestLocation"
                && l["command"]["title"] == "● linked · 1 test"));

        // 12: InlayHints (DEMO-01 and CODE-01, NOT line 0 string literal)
        let hints12 = resp(12)["result"].as_array().unwrap();
        assert_eq!(hints12.len(), 2);
        assert!(hints12
            .iter()
            .all(|h| h["position"]["line"].as_u64().unwrap() > 0));
        assert!(hints12
            .iter()
            .any(|h| h["label"] == " — Enforce API token expiry"));

        // 13, 14, 15: PrepareRename & Cross-language Rename
        assert_eq!(resp(13)["result"]["placeholder"], "DEMO-01");
        assert_eq!(resp(13)["result"]["range"]["start"]["character"], 8);
        let r14 = &resp(14)["result"]["changes"];
        assert_eq!(r14[&sys_uri][0]["newText"], "DEMO-02");
        assert_eq!(r14[&rs_uri].as_array().unwrap().len(), 1);
        assert_eq!(r14[&rs_uri][0]["range"]["start"]["line"], 7);
        assert_eq!(r14[&py_uri][0]["newText"], "DEMO-02");
        assert_eq!(r14[&ts_uri][0]["newText"], "DEMO-02");

        let r15 = &resp(15)["result"]["changes"];
        assert_eq!(r15[&rs_uri].as_array().unwrap().len(), 2);
        assert_eq!(r15[&rs_uri][0]["newText"], "CODE-02");

        // 16: Live overlay T001 diagnostic + Quick Fix targeting systems.yaml + clearing on revert
        let pub_diags: Vec<&Value> = msgs
            .iter()
            .filter(|m| m.get("method").and_then(|v| v.as_str()) == Some("textDocument/publishDiagnostics"))
            .collect();
        assert!(pub_diags.iter().any(|m| {
            m["params"]["uri"] == rs_uri
                && m["params"]["diagnostics"].as_array().is_some_and(|arr| {
                    arr.iter().any(|d| {
                        d["code"] == "T001"
                            && d["range"]["start"]["line"] == 11
                            && d["range"]["start"]["character"] == 9
                            && d["data"]["specId"] == "BRAND-NEW-01"
                    })
                })
        }));
        let acts16 = resp(16)["result"].as_array().unwrap();
        let create_act = acts16
            .iter()
            .find(|a| a["title"] == "Create spec `BRAND-NEW-01` under `plat.api`")
            .unwrap();
        assert!(create_act["edit"]["changes"][&sys_uri][0]["newText"]
            .as_str()
            .unwrap()
            .contains("- id: BRAND-NEW-01"));
        let last_rs_diag = pub_diags
            .iter()
            .rev()
            .find(|m| m["params"]["uri"] == rs_uri)
            .unwrap();
        assert_eq!(last_rs_diag["params"]["diagnostics"].as_array().unwrap().len(), 0);

        // 17..21: `codeAnnotations: false` disables source-code LSP while preserving YAML
        assert!(resp(17)["result"].is_null());
        assert!(resp(18)["result"].as_array().unwrap().is_empty());
        assert!(resp(19)["result"].as_array().unwrap().is_empty());
        assert!(resp(20)["result"].as_array().unwrap().is_empty());
        assert!(resp(21)["result"]["contents"]["value"]
            .as_str()
            .unwrap()
            .contains("Enforce API token expiry"));
    }

    // @spec LSP-ADV-01
    #[test]
    fn provides_document_highlights_folding_ranges_call_hierarchy_and_live_status() {
        let dir = tempdir().unwrap();
        let arch = dir.path().join("arch");
        let src = dir.path().join("src");
        fs::create_dir_all(&arch).unwrap();
        fs::create_dir_all(&src).unwrap();

        let entry = arch.join("index.yaml");
        let sys = arch.join("systems.yaml");
        let rs_file = src.join("api.rs");

        let index_src = r#"version: "1"
project:
  id: demo
  name: Demo
source:
  roots:
    - ../src
imports:
  - ./systems.yaml
nodes:
  - id: user
    kind: actor
    name: User
    uses:
      - to: plat.api
        label: Calls API
"#;
        let sys_src = r#"# Architecture systems file
# Defines platform & API
nodes:
  - id: plat
    kind: system
    name: Platform
    children:
      - id: api
        kind: container
        name: API Service
        source:
          - src
        uses:
          - to: plat.db
            label: Reads & Writes
        specs:
          - id: DEMO-01
            title: Validates JWT
            status: accepted
            text: Enforces signature
      - id: db
        kind: container
        name: Database
flows:
  - id: req-flow
    name: Request Flow
    steps:
      - from: plat.api
        to: plat.db
        label: Queries DB
"#;
        let rs_src = [
            "pub fn sample() { let s = \"@spec DEMO-01\"; let _ = s; }",
            "/// @spec-def CODE-01: Local rate limit",
            "pub fn limit() {}",
            "// @spec DEMO-01",
            "// @spec CODE-01",
            "#[test]",
            "fn check_all() {}",
        ]
        .join("\n");

        fs::write(&entry, index_src).unwrap();
        fs::write(&sys, sys_src).unwrap();
        fs::write(&rs_file, &rs_src).unwrap();

        let entry_uri = path_to_uri(&canon_or_keep(&entry));
        let sys_uri = path_to_uri(&canon_or_keep(&sys));
        let rs_uri = path_to_uri(&canon_or_keep(&rs_file));

        let mut input = Vec::new();
        input.extend(frame_msg(json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {} })));
        input.extend(frame_msg(json!({ "jsonrpc": "2.0", "method": "initialized", "params": {} })));

        // 2: documentHighlight on `plat.api` in systems.yaml (Write id + Read flow step)
        input.extend(frame_msg(json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "textDocument/documentHighlight",
            "params": { "textDocument": { "uri": sys_uri }, "position": { "line": 7, "character": 13 } }
        })));
        // 3: documentHighlight on CODE-01 trace in api.rs (Write def + Read trace)
        input.extend(frame_msg(json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "textDocument/documentHighlight",
            "params": { "textDocument": { "uri": rs_uri }, "position": { "line": 4, "character": 11 } }
        })));
        // 4: documentHighlight inside string literal -> []
        input.extend(frame_msg(json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "textDocument/documentHighlight",
            "params": { "textDocument": { "uri": rs_uri }, "position": { "line": 0, "character": 34 } }
        })));
        // 5: foldingRange on systems.yaml -> comment + region folds
        input.extend(frame_msg(json!({
            "jsonrpc": "2.0",
            "id": 5,
            "method": "textDocument/foldingRange",
            "params": { "textDocument": { "uri": sys_uri } }
        })));
        // 6: foldingRange on api.rs -> []
        input.extend(frame_msg(json!({
            "jsonrpc": "2.0",
            "id": 6,
            "method": "textDocument/foldingRange",
            "params": { "textDocument": { "uri": rs_uri } }
        })));
        // 7: prepareCallHierarchy on `to: plat.api` ref in index.yaml (line 14, char 14)
        input.extend(frame_msg(json!({
            "jsonrpc": "2.0",
            "id": 7,
            "method": "textDocument/prepareCallHierarchy",
            "params": { "textDocument": { "uri": entry_uri }, "position": { "line": 14, "character": 14 } }
        })));
        // 8 & 9: incomingCalls & outgoingCalls on `plat.api`
        let api_item = json!({
            "name": "plat.api",
            "kind": 4,
            "uri": sys_uri,
            "range": { "start": { "line": 7, "character": 0 }, "end": { "line": 19, "character": 34 } },
            "selectionRange": { "start": { "line": 7, "character": 12 }, "end": { "line": 7, "character": 15 } },
            "data": { "nodeId": "plat.api" }
        });
        input.extend(frame_msg(json!({
            "jsonrpc": "2.0",
            "id": 8,
            "method": "callHierarchy/incomingCalls",
            "params": { "item": api_item }
        })));
        input.extend(frame_msg(json!({
            "jsonrpc": "2.0",
            "id": 9,
            "method": "callHierarchy/outgoingCalls",
            "params": { "item": api_item }
        })));
        // 10: see4spec/status on clean workspace
        input.extend(frame_msg(json!({
            "jsonrpc": "2.0",
            "id": 10,
            "method": "see4spec/status",
            "params": {}
        })));
        // Introduce unsaved error in systems.yaml and query live status again (id 11)
        let broken_sys = sys_src.replace("to: plat.db", "to: nope");
        input.extend(frame_msg(json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didOpen",
            "params": { "textDocument": { "uri": sys_uri, "version": 1, "text": broken_sys } }
        })));
        input.extend(frame_msg(json!({
            "jsonrpc": "2.0",
            "id": 11,
            "method": "see4spec/status",
            "params": {}
        })));

        input.extend(frame_msg(json!({ "jsonrpc": "2.0", "id": 12, "method": "shutdown" })));
        input.extend(frame_msg(json!({ "jsonrpc": "2.0", "method": "exit" })));

        let mut output = Vec::new();
        serve_lsp(
            Cursor::new(input),
            &mut output,
            LspConfig::new(entry, vec![]),
        )
        .unwrap();

        let msgs = decode_all_messages(&output);
        let resp = |id: u64| {
            msgs.iter()
                .find(|m| m.get("id").and_then(|v| v.as_u64()) == Some(id))
                .unwrap()
        };

        // 1: Capabilities include documentHighlight, foldingRange, callHierarchy
        let caps = &resp(1)["result"]["capabilities"];
        assert_eq!(caps["documentHighlightProvider"], true);
        assert_eq!(caps["foldingRangeProvider"], true);
        assert_eq!(caps["callHierarchyProvider"], true);

        // 2, 3, 4: Document highlights
        let hl_yaml = resp(2)["result"].as_array().unwrap();
        assert_eq!(hl_yaml.len(), 2);
        assert!(hl_yaml.iter().any(|h| h["kind"] == 3 && h["range"]["start"]["line"] == 7));
        assert!(hl_yaml.iter().any(|h| h["kind"] == 2 && h["range"]["start"]["line"] == 27));

        let hl_code = resp(3)["result"].as_array().unwrap();
        assert_eq!(hl_code.len(), 2);
        assert!(hl_code.iter().any(|h| h["kind"] == 3 && h["range"]["start"]["line"] == 1));
        assert!(hl_code.iter().any(|h| h["kind"] == 2 && h["range"]["start"]["line"] == 4));

        assert!(resp(4)["result"].as_array().unwrap().is_empty());

        // 5 & 6: Folding ranges
        let folds = resp(5)["result"].as_array().unwrap();
        assert!(folds.iter().any(|f| f["kind"] == "comment" && f["startLine"] == 0 && f["endLine"] == 1));
        assert!(folds.iter().any(|f| f["kind"] == "region" && f["startLine"] == 7 && f["endLine"] == 19));
        assert!(resp(6)["result"].as_array().unwrap().is_empty());

        // 7, 8, 9: Call Hierarchy
        let prep = resp(7)["result"].as_array().unwrap();
        assert_eq!(prep.len(), 1);
        assert_eq!(prep[0]["data"]["nodeId"], "plat.api");

        let inc = resp(8)["result"].as_array().unwrap();
        assert_eq!(inc.len(), 1);
        assert_eq!(inc[0]["from"]["data"]["nodeId"], "user");
        assert!(inc[0]["from"]["detail"].as_str().unwrap().contains("Calls API"));
        assert_eq!(inc[0]["fromRanges"][0]["start"]["line"], 14);

        let out = resp(9)["result"].as_array().unwrap();
        assert_eq!(out.len(), 1);
        assert_eq!(out[0]["to"]["data"]["nodeId"], "plat.db");
        assert!(out[0]["to"]["detail"].as_str().unwrap().contains("Reads & Writes"));
        assert_eq!(out[0]["fromRanges"][0]["start"]["line"], 13);

        // 10 & 11: Live see4spec/status before and after unsaved error
        let st10 = &resp(10)["result"];
        assert_eq!(st10["loaded"], true);
        assert_eq!(st10["nodes"], 4);
        assert_eq!(st10["edges"], 2);
        assert_eq!(st10["flows"], 1);
        assert_eq!(st10["specs"]["total"], 2);
        assert_eq!(st10["specs"]["linked"], 2);
        assert_eq!(st10["danglingTraces"], 0);
        assert_eq!(st10["errors"], 0);

        let st11 = &resp(11)["result"];
        assert!(st11["errors"].as_u64().unwrap() >= 1);
    }

    #[test]
    fn diagnostics_token_range_and_schema_meta_invariants_hold() {
        let yaml = "  - id: \"sys.api\"\n    path: ../specs/diff.md#visual-pr-diff\n    label: \"hi\\\"there\"\n";
        // Quoted string spans opening to closing quote
        assert_eq!(diagnostics::compute_token_range(yaml, 1, 9), (0, 8, 17));
        // Path with `#anchor` includes fragment
        assert_eq!(diagnostics::compute_token_range(yaml, 2, 11), (1, 10, 41));
        // Escaped quote inside string
        assert_eq!(diagnostics::compute_token_range(yaml, 3, 12), (2, 11, 22));
        // Out-of-bounds line falls back safely
        assert_eq!(diagnostics::compute_token_range(yaml, 99, 1), (98, 0, 1));

        // Schema metadata key lists stay populated and free of duplicates
        let sections: &[&[schema_meta::KeySpec]] = &[
            schema_meta::ROOT_KEYS,
            schema_meta::PROJECT_KEYS,
            schema_meta::THEME_KEYS,
            schema_meta::SOURCE_KEYS,
            schema_meta::NODE_KEYS,
            schema_meta::INLINE_USE_KEYS,
            schema_meta::RELATION_KEYS,
            schema_meta::CONTRACT_KEYS,
            schema_meta::SPEC_KEYS,
            schema_meta::SCENARIO_KEYS,
            schema_meta::SPEC_REF_KEYS,
            schema_meta::FLOW_KEYS,
            schema_meta::FLOW_STEP_KEYS,
        ];
        for sec in sections {
            let mut seen = std::collections::HashSet::new();
            for k in *sec {
                assert!(seen.insert(k.name), "duplicate schema_meta key {}", k.name);
            }
        }
    }
}
