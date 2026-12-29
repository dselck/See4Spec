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

        // Pin a child node inside `sys` to verify child-scope frame expands to enclose it
        let mut sys_ovr = ScopeLayoutOverride::default();
        sys_ovr.nodes.insert(
            "sys.a".into(),
            NodePositionOverride { x: 900.0, y: 500.0 },
        );
        overrides.scopes.insert("sys".into(), sys_ovr);

        save_layout_overrides(&ovr_path, &overrides).unwrap();
        let loaded = load_layout_overrides(&ovr_path).unwrap().unwrap();
        assert_eq!(loaded, overrides);

        layout_graph_with_overrides(&mut g, Some(&loaded));
        let root = &g.scopes["root"];
        let actor = root.nodes.iter().find(|n| n.node_id == "actor").unwrap();
        assert_eq!(actor.x, 64.0);
        assert_eq!(actor.y, 312.0);
        assert!(!root.nodes.iter().any(|n| n.node_id == "stale.missing.node"));

        if let Some(sys_scope) = g.scopes.get("sys") {
            let sys_a = sys_scope.nodes.iter().find(|n| n.node_id == "sys.a").unwrap();
            assert_eq!(sys_a.x, 900.0);
            assert_eq!(sys_a.y, 500.0);
            let frame = sys_scope.frame.as_ref().expect("sys scope must have a frame");
            assert!(frame.x <= sys_a.x && frame.y <= sys_a.y);
            assert!(frame.x + frame.width >= sys_a.x + sys_a.width);
            assert!(frame.y + frame.height >= sys_a.y + sys_a.height);
        }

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

    // @spec LAY-LIFT-01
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
            .find(|e| e.from == "actor" && e.to == "sys")
            .unwrap();
        assert_eq!(merged.underlying_edge_ids.len(), 3);
        assert!(merged.merged_label().contains("(+2)"));
        assert!(!merged.r#async);

        // Separate purely-async pair retains async = true
        let mut g2 = demo_graph();
        let mut async_only = make_edge("e_async_only", "actor", "ext_db");
        async_only.r#async = Some(true);
        g2.nodes.insert(
            "ext_db".into(),
            make_node("ext_db", None, NodeKind::Container, vec![]),
        );
        g2.edges.insert("e_async_only".into(), async_only);
        let root_lifted_2 = lifting::build_lifted_scope_graph(&g2, "root");
        let async_edge = root_lifted_2
            .edges
            .iter()
            .find(|e| e.from == "actor" && e.to == "ext_db")
            .unwrap();
        assert!(async_edge.r#async);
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
        let mut long_ghost = make_node("long_ghost", None, NodeKind::System, vec![]);
        long_ghost.name = "Local Disk (fs://) & OS Enclaves".into();
        assert_eq!(
            metrics::measure_node(&long_ghost, ScopeNodeRole::GhostOut),
            (200.0, 96.0)
        );
        let mut long_node = make_node("long", None, NodeKind::Container, vec![]);
        long_node.name = "Very Long Service Name That Wraps Across Two Lines".into();
        long_node.summary = Some("Detailed summary that also wraps across multiple lines inside the card".into());
        let (w, h) = metrics::measure_node(&long_node, ScopeNodeRole::Internal);
        assert_eq!(w, 240.0);
        assert!(h > 120.0);
    }

    fn pill_rect(edge: &see4spec_core::ir::ScopeEdgeLayout) -> (f64, f64, f64, f64) {
        let hw = lifting::estimate_pill_width(&edge.label, edge.underlying_edge_ids.len()) / 2.0;
        let hh = 11.0;
        (
            edge.label_pos.x - hw,
            edge.label_pos.y - hh,
            edge.label_pos.x + hw,
            edge.label_pos.y + hh,
        )
    }

    fn rects_overlap(a: (f64, f64, f64, f64), b: (f64, f64, f64, f64)) -> bool {
        a.0 < b.2 && a.2 > b.0 && a.1 < b.3 && a.3 > b.1
    }

    fn assert_no_fused_vertical_wires(scope: &see4spec_core::ir::ScopeLayout) {
        let mut vsegs: Vec<(usize, f64, f64, f64)> = Vec::new();
        for (ei, edge) in scope.edges.iter().enumerate() {
            for pair in edge.points.windows(2) {
                if (pair[0].x - pair[1].x).abs() < 1e-3
                    && (pair[0].y - pair[1].y).abs() > 1.0
                {
                    vsegs.push((
                        ei,
                        pair[0].x,
                        pair[0].y.min(pair[1].y),
                        pair[0].y.max(pair[1].y),
                    ));
                }
            }
        }
        for i in 0..vsegs.len() {
            for j in (i + 1)..vsegs.len() {
                if vsegs[i].0 == vsegs[j].0 {
                    continue;
                }
                let y_ov = vsegs[i].3 > vsegs[j].2 + 1.0 && vsegs[i].2 < vsegs[j].3 - 1.0;
                if y_ov {
                    assert!(
                        (vsegs[i].1 - vsegs[j].1).abs() >= 6.0,
                        "Fused vertical wires in `{}`: edge {} at x={:.2} and edge {} at x={:.2}",
                        scope.scope_id,
                        vsegs[i].0,
                        vsegs[i].1,
                        vsegs[j].0,
                        vsegs[j].1
                    );
                }
            }
        }
    }

    #[test]
    fn offshore_root_bundles_edges_and_avoids_wire_and_pill_collisions() {
        let mut nodes = BTreeMap::new();
        nodes.insert("household_user".into(), make_node("household_user", None, NodeKind::Actor, vec![]));
        nodes.insert("self_hosting_operator".into(), make_node("self_hosting_operator", None, NodeKind::Actor, vec![]));
        let mut relays = make_node("relays", None, NodeKind::System, vec![]);
        relays.external = Some(true);
        nodes.insert("relays".into(), relays);

        nodes.insert("offshore_client".into(), make_node("offshore_client", None, NodeKind::System, vec!["offshore_client.ui", "offshore_client.sync", "offshore_client.storage"]));
        nodes.insert("offshore_client.ui".into(), make_node("offshore_client.ui", Some("offshore_client"), NodeKind::Container, vec![]));
        nodes.insert("offshore_client.sync".into(), make_node("offshore_client.sync", Some("offshore_client"), NodeKind::Container, vec![]));
        nodes.insert("offshore_client.storage".into(), make_node("offshore_client.storage", Some("offshore_client"), NodeKind::Container, vec![]));

        nodes.insert("offshore_server".into(), make_node("offshore_server", None, NodeKind::System, vec!["offshore_server.relay", "offshore_server.conn"]));
        nodes.insert("offshore_server.relay".into(), make_node("offshore_server.relay", Some("offshore_server"), NodeKind::Container, vec![]));
        nodes.insert("offshore_server.conn".into(), make_node("offshore_server.conn", Some("offshore_server"), NodeKind::Container, vec![]));

        for ext_id in ["paired_peers", "local_disk", "ai_providers", "banks", "s3_object_store"] {
            let mut ext = make_node(ext_id, None, NodeKind::System, vec![]);
            ext.external = Some(true);
            nodes.insert(ext_id.into(), ext);
        }

        let raw_edges = [
            ("e01", "household_user", "offshore_client.ui", "Unlocks vault, triggers sync", "UI", false),
            ("e02", "household_user", "offshore_client.ui", "Asks Q&A, scans receipts", "UI", false),
            ("e03", "household_user", "offshore_client.ui", "Enters splits, imports CSV", "UI2", false),
            ("e04", "self_hosting_operator", "offshore_server.conn", "Enrolls external connectors", "CLI", false),
            ("e05", "self_hosting_operator", "offshore_server.conn", "Pairs Server Core via TLS", "mTLS", false),
            ("e06", "relays", "offshore_client.sync", "Delivers inbound E2EE frames", "QUIC", true),
            ("e07", "relays", "offshore_server.relay", "Relays E2EE wakeups, sync", "QUIC", true),
            ("e08", "relays", "offshore_server.relay", "Routes opt-in Tier 2 requests", "HTTPS", false),
            ("e09", "relays", "offshore_server.relay", "Executes interactive Q&A", "gRPC", false),
            ("e10", "relays", "paired_peers", "Delivers encrypted sync frames", "QUIC", true),
            ("e11", "offshore_client.sync", "relays", "Sends E2EE frames over relay", "QUIC", true),
            ("e12", "offshore_server.relay", "relays", "Broadcasts HPKE+Ed25519 beacons", "QUIC", true),
            ("e13", "offshore_client.storage", "local_disk", "Stores hardware-bound keys", "OS Keystore", false),
            ("e14", "offshore_client.ui", "local_disk", "Loads on-device llama.cpp", "Model I/O", false),
            ("e15", "offshore_client.ui", "local_disk", "Loads PaddleOCR/Tesseract", "OCR I/O", false),
            ("e16", "offshore_client.storage", "local_disk", "Persists crash-safe WAL", "POSIX fs", false),
            ("e17", "offshore_server.conn", "local_disk", "Accesses TPM 2.0 / systemd", "TPM2", false),
            ("e18", "offshore_server.conn", "local_disk", "Persists outside-vault leases", "POSIX fs", false),
            ("e19", "offshore_client.ui", "ai_providers", "Sends pseudonymized prompts", "HTTPS", false),
            ("e20", "offshore_server.relay", "ai_providers", "Forwards stateless Privacy Q&A", "HTTPS2", false),
            ("e21", "offshore_client.ui", "banks", "Fetches bank/brokerage feeds", "OFX", false),
            ("e22", "offshore_server.conn", "banks", "Runs unattended 24/7 sync", "OAuth2", false),
            ("e23", "offshore_client.storage", "s3_object_store", "Executes conditional S3 writes", "s3:// CAS", false),
            ("e24", "offshore_server.relay", "s3_object_store", "Fetches encrypted segments", "s3:// Read", false),
            ("e25", "offshore_server.conn", "s3_object_store", "Acquires/renews multi-lease", "s3:// Lease", false),
            ("e26", "offshore_server.conn", "s3_object_store", "Stages write-once HPKE inbox", "s3:// IAM", true),
            ("e27", "offshore_server.relay", "s3_object_store", "Publishes OSH1 flags=0x01", "s3:// Put", false),
            ("e28", "offshore_server.relay", "s3_object_store", "Range-reads table_dek_wrapped", "s3:// Range", false),
            ("e29", "paired_peers", "s3_object_store", "Pulls segments, object index", "s3:// Read", false),
        ];

        let mut edges = BTreeMap::new();
        for (id, from, to, label, proto, is_async) in raw_edges {
            let mut e = make_edge(id, from, to);
            e.label = label.to_string();
            e.protocol = Some(proto.to_string());
            if is_async {
                e.r#async = Some(true);
            }
            edges.insert(id.to_string(), e);
        }

        let mut g = CompiledGraph {
            v: 1,
            meta: GraphMeta {
                id: "offshore".into(),
                name: "Offshore".into(),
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
        };

        layout_graph(&mut g);
        let root = &g.scopes["root"];
        assert_eq!(root.edges.len(), 16);

        let min_node_y = root.nodes.iter().map(|n| n.y).fold(f64::INFINITY, f64::min);
        let max_node_y = root.nodes.iter().map(|n| n.y + n.height).fold(0.0_f64, f64::max);

        for i in 0..root.nodes.len() {
            for j in (i + 1)..root.nodes.len() {
                assert!(!overlaps(&root.nodes[i], &root.nodes[j]));
            }
        }
        for (i, e) in root.edges.iter().enumerate() {
            let pr = pill_rect(e);
            for n in &root.nodes {
                assert!(
                    !rects_overlap(pr, (n.x, n.y, n.x + n.width, n.y + n.height)),
                    "Pill `{}` overlapped node `{}`",
                    e.label,
                    n.node_id
                );
            }
            for j in (i + 1)..root.edges.len() {
                assert!(
                    !rects_overlap(pr, pill_rect(&root.edges[j])),
                    "Pill `{}` overlapped pill `{}`",
                    e.label,
                    root.edges[j].label
                );
            }
            for pair in e.points.windows(2) {
                let dx = (pair[0].x - pair[1].x).abs();
                let dy = (pair[0].y - pair[1].y).abs();
                assert!(dx < 1e-6 || dy < 1e-6);
            }
            for p in &e.points {
                assert!(p.x >= 0.0 && p.x <= root.bounds.width);
                assert!(p.y >= 0.0 && p.y <= root.bounds.height);
            }
            if (e.from == "offshore_client" || e.from == "offshore_server") && e.to == "relays" {
                for p in &e.points {
                    assert!(
                        p.y >= min_node_y - 2.0 && p.y <= max_node_y + 2.0,
                        "Adjacent reverse edge `{}` looped outside node vertical band: y={:.1}",
                        e.label,
                        p.y
                    );
                }
            }
        }
        assert_no_fused_vertical_wires(root);
    }

    #[test]
    fn dense_cyclic_drilldown_stays_compact_ghost_aligned_and_frame_enclosed() {
        let mut nodes = BTreeMap::new();
        nodes.insert("household_user".into(), make_node("household_user", None, NodeKind::Actor, vec![]));
        for ext_id in ["relays", "local_disk", "ai_providers", "banks", "s3_object_store"] {
            let mut ext = make_node(ext_id, None, NodeKind::System, vec![]);
            ext.external = Some(true);
            nodes.insert(ext_id.into(), ext);
        }

        let children = [
            "client.ui_core",
            "client.comm_kernel",
            "client.crypto_boundary",
            "client.storage_core",
            "client.financial_kernel",
            "client.plugin_core",
            "client.ai_engine",
        ];
        nodes.insert(
            "client".into(),
            make_node("client", None, NodeKind::System, children.to_vec()),
        );
        for cid in children {
            nodes.insert(cid.into(), make_node(cid, Some("client"), NodeKind::Container, vec![]));
        }

        let raw_edges = [
            // Ghosts
            ("g1", "household_user", "client.ui_core", "User commands"),
            ("g2", "relays", "client.comm_kernel", "Inbound sync frames"),
            ("g3", "client.ai_engine", "ai_providers", "Pseudonymized Q&A"),
            ("g4", "client.ai_engine", "local_disk", "Loads local models"),
            ("g5", "client.ai_engine", "local_disk", "Loads OCR engines"),
            ("g6", "client.crypto_boundary", "local_disk", "Stores hardware keys"),
            ("g7", "client.storage_core", "local_disk", "Persists WAL"),
            ("g8", "client.storage_core", "s3_object_store", "Executes CAS writes"),
            ("g9", "client.plugin_core", "banks", "Fetches feeds"),
            // Dense cyclic internal edges
            ("i01", "client.ui_core", "client.financial_kernel", "Submits postings"),
            ("i02", "client.ui_core", "client.ai_engine", "Asks Q&A"),
            ("i03", "client.ui_core", "client.storage_core", "Reads views"),
            ("i04", "client.ui_core", "client.crypto_boundary", "Unlocks VMK"),
            ("i05", "client.ui_core", "client.plugin_core", "Triggers imports"),
            ("i06", "client.financial_kernel", "client.storage_core", "Appends journal"),
            ("i07", "client.financial_kernel", "client.crypto_boundary", "Signs entries"),
            ("i08", "client.financial_kernel", "client.ui_core", "Streams ledger updates"),
            ("i09", "client.storage_core", "client.crypto_boundary", "Encrypts segments"),
            ("i10", "client.storage_core", "client.comm_kernel", "Sends encrypted delta"),
            ("i11", "client.storage_core", "client.ai_engine", "Provides indexed docs"),
            ("i12", "client.comm_kernel", "client.storage_core", "Applies verified sync"),
            ("i13", "client.comm_kernel", "client.crypto_boundary", "Unseals HPKE"),
            ("i14", "client.comm_kernel", "client.financial_kernel", "Notifies conflict"),
            ("i15", "client.plugin_core", "client.financial_kernel", "Stages raw entries"),
            ("i16", "client.plugin_core", "client.storage_core", "Stores connector cache"),
            ("i17", "client.plugin_core", "client.crypto_boundary", "Requests Tier A key"),
            ("i18", "client.ai_engine", "client.financial_kernel", "Runs exact i128"),
            ("i19", "client.ai_engine", "client.storage_core", "Queries embeddings"),
            ("i20", "client.crypto_boundary", "client.storage_core", "Commits EpochKeyring"),
        ];

        let mut edges = BTreeMap::new();
        for (id, from, to, label) in raw_edges {
            let mut e = make_edge(id, from, to);
            e.label = label.to_string();
            edges.insert(id.to_string(), e);
        }

        let mut g1 = CompiledGraph {
            v: 1,
            meta: GraphMeta {
                id: "offshore".into(),
                name: "Offshore".into(),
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
        };
        let mut g2 = g1.clone();
        layout_graph(&mut g1);
        layout_graph(&mut g2);
        assert_eq!(
            serde_json::to_string(&g1.scopes["client"]).unwrap(),
            serde_json::to_string(&g2.scopes["client"]).unwrap()
        );

        let scope = &g1.scopes["client"];
        let internals: Vec<&ScopeNodeLayout> = scope
            .nodes
            .iter()
            .filter(|n| n.role == ScopeNodeRole::Internal)
            .collect();
        let distinct_xs: std::collections::BTreeSet<i64> =
            internals.iter().map(|n| n.x.round() as i64).collect();
        assert!(
            distinct_xs.len() <= 4,
            "Expected compact <= 4 internal columns, got {}",
            distinct_xs.len()
        );

        let min_int_x = *distinct_xs.iter().next().unwrap();
        let max_int_x = *distinct_xs.iter().next_back().unwrap();
        let ui = internals.iter().find(|n| n.node_id == "client.ui_core").unwrap();
        let storage = internals.iter().find(|n| n.node_id == "client.storage_core").unwrap();
        let ai = internals.iter().find(|n| n.node_id == "client.ai_engine").unwrap();
        assert_eq!(ui.x.round() as i64, min_int_x);
        assert_eq!(storage.x.round() as i64, max_int_x);
        assert_eq!(ai.x.round() as i64, max_int_x);

        for i in 0..scope.nodes.len() {
            for j in (i + 1)..scope.nodes.len() {
                assert!(!overlaps(&scope.nodes[i], &scope.nodes[j]));
            }
        }

        let frame = scope.frame.as_ref().unwrap();
        let internal_set: std::collections::BTreeSet<&str> =
            internals.iter().map(|n| n.node_id.as_str()).collect();
        for e in &scope.edges {
            let pr = pill_rect(e);
            for n in &scope.nodes {
                assert!(
                    !rects_overlap(pr, (n.x, n.y, n.x + n.width, n.y + n.height)),
                    "Pill `{}` overlapped node `{}`",
                    e.label,
                    n.node_id
                );
            }
            if internal_set.contains(e.from.as_str()) && internal_set.contains(e.to.as_str()) {
                for p in &e.points {
                    assert!(
                        p.x >= frame.x - 1e-3
                            && p.x <= frame.x + frame.width + 1e-3
                            && p.y >= frame.y - 1e-3
                            && p.y <= frame.y + frame.height + 1e-3,
                        "Internal edge `{}` escaped frame at ({:.1}, {:.1})",
                        e.label,
                        p.x,
                        p.y
                    );
                }
            }
        }
        assert_no_fused_vertical_wires(scope);
    }
}
