pub mod actions;
pub mod completion;
pub mod diagnostics;
pub mod schema_meta;
pub mod yaml_ctx;

use see4spec_core::ir::{CompiledGraph, NodeKind, VerifyState};
use see4spec_core::loader::load_project_tolerant;
use see4spec_core::symbols::{SymbolHit, SymbolIndex, SymbolSpan, TextEditPlan};
use see4spec_core::validate::compile_project;
use see4spec_trace::{hydrate_and_import_specs, ingest_results, scan_traces};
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
        }
    }
}

struct CompiledSnapshot {
    graph: CompiledGraph,
    symbols: SymbolIndex,
    watched_paths: Vec<PathBuf>,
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

struct LspServer {
    config: LspConfig,
    overlays: HashMap<PathBuf, String>,
    published_uris: HashSet<String>,
    last_valid: Option<CompiledSnapshot>,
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
                            "completionProvider": {
                                "triggerCharacters": [":", " ", ".", "/", "#", "-", "["]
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

            hydrate_and_import_specs(&mut compiled.graph, &roots, &workspace_root);
            let trace_report = scan_traces(&mut compiled.graph, &roots, &workspace_root);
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

            self.last_valid = Some(CompiledSnapshot {
                graph: compiled.graph,
                symbols: compiled.symbols,
                watched_paths: compiled.watched_paths,
                workspace_root,
            });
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
        let Some((hit, _)) = self.lookup_symbol(params) else {
            return Value::Null;
        };

        let loc = match hit {
            SymbolHit::NodeDef(id) | SymbolHit::NodeRef(id) => snap
                .symbols
                .node_defs
                .get(&id)
                .map(|def| span_to_location(&def.span)),
            SymbolHit::FileRef(target) => Some(LspLocation {
                uri: path_to_uri(&canon_or_keep(&target)),
                range: LspRange {
                    start: LspPosition {
                        line: 0,
                        character: 0,
                    },
                    end: LspPosition {
                        line: 0,
                        character: 0,
                    },
                },
            }),
            SymbolHit::SpecDef(id) => {
                if let Some(fs_path) = snap
                    .graph
                    .specs
                    .get(&id)
                    .and_then(|s| s.source_ref.as_ref())
                    .and_then(|sr| sr.fs_path.as_ref())
                {
                    let line0 = snap
                        .graph
                        .specs
                        .get(&id)
                        .and_then(|s| s.source_ref.as_ref())
                        .and_then(|sr| sr.line)
                        .map(|l| l.saturating_sub(1))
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
        let Some((hit, _)) = self.lookup_symbol(params) else {
            return json!([]);
        };
        let include_decl = params
            .get("context")
            .and_then(|c| c.get("includeDeclaration"))
            .and_then(|v| v.as_bool())
            .unwrap_or(true);

        let mut locs: Vec<LspLocation> = Vec::new();
        match hit {
            SymbolHit::NodeDef(id) | SymbolHit::NodeRef(id) => {
                for sp in snap.symbols.references_for_node(&id, include_decl) {
                    locs.push(span_to_location(&sp));
                }
            }
            SymbolHit::SpecDef(id) => {
                if include_decl {
                    if let Some(sp) = snap.symbols.spec_defs.get(&id) {
                        locs.push(span_to_location(sp));
                    }
                }
                if let Some(spec) = snap.graph.specs.get(&id) {
                    for tr in &spec.traces {
                        let abs = snap.workspace_root.join(&tr.file);
                        let line0 = tr.line.saturating_sub(1);
                        locs.push(LspLocation {
                            uri: path_to_uri(&canon_or_keep(&abs)),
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
                        });
                    }
                }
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
        let Some(snap) = self.last_valid.as_ref() else {
            return Value::Null;
        };
        let Some((hit, span)) = self.lookup_symbol(params) else {
            return Value::Null;
        };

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

        match md {
            Some(value) => json!({
                "contents": {
                    "kind": "markdown",
                    "value": value,
                },
                "range": span_to_range(&span),
            }),
            None => Value::Null,
        }
    }

    fn handle_completion(&self, params: &Value) -> Value {
        let Some((path, line0, char0)) = extract_doc_position(params) else {
            return json!([]);
        };
        if !self.is_arch_yaml(&path) {
            return json!([]);
        }

        let key = canon_or_keep(&path);
        let text = self
            .overlays
            .get(&key)
            .cloned()
            .or_else(|| fs::read_to_string(&key).ok())
            .unwrap_or_default();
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
        actions::provide_code_actions(
            graph,
            symbols,
            &self.overlays,
            params,
            uri_to_path,
            path_to_uri,
        )
    }

    fn handle_prepare_rename(&self, params: &Value) -> Value {
        let Some((hit, span)) = self.lookup_symbol(params) else {
            return Value::Null;
        };
        let placeholder = match hit {
            SymbolHit::NodeDef(id) => {
                // Use raw_id as the default editable token at cursor if available
                self.last_valid
                    .as_ref()
                    .and_then(|s| s.symbols.node_defs.get(&id))
                    .map(|d| d.raw_id.clone())
                    .unwrap_or(id)
            }
            SymbolHit::NodeRef(id) | SymbolHit::SpecDef(id) | SymbolHit::FlowDef(id) => id,
            SymbolHit::FileRef(_) => return Value::Null,
        };
        json!({
            "range": span_to_range(&span),
            "placeholder": placeholder,
        })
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
        let (hit, _) = self
            .lookup_symbol(params)
            .ok_or_else(|| "No renameable symbol under cursor".to_string())?;

        let mut edits = snap.symbols.plan_rename(&hit, new_name)?;

        // When renaming a Spec ID, also rename `@spec <OLD_ID>` annotations in traced code files
        if let SymbolHit::SpecDef(ref old_spec_id) = hit {
            let trimmed_new = new_name.trim();
            if let Some(spec) = snap.graph.specs.get(old_spec_id) {
                let mut seen_code_locs: HashSet<(PathBuf, usize, usize)> = HashSet::new();
                for tr in &spec.traces {
                    let abs_file = canon_or_keep(&snap.workspace_root.join(&tr.file));
                    if let Ok(src) = fs::read_to_string(&abs_file) {
                        if let Some(line_text) = src.lines().nth(tr.line.saturating_sub(1)) {
                            for col1 in find_spec_tag_cols_in_line(line_text, old_spec_id) {
                                if seen_code_locs.insert((abs_file.clone(), tr.line, col1)) {
                                    edits.push(TextEditPlan {
                                        span: SymbolSpan {
                                            file: abs_file.clone(),
                                            line: tr.line,
                                            col: col1,
                                            len: old_spec_id.chars().count(),
                                        },
                                        new_text: trimmed_new.to_string(),
                                    });
                                }
                            }
                        }
                    }
                }
            }
        }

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

fn render_spec_hover(graph: &CompiledGraph, id: &str) -> Option<String> {
    let s = graph.specs.get(id)?;
    let mut out = format!("### `{}` — {}\n\n", s.id, s.title);
    out.push_str(&format!(
        "- **Verify State:** `{}`\n- **Target:** `{}` (`{:?}`)\n",
        verify_label(s.verify_state),
        s.target.id,
        s.level
    ));
    if let Some(txt) = &s.text {
        out.push_str(&format!("\n{txt}\n"));
    }
    if let Some(crit) = &s.criteria {
        out.push_str("\n**Criteria:**\n");
        for c in crit {
            out.push_str(&format!("- {c}\n"));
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
    fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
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
}
