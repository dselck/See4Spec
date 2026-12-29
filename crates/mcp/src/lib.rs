use see4spec_core::context::{extract_context, render_context_markdown};
use see4spec_core::ir::{CompiledGraph, NodeKind, VerifyState};
use see4spec_core::loader::load_project;
use see4spec_core::validate::{compile_project, Diagnostic, DiagnosticSeverity};
use see4spec_trace::{
    extract_l4_nodes, hydrate_and_import_specs, ingest_results, scan_traces, TraceScanReport,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::io::{self, BufRead, Write};
use std::path::PathBuf;

#[derive(Debug, Clone)]
pub struct McpServerConfig {
    pub entry: PathBuf,
    pub results: Vec<PathBuf>,
    pub workspace_root: PathBuf,
}

#[derive(Debug, Deserialize)]
struct JsonRpcRequest {
    #[allow(dead_code)]
    jsonrpc: Option<String>,
    id: Option<Value>,
    method: String,
    #[serde(default)]
    params: Value,
}

#[derive(Debug, Serialize)]
struct JsonRpcResponse {
    jsonrpc: &'static str,
    id: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<JsonRpcError>,
}

#[derive(Debug, Serialize)]
struct JsonRpcError {
    code: i64,
    message: String,
}

struct CompiledSnapshot {
    graph: CompiledGraph,
    diagnostics: Vec<Diagnostic>,
    trace_report: TraceScanReport,
}

fn compile_fresh(cfg: &McpServerConfig, strict: bool) -> Result<CompiledSnapshot, String> {
    let loaded = load_project(&cfg.entry).map_err(|errs| {
        errs.into_iter()
            .map(|e| format!("{}:{}:{}: {}", e.span.file.display(), e.span.line, e.span.col, e.message))
            .collect::<Vec<_>>()
            .join("\n")
    })?;

    let mut compiled = compile_project(&loaded, strict);
    let roots = if compiled.source_roots.is_empty() {
        vec![cfg.workspace_root.clone()]
    } else {
        compiled.source_roots.clone()
    };

    hydrate_and_import_specs(&mut compiled.graph, &roots, &cfg.workspace_root);
    extract_l4_nodes(&mut compiled.graph, &cfg.workspace_root);
    let trace_report = scan_traces(&mut compiled.graph, &roots, &cfg.workspace_root);

    if !cfg.results.is_empty() {
        ingest_results(&mut compiled.graph, &cfg.results)?;
    }

    Ok(CompiledSnapshot {
        graph: compiled.graph,
        diagnostics: compiled.diagnostics,
        trace_report,
    })
}

pub fn serve_stdio<R: BufRead, W: Write>(
    cfg: &McpServerConfig,
    reader: R,
    mut writer: W,
) -> io::Result<()> {
    for line_res in reader.lines() {
        let line = line_res?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }

        let req: JsonRpcRequest = match serde_json::from_str(trimmed) {
            Ok(r) => r,
            Err(e) => {
                let err_resp = JsonRpcResponse {
                    jsonrpc: "2.0",
                    id: Value::Null,
                    result: None,
                    error: Some(JsonRpcError {
                        code: -32700,
                        message: format!("Invalid JSON-RPC payload: {e}"),
                    }),
                };
                writeln!(writer, "{}", serde_json::to_string(&err_resp).unwrap())?;
                writer.flush()?;
                continue;
            }
        };

        // Notifications have no `id` (or null id when notification) and require no response
        let Some(id) = req.id.clone() else {
            continue;
        };

        let resp = handle_request(cfg, id, &req.method, &req.params);
        writeln!(writer, "{}", serde_json::to_string(&resp).unwrap())?;
        writer.flush()?;
    }
    Ok(())
}

fn handle_request(cfg: &McpServerConfig, id: Value, method: &str, params: &Value) -> JsonRpcResponse {
    match method {
        "initialize" => ok_resp(
            id,
            json!({
                "protocolVersion": "2024-11-05",
                "capabilities": {
                    "tools": { "listChanged": false },
                    "resources": { "subscribe": false, "listChanged": false }
                },
                "serverInfo": {
                    "name": "see4spec",
                    "version": env!("CARGO_PKG_VERSION")
                }
            }),
        ),
        "ping" => ok_resp(id, json!({})),
        "tools/list" => ok_resp(id, json!({ "tools": tool_definitions() })),
        "tools/call" => {
            let name = params
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or_default();
            let args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
            ok_resp(id, dispatch_tool(cfg, name, &args))
        }
        "resources/list" => match compile_fresh(cfg, false) {
            Ok(snap) => {
                let mut resources = vec![json!({
                    "uri": "see4spec://graph/summary",
                    "name": "Architecture Summary",
                    "description": "Compiled graph overview, facets, and spec verification totals",
                    "mimeType": "application/json"
                })];
                for doc in snap.graph.docs.values() {
                    resources.push(json!({
                        "uri": format!("see4spec://docs/{}", doc.id),
                        "name": doc.title,
                        "description": doc.path,
                        "mimeType": "text/markdown"
                    }));
                }
                ok_resp(id, json!({ "resources": resources }))
            }
            Err(e) => err_resp(id, -32000, e),
        },
        "resources/read" => {
            let uri = params
                .get("uri")
                .and_then(|v| v.as_str())
                .unwrap_or_default();
            match compile_fresh(cfg, false) {
                Ok(snap) => {
                    if uri == "see4spec://graph/summary" {
                        let summary = json!({
                            "project": snap.graph.meta,
                            "nodes": snap.graph.nodes.len(),
                            "edges": snap.graph.edges.len(),
                            "flows": snap.graph.flows.len(),
                            "specs": snap.graph.specs.len(),
                            "facets": snap.graph.facets,
                        });
                        ok_resp(
                            id,
                            json!({
                                "contents": [{
                                    "uri": uri,
                                    "mimeType": "application/json",
                                    "text": serde_json::to_string_pretty(&summary).unwrap()
                                }]
                            }),
                        )
                    } else if let Some(doc_id) = uri.strip_prefix("see4spec://docs/") {
                        if let Some(doc) = snap.graph.docs.get(doc_id) {
                            ok_resp(
                                id,
                                json!({
                                    "contents": [{
                                        "uri": uri,
                                        "mimeType": "text/markdown",
                                        "text": doc.html
                                    }]
                                }),
                            )
                        } else {
                            err_resp(id, -32002, format!("Resource not found: `{uri}`"))
                        }
                    } else {
                        err_resp(id, -32002, format!("Unknown resource URI: `{uri}`"))
                    }
                }
                Err(e) => err_resp(id, -32000, e),
            }
        }
        _ => err_resp(id, -32601, format!("Method not found: `{method}`")),
    }
}

fn ok_resp(id: Value, result: Value) -> JsonRpcResponse {
    JsonRpcResponse {
        jsonrpc: "2.0",
        id,
        result: Some(result),
        error: None,
    }
}

fn err_resp(id: Value, code: i64, message: String) -> JsonRpcResponse {
    JsonRpcResponse {
        jsonrpc: "2.0",
        id,
        result: None,
        error: Some(JsonRpcError { code, message }),
    }
}

fn tool_text(text: String, is_error: bool) -> Value {
    json!({
        "content": [{ "type": "text", "text": text }],
        "isError": is_error
    })
}

pub fn resource_templates() -> Value {
    json!([
        {
            "uri": "see4spec://graph/summary",
            "name": "Compiled Graph Summary",
            "description": "High-level project metadata, node/edge/flow/spec counts, and available filter facets.",
            "mimeType": "application/json"
        },
        {
            "uri": "see4spec://docs/<doc_id>",
            "name": "Compiled Architecture Document",
            "description": "Raw Markdown documentation referenced via `docs:` in the architecture YAML.",
            "mimeType": "text/markdown"
        }
    ])
}

pub fn tool_definitions() -> Value {
    json!([
        {
            "name": "list_nodes",
            "description": "List C4 nodes in the compiled architecture, optionally filtered by C4 kind, parent ID, tech, or tag.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "kind": { "type": "string", "enum": ["actor", "system", "container", "component", "code"] },
                    "parent": { "type": "string" },
                    "tech": { "type": "string" },
                    "tag": { "type": "string" }
                }
            }
        },
        {
            "name": "get_context",
            "description": "Extract minimal local architectural context for a node, spec, flow, or edge ID (target edit boundary, internal edges, direct children, direct and transitive upstream callers and downstream dependencies with contract/source paths, traversing flows with hydrated flow specs, attached docs, specs, and traced tests).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "target": { "type": "string", "description": "Canonical Node ID, Spec ID, Flow ID, or Edge ID" },
                    "hops": { "type": "integer", "minimum": 0, "maximum": 3, "default": 1 },
                    "format": { "type": "string", "enum": ["md", "json"], "default": "md" }
                },
                "required": ["target"]
            }
        },
        {
            "name": "search_specs",
            "description": "Search specifications by query string, spec kind, status, level, or verification state.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "query": { "type": "string" },
                    "kind": { "type": "string", "enum": ["functional", "contract", "invariant", "nfr", "security"] },
                    "status": { "type": "string", "enum": ["draft", "accepted", "deprecated"] },
                    "level": { "type": "string", "enum": ["system", "container", "component", "code", "contract", "flow"] },
                    "verifyState": { "type": "string", "enum": ["passed", "failed", "skipped", "linked", "untraced"] }
                }
            }
        },
        {
            "name": "get_trace_coverage",
            "description": "Return spec-to-test traceability coverage, traced test locations, and dangling @spec annotations.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "untracedOnly": { "type": "boolean", "default": false }
                }
            }
        },
        {
            "name": "validate_arch",
            "description": "Run semantic validation on the architecture YAML and optionally fail on dangling @spec annotations.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "strict": { "type": "boolean", "default": false },
                    "checkTraces": { "type": "boolean", "default": true }
                }
            }
        }
    ])
}

fn dispatch_tool(cfg: &McpServerConfig, name: &str, args: &Value) -> Value {
    match name {
        "list_nodes" => tool_list_nodes(cfg, args),
        "get_context" => tool_get_context(cfg, args),
        "search_specs" => tool_search_specs(cfg, args),
        "get_trace_coverage" => tool_get_trace_coverage(cfg, args),
        "validate_arch" => tool_validate_arch(cfg, args),
        _ => tool_text(format!("Unknown tool `{name}`"), true),
    }
}

fn tool_list_nodes(cfg: &McpServerConfig, args: &Value) -> Value {
    let snap = match compile_fresh(cfg, false) {
        Ok(s) => s,
        Err(e) => return tool_text(e, true),
    };
    let kind_filter = args
        .get("kind")
        .and_then(|v| v.as_str())
        .and_then(NodeKind::parse);
    let parent_filter = args.get("parent").and_then(|v| v.as_str());
    let tech_filter = args.get("tech").and_then(|v| v.as_str());
    let tag_filter = args.get("tag").and_then(|v| v.as_str());

    let mut depends_on: std::collections::BTreeMap<&str, std::collections::BTreeSet<&str>> =
        std::collections::BTreeMap::new();
    let mut depended_on_by: std::collections::BTreeMap<&str, std::collections::BTreeSet<&str>> =
        std::collections::BTreeMap::new();
    for edge in snap.graph.edges.values() {
        depends_on
            .entry(edge.from.as_str())
            .or_default()
            .insert(edge.to.as_str());
        depended_on_by
            .entry(edge.to.as_str())
            .or_default()
            .insert(edge.from.as_str());
    }

    let items: Vec<Value> = snap
        .graph
        .nodes
        .values()
        .filter(|n| kind_filter.is_none_or(|k| n.kind == k))
        .filter(|n| parent_filter.is_none_or(|p| n.parent.as_deref() == Some(p)))
        .filter(|n| {
            tech_filter
                .is_none_or(|tf| n.tech.iter().any(|nt| nt.eq_ignore_ascii_case(tf)))
        })
        .filter(|n| tag_filter.is_none_or(|t| n.tags.iter().any(|nt| nt == t)))
        .map(|n| {
            let deps: Vec<&str> = depends_on
                .get(n.id.as_str())
                .map(|s| s.iter().copied().collect())
                .unwrap_or_default();
            let callers: Vec<&str> = depended_on_by
                .get(n.id.as_str())
                .map(|s| s.iter().copied().collect())
                .unwrap_or_default();
            json!({
                "id": n.id,
                "name": n.name,
                "kind": n.kind,
                "parent": n.parent,
                "childrenCount": n.children.len(),
                "summary": n.summary,
                "tech": n.tech,
                "tags": n.tags,
                "source": n.source,
                "dependsOn": deps,
                "dependedOnBy": callers,
                "specIds": n.spec_ids,
                "health": n.health,
                "autoExtracted": n.auto_extracted,
            })
        })
        .collect();

    tool_text(serde_json::to_string_pretty(&items).unwrap(), false)
}

fn tool_get_context(cfg: &McpServerConfig, args: &Value) -> Value {
    let Some(target) = args.get("target").and_then(|v| v.as_str()) else {
        return tool_text("Missing required argument `target`".to_string(), true);
    };
    let hops = args.get("hops").and_then(|v| v.as_u64()).unwrap_or(1) as usize;
    let format = args.get("format").and_then(|v| v.as_str()).unwrap_or("md");

    let snap = match compile_fresh(cfg, false) {
        Ok(s) => s,
        Err(e) => return tool_text(e, true),
    };

    let Some(slice) = extract_context(&snap.graph, target, hops) else {
        return tool_text(format!("Node, spec, flow, or edge ID `{target}` not found"), true);
    };

    if format == "json" {
        tool_text(serde_json::to_string_pretty(&slice).unwrap(), false)
    } else {
        tool_text(render_context_markdown(&slice), false)
    }
}

fn tool_search_specs(cfg: &McpServerConfig, args: &Value) -> Value {
    let snap = match compile_fresh(cfg, false) {
        Ok(s) => s,
        Err(e) => return tool_text(e, true),
    };
    let query = args
        .get("query")
        .and_then(|v| v.as_str())
        .map(|s| s.to_ascii_lowercase());
    let kind_f = args
        .get("kind")
        .and_then(|v| v.as_str())
        .map(|s| s.to_ascii_lowercase());
    let status_f = args
        .get("status")
        .and_then(|v| v.as_str())
        .map(|s| s.to_ascii_lowercase());
    let level_f = args
        .get("level")
        .and_then(|v| v.as_str())
        .map(|s| s.to_ascii_lowercase());
    let verify_f = args
        .get("verifyState")
        .and_then(|v| v.as_str())
        .map(|s| s.to_ascii_lowercase());

    let items: Vec<Value> = snap
        .graph
        .specs
        .values()
        .filter(|sp| {
            if let Some(q) = &query {
                let hay = format!(
                    "{} {} {}",
                    sp.id,
                    sp.title,
                    sp.text.as_deref().unwrap_or("")
                )
                .to_ascii_lowercase();
                if !hay.contains(q) {
                    return false;
                }
            }
            if let Some(kf) = &kind_f {
                if format!("{:?}", sp.kind).to_ascii_lowercase() != *kf {
                    return false;
                }
            }
            if let Some(sf) = &status_f {
                if format!("{:?}", sp.status).to_ascii_lowercase() != *sf {
                    return false;
                }
            }
            if let Some(lf) = &level_f {
                if format!("{:?}", sp.level).to_ascii_lowercase() != *lf {
                    return false;
                }
            }
            if let Some(vf) = &verify_f {
                if format!("{:?}", sp.verify_state).to_ascii_lowercase() != *vf {
                    return false;
                }
            }
            true
        })
        .map(|sp| serde_json::to_value(sp).unwrap())
        .collect();

    tool_text(serde_json::to_string_pretty(&items).unwrap(), false)
}

fn tool_get_trace_coverage(cfg: &McpServerConfig, args: &Value) -> Value {
    let snap = match compile_fresh(cfg, false) {
        Ok(s) => s,
        Err(e) => return tool_text(e, true),
    };
    let untraced_only = args
        .get("untracedOnly")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    let total_specs = snap.graph.specs.len();
    let traced_specs = snap
        .graph
        .specs
        .values()
        .filter(|s| s.verify_state != VerifyState::Untraced)
        .count();

    let specs: Vec<Value> = snap
        .graph
        .specs
        .values()
        .filter(|s| !untraced_only || s.verify_state == VerifyState::Untraced)
        .map(|s| {
            json!({
                "id": s.id,
                "title": s.title,
                "verifyState": s.verify_state,
                "target": s.target,
                "traces": s.traces,
            })
        })
        .collect();

    let dangling: Vec<Value> = snap
        .trace_report
        .dangling
        .iter()
        .map(|d| {
            json!({
                "specId": d.spec_id,
                "file": d.file,
                "line": d.line,
                "symbol": d.symbol,
            })
        })
        .collect();

    let payload = json!({
        "totalSpecs": total_specs,
        "tracedSpecs": traced_specs,
        "filesScanned": snap.trace_report.files_scanned,
        "danglingCount": dangling.len(),
        "dangling": dangling,
        "specs": specs,
    });
    tool_text(serde_json::to_string_pretty(&payload).unwrap(), false)
}

fn tool_validate_arch(cfg: &McpServerConfig, args: &Value) -> Value {
    let strict = args.get("strict").and_then(|v| v.as_bool()).unwrap_or(false);
    let check_traces = args
        .get("checkTraces")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);

    let snap = match compile_fresh(cfg, strict) {
        Ok(s) => s,
        Err(e) => return tool_text(e, true),
    };

    let has_errors = snap
        .diagnostics
        .iter()
        .any(|d| d.severity == DiagnosticSeverity::Error)
        || (check_traces && !snap.trace_report.dangling.is_empty());

    let diags: Vec<Value> = snap
        .diagnostics
        .iter()
        .map(|d| {
            json!({
                "code": d.code,
                "severity": format!("{:?}", d.severity).to_lowercase(),
                "message": d.message,
                "file": d.span.file.display().to_string(),
                "line": d.span.line,
                "col": d.span.col,
            })
        })
        .collect();

    let dangling: Vec<Value> = snap
        .trace_report
        .dangling
        .iter()
        .map(|d| {
            json!({
                "specId": d.spec_id,
                "file": d.file,
                "line": d.line,
                "symbol": d.symbol,
            })
        })
        .collect();

    let payload = json!({
        "valid": !has_errors,
        "diagnostics": diags,
        "danglingTraces": if check_traces { dangling } else { vec![] },
    });
    tool_text(serde_json::to_string_pretty(&payload).unwrap(), has_errors)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::io::Cursor;
    use tempfile::tempdir;

    fn sample_cfg() -> (tempfile::TempDir, McpServerConfig) {
        let dir = tempdir().unwrap();
        let arch = dir.path().join("arch");
        let src = dir.path().join("src");
        fs::create_dir_all(&arch).unwrap();
        fs::create_dir_all(&src).unwrap();

        fs::write(
            arch.join("index.yaml"),
            r#"
version: "1"
project:
  id: mcp-demo
  name: MCP Demo
source:
  roots:
    - src
nodes:
  - id: sys
    kind: system
    name: Core System
    children:
      - id: api
        kind: container
        name: API
        tech: [Rust]
        tags: [backend]
        uses:
          - to: sys.db
            label: Reads
        specs:
          - id: API-1
            title: Return 200 OK
            text: Responds quickly
      - id: db
        kind: container
        shape: database
        name: Database
"#,
        )
        .unwrap();

        fs::write(
            src.join("lib.rs"),
            "// @spec API-1\n#[test]\nfn test_api_1() {}\n",
        )
        .unwrap();

        let cfg = McpServerConfig {
            entry: arch.join("index.yaml"),
            results: vec![],
            workspace_root: dir.path().to_path_buf(),
        };
        (dir, cfg)
    }

    // @spec MCP-PROTO-01
    #[test]
    fn handles_json_rpc_stdio_handshake_resources_and_errors() {
        let (_dir, cfg) = sample_cfg();
        let input = concat!(
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#,
            "\n",
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
            "\n",
            r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#,
            "\n",
            r#"{"jsonrpc":"2.0","id":3,"method":"resources/list"}"#,
            "\n",
            r#"{"jsonrpc":"2.0","id":4,"method":"resources/read","params":{"uri":"see4spec://graph/summary"}}"#,
            "\n",
            r#"{"jsonrpc":"2.0","id":5,"method":"unknown/method"}"#,
            "\n",
        );

        let mut output = Vec::new();
        serve_stdio(&cfg, Cursor::new(input), &mut output).unwrap();
        let lines: Vec<Value> = String::from_utf8(output)
            .unwrap()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();

        // Notification produces no output line, so 5 responses total
        assert_eq!(lines.len(), 5);
        assert_eq!(lines[0]["id"], 1);
        assert_eq!(lines[0]["result"]["serverInfo"]["name"], "see4spec");
        assert_eq!(lines[1]["result"]["tools"].as_array().unwrap().len(), 5);
        assert_eq!(
            lines[2]["result"]["resources"][0]["uri"],
            "see4spec://graph/summary"
        );
        assert!(lines[3]["result"]["contents"][0]["text"]
            .as_str()
            .unwrap()
            .contains("mcp-demo"));
        assert_eq!(lines[4]["error"]["code"], -32601);
    }

    // @spec MCP-TOOLS-01
    #[test]
    fn executes_all_five_mcp_tools_with_accurate_compiled_data() {
        let (_dir, cfg) = sample_cfg();
        let input = concat!(
            r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"list_nodes","arguments":{"tag":"backend","tech":"rust"}}}"#,
            "\n",
            r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"get_context","arguments":{"target":"sys.api","hops":1,"format":"md"}}}"#,
            "\n",
            r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"search_specs","arguments":{"query":"200"}}}"#,
            "\n",
            r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"get_trace_coverage","arguments":{}}}"#,
            "\n",
            r#"{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"validate_arch","arguments":{"strict":true,"checkTraces":true}}}"#,
            "\n",
        );

        let mut output = Vec::new();
        serve_stdio(&cfg, Cursor::new(input), &mut output).unwrap();
        let lines: Vec<Value> = String::from_utf8(output)
            .unwrap()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();

        assert_eq!(lines.len(), 5);
        let nodes_txt = lines[0]["result"]["content"][0]["text"].as_str().unwrap();
        let nodes_json: Value = serde_json::from_str(nodes_txt).unwrap();
        let nodes_arr = nodes_json.as_array().unwrap();
        assert_eq!(nodes_arr.len(), 1);
        assert_eq!(nodes_arr[0]["id"], "sys.api");
        assert_eq!(nodes_arr[0]["dependsOn"], json!(["sys.db"]));

        let ctx_txt = lines[1]["result"]["content"][0]["text"].as_str().unwrap();
        assert!(ctx_txt.contains("API-1"));
        assert!(ctx_txt.contains("test_api_1"));
        assert!(ctx_txt.contains("Downstream Dependencies"));

        let spec_txt = lines[2]["result"]["content"][0]["text"].as_str().unwrap();
        assert!(spec_txt.contains("API-1"));

        let trace_txt = lines[3]["result"]["content"][0]["text"].as_str().unwrap();
        assert!(trace_txt.contains("\"tracedSpecs\": 1"));

        let val_txt = lines[4]["result"]["content"][0]["text"].as_str().unwrap();
        assert!(val_txt.contains("\"valid\": true"));
    }

    // @spec EDGE-MCP-01
    #[test]
    fn handles_ping_doc_resources_parse_errors_and_invalid_tool_requests() {
        let (dir, mut cfg) = sample_cfg();
        let adr = dir.path().join("arch").join("adr.md");
        fs::write(&adr, "# Architecture Decision\nKeep things simple.\n").unwrap();
        fs::write(
            &cfg.entry,
            r#"
version: "1"
project:
  id: mcp-demo
  name: MCP Demo
source:
  roots:
    - src
nodes:
  - id: sys
    kind: system
    name: Core System
    docs:
      - ./adr.md
    children:
      - id: api
        kind: container
        name: API
        specs:
          - id: API-1
            title: Return 200 OK
            text: Responds quickly
"#,
        )
        .unwrap();
        let ctrf = dir.path().join("ctrf.json");
        fs::write(
            &ctrf,
            r#"{"results":{"tests":[{"name":"test_api_1","status":"passed"}]}}"#,
        )
        .unwrap();
        cfg.results = vec![ctrf];

        let input = concat!(
            r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#,
            "\n",
            "{broken json\n",
            r#"{"jsonrpc":"2.0","id":2,"method":"resources/read","params":{"uri":"see4spec://docs/doc:1"}}"#,
            "\n",
            r#"{"jsonrpc":"2.0","id":3,"method":"resources/read","params":{"uri":"see4spec://missing"}}"#,
            "\n",
            r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"unknown_tool","arguments":{}}}"#,
            "\n",
            r#"{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"get_context","arguments":{"target":"API-1","format":"json","hops":2}}}"#,
            "\n",
        );

        let mut output = Vec::new();
        serve_stdio(&cfg, Cursor::new(input), &mut output).unwrap();
        let lines: Vec<Value> = String::from_utf8(output)
            .unwrap()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();

        assert_eq!(lines.len(), 6);
        assert_eq!(lines[0]["id"], 1);
        assert!(lines[0]["result"].is_object());
        assert_eq!(lines[1]["error"]["code"], -32700);
        assert!(lines[2]["result"]["contents"][0]["text"]
            .as_str()
            .unwrap()
            .contains("Keep things simple."));
        assert_eq!(lines[3]["error"]["code"], -32002);
        assert_eq!(lines[4]["result"]["isError"], true);
        let ctx_json = lines[5]["result"]["content"][0]["text"].as_str().unwrap();
        assert!(ctx_json.contains("\"verifyState\": \"passed\""));
    }

    #[test]
    fn mcp_tools_filter_and_report_validation_failures_accurately() {
        let (dir, cfg) = sample_cfg();
        // Add a second spec (untraced) and a dangling tag in source to test coverage & validate_arch failure
        fs::write(
            &cfg.entry,
            r#"
version: "1"
project:
  id: mcp-demo
  name: MCP Demo
source:
  roots:
    - src
nodes:
  - id: sys
    kind: system
    name: Core System
    children:
      - id: api
        kind: container
        name: API
        tech: [Rust]
        tags: [backend]
        uses:
          - to: sys.db
            label: Reads
        specs:
          - id: API-1
            title: Return 200 OK
            kind: functional
            status: accepted
            text: Responds quickly
          - id: API-2
            title: Untraced draft spec
            kind: security
            status: draft
            text: Enforces auth
      - id: db
        kind: container
        shape: database
        name: Database
"#,
        )
        .unwrap();
        fs::write(
            dir.path().join("src").join("lib.rs"),
            "// @spec API-1\n#[test]\nfn test_api_1() {}\n// @spec BOGUS-99\n#[test]\nfn bad_test() {}\n",
        )
        .unwrap();

        let input = concat!(
            r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"list_nodes","arguments":{"kind":"container","tag":"backend","parent":"sys"}}}"#,
            "\n",
            r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"search_specs","arguments":{"kind":"security","status":"draft","level":"container","verifyState":"untraced"}}}"#,
            "\n",
            r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"get_trace_coverage","arguments":{"untracedOnly":true}}}"#,
            "\n",
            r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"validate_arch","arguments":{"strict":true,"checkTraces":true}}}"#,
            "\n",
            r#"{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"get_context","arguments":{"target":"NONEXISTENT"}}}"#,
            "\n",
        );

        let mut output = Vec::new();
        serve_stdio(&cfg, Cursor::new(input), &mut output).unwrap();
        let lines: Vec<Value> = String::from_utf8(output)
            .unwrap()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();

        assert_eq!(lines.len(), 5);
        let list_txt = lines[0]["result"]["content"][0]["text"].as_str().unwrap();
        let list_json: Value = serde_json::from_str(list_txt).unwrap();
        let list_arr = list_json.as_array().unwrap();
        assert_eq!(list_arr.len(), 1);
        assert_eq!(list_arr[0]["id"], "sys.api");
        assert_eq!(list_arr[0]["dependsOn"], json!(["sys.db"]));
        assert_eq!(list_arr[0]["dependedOnBy"], json!([]));
        assert!(list_arr[0].get("source").is_some());

        let search_txt = lines[1]["result"]["content"][0]["text"].as_str().unwrap();
        assert!(search_txt.contains("API-2"));
        assert!(!search_txt.contains("API-1"));

        let cov_txt = lines[2]["result"]["content"][0]["text"].as_str().unwrap();
        let cov_json: Value = serde_json::from_str(cov_txt).unwrap();
        assert_eq!(cov_json["totalSpecs"], 2);
        assert_eq!(cov_json["tracedSpecs"], 1);
        assert_eq!(cov_json["danglingCount"], 1);
        assert_eq!(cov_json["specs"].as_array().unwrap().len(), 1);
        assert_eq!(cov_json["specs"][0]["id"], "API-2");
        assert_eq!(cov_json["specs"][0]["verifyState"], "untraced");
        assert_eq!(cov_json["dangling"][0]["specId"], "BOGUS-99");

        let val_txt = lines[3]["result"]["content"][0]["text"].as_str().unwrap();
        assert!(val_txt.contains("\"valid\": false"));
        assert!(val_txt.contains("BOGUS-99"));

        assert_eq!(lines[4]["result"]["isError"], true);
    }

    // @spec MCP-TOOLS-01
    #[test]
    fn mcp_tools_recompile_fresh_after_arch_mutation_and_filter_tech() {
        let (_dir, cfg) = sample_cfg();
        let req_py = r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"list_nodes","arguments":{"tech":"python"}}}"#;
        let mut out1 = Vec::new();
        serve_stdio(&cfg, Cursor::new(format!("{req_py}\n")), &mut out1).unwrap();
        let resp1: Value = serde_json::from_slice(&out1).unwrap();
        let arr1: Value =
            serde_json::from_str(resp1["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(arr1.as_array().unwrap().len(), 0);

        // Mutate arch/index.yaml on disk and verify next tool call picks it up immediately
        let updated = fs::read_to_string(&cfg.entry).unwrap()
            + "      - id: worker\n        kind: container\n        name: Worker\n        tech: [Python]\n";
        fs::write(&cfg.entry, updated).unwrap();

        let mut out2 = Vec::new();
        serve_stdio(&cfg, Cursor::new(format!("{req_py}\n")), &mut out2).unwrap();
        let resp2: Value = serde_json::from_slice(&out2).unwrap();
        let arr2: Value =
            serde_json::from_str(resp2["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(arr2.as_array().unwrap().len(), 1);
        assert_eq!(arr2[0]["id"], "sys.worker");
    }
}
