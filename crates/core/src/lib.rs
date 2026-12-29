pub mod ast;
pub mod context;
pub mod diff;
pub mod ir;
pub mod loader;
pub mod schema;
pub mod symbols;
pub mod validate;

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    // @spec CORE-IMP-01
    #[test]
    fn explicit_imports_reject_cycles_with_chain() {
        let dir = tempdir().unwrap();
        let a = dir.path().join("index.yaml");
        let b = dir.path().join("b.yaml");
        fs::write(
            &a,
            "version: '1'\nproject:\n  id: test\n  name: Test\nimports:\n  - ./b.yaml\n",
        )
        .unwrap();
        fs::write(&b, "imports:\n  - ./index.yaml\n").unwrap();

        let err = loader::load_project(&a).unwrap_err();
        assert!(err.iter().any(|d| {
            d.code == "E002"
                && d.message.contains("index.yaml")
                && d.message.contains("b.yaml")
                && d.message.contains(" -> ")
        }));
    }

    // @spec CORE-VAL-01
    #[test]
    fn rejects_unresolved_relationship_target() {
        let dir = tempdir().unwrap();
        let idx = dir.path().join("index.yaml");
        fs::write(
            &idx,
            r#"
version: "1"
project:
  id: demo
  name: Demo
nodes:
  - id: web
    kind: container
    name: Web App
    uses:
      - to: missing_api
        label: Calls
"#,
        )
        .unwrap();

        let loaded = loader::load_project(&idx).unwrap();
        let out = validate::compile_project(&loaded, false);
        let diag = out
            .diagnostics
            .iter()
            .find(|d| d.code == "E004" && d.message.contains("missing_api"))
            .expect("expected E004 for missing_api");
        assert_eq!(diag.span.file, std::fs::canonicalize(&idx).unwrap());
        assert_eq!(diag.span.line, 11);
        assert_eq!(diag.span.col, 13);
    }

    // @spec CORE-VAL-02
    #[test]
    fn rejects_invalid_c4_nesting() {
        let dir = tempdir().unwrap();
        let idx = dir.path().join("index.yaml");
        fs::write(
            &idx,
            r#"
version: "1"
project:
  id: demo
  name: Demo
nodes:
  - id: comp
    kind: component
    name: Bad Parent
    children:
      - id: sys
        kind: system
        name: Nested System
"#,
        )
        .unwrap();

        let loaded = loader::load_project(&idx).unwrap();
        let out = validate::compile_project(&loaded, false);
        assert!(out.diagnostics.iter().any(|d| d.code == "E005"));
    }

    // @spec CORE-VAL-03
    #[test]
    fn validates_duplicate_ids_and_flow_topology_mismatch() {
        let dir = tempdir().unwrap();
        let idx = dir.path().join("index.yaml");
        fs::write(
            &idx,
            r#"
version: "1"
project:
  id: demo
  name: Demo
nodes:
  - id: a
    kind: system
    name: A
  - id: b
    kind: system
    name: B
    specs:
      - id: DUP-1
        title: Spec 1
        text: ok
      - id: DUP-1
        title: Spec 2
        text: dup
flows:
  - id: f1
    name: F1
    steps:
      - from: a
        to: b
        label: Undeclared edge
"#,
        )
        .unwrap();

        let loaded = loader::load_project(&idx).unwrap();
        let out = validate::compile_project(&loaded, true);
        assert!(out.diagnostics.iter().any(|d| d.code == "E003"));
        assert!(out.diagnostics.iter().any(|d| {
            d.code == "W001" && d.severity == validate::DiagnosticSeverity::Error
        }));
    }

    // @spec CORE-CTX-01
    #[test]
    fn extracts_architectural_context_slice_for_node_and_spec() {
        let dir = tempdir().unwrap();
        let idx = dir.path().join("index.yaml");
        fs::write(
            &idx,
            r#"
version: "1"
project:
  id: demo
  name: Demo
nodes:
  - id: api
    kind: container
    name: API
    uses:
      - to: db
        label: Reads
    specs:
      - id: API-SPEC-1
        title: Fast healthcheck
        text: Must return 200
  - id: db
    kind: container
    shape: database
    name: DB
"#,
        )
        .unwrap();

        let loaded = loader::load_project(&idx).unwrap();
        let out = validate::compile_project(&loaded, false);
        assert!(out.diagnostics.is_empty());

        let slice = context::extract_context(&out.graph, "API-SPEC-1", 1).unwrap();
        assert_eq!(slice.center_nodes[0].id, "api");
        assert_eq!(slice.neighbors[0].id, "db");
        let md = context::render_context_markdown(&slice);
        assert!(md.contains("API-SPEC-1"));
        assert!(md.contains("Fast healthcheck"));
    }

    // @spec CORE-DIFF-01
    #[test]
    fn computes_deterministic_graph_diff_for_added_modified_and_removed_entities() {
        let base_dir = tempdir().unwrap();
        let head_dir = tempdir().unwrap();

        fs::write(
            base_dir.path().join("index.yaml"),
            r#"
version: "1"
project:
  id: demo
  name: Demo
nodes:
  - id: api
    kind: container
    name: API
    summary: Old summary
    uses:
      - to: db
        label: Reads
        protocol: HTTP
    specs:
      - id: S-1
        title: Check health
        text: Returns 200
  - id: db
    kind: container
    shape: database
    name: DB
  - id: legacy
    kind: container
    name: Legacy Worker
"#,
        )
        .unwrap();

        fs::write(
            head_dir.path().join("index.yaml"),
            r#"
version: "1"
project:
  id: demo
  name: Demo
nodes:
  - id: cache
    kind: container
    name: Redis Cache
    uses:
      - to: db
        label: Warms
  - id: api
    kind: container
    name: API
    summary: New summary
    uses:
      - to: db
        label: Reads
        protocol: gRPC
    specs:
      - id: S-1
        title: Check health
        text: Returns 200 OK
  - id: db
    kind: container
    shape: database
    name: DB
"#,
        )
        .unwrap();

        let base = validate::compile_project(&loader::load_project(&base_dir.path().join("index.yaml")).unwrap(), false).graph;
        let head = validate::compile_project(&loader::load_project(&head_dir.path().join("index.yaml")).unwrap(), false).graph;

        let (merged, summary) = diff::compute_graph_diff(&base, &head, "main", "HEAD");
        assert_eq!(summary.nodes["cache"].status, ir::DiffStatus::Added);
        assert_eq!(summary.nodes["api"].status, ir::DiffStatus::Modified);
        assert_eq!(summary.nodes["legacy"].status, ir::DiffStatus::Removed);
        assert!(merged.nodes.contains_key("legacy"));

        // Deterministic edge ID kept `edge:api->db` stable despite `cache->db` being added before it
        assert_eq!(summary.edges["edge:api->db"].status, ir::DiffStatus::Modified);
        assert!(summary.edges["edge:api->db"]
            .changes
            .iter()
            .any(|c| c.contains("gRPC")));
        assert_eq!(summary.edges["edge:cache->db"].status, ir::DiffStatus::Added);
        assert_eq!(summary.specs["S-1"].status, ir::DiffStatus::Modified);
    }

    // @spec CORE-SYM-01
    #[test]
    fn symbol_index_resolves_overlays_spans_and_multi_file_renames() {
        let dir = tempdir().unwrap();
        let idx = dir.path().join("index.yaml");
        let sys_file = dir.path().join("system.yaml");
        fs::write(
            &idx,
            r#"version: "1"
project:
  id: demo
  name: Demo
imports:
  - ./system.yaml
nodes:
  - id: user
    kind: actor
    name: User
    uses:
      - to: "sys.api"
        label: Calls
"#,
        )
        .unwrap();
        fs::write(
            &sys_file,
            r#"nodes:
  - id: sys
    kind: system
    name: Platform
    children:
      - id: api
        kind: container
        name: API
        specs:
          - id: SPEC-01
            title: Responds fast
            text: Under 50ms
"#,
        )
        .unwrap();

        // Test unsaved in-memory overlay overriding `system.yaml`
        let mut overlays = std::collections::HashMap::new();
        overlays.insert(
            sys_file.clone(),
            r#"nodes:
  - id: sys
    kind: system
    name: Platform
    children:
      - id: api
        kind: container
        name: API v2
        specs:
          - id: SPEC-01
            title: Responds fast
            text: Under 25ms
"#
            .to_string(),
        );
        let loaded = loader::load_project_with_overlays(&idx, &overlays).unwrap();
        let out = validate::compile_project(&loaded, false);
        assert!(out.diagnostics.is_empty());
        assert_eq!(out.graph.nodes["sys.api"].name, "API v2");

        // Quoted reference `to: "sys.api"` on line 12 of index.yaml: skip opening quote
        let ref_span = &out.symbols.node_refs[0].1;
        let line12 = fs::read_to_string(&idx)
            .unwrap()
            .lines()
            .nth(ref_span.line - 1)
            .unwrap()
            .to_string();
        let slice: String = line12
            .chars()
            .skip(ref_span.col - 1)
            .take(ref_span.len)
            .collect();
        assert_eq!(slice, "sys.api");

        // `symbol_at` lookup finds NodeRef on line 12 inside `"sys.api"`
        let (hit, _) = out
            .symbols
            .symbol_at(&idx, ref_span.line, ref_span.col + 2)
            .unwrap();
        assert_eq!(hit, symbols::SymbolHit::NodeRef("sys.api".to_string()));

        // Renaming parent system `sys` -> `platform` updates def + `to: "sys.api"` -> `platform.api`
        // while leaving relative child `id: api` untouched.
        let sys_def_hit = symbols::SymbolHit::NodeDef("sys".to_string());
        let edits = out.symbols.plan_rename(&sys_def_hit, "platform").unwrap();
        assert_eq!(edits.len(), 2);
        assert!(edits.iter().any(|e| e.new_text == "platform" && e.span.file == fs::canonicalize(&sys_file).unwrap()));
        assert!(edits.iter().any(|e| e.new_text == "platform.api" && e.span.file == fs::canonicalize(&idx).unwrap()));

        // Collision check rejects renaming to an existing node
        assert!(out.symbols.plan_rename(&sys_def_hit, "user").is_err());
    }

    #[test]
    fn loader_reports_key_hints_scalar_list_syntax_missing_files_and_diamond_dag() {
        let dir = tempdir().unwrap();
        let idx = dir.path().join("index.yaml");
        let shared = dir.path().join("shared.yaml");
        let branch_a = dir.path().join("branch_a.yaml");
        let branch_b = dir.path().join("branch_b.yaml");

        // Diamond DAG: index -> branch_a -> shared, index -> branch_b -> shared (must NOT trigger E002)
        fs::write(
            &shared,
            "nodes:\n  - id: db\n    kind: container\n    shape: database\n    name: DB\n",
        )
        .unwrap();
        fs::write(&branch_a, "imports:\n  - ./shared.yaml\n").unwrap();
        fs::write(&branch_b, "imports:\n  - ./shared.yaml\n").unwrap();
        fs::write(
            &idx,
            r##"
version: "1"
project:
  id: diamond
  name: Diamond
  theme:
    default: blueprint
    tokens:
      accent: "#38bdf8"
imports:
  - ./branch_a.yaml
  - ./branch_b.yaml
"##,
        )
        .unwrap();

        let loaded = loader::load_project(&idx).unwrap();
        let out = validate::compile_project(&loaded, false);
        assert!(out.diagnostics.is_empty());
        assert_eq!(out.graph.meta.theme.default, ir::ThemeName::Blueprint);
        assert_eq!(
            out.graph
                .meta
                .theme
                .tokens
                .as_ref()
                .and_then(|t| t.get("accent"))
                .map(String::as_str),
            Some("#38bdf8")
        );
        assert!(out.graph.nodes.contains_key("db"));

        // Unknown key hints (alias + edit distance), scalar-for-list, and missing import in tolerant mode
        let bad = dir.path().join("bad.yaml");
        fs::write(
            &bad,
            r#"
version: "1"
project:
  id: bad
  name: Bad
imports:
  - ./missing_import.yaml
nodes:
  - id: svc
    kind: container
    name: Service
    tech: Rust
    sumary: Typo
    uses:
      - to: svc
        label: Calls
        via: HTTP
"#,
        )
        .unwrap();

        let tol = loader::load_project_tolerant(&bad, &std::collections::HashMap::new());
        assert!(tol.project.is_some());
        assert!(tol.diagnostics.iter().any(|d| d.code == "E001"));
        assert!(tol
            .diagnostics
            .iter()
            .any(|d| d.code == "E000" && d.help.as_deref().unwrap_or("").contains("[Rust]")));
        assert!(tol
            .diagnostics
            .iter()
            .any(|d| d.code == "E000" && d.help.as_deref().unwrap_or("").contains("`protocol`")));
        assert!(tol
            .diagnostics
            .iter()
            .any(|d| d.code == "E000" && d.help.as_deref().unwrap_or("").contains("`summary`")));

        // Missing entrypoint and YAML syntax error
        let missing_err = loader::load_project(&dir.path().join("nope.yaml")).unwrap_err();
        assert_eq!(missing_err[0].code, "E001");

        let syntax_bad = dir.path().join("syntax.yaml");
        fs::write(&syntax_bad, "version: [\nunclosed").unwrap();
        let syntax_err = loader::load_project(&syntax_bad).unwrap_err();
        assert_eq!(syntax_err[0].code, "E000");
    }

    // @spec CORE-COMP-01
    #[test]
    fn validator_enforces_enums_nesting_relations_rollups_and_manual_l4_nodes() {
        let dir = tempdir().unwrap();
        let idx = dir.path().join("index.yaml");
        let adr = dir.path().join("adr.md");
        fs::write(&adr, "# Edge ADR\nDetails here.\n").unwrap();
        fs::write(
            &idx,
            r#"
version: "1"
project:
  id: val
  name: Validation Suite
  theme:
    default: neon
source:
  l4_default: bogus
nodes:
  - id: actor_parent
    kind: actor
    name: Actor
    children:
      - id: child
        kind: container
        name: Invalid Actor Child
  - id: sys
    kind: system
    name: Platform
    children:
      - id: skipped_level
        kind: component
        name: Skipped Container
  - id: ok_sys
    kind: system
    name: Good System
    children:
      - id: api
        kind: container
        shape: pyramid
        l4: nope
        name: API
        children:
          - id: handler
            kind: component
            name: Handler
            specs:
              - id: COMP-EMPTY
                title: Empty Spec
                kind: bogus_kind
                status: bogus_status
            children:
              - id: fn_handle
                kind: code
                shape: hex
                name: handle()
                specs:
                  - id: CODE-INV-01
                    title: Manual L4 invariant
                    kind: invariant
                    text: Preserved code-level spec
relations:
  - id: explicit-rel
    from: ok_sys.api
    to: ok_sys.api.handler
    label: Invokes
    async: true
    tags: [internal]
    docs:
      - ./adr.md
      - ./missing-doc.md
    specs:
      - id: REL-SPEC-01
        title: Edge contract spec
        text: Must uphold contract
  - id: explicit-rel
    from: ok_sys.api
    to: ok_sys.api.handler
    label: Duplicate ID
    contract:
      path: ./missing-contract.yaml
"#,
        )
        .unwrap();

        let loaded = loader::load_project(&idx).unwrap();
        let mut out = validate::compile_project(&loaded, false);
        let codes: Vec<&str> = out.diagnostics.iter().map(|d| d.code).collect();
        assert!(codes.contains(&"E006"));
        assert!(codes.contains(&"E005"));
        assert!(codes.contains(&"E003"));
        assert!(codes.contains(&"E001"));
        assert!(codes.contains(&"W002"));

        // Manual L4 node and code-level spec preserved cleanly
        let code_node = &out.graph.nodes["ok_sys.api.handler.fn_handle"];
        assert_eq!(code_node.kind, ir::NodeKind::Code);
        assert_eq!(code_node.auto_extracted, None);
        assert_eq!(
            out.graph.specs["CODE-INV-01"].level,
            ir::SpecLevel::Code
        );

        // Top-level relation defaults spec kind to Contract
        assert_eq!(
            out.graph.specs["REL-SPEC-01"].kind,
            ir::SpecKind::Contract
        );
        assert_eq!(out.graph.edges["explicit-rel"].r#async, Some(true));
        assert_eq!(out.graph.edges["explicit-rel"].tags, vec!["internal"]);

        // Test VerificationRollup precedence: Failed > Passed > Skipped > Linked > Untraced
        out.graph.specs.get_mut("CODE-INV-01").unwrap().traces.push(ir::TestTrace {
            file: "a.rs".into(),
            line: 1,
            symbol: "t1".into(),
            language: "rust".into(),
            result: Some(ir::TestTraceResult {
                status: ir::TestResultStatus::Passed,
                duration_ms: Some(1),
                message: None,
            }),
        });
        out.graph.specs.get_mut("COMP-EMPTY").unwrap().traces.push(ir::TestTrace {
            file: "b.rs".into(),
            line: 2,
            symbol: "t2".into(),
            language: "rust".into(),
            result: Some(ir::TestTraceResult {
                status: ir::TestResultStatus::Failed,
                duration_ms: Some(2),
                message: Some("boom".into()),
            }),
        });
        ir::recompute_verification_rollups(&mut out.graph);
        assert_eq!(
            out.graph.specs["CODE-INV-01"].verify_state,
            ir::VerifyState::Passed
        );
        assert_eq!(
            out.graph.specs["COMP-EMPTY"].verify_state,
            ir::VerifyState::Failed
        );
        assert_eq!(out.graph.nodes["ok_sys"].health.passed, 1);
        assert_eq!(out.graph.nodes["ok_sys"].health.failed, 1);
    }

    // @spec CORE-SCH-01
    #[test]
    fn schema_export_produces_valid_arch_json_schema() {
        let json_str = schema::export_json_schema().unwrap();
        let val: serde_json::Value = serde_json::from_str(&json_str).unwrap();
        assert!(val.get("$schema").is_some());
        let props = val["properties"].as_object().unwrap();
        for key in ["version", "project", "source", "imports", "nodes", "relations", "flows"] {
            assert!(props.contains_key(key), "missing schema root key {key}");
        }
    }

    #[test]
    fn context_slicer_handles_edge_flow_multi_hop_and_missing_targets() {
        let dir = tempdir().unwrap();
        let idx = dir.path().join("index.yaml");
        fs::write(
            &idx,
            r#"
version: "1"
project:
  id: ctx
  name: Context
nodes:
  - id: client
    kind: actor
    name: Client
    uses:
      - to: gw
        label: Sends HTTP
        specs:
          - id: EDGE-CTX-1
            title: Auth header required
            criteria:
              - Rejects missing bearer token
  - id: gw
    kind: container
    name: Gateway
    uses:
      - to: db
        label: Queries
  - id: db
    kind: container
    shape: database
    name: Database
flows:
  - id: req
    name: Request Flow
    steps:
      - from: client
        to: gw
        label: Ingress
      - from: gw
        to: db
        label: Lookup
    specs:
      - id: FLOW-CTX-1
        title: End-to-end latency under 100ms
        scenarios:
          - name: Normal flow
            given: [Warm cache]
            when: Request arrives
            then: [Responds in time]
"#,
        )
        .unwrap();

        let loaded = loader::load_project(&idx).unwrap();
        let out = validate::compile_project(&loaded, true);
        assert!(out.diagnostics.is_empty());

        assert!(context::extract_context(&out.graph, "NO-SUCH-ID", 1).is_none());

        // Edge spec slice
        let edge_slice = context::extract_context(&out.graph, "EDGE-CTX-1", 0).unwrap();
        assert_eq!(edge_slice.center_nodes.len(), 2);
        let edge_md = context::render_context_markdown(&edge_slice);
        assert!(edge_md.contains("EDGE-CTX-1"));
        assert!(edge_md.contains("Rejects missing bearer token"));
        assert!(edge_md.contains("none traced"));

        // 2-hop slice from client reaches db; 0-hop does not
        let hop0 = context::extract_context(&out.graph, "client", 0).unwrap();
        assert!(hop0.neighbors.is_empty());
        let hop2 = context::extract_context(&out.graph, "client", 2).unwrap();
        assert!(hop2.neighbors.iter().any(|n| n.id == "db"));

        // Flow spec slice
        let flow_slice = context::extract_context(&out.graph, "FLOW-CTX-1", 0).unwrap();
        let flow_md = context::render_context_markdown(&flow_slice);
        assert!(flow_md.contains("Normal flow"));
        assert!(flow_md.contains("GIVEN Warm cache"));
    }

    // @spec CORE-CTX-01
    #[test]
    fn context_slicer_includes_directional_edges_children_docs_contracts_and_flows() {
        let dir = tempdir().unwrap();
        let contract_path = dir.path().join("db-api.yaml");
        fs::write(&contract_path, "openapi: '3.1.0'\ninfo:\n  title: DB API\n  version: '1'\npaths: {}\n").unwrap();
        let doc_path = dir.path().join("adr.md");
        fs::write(&doc_path, "# Gateway ADR\nUse connection pooling.\n").unwrap();
        let idx = dir.path().join("index.yaml");
        fs::write(
            &idx,
            r#"
version: "1"
project:
  id: ctx-rich
  name: Context Rich
nodes:
  - id: client
    kind: actor
    name: Client
    source: [src/client.rs]
    uses:
      - to: gw
        label: Sends HTTP
  - id: gw
    kind: container
    name: Gateway
    source: [src/gw.rs]
    docs: [./adr.md]
    uses:
      - to: db
        label: Queries
        protocol: SQL
        contract:
          path: ./db-api.yaml
          format: openapi
          summary: Query contract
    specs:
      - id: GW-SPEC-1
        title: Pools DB connections
        status: draft
        text: Reuses connections
    children:
      - id: router
        kind: component
        name: Router
        source: [src/gw/router.rs]
  - id: db
    kind: container
    shape: database
    name: Database
    source: [src/db.rs]
flows:
  - id: req
    name: Request Flow
    steps:
      - from: client
        to: gw
        label: Ingress
      - from: gw
        to: db
        label: Lookup
    specs:
      - id: FLOW-REQ-1
        title: Requests carry correlation ID end-to-end
        kind: invariant
        criteria:
          - Preserves correlation ID across gateway and database calls
"#,
        )
        .unwrap();

        let loaded = loader::load_project(&idx).unwrap();
        let mut out = validate::compile_project(&loaded, true);
        assert!(out.diagnostics.is_empty());

        // Add a synthetic auto-extracted L4 child under gw to verify it is excluded from `children`
        out.graph.nodes.insert(
            "gw.auto_helper".to_string(),
            ir::GraphNode {
                id: "gw.auto_helper".to_string(),
                parent: Some("gw".to_string()),
                children: vec![],
                kind: ir::NodeKind::Code,
                shape: ir::NodeShape::Hex,
                external: None,
                name: "auto_helper".to_string(),
                summary: None,
                description_html: None,
                description_markdown: None,
                tech: vec![],
                tags: vec![],
                source: Some(vec!["src/gw.rs:1".to_string()]),
                doc_ids: vec![],
                spec_ids: vec![],
                health: ir::VerificationRollup::default(),
                auto_extracted: Some(true),
                l4_mode: ir::L4Mode::Auto,
            },
        );
        out.graph.nodes.get_mut("gw").unwrap().children.push("gw.auto_helper".to_string());

        let slice = context::extract_context(&out.graph, "gw", 1).unwrap();
        assert_eq!(slice.upstream_edges.len(), 1);
        assert_eq!(slice.upstream_edges[0].from, "client");
        assert_eq!(slice.downstream_edges.len(), 1);
        assert_eq!(slice.downstream_edges[0].to, "db");
        assert_eq!(slice.children.len(), 1);
        assert_eq!(slice.children[0].id, "gw.router");
        assert_eq!(slice.docs.len(), 1);
        assert_eq!(slice.docs[0].title, "Gateway ADR");
        assert_eq!(slice.flows.len(), 1);
        assert_eq!(slice.flows[0].id, "req");
        // Traversing flow spec is hydrated into slice.specs automatically
        assert!(slice.specs.iter().any(|s| s.id == "FLOW-REQ-1"));

        let md = context::render_context_markdown(&slice);
        assert!(md.contains("## Target Scope (Edit Boundary)"));
        assert!(md.contains("### Direct Children"));
        assert!(md.contains("gw.router"));
        assert!(!md.contains("gw.auto_helper"));
        assert!(md.contains("## Upstream Callers — Inbound Blast Radius"));
        assert!(md.contains("src/client.rs"));
        assert!(md.contains("## Downstream Dependencies — Outbound Contracts"));
        assert!(md.contains("openapi"));
        assert!(md.contains("Query contract"));
        assert!(md.contains("db-api.yaml"));
        assert!(md.contains("src/db.rs"));
        assert!(md.contains("## Traversing Flows"));
        assert!(md.contains("Request Flow"));
        assert!(md.contains("## Attached Docs"));
        assert!(md.contains("Gateway ADR"));
        assert!(md.contains("adr.md"));
        assert!(md.contains("Draft"));
        assert!(md.contains("*(cross-cutting flow: `req`)*"));
        assert!(md.contains("Preserves correlation ID across gateway and database calls"));

        // Verify linked trace locations and JSON camelCase fields
        out.graph.specs.get_mut("GW-SPEC-1").unwrap().traces.push(ir::TestTrace {
            file: "src/gw_test.rs".into(),
            line: 42,
            symbol: "pools_db_connections".into(),
            language: "rust".into(),
            result: None,
        });
        let traced_slice = context::extract_context(&out.graph, "gw", 1).unwrap();
        let traced_json = serde_json::to_value(&traced_slice).unwrap();
        assert!(traced_json.get("upstreamEdges").is_some());
        assert!(traced_json.get("downstreamEdges").is_some());
        let traced_md = context::render_context_markdown(&traced_slice);
        assert!(traced_md.contains("`pools_db_connections` at `src/gw_test.rs:42`"));

        // Direct flow ID lookup
        let flow_slice = context::extract_context(&out.graph, "req", 1).unwrap();
        assert!(flow_slice.center_nodes.iter().any(|n| n.id == "client"));
        assert!(flow_slice.center_nodes.iter().any(|n| n.id == "gw"));
        assert!(flow_slice.center_nodes.iter().any(|n| n.id == "db"));
        assert!(flow_slice.specs.iter().any(|s| s.id == "FLOW-REQ-1"));
        let flow_md = context::render_context_markdown(&flow_slice);
        assert!(flow_md.contains("## Internal Target Edges"));
        assert!(flow_md.contains("## Traversing Flows"));
        assert!(flow_md.contains("FLOW-REQ-1"));

        // Direct edge ID lookup
        let edge_slice = context::extract_context(&out.graph, "edge:gw->db", 1).unwrap();
        assert_eq!(edge_slice.center_nodes.len(), 2);
        let edge_md = context::render_context_markdown(&edge_slice);
        assert!(edge_md.contains("## Internal Target Edges"));
        assert!(edge_md.contains("db-api.yaml"));
        assert!(edge_md.contains("Query contract"));
    }

    // @spec CORE-CTX-01
    #[test]
    fn context_slicer_separates_transitive_directional_blast_radius_edges() {
        let dir = tempdir().unwrap();
        let idx = dir.path().join("index.yaml");
        fs::write(
            &idx,
            r#"
version: "1"
project:
  id: hops-dir
  name: Directional Hops
nodes:
  - id: a
    kind: container
    name: A
    uses:
      - to: b
        label: A to B
  - id: b
    kind: container
    name: B
    uses:
      - to: c
        label: B to C
  - id: c
    kind: container
    name: C
    uses:
      - to: d
        label: C to D
  - id: d
    kind: container
    name: D
    uses:
      - to: e
        label: D to E
  - id: e
    kind: container
    name: E
  - id: side
    kind: container
    name: Side
    uses:
      - to: d
        label: Side to D
"#,
        )
        .unwrap();

        let loaded = loader::load_project(&idx).unwrap();
        let out = validate::compile_project(&loaded, true);
        assert!(out.diagnostics.is_empty());

        let slice = context::extract_context(&out.graph, "c", 2).unwrap();
        assert_eq!(slice.upstream_edges.len(), 1);
        assert_eq!(slice.upstream_edges[0].id, "edge:b->c");
        assert_eq!(slice.downstream_edges.len(), 1);
        assert_eq!(slice.downstream_edges[0].id, "edge:c->d");
        assert_eq!(slice.transitive_upstream_edges.len(), 1);
        assert_eq!(slice.transitive_upstream_edges[0].id, "edge:a->b");
        assert_eq!(slice.transitive_downstream_edges.len(), 1);
        assert_eq!(slice.transitive_downstream_edges[0].id, "edge:d->e");

        let md = context::render_context_markdown(&slice);
        assert!(md.contains("### Transitive Upstream Callers (2+ Hops)"));
        assert!(md.contains("`a` → `b`"));
        assert!(md.contains("### Transitive Downstream Dependencies (2+ Hops)"));
        assert!(md.contains("`d` → `e`"));
        // Lateral edge side->d stays in Additional Neighborhood Edges
        assert!(md.contains("## Additional Neighborhood Edges"));
        assert!(md.contains("`side` → `d`"));
    }

    // @spec CORE-DIFF-01
    #[test]
    fn diff_engine_tracks_edge_contracts_and_node_source_boundaries() {
        let base_dir = tempdir().unwrap();
        let head_dir = tempdir().unwrap();
        let same_dir = tempdir().unwrap();

        let contract_v1 = "openapi: '3.1.0'\ninfo:\n  title: API\n  version: '1'\npaths: {}\n";
        let contract_v2 = "openapi: '3.1.0'\ninfo:\n  title: API\n  version: '2'\npaths: {}\n";

        fs::write(base_dir.path().join("c_mod.yaml"), contract_v1).unwrap();
        fs::write(base_dir.path().join("c_drop.yaml"), contract_v1).unwrap();
        fs::write(base_dir.path().join("c_same.yaml"), contract_v1).unwrap();

        fs::write(head_dir.path().join("c_mod.yaml"), contract_v2).unwrap();
        fs::write(head_dir.path().join("c_add.yaml"), contract_v1).unwrap();
        fs::write(head_dir.path().join("c_same.yaml"), contract_v1).unwrap();

        fs::write(same_dir.path().join("c_mod.yaml"), contract_v1).unwrap();
        fs::write(same_dir.path().join("c_drop.yaml"), contract_v1).unwrap();
        fs::write(same_dir.path().join("c_same.yaml"), contract_v1).unwrap();

        let base_yaml = r#"
version: "1"
project:
  id: diff-c
  name: Diff Contracts
nodes:
  - id: a
    kind: container
    name: A
    source: [src/a_v1.rs]
    uses:
      - to: b
        label: Mod contract
        contract:
          path: ./c_mod.yaml
          format: openapi
          summary: Old summary
      - to: c
        label: Drop contract
        contract:
          path: ./c_drop.yaml
          format: openapi
      - to: d
        label: Add contract
      - to: e
        label: Same contract
        contract:
          path: ./c_same.yaml
          format: openapi
  - id: b
    kind: container
    name: B
  - id: c
    kind: container
    name: C
  - id: d
    kind: container
    name: D
  - id: e
    kind: container
    name: E
"#;
        let head_yaml = r#"
version: "1"
project:
  id: diff-c
  name: Diff Contracts
nodes:
  - id: a
    kind: container
    name: A
    source: [src/a_v2.rs]
    uses:
      - to: b
        label: Mod contract
        contract:
          path: ./c_mod.yaml
          format: asyncapi
          summary: New summary
      - to: c
        label: Drop contract
      - to: d
        label: Add contract
        contract:
          path: ./c_add.yaml
          format: markdown
      - to: e
        label: Same contract
        contract:
          path: ./c_same.yaml
          format: openapi
  - id: b
    kind: container
    name: B
  - id: c
    kind: container
    name: C
  - id: d
    kind: container
    name: D
  - id: e
    kind: container
    name: E
"#;

        fs::write(base_dir.path().join("index.yaml"), base_yaml).unwrap();
        fs::write(head_dir.path().join("index.yaml"), head_yaml).unwrap();
        fs::write(same_dir.path().join("index.yaml"), base_yaml).unwrap();

        let base = validate::compile_project(&loader::load_project(&base_dir.path().join("index.yaml")).unwrap(), false).graph;
        let head = validate::compile_project(&loader::load_project(&head_dir.path().join("index.yaml")).unwrap(), false).graph;
        let same = validate::compile_project(&loader::load_project(&same_dir.path().join("index.yaml")).unwrap(), false).graph;

        // Identical snapshots in different temp directories must show zero diff
        let (_m_same, s_same) = diff::compute_graph_diff(&base, &same, "base", "same");
        assert_eq!(s_same.counts.added, 0);
        assert_eq!(s_same.counts.modified, 0);
        assert_eq!(s_same.counts.removed, 0);

        let (_m, summary) = diff::compute_graph_diff(&base, &head, "base", "head");
        assert!(summary.nodes["a"].changes.iter().any(|c| c.contains("source boundary:")));
        assert!(summary.edges["edge:a->b"].changes.iter().any(|c| c.contains("contract format:")));
        assert!(summary.edges["edge:a->b"].changes.iter().any(|c| c.contains("contract summary changed")));
        assert!(summary.edges["edge:a->b"].changes.iter().any(|c| c.contains("contract content changed")));
        assert!(summary.edges["edge:a->c"].changes.iter().any(|c| c.contains("contract removed: `./c_drop.yaml`")));
        assert!(summary.edges["edge:a->d"].changes.iter().any(|c| c.contains("contract added: `./c_add.yaml`")));
        assert!(!summary.edges.contains_key("edge:a->e"));
    }

    // @spec CORE-DIFF-01
    #[test]
    fn diff_engine_covers_flows_removed_parents_and_empty_diff_markdown() {
        let dir = tempdir().unwrap();
        let base_idx = dir.path().join("base.yaml");
        let head_idx = dir.path().join("head.yaml");

        fs::write(
            &base_idx,
            r#"
version: "1"
project:
  id: d
  name: D
nodes:
  - id: a
    kind: system
    name: Sys A
    children:
      - id: c1
        kind: container
        name: Old C1
  - id: b
    kind: actor
    name: Actor B
    uses:
      - to: a.c1
        label: Calls
flows:
  - id: f_old
    name: Old Flow
    steps:
      - from: b
        to: a.c1
        label: Step 1
"#,
        )
        .unwrap();
        fs::write(
            &head_idx,
            r#"
version: "1"
project:
  id: d
  name: D
nodes:
  - id: b
    kind: actor
    name: Actor B
flows:
  - id: f_new
    name: New Flow
"#,
        )
        .unwrap();

        let base = validate::compile_project(&loader::load_project(&base_idx).unwrap(), false).graph;
        let head = validate::compile_project(&loader::load_project(&head_idx).unwrap(), false).graph;

        let (_merged_same, empty_summary) = diff::compute_graph_diff(&head, &head, "a", "b");
        let empty_md = diff::render_diff_markdown(&empty_summary);
        assert!(empty_md.contains("No architectural or specification changes detected."));

        let (merged, summary) = diff::compute_graph_diff(&base, &head, "v1", "v2");
        assert_eq!(summary.nodes["a"].status, ir::DiffStatus::Removed);
        assert_eq!(summary.nodes["a.c1"].status, ir::DiffStatus::Removed);
        assert!(merged.nodes["a"].children.contains(&"a.c1".to_string()));
        assert_eq!(summary.edges["edge:b->a.c1"].status, ir::DiffStatus::Removed);
        assert_eq!(summary.flows["f_old"].status, ir::DiffStatus::Removed);
        assert_eq!(summary.flows["f_new"].status, ir::DiffStatus::Added);

        let md = diff::render_diff_markdown(&summary);
        assert!(md.contains("## Flows"));
        assert!(md.contains("- REMOVED"));
        assert!(md.contains("+ ADDED"));
    }

    // @spec CORE-SYM-01
    #[test]
    fn symbol_index_renames_specs_flows_children_and_rejects_invalid_renames() {
        let dir = tempdir().unwrap();
        let idx = dir.path().join("index.yaml");
        fs::write(
            &idx,
            r#"
version: "1"
project:
  id: s
  name: S
nodes:
  - id: sys
    kind: system
    name: Sys
    children:
      - id: api
        kind: container
        name: API
        specs:
          - id: S-1
            title: Spec 1
            text: ok
          - id: S-2
            title: Spec 2
            text: ok
flows:
  - id: f1
    name: Flow 1
    steps:
      - from: sys
        to: sys.api
        label: Calls
"#,
        )
        .unwrap();

        let loaded = loader::load_project(&idx).unwrap();
        let out = validate::compile_project(&loaded, false);

        // Child rename accepts local suffix or matching parent prefix, rejects different parent
        let child_hit = symbols::SymbolHit::NodeDef("sys.api".into());
        let ok_local = out.symbols.plan_rename(&child_hit, "gateway").unwrap();
        assert_eq!(ok_local.len(), 2); // def `api` -> `gateway` + flow ref `sys.api` -> `sys.gateway`
        assert!(out.symbols.plan_rename(&child_hit, "other.gateway").is_err());
        assert!(out.symbols.plan_rename(&child_hit, ".bad").is_err());

        // Spec & Flow rename + collision checks
        let spec_hit = symbols::SymbolHit::SpecDef("S-1".into());
        assert_eq!(out.symbols.plan_rename(&spec_hit, "S-1-NEW").unwrap()[0].new_text, "S-1-NEW");
        assert!(out.symbols.plan_rename(&spec_hit, "S-2").is_err());

        let flow_hit = symbols::SymbolHit::FlowDef("f1".into());
        assert_eq!(out.symbols.plan_rename(&flow_hit, "f2").unwrap()[0].new_text, "f2");

        // FileRef rename unsupported
        assert!(out
            .symbols
            .plan_rename(&symbols::SymbolHit::FileRef(idx.clone()), "x")
            .is_err());

        // references_for_node include_decl toggle
        assert_eq!(out.symbols.references_for_node("sys.api", true).len(), 2);
        assert_eq!(out.symbols.references_for_node("sys.api", false).len(), 1);
    }
}
