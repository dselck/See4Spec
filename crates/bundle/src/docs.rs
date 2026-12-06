use marked_yaml::{parse_yaml, Node as YamlNode};
use pulldown_cmark::{html, Options, Parser};
use see4spec_core::ir::CompiledGraph;
use serde_json::{Map, Value};
use std::collections::HashSet;
use std::fs;

pub fn render_markdown_safe(md: &str) -> String {
    let mut opts = Options::empty();
    opts.insert(Options::ENABLE_TABLES);
    opts.insert(Options::ENABLE_STRIKETHROUGH);
    opts.insert(Options::ENABLE_TASKLISTS);
    let parser = Parser::new_ext(md, opts);
    let mut raw_html = String::new();
    html::push_html(&mut raw_html, parser);
    ammonia::clean(&raw_html)
}

fn escape_html(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn yaml_to_json(node: &YamlNode) -> Value {
    match node {
        YamlNode::Scalar(s) => {
            if let Some(b) = s.as_bool() {
                Value::Bool(b)
            } else if let Ok(n) = s.as_str().parse::<i64>() {
                Value::Number(n.into())
            } else {
                Value::String(s.as_str().to_string())
            }
        }
        YamlNode::Sequence(seq) => Value::Array(seq.iter().map(yaml_to_json).collect()),
        YamlNode::Mapping(map) => {
            let mut obj = Map::new();
            for (k, v) in map.iter() {
                obj.insert(k.as_str().to_string(), yaml_to_json(v));
            }
            Value::Object(obj)
        }
    }
}

fn parse_structured_contract(raw: &str, path_hint: &str) -> Option<Value> {
    let trimmed = raw.trim();
    if trimmed.starts_with('{') || path_hint.ends_with(".json") {
        if let Ok(v) = serde_json::from_str::<Value>(trimmed) {
            return Some(v);
        }
    }
    if let Ok(node) = parse_yaml(0, raw) {
        let v = yaml_to_json(&node);
        if v.is_object() {
            return Some(v);
        }
    }
    None
}

fn sanitize_contract_html(raw_html: &str) -> String {
    let mut tags: HashSet<&str> = ammonia::Builder::default().clone_tags();
    for t in [
        "details", "summary", "table", "thead", "tbody", "tr", "th", "td", "pre", "code", "span",
        "div", "strong", "p",
    ] {
        tags.insert(t);
    }
    let mut builder = ammonia::Builder::default();
    builder
        .tags(tags)
        .add_generic_attributes(["class"]);
    builder.clean(raw_html).to_string()
}

fn truncate_source(raw: &str, max_bytes: usize) -> (&str, bool) {
    if raw.len() <= max_bytes {
        return (raw, false);
    }
    let mut cut = max_bytes;
    while cut > 0 && !raw.is_char_boundary(cut) {
        cut -= 1;
    }
    (&raw[..cut], true)
}

fn render_raw_collapsible(raw: &str, open_by_default: bool) -> String {
    let (snippet, truncated) = truncate_source(raw.trim(), 16 * 1024);
    let suffix = if truncated { "\n... (truncated)" } else { "" };
    if open_by_default {
        format!(
            "<pre><code>{}{}</code></pre>",
            escape_html(snippet),
            escape_html(suffix)
        )
    } else {
        format!(
            "<details class=\"contract-raw\"><summary>Raw contract source</summary><pre><code>{}{}</code></pre></details>",
            escape_html(snippet),
            escape_html(suffix)
        )
    }
}

fn render_openapi_preview(doc: &Value, raw: &str) -> String {
    let spec_ver = doc
        .get("openapi")
        .or_else(|| doc.get("swagger"))
        .and_then(|v| v.as_str())
        .unwrap_or("3.x");
    let info = doc.get("info");
    let title = info
        .and_then(|i| i.get("title"))
        .and_then(|v| v.as_str())
        .unwrap_or("API Contract");
    let api_ver = info
        .and_then(|i| i.get("version"))
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let desc = info
        .and_then(|i| i.get("description"))
        .and_then(|v| v.as_str());

    let mut out = String::new();
    out.push_str("<div class=\"contract-meta\">");
    out.push_str(&format!(
        "<strong>{}</strong>",
        escape_html(title)
    ));
    if !api_ver.is_empty() {
        out.push_str(&format!(" <span class=\"pill\">v{}</span>", escape_html(api_ver)));
    }
    out.push_str(&format!(
        " <span class=\"pill\">OpenAPI {}</span>",
        escape_html(spec_ver)
    ));
    out.push_str("</div>");
    if let Some(d) = desc {
        out.push_str(&format!("<p class=\"contract-desc\">{}</p>", escape_html(d)));
    }

    if let Some(paths) = doc.get("paths").and_then(|p| p.as_object()) {
        out.push_str("<table class=\"contract-table\"><thead><tr><th>Method</th><th>Endpoint</th><th>Summary</th></tr></thead><tbody>");
        let methods = ["get", "post", "put", "patch", "delete", "head", "options"];
        for (route, item) in paths {
            let Some(item_obj) = item.as_object() else {
                continue;
            };
            for m in methods {
                let Some(op) = item_obj.get(m).and_then(|v| v.as_object()) else {
                    continue;
                };
                let summary = op
                    .get("summary")
                    .or_else(|| op.get("operationId"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                let codes: Vec<&str> = op
                    .get("responses")
                    .and_then(|r| r.as_object())
                    .map(|r| r.keys().map(|k| k.as_str()).collect())
                    .unwrap_or_default();
                let resp_text = if codes.is_empty() {
                    String::new()
                } else {
                    format!(" [{}]", codes.join(", "))
                };
                out.push_str(&format!(
                    "<tr><td><span class=\"http-method http-{m}\">{}</span></td><td><code>{}</code></td><td>{}{}</td></tr>",
                    m.to_ascii_uppercase(),
                    escape_html(route),
                    escape_html(summary),
                    escape_html(&resp_text)
                ));
            }
        }
        out.push_str("</tbody></table>");
    }

    out.push_str(&render_raw_collapsible(raw, false));
    sanitize_contract_html(&out)
}

fn render_asyncapi_preview(doc: &Value, raw: &str) -> String {
    let spec_ver = doc
        .get("asyncapi")
        .and_then(|v| v.as_str())
        .unwrap_or("2.x");
    let info = doc.get("info");
    let title = info
        .and_then(|i| i.get("title"))
        .and_then(|v| v.as_str())
        .unwrap_or("Event Contract");
    let api_ver = info
        .and_then(|i| i.get("version"))
        .and_then(|v| v.as_str())
        .unwrap_or("");

    let mut out = String::new();
    out.push_str("<div class=\"contract-meta\">");
    out.push_str(&format!("<strong>{}</strong>", escape_html(title)));
    if !api_ver.is_empty() {
        out.push_str(&format!(" <span class=\"pill\">v{}</span>", escape_html(api_ver)));
    }
    out.push_str(&format!(
        " <span class=\"pill\">AsyncAPI {}</span>",
        escape_html(spec_ver)
    ));
    out.push_str("</div>");

    if let Some(channels) = doc.get("channels").and_then(|c| c.as_object()) {
        out.push_str("<table class=\"contract-table\"><thead><tr><th>Channel</th><th>Ops</th><th>Summary</th></tr></thead><tbody>");
        for (ch_name, ch_val) in channels {
            let obj = ch_val.as_object();
            let mut ops = Vec::new();
            if obj.is_some_and(|m| m.contains_key("publish")) {
                ops.push("pub");
            }
            if obj.is_some_and(|m| m.contains_key("subscribe")) {
                ops.push("sub");
            }
            let summary = obj
                .and_then(|m| m.get("summary").or_else(|| m.get("description")))
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let ops_str = if ops.is_empty() {
                "-".to_string()
            } else {
                ops.join("/")
            };
            out.push_str(&format!(
                "<tr><td><code>{}</code></td><td>{}</td><td>{}</td></tr>",
                escape_html(ch_name),
                escape_html(&ops_str),
                escape_html(summary)
            ));
        }
        out.push_str("</tbody></table>");
    }

    out.push_str(&render_raw_collapsible(raw, false));
    sanitize_contract_html(&out)
}

pub fn render_contract_preview_safe(
    raw: &str,
    format_hint: Option<&str>,
    path_hint: &str,
) -> String {
    let lower_path = path_hint.to_ascii_lowercase();
    let lower_fmt = format_hint.unwrap_or("").to_ascii_lowercase();

    if lower_fmt == "markdown" || lower_fmt == "md" || lower_path.ends_with(".md") {
        return render_markdown_safe(raw);
    }

    if let Some(doc) = parse_structured_contract(raw, &lower_path) {
        if doc.get("openapi").is_some()
            || doc.get("swagger").is_some()
            || (lower_fmt.contains("openapi") && doc.get("paths").is_some())
        {
            return render_openapi_preview(&doc, raw);
        }
        if doc.get("asyncapi").is_some()
            || (lower_fmt.contains("asyncapi") && doc.get("channels").is_some())
        {
            return render_asyncapi_preview(&doc, raw);
        }
    }

    sanitize_contract_html(&render_raw_collapsible(raw, true))
}

pub fn compile_all_docs(graph: &mut CompiledGraph) {
    for doc in graph.docs.values_mut() {
        doc.html = render_markdown_safe(&doc.html);
    }

    for node in graph.nodes.values_mut() {
        if let Some(md) = node.description_markdown.take() {
            node.description_html = Some(render_markdown_safe(&md));
        }
    }

    for edge in graph.edges.values_mut() {
        if let Some(ref mut contract) = edge.contract {
            if let Some(ref fs_path) = contract.fs_path {
                if let Ok(raw) = fs::read_to_string(fs_path) {
                    contract.preview_html = Some(render_contract_preview_safe(
                        &raw,
                        contract.format.as_deref(),
                        &contract.path,
                    ));
                }
            }
        }
    }
}
