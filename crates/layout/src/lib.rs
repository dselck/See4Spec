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
}
