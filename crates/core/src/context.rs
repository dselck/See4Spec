use crate::ir::{CompiledGraph, GraphEdge, GraphNode, GraphSpec};
use serde::Serialize;
use std::collections::{BTreeSet, VecDeque};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextSlice {
    pub query: String,
    pub center_nodes: Vec<GraphNode>,
    pub neighbors: Vec<GraphNode>,
    pub edges: Vec<GraphEdge>,
    pub specs: Vec<GraphSpec>,
}

pub fn extract_context(graph: &CompiledGraph, target_id: &str, hops: usize) -> Option<ContextSlice> {
    let mut seed_nodes = BTreeSet::new();
    let mut extra_spec_ids = BTreeSet::new();

    if graph.nodes.contains_key(target_id) {
        seed_nodes.insert(target_id.to_string());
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

    let center_nodes: Vec<GraphNode> = seed_nodes
        .iter()
        .filter_map(|id| graph.nodes.get(id).cloned())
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

    let mut spec_ids = extra_spec_ids;
    for n in &center_nodes {
        for sid in &n.spec_ids {
            spec_ids.insert(sid.clone());
        }
    }
    for e in &edges {
        for sid in &e.spec_ids {
            spec_ids.insert(sid.clone());
        }
    }

    let specs: Vec<GraphSpec> = spec_ids
        .iter()
        .filter_map(|sid| graph.specs.get(sid).cloned())
        .collect();

    Some(ContextSlice {
        query: target_id.to_string(),
        center_nodes,
        neighbors,
        edges,
        specs,
    })
}

pub fn render_context_markdown(slice: &ContextSlice) -> String {
    let mut out = String::new();
    out.push_str(&format!("# Architectural Context: `{}`\n\n", slice.query));

    out.push_str("## Target Components\n");
    for n in &slice.center_nodes {
        out.push_str(&format!("- **{}** (`{}` · `{:?}`)", n.name, n.id, n.kind));
        if let Some(s) = &n.summary {
            out.push_str(&format!(" — {s}"));
        }
        out.push('\n');
        if let Some(srcs) = &n.source {
            out.push_str(&format!("  - Source: `{}`\n", srcs.join("`, `")));
        }
    }

    if !slice.neighbors.is_empty() {
        out.push_str("\n## Connected Neighbors\n");
        for n in &slice.neighbors {
            out.push_str(&format!("- **{}** (`{}` · `{:?}`)\n", n.name, n.id, n.kind));
        }
    }

    if !slice.edges.is_empty() {
        out.push_str("\n## Contracts & Relationships\n");
        for e in &slice.edges {
            out.push_str(&format!("- `{}` → `{}`: {}", e.from, e.to, e.label));
            if let Some(proto) = &e.protocol {
                out.push_str(&format!(" (`{proto}`)"));
            }
            out.push('\n');
        }
    }

    if !slice.specs.is_empty() {
        out.push_str("\n## Specifications & Traced Tests\n");
        for sp in &slice.specs {
            out.push_str(&format!(
                "### {} — {} (`{:?}` / `{:?}`)\n",
                sp.id, sp.title, sp.kind, sp.verify_state
            ));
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
