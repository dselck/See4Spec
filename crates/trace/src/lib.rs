pub mod l4;
pub mod results;
pub mod scanner;
pub mod spec_import;

pub use l4::extract_l4_nodes;
pub use results::ingest_results;
pub use scanner::{
    extract_code_spec_tags, extract_source_comments, is_supported_source_ext, scan_traces,
    scan_traces_with_overlays, CodeSpecTag, CodeSpecTagKind, DanglingSpecRef, SourceCommentSpan,
    TraceScanReport,
};
pub use spec_import::{
    find_owning_node_for_path, hydrate_and_import_specs, hydrate_and_import_specs_with_overlays,
    list_markdown_headings, MarkdownHeading,
};

#[cfg(test)]
mod tests {
    use super::*;
    use see4spec_core::ir::{
        CompiledGraph, GraphFacets, GraphMeta, GraphNode, GraphSpec, L4Mode, NodeKind, NodeShape,
        SpecKind, SpecLevel, SpecSourceRef, SpecStatus, SpecTarget, SpecTargetType, ThemeConfig,
        ThemeName, VerificationRollup, VerifyState,
    };
    use std::collections::BTreeMap;
    use std::fs;
    use tempfile::tempdir;

    fn graph_with_spec(id: &str) -> CompiledGraph {
        let mut nodes = BTreeMap::new();
        nodes.insert(
            "n1".into(),
            GraphNode {
                id: "n1".into(),
                parent: None,
                children: vec![],
                kind: NodeKind::Container,
                shape: NodeShape::Box,
                external: None,
                name: "N1".into(),
                summary: None,
                description_html: None,
                description_markdown: None,
                tech: vec![],
                tags: vec![],
                source: None,
                doc_ids: vec![],
                spec_ids: vec![id.into()],
                health: VerificationRollup::default(),
                auto_extracted: None,
                l4_mode: L4Mode::Auto,
            },
        );
        let mut specs = BTreeMap::new();
        specs.insert(
            id.into(),
            GraphSpec {
                id: id.into(),
                title: "Test Spec".into(),
                kind: SpecKind::Functional,
                status: SpecStatus::Accepted,
                level: SpecLevel::Container,
                target: SpecTarget {
                    r#type: SpecTargetType::Node,
                    id: "n1".into(),
                },
                text: Some("Must work".into()),
                criteria: None,
                scenarios: None,
                doc_ids: vec![],
                source_ref: None,
                traces: vec![],
                verify_state: VerifyState::Untraced,
            },
        );

        CompiledGraph {
            v: 1,
            meta: GraphMeta {
                id: "t".into(),
                name: "T".into(),
                description: None,
                generated_at: "".into(),
                theme: ThemeConfig {
                    default: ThemeName::Dark,
                    tokens: None,
                },
            },
            nodes,
            edges: BTreeMap::new(),
            specs,
            flows: BTreeMap::new(),
            docs: BTreeMap::new(),
            scopes: BTreeMap::new(),
            facets: GraphFacets::default(),
            diff: None,
        }
    }

    // @spec TRC-SCAN-01
    #[test]
    fn tree_sitter_scans_rust_and_ts_comments_while_ignoring_string_literals() {
        let dir = tempdir().unwrap();
        fs::write(
            dir.path().join("lib.rs"),
            r#"
fn ignore_strings() {
    let s = "@spec SPEC-OK";
    println!("{s}");
}

// @spec SPEC-OK
#[test]
fn verifies_spec_ok() {}
"#,
        )
        .unwrap();
        fs::write(
            dir.path().join("app.test.ts"),
            r#"
// @spec SPEC-OK
it("checks spec ok from TS", () => {});
"#,
        )
        .unwrap();

        let mut g = graph_with_spec("SPEC-OK");
        let report = scan_traces(&mut g, &[dir.path().to_path_buf()], dir.path());
        assert_eq!(report.files_scanned, 2);
        assert_eq!(report.traces_linked, 2);
        let traces = &g.specs["SPEC-OK"].traces;
        assert!(traces.iter().any(|t| t.symbol == "verifies_spec_ok"));
        assert!(traces.iter().any(|t| t.symbol == "checks spec ok from TS"));
        assert_eq!(g.specs["SPEC-OK"].verify_state, VerifyState::Linked);
    }

    // @spec TRC-SCAN-02
    #[test]
    fn detects_dangling_spec_annotations_in_source() {
        let dir = tempdir().unwrap();
        fs::write(
            dir.path().join("orphan.rs"),
            "// @spec NONEXISTENT-99\n#[test]\nfn orphan_test() {}\n",
        )
        .unwrap();
        let mut g = graph_with_spec("REAL-1");
        let report = scan_traces(&mut g, &[dir.path().to_path_buf()], dir.path());
        assert_eq!(report.dangling.len(), 1);
        assert_eq!(report.dangling[0].spec_id, "NONEXISTENT-99");
    }

    // @spec TRC-RES-01
    #[test]
    fn ingests_junit_xml_and_ctrf_json_and_rolls_up_status() {
        let dir = tempdir().unwrap();
        fs::write(
            dir.path().join("lib.rs"),
            "// @spec SPEC-A\n#[test]\nfn test_alpha() {}\n",
        )
        .unwrap();
        let junit = dir.path().join("junit.xml");
        fs::write(
            &junit,
            r#"<testsuite name="suite"><testcase classname="lib" name="crate::tests::test_alpha" time="0.012"><failure message="boom"/></testcase></testsuite>"#,
        )
        .unwrap();

        let mut g = graph_with_spec("SPEC-A");
        scan_traces(&mut g, &[dir.path().to_path_buf()], dir.path());
        let matched = ingest_results(&mut g, &[&junit]).unwrap();
        assert_eq!(matched, 1);
        assert_eq!(g.specs["SPEC-A"].verify_state, VerifyState::Failed);
        assert_eq!(g.nodes["n1"].health.failed, 1);

        let ctrf = dir.path().join("ctrf.json");
        fs::write(
            &ctrf,
            r#"{"results":{"tests":[{"name":"test_alpha","status":"passed","duration":5}]}}"#,
        )
        .unwrap();
        ingest_results(&mut g, &[&ctrf]).unwrap();
        assert_eq!(g.specs["SPEC-A"].verify_state, VerifyState::Passed);
        assert_eq!(g.nodes["n1"].health.passed, 1);
    }

    // @spec TRC-PYGO-01
    #[test]
    fn tree_sitter_scans_python_and_go_comments_while_ignoring_strings() {
        let dir = tempdir().unwrap();
        fs::write(
            dir.path().join("test_api.py"),
            r#"
def helper():
    s = "@spec PY-GO-1"
    return s

# @spec PY-GO-1
def test_python_endpoint():
    assert True
"#,
        )
        .unwrap();
        fs::write(
            dir.path().join("api_test.go"),
            r#"
package api

// @spec PY-GO-1
func TestGoEndpoint(t *testing.T) {
    _ = "@spec PY-GO-1"
}
"#,
        )
        .unwrap();

        let mut g = graph_with_spec("PY-GO-1");
        let report = scan_traces(&mut g, &[dir.path().to_path_buf()], dir.path());
        assert_eq!(report.files_scanned, 2);
        assert_eq!(report.traces_linked, 2);
        let traces = &g.specs["PY-GO-1"].traces;
        assert!(traces.iter().any(|t| t.symbol == "test_python_endpoint" && t.language == "python"));
        assert!(traces.iter().any(|t| t.symbol == "TestGoEndpoint" && t.language == "go"));
    }

    // @spec TRC-L4-01
    #[test]
    fn extracts_l4_code_nodes_from_component_sources_and_preserves_manual() {
        let dir = tempdir().unwrap();
        let src = dir.path().join("comp");
        fs::create_dir_all(&src).unwrap();
        fs::write(
            src.join("mod.rs"),
            r#"
pub struct Engine {}
pub fn run_engine() {}
fn private_helper() {}
#[test]
pub fn test_should_skip() {}
"#,
        )
        .unwrap();
        fs::write(
            src.join("service.py"),
            "class PyService:\n    pass\ndef _internal():\n    pass\n",
        )
        .unwrap();
        fs::write(
            src.join("handler.go"),
            "package main\ntype Config struct{}\nfunc Serve() {}\nfunc TestSkip() {}\n",
        )
        .unwrap();

        let mut g = graph_with_spec("X");
        g.nodes.insert(
            "c1".into(),
            GraphNode {
                id: "c1".into(),
                parent: None,
                children: vec!["c1.engine".into()],
                kind: NodeKind::Component,
                shape: NodeShape::Box,
                external: None,
                name: "Comp".into(),
                summary: None,
                description_html: None,
                description_markdown: None,
                tech: vec![],
                tags: vec![],
                source: Some(vec!["comp".into()]),
                doc_ids: vec![],
                spec_ids: vec![],
                health: VerificationRollup::default(),
                auto_extracted: None,
                l4_mode: L4Mode::Auto,
            },
        );
        // Existing manual L4 node with same ID `c1.engine` must not be overwritten
        g.nodes.insert(
            "c1.engine".into(),
            GraphNode {
                id: "c1.engine".into(),
                parent: Some("c1".into()),
                children: vec![],
                kind: NodeKind::Code,
                shape: NodeShape::Hex,
                external: None,
                name: "Manual Engine".into(),
                summary: None,
                description_html: None,
                description_markdown: None,
                tech: vec![],
                tags: vec![],
                source: None,
                doc_ids: vec![],
                spec_ids: vec![],
                health: VerificationRollup::default(),
                auto_extracted: None,
                l4_mode: L4Mode::Off,
            },
        );

        let inserted = extract_l4_nodes(&mut g, dir.path());
        assert!(inserted >= 4);
        assert_eq!(g.nodes["c1.engine"].name, "Manual Engine");
        assert_eq!(g.nodes["c1.run_engine"].auto_extracted, Some(true));
        assert!(g.nodes.contains_key("c1.pyservice"));
        assert!(g.nodes.contains_key("c1.serve"));
        assert!(!g.nodes.contains_key("c1.private_helper"));
        assert!(!g.nodes.contains_key("c1.test_should_skip"));
        assert!(!g.nodes.contains_key("c1.testskip"));
    }

    // @spec TRC-IMP-01
    #[test]
    fn hydrates_openspec_markdown_and_imports_code_spec_defs() {
        let dir = tempdir().unwrap();
        let src = dir.path().join("src");
        fs::create_dir_all(&src).unwrap();

        let md = dir.path().join("spec.md");
        fs::write(
            &md,
            r#"
## Payment Contract
Validates idempotency keys.

#### Scenario: Duplicate request
- **GIVEN** an existing payment key
- **WHEN** the client retries
- **THEN** returns the cached charge ID
"#,
        )
        .unwrap();

        fs::write(
            src.join("worker.rs"),
            r#"
/// @spec-def WRK-01: Bounded retry queue
/// KIND: invariant
/// GIVEN a transient downstream timeout
/// WHEN the worker retries
/// THEN caps attempts at 3
pub fn retry() {}
"#,
        )
        .unwrap();

        let mut g = graph_with_spec("MD-1");
        g.nodes.get_mut("n1").unwrap().source = Some(vec!["src".into()]);
        let sp = g.specs.get_mut("MD-1").unwrap();
        sp.text = None;
        sp.source_ref = Some(SpecSourceRef {
            path: "spec.md".into(),
            line: None,
            section: Some("payment-contract".into()),
            symbol: None,
            fs_path: Some(md),
        });

        let changed = hydrate_and_import_specs(&mut g, &[src], dir.path());
        assert!(changed >= 2);
        let md_spec = &g.specs["MD-1"];
        assert!(md_spec.text.as_deref().unwrap().contains("idempotency"));
        assert_eq!(md_spec.scenarios.as_ref().unwrap()[0].name, "Duplicate request");

        let code_spec = &g.specs["WRK-01"];
        assert_eq!(code_spec.kind, SpecKind::Invariant);
        assert_eq!(code_spec.target.id, "n1");
        assert_eq!(
            code_spec.scenarios.as_ref().unwrap()[0].then,
            vec!["caps attempts at 3"]
        );
    }

    // @spec LSP-CODE-01
    #[test]
    fn extracts_code_comments_tags_columns_and_scans_live_overlays() {
        use std::collections::HashMap;

        let dir = tempdir().unwrap();
        let src_dir = dir.path().join("src");
        fs::create_dir_all(&src_dir).unwrap();

        let rs_file = src_dir.join("app.rs");
        let rs_disk = r#"
fn dummy() {
    let literal = "@spec SPEC-OK";
    // foo@spec SPEC-OK should be ignored by boundary check
    let not_tag = "email@spec SPEC-OK";
}

/* multi-line — non-ASCII prefix
   // äö @spec SPEC-OK
*/
#[test]
fn check_multi() {}
"#;
        fs::write(&rs_file, rs_disk).unwrap();

        let comments = extract_source_comments(rs_disk, "rs");
        assert_eq!(comments.len(), 2);

        let tags = extract_code_spec_tags(rs_disk, "rs");
        assert_eq!(tags.len(), 1);
        assert_eq!(tags[0].kind, CodeSpecTagKind::Trace);
        assert_eq!(tags[0].spec_id, "SPEC-OK");
        assert_eq!(tags[0].line0, 8);
        // Line 8: trace tag starts at char 9, SPEC-OK starts at char 15
        assert_eq!(tags[0].tag_start_col0, 9);
        assert_eq!(tags[0].id_start_col0, 15);
        assert_eq!(tags[0].id_end_col0, 22);
        assert_eq!(tags[0].symbol.as_deref(), Some("check_multi"));

        // Overlay overrides disk contents for live trace scanning & @spec-def hydration
        let canon_rs = fs::canonicalize(&rs_file).unwrap();
        let mut overlays = HashMap::new();
        overlays.insert(
            canon_rs.clone(),
            r#"
/// @spec-def LIVE-01: Live overlay spec
/// GIVEN unsaved buffer
pub fn live_fn() {}

// @spec LIVE-01
// @spec MISSING-99
#[test]
fn check_live() {}
"#
            .to_string(),
        );

        let mut g = graph_with_spec("SPEC-OK");
        g.nodes.get_mut("n1").unwrap().source = Some(vec!["src".into()]);

        let imported = hydrate_and_import_specs_with_overlays(
            &mut g,
            std::slice::from_ref(&src_dir),
            dir.path(),
            &overlays,
        );
        assert!(imported >= 1);
        assert!(g.specs.contains_key("LIVE-01"));

        let report =
            scan_traces_with_overlays(&mut g, &[src_dir], dir.path(), &overlays);
        assert_eq!(report.traces_linked, 1);
        assert_eq!(g.specs["LIVE-01"].traces.len(), 1);
        assert_eq!(report.dangling.len(), 1);
        assert_eq!(report.dangling[0].spec_id, "MISSING-99");
        assert_eq!(report.dangling[0].line, 7);
        assert_eq!(report.dangling[0].col, 10); // `MISSING-99` starts at 1-based col 10
    }
}
