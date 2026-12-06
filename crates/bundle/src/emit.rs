use see4spec_core::ir::CompiledGraph;
use std::fs;
use std::path::Path;

pub const VIEWER_JS: &str = include_str!("../../../viewer/dist/viewer.min.js");
pub const VIEWER_CSS: &str = include_str!("../../../viewer/dist/viewer.min.css");

pub struct BundleSummary {
    pub index_html_bytes: usize,
    pub embed_js_bytes: usize,
    pub graph_json_bytes: Option<usize>,
}

/// Serializes `CompiledGraph` into an inline-safe JavaScript expression so `</script>`
/// or U+2028/U+2029 inside compiled docs cannot break HTML `<script>` parsing.
pub fn serialize_graph_js_literal(graph: &CompiledGraph) -> Result<String, serde_json::Error> {
    let json = serde_json::to_string(graph)?;
    Ok(escape_for_inline_script(&json))
}

pub fn escape_for_inline_script(raw: &str) -> String {
    raw.replace("</", "<\\/")
        .replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029")
}

fn html_escape_text(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

pub fn render_standalone_html(
    graph: &CompiledGraph,
    dev_reload_script: Option<&str>,
) -> Result<String, serde_json::Error> {
    let graph_js = serialize_graph_js_literal(graph)?;
    let css_json = serde_json::to_string(VIEWER_CSS)?;
    let css_safe = escape_for_inline_script(&css_json);
    let viewer_safe = escape_for_inline_script(VIEWER_JS);
    let title = html_escape_text(&graph.meta.name);
    let reload_block = dev_reload_script.unwrap_or("");

    Ok(format!(
        r#"<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1" />
  <title>{title} — Architecture Explorer</title>
  <style>
    html, body {{
      margin: 0;
      padding: 0;
      width: 100%;
      height: 100%;
      overflow: hidden;
      background: #0b0f17;
    }}
    arch-viewer {{
      width: 100%;
      height: 100%;
      display: block;
    }}
  </style>
</head>
<body>
  <arch-viewer></arch-viewer>
  <script>
    window.__SEE4SPEC_CSS__ = {css_safe};
    window.__SEE4SPEC_DATA__ = {graph_js};
  </script>
  <script>
    {viewer_safe}
  </script>
  {reload_block}
</body>
</html>
"#
    ))
}

pub fn render_embed_js(graph: &CompiledGraph) -> Result<String, serde_json::Error> {
    let graph_js = serialize_graph_js_literal(graph)?;
    let css_json = serde_json::to_string(VIEWER_CSS)?;
    Ok(format!(
        r#"// Self-contained Architecture Explorer Web Component (<arch-viewer>)
export const GRAPH_DATA = {graph_js};
if (typeof window !== "undefined") {{
  window.__SEE4SPEC_CSS__ = {css_json};
  window.__SEE4SPEC_DATA__ = GRAPH_DATA;
}}
{VIEWER_JS}
if (typeof document !== "undefined") {{
  const hydrate = () => {{
    document.querySelectorAll("arch-viewer").forEach((el) => {{
      if (!el.data) el.data = GRAPH_DATA;
    }});
  }};
  if (document.readyState === "loading") {{
    document.addEventListener("DOMContentLoaded", hydrate, {{ once: true }});
  }} else {{
    hydrate();
  }}
}}
export default GRAPH_DATA;
"#
    ))
}

pub fn write_bundle(
    graph: &CompiledGraph,
    out_dir: &Path,
    emit_json: bool,
) -> Result<BundleSummary, String> {
    fs::create_dir_all(out_dir)
        .map_err(|e| format!("Failed to create output dir `{}`: {e}", out_dir.display()))?;

    let html = render_standalone_html(graph, None)
        .map_err(|e| format!("Failed to serialize standalone HTML: {e}"))?;
    let embed = render_embed_js(graph)
        .map_err(|e| format!("Failed to serialize embed.js: {e}"))?;

    fs::write(out_dir.join("index.html"), &html)
        .map_err(|e| format!("Failed to write index.html: {e}"))?;
    fs::write(out_dir.join("embed.js"), &embed)
        .map_err(|e| format!("Failed to write embed.js: {e}"))?;

    let graph_json_bytes = if emit_json {
        let json = serde_json::to_string_pretty(graph)
            .map_err(|e| format!("Failed to serialize graph.json: {e}"))?;
        fs::write(out_dir.join("graph.json"), &json)
            .map_err(|e| format!("Failed to write graph.json: {e}"))?;
        Some(json.len())
    } else {
        None
    };

    Ok(BundleSummary {
        index_html_bytes: html.len(),
        embed_js_bytes: embed.len(),
        graph_json_bytes,
    })
}
