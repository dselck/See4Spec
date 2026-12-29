pub mod docs;
pub mod emit;

pub use docs::{compile_all_docs, render_contract_preview_safe, render_markdown_safe};
pub use emit::{render_embed_js, render_standalone_html, write_bundle, BundleSummary};

#[cfg(test)]
mod tests {
    use super::*;
    use see4spec_core::ir::{
        CompiledDoc, CompiledGraph, GraphFacets, GraphMeta, ThemeConfig, ThemeName,
    };
    use std::collections::BTreeMap;
    use std::fs;
    use std::path::PathBuf;
    use tempfile::tempdir;

    fn sample_graph_with_doc(raw_md: &str) -> CompiledGraph {
        let mut docs = BTreeMap::new();
        docs.insert(
            "doc:1".into(),
            CompiledDoc {
                id: "doc:1".into(),
                title: "ADR 001".into(),
                path: "docs/adr.md".into(),
                fs_path: PathBuf::from("docs/adr.md"),
                html: raw_md.into(),
            },
        );
        CompiledGraph {
            v: 1,
            meta: GraphMeta {
                id: "demo".into(),
                name: "Demo <App>".into(),
                description: None,
                generated_at: "2026-12-05T00:00:00Z".into(),
                theme: ThemeConfig {
                    default: ThemeName::Dark,
                    tokens: None,
                },
            },
            nodes: BTreeMap::new(),
            edges: BTreeMap::new(),
            specs: BTreeMap::new(),
            flows: BTreeMap::new(),
            docs,
            scopes: BTreeMap::new(),
            facets: GraphFacets::default(),
            diff: None,
        }
    }

    // @spec BND-DOC-01
    #[test]
    fn compiles_markdown_docs_and_strips_unsafe_scripts() {
        let mut g = sample_graph_with_doc("# Title\n\nHello **world**.<script>alert(1)</script>");
        compile_all_docs(&mut g);
        let html = &g.docs["doc:1"].html;
        assert!(html.contains("<h1>Title</h1>"));
        assert!(html.contains("<strong>world</strong>"));
        assert!(!html.contains("<script>"));
    }

    // @spec BND-HTML-01
    #[test]
    fn escapes_inline_script_closing_tags_in_standalone_html() {
        let mut g = sample_graph_with_doc("safe body");
        g.meta.name = "Demo </script><img src=x>".into();
        g.docs.get_mut("doc:1").unwrap().html = "</script>\u{2028}\u{2029}".into();
        let html = render_standalone_html(&g, None).unwrap();
        assert!(html.contains("<arch-viewer></arch-viewer>"));
        assert!(!html.contains("Demo </script>"));
        assert!(html.contains("<\\/script>"));
        assert!(html.contains("\\u2028"));
        assert!(html.contains("\\u2029"));
        assert!(html.contains("<title>Demo &lt;/script&gt;&lt;img src=x&gt;"));
    }

    // @spec BND-EMB-01
    #[test]
    fn emits_self_contained_index_html_and_embed_js_bundle() {
        let dir = tempdir().unwrap();
        let mut g = sample_graph_with_doc("Safe doc.");
        compile_all_docs(&mut g);
        let summary = write_bundle(&g, dir.path(), true).unwrap();
        assert!(summary.index_html_bytes > 10_000);
        assert!(summary.embed_js_bytes > 10_000);
        assert!(summary.graph_json_bytes.is_some());
        let embed = fs::read_to_string(dir.path().join("embed.js")).unwrap();
        assert!(embed.contains("export const GRAPH_DATA"));
        assert!(embed.contains("arch-viewer"));
    }

    // @spec BND-CTR-01
    #[test]
    fn renders_sanitized_openapi_and_asyncapi_contract_previews() {
        let openapi_yaml = r#"
openapi: "3.1.0"
info:
  title: Serve API
  version: "1.0"
  description: "Safe summary <script>alert(1)</script>"
paths:
  /__layout:
    post:
      summary: Save pinned coordinates
      responses:
        "200":
          description: Saved
    delete:
      summary: Reset scope overrides
      responses:
        "200":
          description: Cleared
"#;
        let html = render_contract_preview_safe(openapi_yaml, Some("openapi"), "serve-api.yaml");
        assert!(html.contains("OpenAPI 3.1.0"));
        assert!(html.contains("/__layout"));
        assert!(html.contains("POST"));
        assert!(html.contains("DELETE"));
        assert!(html.contains("Save pinned coordinates"));
        assert!(!html.contains("<script>"));

        let asyncapi_yaml = r#"
asyncapi: "2.6.0"
info:
  title: Domain Events
  version: "0.1"
channels:
  orders.created:
    publish:
      summary: Order emitted
"#;
        let async_html =
            render_contract_preview_safe(asyncapi_yaml, Some("asyncapi"), "events.yaml");
        assert!(async_html.contains("AsyncAPI 2.6.0"));
        assert!(async_html.contains("orders.created"));
        assert!(async_html.contains("pub"));

        // Markdown contract & raw fallback with >16KB UTF-8 truncation
        let md_html = render_contract_preview_safe(
            "## Endpoints\n\n- `GET /health`<script>bad()</script>",
            Some("markdown"),
            "api.md",
        );
        assert!(md_html.contains("Endpoints"));
        assert!(!md_html.contains("<script>"));

        let big_proto = format!("syntax = \"proto3\";\n{}", "é".repeat(10_000));
        let proto_html = render_contract_preview_safe(&big_proto, Some("proto"), "svc.proto");
        assert!(proto_html.contains("... (truncated)"));

        // JSON OpenAPI format
        let json_openapi = r#"{"openapi":"3.1.0","info":{"title":"J","version":"1.0"},"paths":{"/ping":{"get":{"summary":"Ping"}}}}"#;
        let json_html = render_contract_preview_safe(json_openapi, None, "api.json");
        assert!(json_html.contains("/ping"));
    }

    // @spec BND-NFR-01
    #[test]
    fn emitted_bundle_is_offline_self_contained_and_escapes_unicode_separators() {
        let dir = tempdir().unwrap();
        let mut g = sample_graph_with_doc("Line sep:\u{2028}Para sep:\u{2029}Done.");
        compile_all_docs(&mut g);

        let html = render_standalone_html(&g, Some("<script>window.__TEST__=1;</script>")).unwrap();
        assert!(html.contains("Demo &lt;App&gt;"));
        assert!(html.contains("\\u2028"));
        assert!(html.contains("\\u2029"));
        assert!(html.contains("window.__TEST__=1;"));
        assert!(!html.contains("https://cdn"));
        assert!(!html.contains("<script src=\"http"));

        let summary = write_bundle(&g, dir.path(), false).unwrap();
        assert!(summary.graph_json_bytes.is_none());
        assert!(!dir.path().join("graph.json").exists());
        let embed = fs::read_to_string(dir.path().join("embed.js")).unwrap();
        assert!(!embed.contains("<script src=\"http"));
    }
}
