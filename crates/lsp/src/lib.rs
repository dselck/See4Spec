use see4spec_core::ir::{CompiledGraph, NodeKind, VerifyState};
use see4spec_core::loader::{load_project_with_overlays, LoadDiagnostic};
use see4spec_core::symbols::{SymbolHit, SymbolIndex, SymbolSpan, TextEditPlan};
use see4spec_core::validate::{compile_project, Diagnostic, DiagnosticSeverity};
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
}

struct CompiledSnapshot {
    graph: CompiledGraph,
    symbols: SymbolIndex,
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
            "initialize" => rpc_ok(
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
                            "triggerCharacters": [":", " ", "."]
                        },
                        "renameProvider": {
                            "prepareProvider": true
                        }
                    }
                }),
            ),
            "shutdown" => {
                self.shutdown_requested = true;
                rpc_ok(id, Value::Null)
            }
            "textDocument/definition" => rpc_ok(id, self.handle_definition(params)),
            "textDocument/references" => rpc_ok(id, self.handle_references(params)),
            "textDocument/hover" => rpc_ok(id, self.handle_hover(params)),
            "textDocument/completion" => rpc_ok(id, self.handle_completion(params)),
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
            _ => {}
        }
        Ok(())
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

        match load_project_with_overlays(&self.config.entry, &self.overlays) {
            Err(load_errs) => {
                for err in load_errs {
                    let uri = path_to_uri(&canon_or_keep(&err.span.file));
                    per_uri
                        .entry(uri)
                        .or_default()
                        .push(load_diag_to_lsp(&err));
                }
            }
            Ok(loaded) => {
                let mut compiled = compile_project(&loaded, false);
                for diag in &compiled.diagnostics {
                    let uri = path_to_uri(&canon_or_keep(&diag.span.file));
                    per_uri
                        .entry(uri)
                        .or_default()
                        .push(compile_diag_to_lsp(diag));
                }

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
                let _ = scan_traces(&mut compiled.graph, &roots, &workspace_root);
                if !self.config.results.is_empty() {
                    let _ = ingest_results(&mut compiled.graph, &self.config.results);
                }

                self.last_valid = Some(CompiledSnapshot {
                    graph: compiled.graph,
                    symbols: compiled.symbols,
                    workspace_root,
                });
            }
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
        let Some(snap) = self.last_valid.as_ref() else {
            return json!([]);
        };
        let Some((path, line0, char0)) = extract_doc_position(params) else {
            return json!([]);
        };

        let key = canon_or_keep(&path);
        let text = self
            .overlays
            .get(&key)
            .cloned()
            .or_else(|| fs::read_to_string(&key).ok())
            .unwrap_or_default();
        let line_str = text.lines().nth(line0).unwrap_or("");
        let prefix: String = line_str.chars().take(char0).collect();
        let trimmed = prefix.trim_start().trim_start_matches('-').trim_start();

        let mut items = Vec::new();
        if trimmed.starts_with("to:") || trimmed.starts_with("from:") {
            for node in snap.graph.nodes.values() {
                if node.auto_extracted == Some(true) {
                    continue;
                }
                items.push(json!({
                    "label": node.id,
                    "kind": 7,
                    "detail": format!("{} ({})", node.name, kind_label(node.kind)),
                    "documentation": node.summary.clone().unwrap_or_default(),
                }));
            }
        } else if trimmed.starts_with("kind:") {
            for kw in ["actor", "system", "container", "component", "code"] {
                items.push(json!({ "label": kw, "kind": 14, "detail": "C4 node kind" }));
            }
        } else if trimmed.starts_with("shape:") {
            for sh in ["box", "person", "database", "queue", "browser", "cli", "hex"] {
                items.push(json!({ "label": sh, "kind": 13, "detail": "Visual node shape" }));
            }
        } else if trimmed.starts_with("l4:") || trimmed.starts_with("l4_default:") {
            for m in ["auto", "manual", "off"] {
                items.push(json!({ "label": m, "kind": 12, "detail": "L4 extraction mode" }));
            }
        }

        Value::Array(items)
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

fn load_diag_to_lsp(d: &LoadDiagnostic) -> Value {
    let line0 = d.span.line.saturating_sub(1);
    let col0 = d.span.col.saturating_sub(1);
    let mut msg = d.message.clone();
    if let Some(help) = &d.help {
        msg.push_str(&format!("\nHelp: {help}"));
    }
    json!({
        "range": {
            "start": { "line": line0, "character": col0 },
            "end": { "line": line0, "character": col0 + 1 },
        },
        "severity": 1,
        "code": d.code,
        "source": "see4spec",
        "message": msg,
    })
}

fn compile_diag_to_lsp(d: &Diagnostic) -> Value {
    let line0 = d.span.line.saturating_sub(1);
    let col0 = d.span.col.saturating_sub(1);
    let sev = match d.severity {
        DiagnosticSeverity::Error => 1,
        DiagnosticSeverity::Warning => 2,
    };
    let mut msg = d.message.clone();
    if let Some(help) = &d.help {
        msg.push_str(&format!("\nHelp: {help}"));
    }
    json!({
        "range": {
            "start": { "line": line0, "character": col0 },
            "end": { "line": line0, "character": col0 + 1 },
        },
        "severity": sev,
        "code": d.code,
        "source": "see4spec",
        "message": msg,
    })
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
            LspConfig {
                entry: entry.clone(),
                results: vec![],
            },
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
            LspConfig {
                entry: entry.clone(),
                results: vec![],
            },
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
}
