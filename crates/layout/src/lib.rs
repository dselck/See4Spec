pub mod lifting;
pub mod metrics;
pub mod overrides;
pub mod sugiyama;

pub use overrides::{
    load_layout_overrides, merge_scope_overrides, save_layout_overrides, LayoutOverrides,
    NodePositionOverride, ScopeLayoutOverride,
};
pub use sugiyama::{
    layout_graph, layout_graph_with_overrides, layout_scope, layout_scope_with_overrides,
};

#[cfg(test)]
mod tests {
    use super::*;
    use see4spec_core::ir::{
        CompiledGraph, GraphEdge, GraphFacets, GraphMeta, GraphNode, NodeKind, NodeShape,
        ScopeNodeLayout, ScopeNodeRole, ThemeConfig, ThemeName, VerificationRollup,
    };
    use std::collections::BTreeMap;

    fn make_node(id: &str, parent: Option<&str>, kind: NodeKind, children: Vec<&str>) -> GraphNode {
        GraphNode {
            id: id.to_string(),
            parent: parent.map(|s| s.to_string()),
            children: children.into_iter().map(|s| s.to_string()).collect(),
            kind,
            shape: NodeShape::Box,
            external: None,
            name: id.to_string(),
            summary: Some("Component summary".to_string()),
            description_html: None,
            description_markdown: None,
            tech: vec!["Rust".to_string()],
            tags: vec![],
            source: None,
            doc_ids: vec![],
            spec_ids: vec![],
            health: VerificationRollup::default(),
            auto_extracted: None,
            l4_mode: see4spec_core::ir::L4Mode::Auto,
        }
    }

    fn make_edge(id: &str, from: &str, to: &str) -> GraphEdge {
        GraphEdge {
            id: id.to_string(),
            from: from.to_string(),
            to: to.to_string(),
            label: format!("{from}->{to}"),
            protocol: Some("gRPC".to_string()),
            tags: vec![],
            r#async: None,
            contract: None,
            doc_ids: vec![],
            spec_ids: vec![],
            health: VerificationRollup::default(),
        }
    }

    fn overlaps(a: &ScopeNodeLayout, b: &ScopeNodeLayout) -> bool {
        a.x < b.x + b.width
            && a.x + a.width > b.x
            && a.y < b.y + b.height
            && a.y + a.height > b.y
    }

    fn demo_graph() -> CompiledGraph {
        let mut nodes = BTreeMap::new();
        nodes.insert("actor".into(), make_node("actor", None, NodeKind::Actor, vec![]));
        nodes.insert(
            "sys".into(),
            make_node("sys", None, NodeKind::System, vec!["sys.a", "sys.b", "sys.c"]),
        );
        nodes.insert("sys.a".into(), make_node("sys.a", Some("sys"), NodeKind::Container, vec![]));
        nodes.insert("sys.b".into(), make_node("sys.b", Some("sys"), NodeKind::Container, vec![]));
        nodes.insert("sys.c".into(), make_node("sys.c", Some("sys"), NodeKind::Container, vec![]));

        let mut edges = BTreeMap::new();
        edges.insert("e1".into(), make_edge("e1", "actor", "sys.a"));
        edges.insert("e2".into(), make_edge("e2", "sys.a", "sys.b"));
        edges.insert("e3".into(), make_edge("e3", "sys.b", "sys.c"));
        edges.insert("e4".into(), make_edge("e4", "sys.c", "sys.a")); // intentional cycle

        CompiledGraph {
            v: 1,
            meta: GraphMeta {
                id: "test".into(),
                name: "Test".into(),
                description: None,
                generated_at: "".into(),
                theme: ThemeConfig {
                    default: ThemeName::Dark,
                    tokens: None,
                },
            },
            nodes,
            edges,
            specs: BTreeMap::new(),
            flows: BTreeMap::new(),
            docs: BTreeMap::new(),
            scopes: BTreeMap::new(),
            facets: GraphFacets::default(),
            diff: None,
        }
    }

    // @spec LAY-LIFT-01
    #[test]
    fn lifts_deep_edges_across_c4_scopes_and_places_boundary_ghosts() {
        let mut g = demo_graph();
        layout_graph(&mut g);

        let root = &g.scopes["root"];
        assert!(root.edges.iter().any(|e| {
            e.from == "actor" && e.to == "sys" && e.underlying_edge_ids == vec!["e1"]
        }));

        let sys_scope = &g.scopes["sys"];
        assert!(sys_scope
            .nodes
            .iter()
            .any(|n| n.node_id == "actor" && n.role == ScopeNodeRole::GhostIn));
        assert!(sys_scope.frame.is_some());
    }

    // @spec LAY-SUG-01
    #[test]
    fn sugiyama_layout_is_deterministic_even_with_cycles() {
        let mut g1 = demo_graph();
        let mut g2 = demo_graph();
        layout_graph(&mut g1);
        layout_graph(&mut g2);

        let s1 = serde_json::to_string(&g1.scopes).unwrap();
        let s2 = serde_json::to_string(&g2.scopes).unwrap();
        assert_eq!(s1, s2);
    }

    // @spec LAY-OVLP-01
    #[test]
    fn guarantees_zero_overlapping_cards_in_every_scope() {
        let mut g = demo_graph();
        layout_graph(&mut g);

        for scope in g.scopes.values() {
            for i in 0..scope.nodes.len() {
                for j in (i + 1)..scope.nodes.len() {
                    assert!(
                        !overlaps(&scope.nodes[i], &scope.nodes[j]),
                        "Overlap in scope `{}` between `{}` and `{}`",
                        scope.scope_id,
                        scope.nodes[i].node_id,
                        scope.nodes[j].node_id
                    );
                }
            }
            for edge in &scope.edges {
                for pair in edge.points.windows(2) {
                    let dx = (pair[0].x - pair[1].x).abs();
                    let dy = (pair[0].y - pair[1].y).abs();
                    assert!(
                        dx < 1e-6 || dy < 1e-6,
                        "Non-orthogonal segment in `{}` edge `{}`: {:?} -> {:?}",
                        scope.scope_id,
                        edge.id,
                        pair[0],
                        pair[1]
                    );
                }
            }
        }
    }

    #[test]
    fn distributes_ports_for_fan_in_edges() {
        let mut g = demo_graph();
        g.nodes.insert("actor2".into(), make_node("actor2", None, NodeKind::Actor, vec![]));
        g.edges.insert("e_a2".into(), make_edge("e_a2", "actor2", "sys.a"));
        layout_graph(&mut g);

        let root = &g.scopes["root"];
        let ys: Vec<f64> = root
            .edges
            .iter()
            .filter(|e| e.to == "sys")
            .map(|e| e.points.last().unwrap().y)
            .collect();
        assert_eq!(ys.len(), 2);
        assert!((ys[0] - ys[1]).abs() > 10.0);
    }

    // @spec LAY-OVR-01
    #[test]
    fn applies_layout_overrides_reroutes_wires_orthogonally_and_ignores_stale_ids() {
        let dir = tempfile::tempdir().unwrap();
        let ovr_path = dir.path().join(".arch-layout.json");

        let mut g = demo_graph();
        let mut overrides = LayoutOverrides::default();
        let mut root_ovr = ScopeLayoutOverride::default();
        root_ovr.nodes.insert(
            "actor".into(),
            NodePositionOverride { x: 64.0, y: 312.0 },
        );
        root_ovr.nodes.insert(
            "stale.missing.node".into(),
            NodePositionOverride { x: 999.0, y: 999.0 },
        );
        overrides.scopes.insert("root".into(), root_ovr);

        save_layout_overrides(&ovr_path, &overrides).unwrap();
        let loaded = load_layout_overrides(&ovr_path).unwrap().unwrap();
        assert_eq!(loaded, overrides);

        layout_graph_with_overrides(&mut g, Some(&loaded));
        let root = &g.scopes["root"];
        let actor = root.nodes.iter().find(|n| n.node_id == "actor").unwrap();
        assert_eq!(actor.x, 64.0);
        assert_eq!(actor.y, 312.0);
        assert!(!root.nodes.iter().any(|n| n.node_id == "stale.missing.node"));

        // Edge from `actor` starts at actor's right face and stays strictly orthogonal
        let edge = root.edges.iter().find(|e| e.from == "actor").unwrap();
        assert!((edge.points[0].x - (actor.x + actor.width)).abs() < 1e-6);
        assert!(edge.points[0].y >= actor.y && edge.points[0].y <= actor.y + actor.height);
        for pair in edge.points.windows(2) {
            let dx = (pair[0].x - pair[1].x).abs();
            let dy = (pair[0].y - pair[1].y).abs();
            assert!(dx < 1e-6 || dy < 1e-6);
        }
    }

    #[test]
    fn lifting_handles_ghost_out_dedup_and_edge_merging() {
        let mut g = demo_graph();
        g.nodes.insert(
            "ext_db".into(),
            make_node("ext_db", None, NodeKind::Container, vec![]),
        );
        // Outbound from sys.b -> ext_db, and bidirectional actor <-> sys.a
        g.edges.insert("e_out".into(), make_edge("e_out", "sys.b", "ext_db"));
        g.edges.insert("e_back_ext".into(), make_edge("e_back_ext", "sys.a", "actor"));
        // Two edges between actor -> sys.a with same protocol and distinct labels merge, async edge stays separate
        let mut e1_b = make_edge("e1_b", "actor", "sys.a");
        e1_b.label = "Second call".to_string();
        g.edges.insert("e1_b".into(), e1_b);
        let mut async_edge = make_edge("e_async", "actor", "sys.a");
        async_edge.r#async = Some(true);
        g.edges.insert("e_async".into(), async_edge);

        let lifted = lifting::build_lifted_scope_graph(&g, "sys");
        // `actor` appeared in both in/out and must deduplicate to GhostIn only
        assert!(lifted.ghost_in_nodes.contains("actor"));
        assert!(!lifted.ghost_out_nodes.contains("actor"));
        assert!(lifted.ghost_out_nodes.contains("ext_db"));

        let root_lifted = lifting::build_lifted_scope_graph(&g, "root");
        let merged = root_lifted
            .edges
            .iter()
            .find(|e| e.from == "actor" && e.to == "sys" && !e.r#async)
            .unwrap();
        assert_eq!(merged.underlying_edge_ids.len(), 2);
        assert!(merged.merged_label().contains("(+1)"));
        assert!(root_lifted
            .edges
            .iter()
            .any(|e| e.from == "actor" && e.to == "sys" && e.r#async));
    }

    #[test]
    fn sugiyama_handles_empty_scope_edgeless_grid_self_loop_and_same_col() {
        let mut g = demo_graph();
        // Empty children scope returns fallback bounds
        let empty_scope = layout_scope(&g, "actor");
        assert!(empty_scope.nodes.is_empty());
        assert_eq!(empty_scope.bounds.width, 420.0);

        // Edgeless grid (>3 nodes with zero internal edges)
        let mut grid_nodes = BTreeMap::new();
        grid_nodes.insert(
            "bag".into(),
            make_node("bag", None, NodeKind::Container, vec!["bag.1", "bag.2", "bag.3", "bag.4", "bag.5"]),
        );
        for i in 1..=5 {
            let id = format!("bag.{i}");
            grid_nodes.insert(id.clone(), make_node(&id, Some("bag"), NodeKind::Component, vec![]));
        }
        g.nodes.extend(grid_nodes);
        let grid_layout = layout_scope(&g, "bag");
        assert_eq!(grid_layout.nodes.len(), 5);
        // Should pack into multiple columns rather than 1 tall stack
        let distinct_xs: std::collections::BTreeSet<i64> =
            grid_layout.nodes.iter().map(|n| n.x.round() as i64).collect();
        assert!(distinct_xs.len() >= 2);

        // Same-column edge and back-edge remain strictly orthogonal
        g.nodes.insert("sys.d".into(), make_node("sys.d", Some("sys"), NodeKind::Container, vec![]));
        if let Some(sys) = g.nodes.get_mut("sys") {
            sys.children.push("sys.d".into());
        }
        g.edges.insert("e_bd".into(), make_edge("e_bd", "sys.b", "sys.d"));
        g.edges.insert("e_cd".into(), make_edge("e_cd", "sys.c", "sys.d"));
        let sys_layout = layout_scope(&g, "sys");
        assert!(sys_layout.edges.iter().any(|e| e.from == "sys.c" && e.to == "sys.a"));
        assert!(sys_layout.edges.iter().any(|e| e.from == "sys.c" && e.to == "sys.d"));
        for edge in &sys_layout.edges {
            for pair in edge.points.windows(2) {
                let dx = (pair[0].x - pair[1].x).abs();
                let dy = (pair[0].y - pair[1].y).abs();
                assert!(dx < 1e-6 || dy < 1e-6);
            }
        }
    }

    #[test]
    fn overrides_and_metrics_handle_errors_empty_save_and_wrapping() {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("missing.json");
        assert!(load_layout_overrides(&missing).unwrap().is_none());

        let bad_ver = dir.path().join("bad_ver.json");
        std::fs::write(&bad_ver, r#"{"v":2,"scopes":{}}"#).unwrap();
        assert!(load_layout_overrides(&bad_ver).is_err());

        let bad_json = dir.path().join("bad.json");
        std::fs::write(&bad_json, "{").unwrap();
        assert!(load_layout_overrides(&bad_json).is_err());

        // Saving empty overrides removes existing file
        let ovr_path = dir.path().join(".arch-layout.json");
        let mut base = LayoutOverrides::default();
        let mut incoming = LayoutOverrides::default();
        let mut sc = ScopeLayoutOverride::default();
        sc.nodes.insert("a".into(), NodePositionOverride { x: 16.0, y: 32.0 });
        incoming.scopes.insert("root".into(), sc);
        merge_scope_overrides(&mut base, incoming);
        save_layout_overrides(&ovr_path, &base).unwrap();
        assert!(ovr_path.exists());

        let mut clear = LayoutOverrides::default();
        clear.scopes.insert("root".into(), ScopeLayoutOverride::default());
        merge_scope_overrides(&mut base, clear);
        save_layout_overrides(&ovr_path, &base).unwrap();
        assert!(!ovr_path.exists());

        // Metrics sizing
        let ghost = make_node("g", None, NodeKind::Actor, vec![]);
        assert_eq!(metrics::measure_node(&ghost, ScopeNodeRole::GhostIn), (200.0, 78.0));
        let mut long_node = make_node("long", None, NodeKind::Container, vec![]);
        long_node.name = "Very Long Service Name That Wraps Across Two Lines".into();
        long_node.summary = Some("Detailed summary that also wraps across multiple lines inside the card".into());
        let (w, h) = metrics::measure_node(&long_node, ScopeNodeRole::Internal);
        assert_eq!(w, 240.0);
        assert!(h > 120.0);
    }
}
