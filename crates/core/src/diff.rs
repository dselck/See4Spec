use crate::ir::{
    rebuild_facets, CompiledGraph, DiffCounts, DiffStatus, EntityDiffDetail, GraphDiffSummary,
    GraphEdge, GraphFlow, GraphNode, GraphSpec,
};
use std::collections::BTreeMap;

pub fn compute_graph_diff(
    base: &CompiledGraph,
    head: &CompiledGraph,
    base_label: &str,
    head_label: &str,
) -> (CompiledGraph, GraphDiffSummary) {
    let mut counts = DiffCounts::default();
    let mut node_diffs = BTreeMap::new();
    let mut edge_diffs = BTreeMap::new();
    let mut spec_diffs = BTreeMap::new();
    let mut flow_diffs = BTreeMap::new();

    let mut merged = head.clone();

    // Compare nodes
    for (id, h_node) in &head.nodes {
        match base.nodes.get(id) {
            None => {
                counts.added += 1;
                node_diffs.insert(
                    id.clone(),
                    EntityDiffDetail {
                        status: DiffStatus::Added,
                        changes: vec![format!("Added {:?} `{}`", h_node.kind, h_node.name)],
                    },
                );
            }
            Some(b_node) => {
                let changes = diff_node(b_node, h_node);
                if !changes.is_empty() {
                    counts.modified += 1;
                    node_diffs.insert(
                        id.clone(),
                        EntityDiffDetail {
                            status: DiffStatus::Modified,
                            changes,
                        },
                    );
                }
            }
        }
    }

    for (id, b_node) in &base.nodes {
        if !head.nodes.contains_key(id) {
            counts.removed += 1;
            node_diffs.insert(
                id.clone(),
                EntityDiffDetail {
                    status: DiffStatus::Removed,
                    changes: vec![format!("Removed {:?} `{}`", b_node.kind, b_node.name)],
                },
            );
            // Graft removed node back into merged graph so it renders visually as Removed
            let mut ghost_removed = b_node.clone();
            ghost_removed.children = b_node
                .children
                .iter()
                .filter(|cid| head.nodes.contains_key(*cid) || !base.nodes.contains_key(*cid))
                .cloned()
                .collect();
            if let Some(pid) = &b_node.parent {
                if let Some(parent_node) = merged.nodes.get_mut(pid) {
                    if !parent_node.children.contains(id) {
                        parent_node.children.push(id.clone());
                    }
                } else {
                    // If parent itself was removed or missing, place at root if parent missing
                    if !base.nodes.contains_key(pid) {
                        ghost_removed.parent = None;
                    }
                }
            }
            merged.nodes.insert(id.clone(), ghost_removed);
        }
    }
    // Ensure removed children under removed parents stay linked
    for (id, b_node) in &base.nodes {
        if !head.nodes.contains_key(id) {
            if let Some(pid) = &b_node.parent {
                if let Some(parent_node) = merged.nodes.get_mut(pid) {
                    if !parent_node.children.contains(id) {
                        parent_node.children.push(id.clone());
                    }
                }
            }
        }
    }

    // Compare edges
    for (id, h_edge) in &head.edges {
        match base.edges.get(id) {
            None => {
                counts.added += 1;
                edge_diffs.insert(
                    id.clone(),
                    EntityDiffDetail {
                        status: DiffStatus::Added,
                        changes: vec![format!(
                            "Added edge `{} -> {}` ({})",
                            h_edge.from, h_edge.to, h_edge.label
                        )],
                    },
                );
            }
            Some(b_edge) => {
                let changes = diff_edge(b_edge, h_edge);
                if !changes.is_empty() {
                    counts.modified += 1;
                    edge_diffs.insert(
                        id.clone(),
                        EntityDiffDetail {
                            status: DiffStatus::Modified,
                            changes,
                        },
                    );
                }
            }
        }
    }

    for (id, b_edge) in &base.edges {
        if !head.edges.contains_key(id) {
            counts.removed += 1;
            edge_diffs.insert(
                id.clone(),
                EntityDiffDetail {
                    status: DiffStatus::Removed,
                    changes: vec![format!(
                        "Removed edge `{} -> {}` ({})",
                        b_edge.from, b_edge.to, b_edge.label
                    )],
                },
            );
            if merged.nodes.contains_key(&b_edge.from) && merged.nodes.contains_key(&b_edge.to) {
                merged.edges.insert(id.clone(), b_edge.clone());
            }
        }
    }

    // Compare specs
    for (id, h_spec) in &head.specs {
        match base.specs.get(id) {
            None => {
                counts.added += 1;
                spec_diffs.insert(
                    id.clone(),
                    EntityDiffDetail {
                        status: DiffStatus::Added,
                        changes: vec![format!("Added spec `{id}`: {}", h_spec.title)],
                    },
                );
            }
            Some(b_spec) => {
                let changes = diff_spec(b_spec, h_spec);
                if !changes.is_empty() {
                    counts.modified += 1;
                    spec_diffs.insert(
                        id.clone(),
                        EntityDiffDetail {
                            status: DiffStatus::Modified,
                            changes,
                        },
                    );
                }
            }
        }
    }

    for (id, b_spec) in &base.specs {
        if !head.specs.contains_key(id) {
            counts.removed += 1;
            spec_diffs.insert(
                id.clone(),
                EntityDiffDetail {
                    status: DiffStatus::Removed,
                    changes: vec![format!("Removed spec `{id}`: {}", b_spec.title)],
                },
            );
            merged.specs.insert(id.clone(), b_spec.clone());
        }
    }

    // Compare flows
    for (id, h_flow) in &head.flows {
        match base.flows.get(id) {
            None => {
                counts.added += 1;
                flow_diffs.insert(
                    id.clone(),
                    EntityDiffDetail {
                        status: DiffStatus::Added,
                        changes: vec![format!("Added flow `{}`", h_flow.name)],
                    },
                );
            }
            Some(b_flow) => {
                let changes = diff_flow(b_flow, h_flow);
                if !changes.is_empty() {
                    counts.modified += 1;
                    flow_diffs.insert(
                        id.clone(),
                        EntityDiffDetail {
                            status: DiffStatus::Modified,
                            changes,
                        },
                    );
                }
            }
        }
    }

    for (id, b_flow) in &base.flows {
        if !head.flows.contains_key(id) {
            counts.removed += 1;
            flow_diffs.insert(
                id.clone(),
                EntityDiffDetail {
                    status: DiffStatus::Removed,
                    changes: vec![format!("Removed flow `{}`", b_flow.name)],
                },
            );
            merged.flows.insert(id.clone(), b_flow.clone());
        }
    }

    let summary = GraphDiffSummary {
        base_label: base_label.to_string(),
        head_label: head_label.to_string(),
        counts,
        nodes: node_diffs,
        edges: edge_diffs,
        specs: spec_diffs,
        flows: flow_diffs,
    };

    merged.diff = Some(summary.clone());
    rebuild_facets(&mut merged);

    (merged, summary)
}

fn diff_node(a: &GraphNode, b: &GraphNode) -> Vec<String> {
    let mut changes = Vec::new();
    if a.name != b.name {
        changes.push(format!("name: `{}` -> `{}`", a.name, b.name));
    }
    if a.kind != b.kind {
        changes.push(format!("kind: `{:?}` -> `{:?}`", a.kind, b.kind));
    }
    if a.summary != b.summary {
        changes.push("summary changed".to_string());
    }
    if a.description_markdown != b.description_markdown {
        changes.push("description changed".to_string());
    }
    if a.tech != b.tech {
        changes.push("tech stack changed".to_string());
    }
    if a.tags != b.tags {
        changes.push("tags changed".to_string());
    }
    if a.spec_ids != b.spec_ids {
        changes.push("attached specs changed".to_string());
    }
    let a_src = a.source.as_deref().unwrap_or(&[]);
    let b_src = b.source.as_deref().unwrap_or(&[]);
    if a_src != b_src {
        let fmt_src = |s: &[String]| {
            if s.is_empty() {
                "none".to_string()
            } else {
                s.join(", ")
            }
        };
        changes.push(format!(
            "source boundary: `{}` -> `{}`",
            fmt_src(a_src),
            fmt_src(b_src)
        ));
    }
    changes
}

fn diff_edge(a: &GraphEdge, b: &GraphEdge) -> Vec<String> {
    let mut changes = Vec::new();
    if a.label != b.label {
        changes.push(format!("label: `{}` -> `{}`", a.label, b.label));
    }
    if a.protocol != b.protocol {
        changes.push(format!(
            "protocol: `{}` -> `{}`",
            a.protocol.as_deref().unwrap_or("none"),
            b.protocol.as_deref().unwrap_or("none")
        ));
    }
    if a.r#async != b.r#async {
        changes.push("async flag changed".to_string());
    }
    if a.spec_ids != b.spec_ids {
        changes.push("contract specs changed".to_string());
    }
    match (&a.contract, &b.contract) {
        (None, Some(c)) => {
            changes.push(format!("contract added: `{}`", c.path));
        }
        (Some(c), None) => {
            changes.push(format!("contract removed: `{}`", c.path));
        }
        (Some(ac), Some(bc)) => {
            if ac.path != bc.path {
                changes.push(format!("contract path: `{}` -> `{}`", ac.path, bc.path));
            }
            if ac.format != bc.format {
                changes.push(format!(
                    "contract format: `{}` -> `{}`",
                    ac.format.as_deref().unwrap_or("none"),
                    bc.format.as_deref().unwrap_or("none")
                ));
            }
            if ac.summary != bc.summary {
                changes.push("contract summary changed".to_string());
            }
            if ac.path == bc.path {
                let content_changed = match (ac.fs_path.as_deref(), bc.fs_path.as_deref()) {
                    (Some(ap), Some(bp)) => match (std::fs::read(ap), std::fs::read(bp)) {
                        (Ok(ab), Ok(bb)) => ab != bb,
                        _ => ac.preview_html != bc.preview_html,
                    },
                    _ => ac.preview_html != bc.preview_html,
                };
                if content_changed {
                    changes.push("contract content changed".to_string());
                }
            }
        }
        (None, None) => {}
    }
    changes
}

fn diff_spec(a: &GraphSpec, b: &GraphSpec) -> Vec<String> {
    let mut changes = Vec::new();
    if a.title != b.title {
        changes.push(format!("title: `{}` -> `{}`", a.title, b.title));
    }
    if a.kind != b.kind {
        changes.push(format!("kind: `{:?}` -> `{:?}`", a.kind, b.kind));
    }
    if a.status != b.status {
        changes.push(format!("status: `{:?}` -> `{:?}`", a.status, b.status));
    }
    if a.text != b.text {
        changes.push("text changed".to_string());
    }
    if a.criteria != b.criteria {
        changes.push("criteria changed".to_string());
    }
    let a_sc = serde_json::to_string(&a.scenarios).unwrap_or_default();
    let b_sc = serde_json::to_string(&b.scenarios).unwrap_or_default();
    if a_sc != b_sc {
        changes.push("scenarios changed".to_string());
    }
    changes
}

fn diff_flow(a: &GraphFlow, b: &GraphFlow) -> Vec<String> {
    let mut changes = Vec::new();
    if a.name != b.name {
        changes.push(format!("name: `{}` -> `{}`", a.name, b.name));
    }
    if a.summary != b.summary {
        changes.push("summary changed".to_string());
    }
    let a_st = serde_json::to_string(&a.steps).unwrap_or_default();
    let b_st = serde_json::to_string(&b.steps).unwrap_or_default();
    if a_st != b_st {
        changes.push("flow steps changed".to_string());
    }
    if a.spec_ids != b.spec_ids {
        changes.push("flow specs changed".to_string());
    }
    changes
}

pub fn render_diff_markdown(summary: &GraphDiffSummary) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "# Architecture Diff: `{}` → `{}`\n\n",
        summary.base_label, summary.head_label
    ));
    out.push_str(&format!(
        "- **Added:** {}\n- **Modified:** {}\n- **Removed:** {}\n\n",
        summary.counts.added, summary.counts.modified, summary.counts.removed
    ));

    let sections: [(&str, &BTreeMap<String, EntityDiffDetail>); 4] = [
        ("Nodes", &summary.nodes),
        ("Edges", &summary.edges),
        ("Specifications", &summary.specs),
        ("Flows", &summary.flows),
    ];

    for (title, map) in sections {
        if map.is_empty() {
            continue;
        }
        out.push_str(&format!("## {title}\n"));
        for (id, detail) in map {
            let badge = match detail.status {
                DiffStatus::Added => "+ ADDED",
                DiffStatus::Modified => "~ MODIFIED",
                DiffStatus::Removed => "- REMOVED",
            };
            out.push_str(&format!("- **{badge}** `{id}`: {}\n", detail.changes.join("; ")));
        }
        out.push('\n');
    }

    if summary.counts.added == 0 && summary.counts.modified == 0 && summary.counts.removed == 0 {
        out.push_str("No architectural or specification changes detected.\n");
    }

    out
}
