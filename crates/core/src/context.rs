use crate::ir::{CompiledGraph, GraphEdge, GraphNode, GraphSpec};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::Path;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextDocRef {
    pub id: String,
    pub title: String,
    pub path: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextFlowStepRef {
    pub index: usize,
    pub from: String,
    pub to: String,
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub r#async: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextFlowRef {
    pub id: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    pub spec_ids: Vec<String>,
    pub steps: Vec<ContextFlowStepRef>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextSlice {
    pub query: String,
    pub center_nodes: Vec<GraphNode>,
    pub children: Vec<GraphNode>,
    pub neighbors: Vec<GraphNode>,
    pub upstream_edges: Vec<GraphEdge>,
    pub downstream_edges: Vec<GraphEdge>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub transitive_upstream_edges: Vec<GraphEdge>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub transitive_downstream_edges: Vec<GraphEdge>,
    pub edges: Vec<GraphEdge>,
    pub docs: Vec<ContextDocRef>,
    pub flows: Vec<ContextFlowRef>,
    pub specs: Vec<GraphSpec>,
}

fn display_rel_path(fs_path: Option<&Path>, fallback: &str) -> String {
    if let Some(p) = fs_path {
        if let Ok(cwd) = std::env::current_dir() {
            if let Ok(canon_cwd) = std::fs::canonicalize(&cwd) {
                let canon_p = std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
                if let Ok(rel) = canon_p.strip_prefix(&canon_cwd) {
                    return rel.to_string_lossy().replace('\\', "/");
                }
            }
            if let Ok(rel) = p.strip_prefix(&cwd) {
                return rel.to_string_lossy().replace('\\', "/");
            }
        }
    }
    fallback.to_string()
}

pub fn extract_context(graph: &CompiledGraph, target_id: &str, hops: usize) -> Option<ContextSlice> {
    let mut seed_nodes = BTreeSet::new();
    let mut extra_spec_ids = BTreeSet::new();
    let mut target_flow_id: Option<&str> = None;

    if graph.nodes.contains_key(target_id) {
        seed_nodes.insert(target_id.to_string());
    } else if let Some(edge) = graph.edges.get(target_id) {
        seed_nodes.insert(edge.from.clone());
        seed_nodes.insert(edge.to.clone());
        for sid in &edge.spec_ids {
            extra_spec_ids.insert(sid.clone());
        }
    } else if let Some(flow) = graph.flows.get(target_id) {
        target_flow_id = Some(flow.id.as_str());
        for st in &flow.steps {
            seed_nodes.insert(st.from.clone());
            seed_nodes.insert(st.to.clone());
        }
        for sid in &flow.spec_ids {
            extra_spec_ids.insert(sid.clone());
        }
    } else {
        let spec = graph.specs.get(target_id)?;
        extra_spec_ids.insert(spec.id.clone());
        match spec.target.r#type {
            crate::ir::SpecTargetType::Node => {
                seed_nodes.insert(spec.target.id.clone());
            }
            crate::ir::SpecTargetType::Edge => {
                if let Some(edge) = graph.edges.get(&spec.target.id) {
                    seed_nodes.insert(edge.from.clone());
                    seed_nodes.insert(edge.to.clone());
                }
            }
            crate::ir::SpecTargetType::Flow => {
                target_flow_id = Some(spec.target.id.as_str());
                if let Some(flow) = graph.flows.get(&spec.target.id) {
                    for st in &flow.steps {
                        seed_nodes.insert(st.from.clone());
                        seed_nodes.insert(st.to.clone());
                    }
                }
            }
        }
    }

    let mut visited: BTreeSet<String> = seed_nodes.clone();
    let mut q: VecDeque<(String, usize)> = seed_nodes.iter().cloned().map(|id| (id, 0)).collect();

    while let Some((curr, dist)) = q.pop_front() {
        if dist >= hops {
            continue;
        }
        for edge in graph.edges.values() {
            if edge.from == curr && !visited.contains(&edge.to) {
                visited.insert(edge.to.clone());
                q.push_back((edge.to.clone(), dist + 1));
            }
            if edge.to == curr && !visited.contains(&edge.from) {
                visited.insert(edge.from.clone());
                q.push_back((edge.from.clone(), dist + 1));
            }
        }
    }

    // Directed BFS passes for multi-hop inbound/outbound blast radius separation
    let mut upstream_dist: BTreeMap<String, usize> =
        seed_nodes.iter().cloned().map(|id| (id, 0)).collect();
    let mut uq: VecDeque<(String, usize)> = seed_nodes.iter().cloned().map(|id| (id, 0)).collect();
    while let Some((curr, dist)) = uq.pop_front() {
        if dist >= hops {
            continue;
        }
        for edge in graph.edges.values() {
            if edge.to == curr && !upstream_dist.contains_key(&edge.from) {
                upstream_dist.insert(edge.from.clone(), dist + 1);
                uq.push_back((edge.from.clone(), dist + 1));
            }
        }
    }

    let mut downstream_dist: BTreeMap<String, usize> =
        seed_nodes.iter().cloned().map(|id| (id, 0)).collect();
    let mut dq: VecDeque<(String, usize)> = seed_nodes.iter().cloned().map(|id| (id, 0)).collect();
    while let Some((curr, dist)) = dq.pop_front() {
        if dist >= hops {
            continue;
        }
        for edge in graph.edges.values() {
            if edge.from == curr && !downstream_dist.contains_key(&edge.to) {
                downstream_dist.insert(edge.to.clone(), dist + 1);
                dq.push_back((edge.to.clone(), dist + 1));
            }
        }
    }

    let center_nodes: Vec<GraphNode> = seed_nodes
        .iter()
        .filter_map(|id| graph.nodes.get(id).cloned())
        .collect();

    let mut child_ids = BTreeSet::new();
    for n in &center_nodes {
        for cid in &n.children {
            if !seed_nodes.contains(cid) {
                child_ids.insert(cid.clone());
            }
        }
    }
    let children: Vec<GraphNode> = child_ids
        .iter()
        .filter_map(|id| graph.nodes.get(id))
        .filter(|n| n.auto_extracted != Some(true))
        .cloned()
        .collect();

    let neighbors: Vec<GraphNode> = visited
        .iter()
        .filter(|id| !seed_nodes.contains(*id))
        .filter_map(|id| graph.nodes.get(id).cloned())
        .collect();

    let edges: Vec<GraphEdge> = graph
        .edges
        .values()
        .filter(|e| visited.contains(&e.from) && visited.contains(&e.to))
        .cloned()
        .collect();

    let upstream_edges: Vec<GraphEdge> = graph
        .edges
        .values()
        .filter(|e| seed_nodes.contains(&e.to) && !seed_nodes.contains(&e.from))
        .cloned()
        .collect();

    let downstream_edges: Vec<GraphEdge> = graph
        .edges
        .values()
        .filter(|e| seed_nodes.contains(&e.from) && !seed_nodes.contains(&e.to))
        .cloned()
        .collect();

    let transitive_upstream_edges: Vec<GraphEdge> = graph
        .edges
        .values()
        .filter(|e| {
            !seed_nodes.contains(&e.to)
                && !seed_nodes.contains(&e.from)
                && upstream_dist.get(&e.to).is_some_and(|&d| d >= 1 && d < hops)
                && upstream_dist.contains_key(&e.from)
        })
        .cloned()
        .collect();

    let transitive_downstream_edges: Vec<GraphEdge> = graph
        .edges
        .values()
        .filter(|e| {
            !seed_nodes.contains(&e.from)
                && !seed_nodes.contains(&e.to)
                && downstream_dist
                    .get(&e.from)
                    .is_some_and(|&d| d >= 1 && d < hops)
                && downstream_dist.contains_key(&e.to)
        })
        .cloned()
        .collect();

    let flows: Vec<ContextFlowRef> = graph
        .flows
        .values()
        .filter(|fl| {
            target_flow_id == Some(fl.id.as_str())
                || fl
                    .steps
                    .iter()
                    .any(|st| seed_nodes.contains(&st.from) || seed_nodes.contains(&st.to))
        })
        .map(|fl| ContextFlowRef {
            id: fl.id.clone(),
            name: fl.name.clone(),
            summary: fl.summary.clone(),
            spec_ids: fl.spec_ids.clone(),
            steps: fl
                .steps
                .iter()
                .filter(|st| {
                    visited.contains(&st.from)
                        || visited.contains(&st.to)
                        || seed_nodes.contains(&st.from)
                        || seed_nodes.contains(&st.to)
                })
                .map(|st| ContextFlowStepRef {
                    index: st.index,
                    from: st.from.clone(),
                    to: st.to.clone(),
                    label: st.label.clone(),
                    r#async: st.r#async,
                    note: st.note.clone(),
                })
                .collect(),
        })
        .collect();

    let mut spec_ids = extra_spec_ids;
    for n in &center_nodes {
        for sid in &n.spec_ids {
            spec_ids.insert(sid.clone());
        }
    }
    for e in edges
        .iter()
        .chain(upstream_edges.iter())
        .chain(downstream_edges.iter())
        .chain(transitive_upstream_edges.iter())
        .chain(transitive_downstream_edges.iter())
    {
        for sid in &e.spec_ids {
            spec_ids.insert(sid.clone());
        }
    }
    for fl in &flows {
        for sid in &fl.spec_ids {
            spec_ids.insert(sid.clone());
        }
    }

    let specs: Vec<GraphSpec> = spec_ids
        .iter()
        .filter_map(|sid| graph.specs.get(sid).cloned())
        .collect();

    let mut doc_ids = BTreeSet::new();
    for n in &center_nodes {
        for did in &n.doc_ids {
            doc_ids.insert(did.clone());
        }
    }
    for e in edges
        .iter()
        .chain(upstream_edges.iter())
        .chain(downstream_edges.iter())
        .chain(transitive_upstream_edges.iter())
        .chain(transitive_downstream_edges.iter())
    {
        for did in &e.doc_ids {
            doc_ids.insert(did.clone());
        }
    }
    for sp in &specs {
        for did in &sp.doc_ids {
            doc_ids.insert(did.clone());
        }
    }
    let docs: Vec<ContextDocRef> = doc_ids
        .iter()
        .filter_map(|did| graph.docs.get(did))
        .map(|d| ContextDocRef {
            id: d.id.clone(),
            title: d.title.clone(),
            path: display_rel_path(Some(&d.fs_path), &d.path),
        })
        .collect();

    Some(ContextSlice {
        query: target_id.to_string(),
        center_nodes,
        children,
        neighbors,
        upstream_edges,
        downstream_edges,
        transitive_upstream_edges,
        transitive_downstream_edges,
        edges,
        docs,
        flows,
        specs,
    })
}

fn format_edge_line(
    out: &mut String,
    e: &GraphEdge,
    counterparty_id: Option<&str>,
    node_map: &BTreeMap<&str, &GraphNode>,
) {
    out.push_str(&format!("- `{}` → `{}`: {}", e.from, e.to, e.label));
    if let Some(proto) = &e.protocol {
        out.push_str(&format!(" (`{proto}`)"));
    }
    if e.r#async == Some(true) {
        out.push_str(" *(async)*");
    }
    out.push('\n');
    if let Some(cid) = counterparty_id {
        if let Some(cn) = node_map.get(cid) {
            if let Some(srcs) = &cn.source {
                if !srcs.is_empty() {
                    out.push_str(&format!("  - Source (`{cid}`): `{}`\n", srcs.join("`, `")));
                }
            }
        }
    }
    if let Some(contract) = &e.contract {
        let cpath = display_rel_path(contract.fs_path.as_deref(), &contract.path);
        let fmt = contract.format.as_deref().unwrap_or("contract");
        out.push_str(&format!("  - Contract: `{cpath}` (`{fmt}`)"));
        if let Some(sum) = &contract.summary {
            out.push_str(&format!(" — {sum}"));
        }
        out.push('\n');
    }
    if !e.spec_ids.is_empty() {
        out.push_str(&format!("  - Edge specs: `{}`\n", e.spec_ids.join("`, `")));
    }
}

pub fn render_context_markdown(slice: &ContextSlice) -> String {
    let mut out = String::new();
    let doc_map: BTreeMap<&str, &ContextDocRef> =
        slice.docs.iter().map(|d| (d.id.as_str(), d)).collect();
    let node_map: BTreeMap<&str, &GraphNode> = slice
        .center_nodes
        .iter()
        .chain(slice.neighbors.iter())
        .chain(slice.children.iter())
        .map(|n| (n.id.as_str(), n))
        .collect();

    out.push_str(&format!("# Architectural Context: `{}`\n\n", slice.query));

    out.push_str("## Target Scope (Edit Boundary)\n");
    for n in &slice.center_nodes {
        out.push_str(&format!("- **{}** (`{}` · `{:?}`)", n.name, n.id, n.kind));
        if let Some(s) = &n.summary {
            out.push_str(&format!(" — {s}"));
        }
        out.push('\n');
        if let Some(parent) = &n.parent {
            out.push_str(&format!("  - Parent: `{parent}`\n"));
        }
        if !n.tech.is_empty() {
            out.push_str(&format!("  - Tech: `{}`\n", n.tech.join("`, `")));
        }
        if let Some(srcs) = &n.source {
            out.push_str(&format!("  - Source: `{}`\n", srcs.join("`, `")));
        }
        if !n.doc_ids.is_empty() {
            let paths: Vec<&str> = n
                .doc_ids
                .iter()
                .filter_map(|id| doc_map.get(id.as_str()).map(|d| d.path.as_str()))
                .collect();
            if !paths.is_empty() {
                out.push_str(&format!("  - Docs: `{}`\n", paths.join("`, `")));
            }
        }
    }

    if !slice.children.is_empty() {
        out.push_str("\n### Direct Children\n");
        for ch in &slice.children {
            out.push_str(&format!(
                "- **{}** (`{}` · `{:?}` · specs: {}/{} traced)",
                ch.name,
                ch.id,
                ch.kind,
                ch.health.total.saturating_sub(ch.health.untraced),
                ch.health.total
            ));
            if let Some(srcs) = &ch.source {
                if !srcs.is_empty() {
                    out.push_str(&format!(" — `{}`", srcs.join("`, `")));
                }
            }
            out.push('\n');
        }
    }

    let seed_ids: BTreeSet<&str> = slice.center_nodes.iter().map(|n| n.id.as_str()).collect();
    let internal_edges: Vec<&GraphEdge> = slice
        .edges
        .iter()
        .filter(|e| seed_ids.contains(e.from.as_str()) && seed_ids.contains(e.to.as_str()))
        .collect();
    if !internal_edges.is_empty() {
        out.push_str("\n## Internal Target Edges\n");
        for e in &internal_edges {
            format_edge_line(&mut out, e, None, &node_map);
        }
    }

    if !slice.upstream_edges.is_empty() || !slice.transitive_upstream_edges.is_empty() {
        out.push_str("\n## Upstream Callers — Inbound Blast Radius\n");
        for e in &slice.upstream_edges {
            format_edge_line(&mut out, e, Some(e.from.as_str()), &node_map);
        }
        if !slice.transitive_upstream_edges.is_empty() {
            out.push_str("\n### Transitive Upstream Callers (2+ Hops)\n");
            for e in &slice.transitive_upstream_edges {
                format_edge_line(&mut out, e, Some(e.from.as_str()), &node_map);
            }
        }
    }

    if !slice.downstream_edges.is_empty() || !slice.transitive_downstream_edges.is_empty() {
        out.push_str("\n## Downstream Dependencies — Outbound Contracts\n");
        for e in &slice.downstream_edges {
            format_edge_line(&mut out, e, Some(e.to.as_str()), &node_map);
        }
        if !slice.transitive_downstream_edges.is_empty() {
            out.push_str("\n### Transitive Downstream Dependencies (2+ Hops)\n");
            for e in &slice.transitive_downstream_edges {
                format_edge_line(&mut out, e, Some(e.to.as_str()), &node_map);
            }
        }
    }

    let shown_edge_ids: BTreeSet<&str> = internal_edges
        .iter()
        .map(|e| e.id.as_str())
        .chain(slice.upstream_edges.iter().map(|e| e.id.as_str()))
        .chain(slice.downstream_edges.iter().map(|e| e.id.as_str()))
        .chain(slice.transitive_upstream_edges.iter().map(|e| e.id.as_str()))
        .chain(
            slice
                .transitive_downstream_edges
                .iter()
                .map(|e| e.id.as_str()),
        )
        .collect();
    let extra_edges: Vec<&GraphEdge> = slice
        .edges
        .iter()
        .filter(|e| !shown_edge_ids.contains(e.id.as_str()))
        .collect();
    if !extra_edges.is_empty() {
        out.push_str("\n## Additional Neighborhood Edges\n");
        for e in extra_edges {
            format_edge_line(&mut out, e, None, &node_map);
        }
    }

    if !slice.neighbors.is_empty() {
        out.push_str("\n## Connected Neighbors (Read Interfaces/Contracts Only)\n");
        for n in &slice.neighbors {
            out.push_str(&format!("- **{}** (`{}` · `{:?}`)", n.name, n.id, n.kind));
            if let Some(s) = &n.summary {
                out.push_str(&format!(" — {s}"));
            }
            out.push('\n');
            if let Some(srcs) = &n.source {
                if !srcs.is_empty() {
                    out.push_str(&format!("  - Source: `{}`\n", srcs.join("`, `")));
                }
            }
        }
    }

    if !slice.flows.is_empty() {
        out.push_str("\n## Traversing Flows\n");
        for fl in &slice.flows {
            out.push_str(&format!("- **{}** (`{}`)", fl.name, fl.id));
            if let Some(sum) = &fl.summary {
                out.push_str(&format!(" — {sum}"));
            }
            out.push('\n');
            if !fl.spec_ids.is_empty() {
                out.push_str(&format!("  - Flow specs: `{}`\n", fl.spec_ids.join("`, `")));
            }
            for st in &fl.steps {
                out.push_str(&format!(
                    "  - Step {}: `{}` → `{}`: {}",
                    st.index + 1,
                    st.from,
                    st.to,
                    st.label
                ));
                if let Some(note) = &st.note {
                    out.push_str(&format!(" ({note})"));
                }
                out.push('\n');
            }
        }
    }

    if !slice.docs.is_empty() {
        out.push_str("\n## Attached Docs\n");
        for d in &slice.docs {
            out.push_str(&format!("- `{}` — **{}** (`{}`)\n", d.id, d.title, d.path));
        }
    }

    if !slice.specs.is_empty() {
        out.push_str("\n## Specifications & Traced Tests\n");
        for sp in &slice.specs {
            let annotation = if sp.id == slice.query {
                " *(requested)*".to_string()
            } else {
                match sp.target.r#type {
                    crate::ir::SpecTargetType::Flow => {
                        format!(" *(cross-cutting flow: `{}`)*", sp.target.id)
                    }
                    crate::ir::SpecTargetType::Edge => {
                        format!(" *(edge contract: `{}`)*", sp.target.id)
                    }
                    crate::ir::SpecTargetType::Node => String::new(),
                }
            };
            out.push_str(&format!(
                "### {} — {} (`{:?}` / `{:?}` / `{:?}`){}\n",
                sp.id, sp.title, sp.kind, sp.status, sp.verify_state, annotation
            ));
            if let Some(sr) = &sp.source_ref {
                let sref_path = display_rel_path(sr.fs_path.as_deref(), &sr.path);
                if let Some(sec) = &sr.section {
                    out.push_str(&format!("- Source ref: `{sref_path}#{sec}`\n"));
                } else {
                    out.push_str(&format!("- Source ref: `{sref_path}`\n"));
                }
            }
            if let Some(text) = &sp.text {
                out.push_str(&format!("{text}\n"));
            }
            if let Some(criteria) = &sp.criteria {
                for c in criteria {
                    out.push_str(&format!("- {c}\n"));
                }
            }
            if let Some(scenarios) = &sp.scenarios {
                for sc in scenarios {
                    out.push_str(&format!("- Scenario **{}**:\n", sc.name));
                    if let Some(givens) = &sc.given {
                        for g in givens {
                            out.push_str(&format!("  - GIVEN {g}\n"));
                        }
                    }
                    if let Some(w) = &sc.when {
                        out.push_str(&format!("  - WHEN {w}\n"));
                    }
                    for t in &sc.then {
                        out.push_str(&format!("  - THEN {t}\n"));
                    }
                }
            }
            if sp.traces.is_empty() {
                out.push_str("- Linked tests: *(none traced)*\n");
            } else {
                out.push_str("- Linked tests:\n");
                for tr in &sp.traces {
                    out.push_str(&format!("  - `{}` at `{}:{}`\n", tr.symbol, tr.file, tr.line));
                }
            }
            out.push('\n');
        }
    }

    out
}
