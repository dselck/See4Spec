use see4spec_core::ir::{CompiledGraph, EdgeId, NodeId};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone)]
pub struct LiftedScopeGraph {
    pub internal_nodes: BTreeSet<NodeId>,
    pub ghost_in_nodes: BTreeSet<NodeId>,
    pub ghost_out_nodes: BTreeSet<NodeId>,
    pub edges: Vec<LiftedEdge>,
}

#[derive(Debug, Clone)]
pub struct LiftedEdge {
    pub id: String,
    pub from: NodeId,
    pub to: NodeId,
    pub underlying_edge_ids: Vec<EdgeId>,
    pub labels: Vec<String>,
    pub protocol: Option<String>,
    pub r#async: bool,
}

impl LiftedEdge {
    pub fn merged_label(&self) -> String {
        let first = self.labels.first().map(String::as_str).unwrap_or("");
        if self.underlying_edge_ids.len() <= 1 {
            first.to_string()
        } else {
            format!("{first} (+{})", self.underlying_edge_ids.len() - 1)
        }
    }
}

pub fn format_pill_label(label: &str, underlying_count: usize) -> String {
    if underlying_count > 1 {
        let suffix = format!(" (+{})", underlying_count - 1);
        let base = strip_trailing_count_suffix(label);
        let max_base = 24usize.saturating_sub(suffix.chars().count()).max(10);
        let base_chars: Vec<char> = base.chars().collect();
        if base_chars.len() > max_base {
            let take = max_base.saturating_sub(1);
            let prefix: String = base_chars.into_iter().take(take).collect();
            format!("{}…{suffix}", prefix.trim_end())
        } else {
            format!("{base}{suffix}")
        }
    } else {
        let chars: Vec<char> = label.chars().collect();
        if chars.len() > 24 {
            let prefix: String = chars.into_iter().take(22).collect();
            format!("{}…", prefix.trim_end())
        } else {
            label.to_string()
        }
    }
}

pub fn estimate_pill_width(label: &str, underlying_count: usize) -> f64 {
    let display = format_pill_label(label, underlying_count);
    (display.chars().count() as f64 * 6.3 + 26.0).max(58.0)
}

fn strip_trailing_count_suffix(label: &str) -> &str {
    if let Some(idx) = label.rfind(" (+") {
        let tail = &label[idx + 3..];
        if let Some(digits) = tail.strip_suffix(')') {
            if !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()) {
                return label[..idx].trim_end();
            }
        }
    }
    label
}

fn is_ancestor_or_self(graph: &CompiledGraph, ancestor: &str, node_id: &str) -> bool {
    let mut curr = Some(node_id);
    while let Some(id) = curr {
        if id == ancestor {
            return true;
        }
        curr = graph.nodes.get(id).and_then(|n| n.parent.as_deref());
    }
    false
}

/// Returns the ancestor of `node_id` that is a direct child of `scope_id` (or root if scope_id == "root"),
/// or `None` if `node_id` is outside `scope_id`.
fn direct_child_in_scope<'a>(
    graph: &'a CompiledGraph,
    scope_id: &str,
    mut node_id: &'a str,
) -> Option<&'a str> {
    loop {
        let node = graph.nodes.get(node_id)?;
        match (&node.parent, scope_id) {
            (None, "root") => return Some(node.id.as_str()),
            (Some(p), s) if p == s => return Some(node.id.as_str()),
            (Some(p), _) => node_id = p.as_str(),
            (None, _) => return None,
        }
    }
}

/// For an external node outside `scope_id`, pick its highest meaningful representative
/// (top-level system/actor, or if it lives inside a sibling container/system without crossing
/// back into `scope_id`, its lowest container/system or direct node).
/// Choosing the nearest ancestor that isn't an ancestor of `scope_id` keeps ghosts crisp,
/// or using the exact target node when it's already a sibling/external system.
fn external_representative<'a>(
    graph: &'a CompiledGraph,
    scope_id: &str,
    node_id: &'a str,
) -> Option<&'a str> {
    // If scope_id == "root", every node has a top-level ancestor in root!
    if scope_id == "root" {
        return direct_child_in_scope(graph, "root", node_id);
    }

    // If node_id is an ancestor of scope_id, ignore
    if is_ancestor_or_self(graph, node_id, scope_id) {
        return None;
    }

    // Walk up from node_id while the parent is not "root" AND is not an ancestor of scope_id,
    // stopping at container/system/actor level? Actually, keeping the exact node or its parent system
    // if parent is a sibling system: let's keep the direct node_id if it has no parent or is a sibling
    // of scope_id, otherwise lift to sibling under the same parent or top-level system.
    let scope_parent = graph.nodes.get(scope_id).and_then(|n| n.parent.as_deref());
    if let Some(sp) = scope_parent {
        if let Some(sibling) = direct_child_in_scope(graph, sp, node_id) {
            return Some(sibling);
        }
    }
    direct_child_in_scope(graph, "root", node_id).or(Some(node_id))
}

pub fn build_lifted_scope_graph(graph: &CompiledGraph, scope_id: &str) -> LiftedScopeGraph {
    let mut internal_nodes = BTreeSet::new();
    for node in graph.nodes.values() {
        let in_scope = match (&node.parent, scope_id) {
            (None, "root") => true,
            (Some(p), s) if p == s => true,
            _ => false,
        };
        if in_scope {
            internal_nodes.insert(node.id.clone());
        }
    }

    let mut ghost_in_nodes = BTreeSet::new();
    let mut ghost_out_nodes = BTreeSet::new();

    type GroupKey = (String, String);
    type GroupItem = (String, String, Option<String>, bool);
    let mut grouped: BTreeMap<GroupKey, Vec<GroupItem>> = BTreeMap::new();

    for edge in graph.edges.values() {
        let from_in = direct_child_in_scope(graph, scope_id, &edge.from);
        let to_in = direct_child_in_scope(graph, scope_id, &edge.to);
        let item = (
            edge.id.clone(),
            edge.label.clone(),
            edge.protocol.clone(),
            edge.r#async.unwrap_or(false),
        );

        match (from_in, to_in) {
            (Some(f), Some(t)) => {
                if f == t {
                    // Internal to a single child scope; rendered inside child scope
                    continue;
                }
                let key = (f.to_string(), t.to_string());
                grouped.entry(key).or_default().push(item);
            }
            (None, Some(t)) if scope_id != "root" => {
                if let Some(ext) = external_representative(graph, scope_id, &edge.from) {
                    ghost_in_nodes.insert(ext.to_string());
                    let key = (ext.to_string(), t.to_string());
                    grouped.entry(key).or_default().push(item);
                }
            }
            (Some(f), None) if scope_id != "root" => {
                if let Some(ext) = external_representative(graph, scope_id, &edge.to) {
                    ghost_out_nodes.insert(ext.to_string());
                    let key = (f.to_string(), ext.to_string());
                    grouped.entry(key).or_default().push(item);
                }
            }
            _ => {}
        }
    }

    // If a node appears in both ghost_in and ghost_out, prefer ghost_in so it renders once cleanly
    for g in &ghost_in_nodes {
        ghost_out_nodes.remove(g);
    }

    let mut edges = Vec::with_capacity(grouped.len());
    for (idx, ((from, to), items)) in grouped.into_iter().enumerate() {
        let mut underlying_edge_ids = Vec::with_capacity(items.len());
        let mut labels = Vec::new();
        let mut unique_protocols = Vec::new();
        let all_async = !items.is_empty() && items.iter().all(|(_, _, _, is_async)| *is_async);

        for (eid, lbl, proto, _) in items {
            underlying_edge_ids.push(eid);
            if !labels.contains(&lbl) {
                labels.push(lbl);
            }
            if let Some(p) = proto {
                let trimmed = p.trim();
                if !trimmed.is_empty() && !unique_protocols.iter().any(|up| up == trimmed) {
                    unique_protocols.push(trimmed.to_string());
                }
            }
        }
        let protocol = if unique_protocols.len() == 1 {
            Some(unique_protocols.remove(0))
        } else {
            None
        };

        edges.push(LiftedEdge {
            id: format!("scope:{scope_id}:e{idx}"),
            from,
            to,
            underlying_edge_ids,
            labels,
            protocol,
            r#async: all_async,
        });
    }

    LiftedScopeGraph {
        internal_nodes,
        ghost_in_nodes,
        ghost_out_nodes,
        edges,
    }
}
