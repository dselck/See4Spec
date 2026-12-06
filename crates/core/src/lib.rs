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
        assert!(err.iter().any(|d| d.code == "E002"));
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
        assert!(out
            .diagnostics
            .iter()
            .any(|d| d.code == "E004" && d.message.contains("missing_api")));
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
}
