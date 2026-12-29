use crate::lifting::{
    build_lifted_scope_graph, estimate_pill_width, LiftedEdge, LiftedScopeGraph,
};
use crate::metrics::measure_node;
use crate::overrides::{LayoutOverrides, ScopeLayoutOverride};
use see4spec_core::ir::{
    Bounds, CompiledGraph, FrameRect, NodeKind, Point, ScopeEdgeLayout, ScopeLayout,
    ScopeNodeLayout, ScopeNodeRole,
};
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};

const OUTER_PAD: f64 = 48.0;
const FRAME_PAD_X: f64 = 36.0;
const FRAME_PAD_TOP: f64 = 54.0;
const FRAME_PAD_BOTTOM: f64 = 36.0;
const V_GAP: f64 = 54.0;
const PILL_HALF_H: f64 = 14.0;

pub fn layout_graph(graph: &mut CompiledGraph) {
    layout_graph_with_overrides(graph, None);
}

pub fn layout_graph_with_overrides(
    graph: &mut CompiledGraph,
    overrides: Option<&LayoutOverrides>,
) {
    let mut scope_ids = vec!["root".to_string()];
    for node in graph.nodes.values() {
        if !node.children.is_empty() {
            scope_ids.push(node.id.clone());
        }
    }

    let mut scopes = BTreeMap::new();
    for sid in scope_ids {
        let scope_ovr = overrides.and_then(|o| o.scopes.get(&sid));
        let layout = layout_scope_with_overrides(graph, &sid, scope_ovr);
        scopes.insert(sid, layout);
    }
    graph.scopes = scopes;
}

pub fn layout_scope(graph: &CompiledGraph, scope_id: &str) -> ScopeLayout {
    layout_scope_with_overrides(graph, scope_id, None)
}

pub fn layout_scope_with_overrides(
    graph: &CompiledGraph,
    scope_id: &str,
    scope_override: Option<&ScopeLayoutOverride>,
) -> ScopeLayout {
    let lifted = build_lifted_scope_graph(graph, scope_id);
    let internal_ids: Vec<String> = lifted.internal_nodes.iter().cloned().collect();

    if internal_ids.is_empty() {
        return ScopeLayout {
            scope_id: scope_id.to_string(),
            bounds: Bounds {
                width: 420.0,
                height: 240.0,
            },
            frame: None,
            nodes: Vec::new(),
            edges: Vec::new(),
        };
    }

    let internal_edges: Vec<&LiftedEdge> = lifted
        .edges
        .iter()
        .filter(|e| lifted.internal_nodes.contains(&e.from) && lifted.internal_nodes.contains(&e.to))
        .collect();

    let is_edgeless_grid = internal_edges.is_empty() && internal_ids.len() > 3;
    let mut layers: Vec<Vec<String>> = if is_edgeless_grid {
        let num_cols = (internal_ids.len() as f64).sqrt().ceil().clamp(2.0, 4.0) as usize;
        let mut grid = vec![Vec::new(); num_cols];
        for (idx, id) in internal_ids.iter().enumerate() {
            grid[idx % num_cols].push(id.clone());
        }
        grid
    } else {
        let (ranks, max_rank) = assign_ranks(graph, &lifted, &internal_ids, &internal_edges);
        let mut l = vec![Vec::new(); max_rank + 1];
        for id in &internal_ids {
            let r = ranks.get(id).copied().unwrap_or(0);
            l[r].push(id.clone());
        }
        l
    };

    let mut ghost_in_ids: Vec<String> = lifted.ghost_in_nodes.iter().cloned().collect();
    let mut ghost_out_ids: Vec<String> = lifted.ghost_out_nodes.iter().cloned().collect();

    if !is_edgeless_grid {
        minimize_crossings(&mut ghost_in_ids, &mut layers, &mut ghost_out_ids, &lifted.edges);
    }

    // Build unified column sequence and node->column index map
    let mut all_cols: Vec<Vec<String>> = Vec::new();
    let has_ghost_in = !ghost_in_ids.is_empty();
    let has_ghost_out = !ghost_out_ids.is_empty();
    if has_ghost_in {
        all_cols.push(ghost_in_ids.clone());
    }
    let first_internal_col = all_cols.len();
    for col in &layers {
        all_cols.push(col.clone());
    }
    let last_internal_col = first_internal_col + layers.len().saturating_sub(1);
    if has_ghost_out {
        all_cols.push(ghost_out_ids.clone());
    }

    let mut col_of: HashMap<String, usize> = HashMap::new();
    for (c, col) in all_cols.iter().enumerate() {
        for id in col {
            col_of.insert(id.clone(), c);
        }
    }

    // Measure every node (internal + ghost) and scale internal height for high fan-in/fan-out
    let mut left_port_counts: HashMap<String, usize> = HashMap::new();
    let mut right_port_counts: HashMap<String, usize> = HashMap::new();
    let mut has_skip_col_internal = false;

    for e in &lifted.edges {
        let (Some(&cf), Some(&ct)) = (col_of.get(&e.from), col_of.get(&e.to)) else {
            continue;
        };
        if cf < ct {
            *right_port_counts.entry(e.from.clone()).or_default() += 1;
            *left_port_counts.entry(e.to.clone()).or_default() += 1;
        } else if cf > ct {
            *left_port_counts.entry(e.from.clone()).or_default() += 1;
            *right_port_counts.entry(e.to.clone()).or_default() += 1;
        } else if e.from != e.to {
            *right_port_counts.entry(e.from.clone()).or_default() += 1;
            *right_port_counts.entry(e.to.clone()).or_default() += 1;
        }
        if lifted.internal_nodes.contains(&e.from)
            && lifted.internal_nodes.contains(&e.to)
            && cf.abs_diff(ct) > 1
        {
            has_skip_col_internal = true;
        }
    }

    let mut sizes: HashMap<String, (f64, f64)> = HashMap::new();
    for id in &internal_ids {
        let (w, mut h) = graph
            .nodes
            .get(id)
            .map(|n| measure_node(n, ScopeNodeRole::Internal))
            .unwrap_or((240.0, 100.0));
        let max_ports = left_port_counts
            .get(id)
            .copied()
            .unwrap_or(0)
            .max(right_port_counts.get(id).copied().unwrap_or(0));
        if max_ports >= 4 {
            h = h.max((max_ports - 1) as f64 * 26.0 + 44.0);
        }
        sizes.insert(id.clone(), (w, h));
    }
    for gid in &ghost_in_ids {
        let sz = graph
            .nodes
            .get(gid)
            .map(|n| measure_node(n, ScopeNodeRole::GhostIn))
            .unwrap_or((200.0, 78.0));
        sizes.insert(gid.clone(), sz);
    }
    for gid in &ghost_out_ids {
        let sz = graph
            .nodes
            .get(gid)
            .map(|n| measure_node(n, ScopeNodeRole::GhostOut))
            .unwrap_or((200.0, 78.0));
        sizes.insert(gid.clone(), sz);
    }

    let effective_v_gap = if is_edgeless_grid {
        32.0
    } else if has_skip_col_internal {
        76.0
    } else {
        64.0
    };
    let ghost_v_gap = V_GAP * 0.7;

    // Per-column dimensions
    let mut col_widths = vec![0.0_f64; all_cols.len()];
    let mut col_heights = vec![0.0_f64; all_cols.len()];
    for (c, col) in all_cols.iter().enumerate() {
        let is_ghost_col = (has_ghost_in && c == 0) || (has_ghost_out && c + 1 == all_cols.len());
        let gap = if is_ghost_col {
            ghost_v_gap
        } else {
            effective_v_gap
        };
        let mut w_max = 0.0_f64;
        let mut h_sum = 0.0_f64;
        for (i, id) in col.iter().enumerate() {
            let (w, h) = sizes[id];
            w_max = w_max.max(w);
            h_sum += h + if i > 0 { gap } else { 0.0 };
        }
        col_widths[c] = w_max;
        col_heights[c] = h_sum;
    }

    // Per-gutter horizontal spacing sized by edge count & max pill width
    let mut gutter_gaps = Vec::with_capacity(all_cols.len().saturating_sub(1));
    for g in 0..all_cols.len().saturating_sub(1) {
        if is_edgeless_grid && g >= first_internal_col && g < last_internal_col {
            gutter_gaps.push(40.0);
            continue;
        }
        let edges_in_gutter: Vec<&LiftedEdge> = lifted
            .edges
            .iter()
            .filter(|e| {
                let (Some(&cf), Some(&ct)) = (col_of.get(&e.from), col_of.get(&e.to)) else {
                    return false;
                };
                cf.min(ct) <= g && cf.max(ct) > g
            })
            .collect();

        let max_pill_w = edges_in_gutter
            .iter()
            .map(|e| estimate_pill_width(&e.merged_label(), e.underlying_edge_ids.len()))
            .fold(140.0_f64, f64::max);
        let track_band = (edges_in_gutter.len().min(10) as f64) * 16.0 + 28.0;
        let gutter_w = (track_band + max_pill_w + 36.0).clamp(264.0, 440.0);
        gutter_gaps.push(gutter_w);
    }

    let has_frame = scope_id != "root";
    let frame_inner_top = if has_frame { FRAME_PAD_TOP } else { 0.0 };
    let frame_inner_bottom = if has_frame { FRAME_PAD_BOTTOM } else { 0.0 };

    let max_internal_h = (first_internal_col..=last_internal_col)
        .map(|c| col_heights[c])
        .fold(0.0_f64, f64::max);
    let frame_h = max_internal_h + frame_inner_top + frame_inner_bottom;
    let max_ghost_h = all_cols
        .iter()
        .enumerate()
        .filter(|(c, _)| *c < first_internal_col || *c > last_internal_col)
        .map(|(c, _)| col_heights[c])
        .fold(0.0_f64, f64::max);
    let total_content_h = frame_h.max(max_ghost_h);

    let mut x_cursor = OUTER_PAD;
    let mut node_layouts = Vec::new();
    let mut box_map: HashMap<String, ScopeNodeLayout> = HashMap::new();

    for (c, col) in all_cols.iter().enumerate() {
        let is_ghost_in_col = has_ghost_in && c == 0;
        let is_ghost_out_col = has_ghost_out && c + 1 == all_cols.len();
        let role = if is_ghost_in_col {
            ScopeNodeRole::GhostIn
        } else if is_ghost_out_col {
            ScopeNodeRole::GhostOut
        } else {
            ScopeNodeRole::Internal
        };

        let gap = if role == ScopeNodeRole::Internal {
            effective_v_gap
        } else {
            ghost_v_gap
        };

        let mut cy = if role == ScopeNodeRole::Internal {
            let frame_y = OUTER_PAD + (total_content_h - frame_h) / 2.0;
            frame_y + frame_inner_top + (max_internal_h - col_heights[c]) / 2.0
        } else {
            OUTER_PAD + (total_content_h - col_heights[c]) / 2.0
        };

        for id in col {
            let (w, h) = sizes[id];
            let layout = ScopeNodeLayout {
                node_id: id.clone(),
                role,
                x: x_cursor + (col_widths[c] - w) / 2.0,
                y: cy,
                width: w,
                height: h,
            };
            box_map.insert(id.clone(), layout.clone());
            node_layouts.push(layout);
            cy += h + gap;
        }

        x_cursor += col_widths[c];
        if c < gutter_gaps.len() {
            x_cursor += gutter_gaps[c];
        }
    }

    if let Some(ovr) = scope_override {
        for sn in &mut node_layouts {
            if let Some(pos) = ovr.nodes.get(&sn.node_id) {
                if pos.x.is_finite() && pos.y.is_finite() {
                    sn.x = pos.x;
                    sn.y = pos.y;
                    box_map.insert(sn.node_id.clone(), sn.clone());
                }
            }
        }
    }

    let mut edge_layouts = route_edges(&lifted.edges, &box_map);

    let mut frame = if has_frame {
        let mut min_x = f64::INFINITY;
        let mut min_y = f64::INFINITY;
        let mut max_x = f64::NEG_INFINITY;
        let mut max_y = f64::NEG_INFINITY;
        let mut any_internal = false;
        for sn in &node_layouts {
            if sn.role == ScopeNodeRole::Internal {
                any_internal = true;
                min_x = min_x.min(sn.x);
                min_y = min_y.min(sn.y);
                max_x = max_x.max(sn.x + sn.width);
                max_y = max_y.max(sn.y + sn.height);
            }
        }
        for el in &edge_layouts {
            if lifted.internal_nodes.contains(&el.from) && lifted.internal_nodes.contains(&el.to) {
                for p in &el.points {
                    min_x = min_x.min(p.x);
                    min_y = min_y.min(p.y);
                    max_x = max_x.max(p.x);
                    max_y = max_y.max(p.y);
                }
                let hw = estimate_pill_width(&el.label, el.underlying_edge_ids.len()) / 2.0 + 4.0;
                min_x = min_x.min(el.label_pos.x - hw);
                max_x = max_x.max(el.label_pos.x + hw);
                min_y = min_y.min(el.label_pos.y - PILL_HALF_H);
                max_y = max_y.max(el.label_pos.y + PILL_HALF_H);
            }
        }
        if any_internal {
            Some(FrameRect {
                x: min_x - FRAME_PAD_X,
                y: min_y - FRAME_PAD_TOP,
                width: (max_x - min_x) + FRAME_PAD_X * 2.0,
                height: (max_y - min_y) + FRAME_PAD_TOP + FRAME_PAD_BOTTOM,
            })
        } else {
            None
        }
    } else {
        None
    };

    // Compute full bounding box and normalize negative/edge coordinates when no explicit overrides exist
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_right = x_cursor;
    let mut max_bottom = OUTER_PAD + total_content_h;

    for sn in &node_layouts {
        min_x = min_x.min(sn.x);
        min_y = min_y.min(sn.y);
        max_right = max_right.max(sn.x + sn.width);
        max_bottom = max_bottom.max(sn.y + sn.height);
    }
    if let Some(ref f) = frame {
        min_x = min_x.min(f.x);
        min_y = min_y.min(f.y);
        max_right = max_right.max(f.x + f.width);
        max_bottom = max_bottom.max(f.y + f.height);
    }
    for el in &edge_layouts {
        for p in &el.points {
            min_x = min_x.min(p.x);
            min_y = min_y.min(p.y);
            max_right = max_right.max(p.x);
            max_bottom = max_bottom.max(p.y);
        }
        let hw = estimate_pill_width(&el.label, el.underlying_edge_ids.len()) / 2.0 + 4.0;
        min_x = min_x.min(el.label_pos.x - hw);
        max_right = max_right.max(el.label_pos.x + hw);
        min_y = min_y.min(el.label_pos.y - PILL_HALF_H);
        max_bottom = max_bottom.max(el.label_pos.y + PILL_HALF_H);
    }

    let (dx, dy) = if scope_override.is_none() {
        (
            (OUTER_PAD - min_x).max(0.0),
            (OUTER_PAD - min_y).max(0.0),
        )
    } else {
        (0.0, 0.0)
    };

    if dx > 0.0 || dy > 0.0 {
        for sn in &mut node_layouts {
            sn.x += dx;
            sn.y += dy;
        }
        if let Some(ref mut f) = frame {
            f.x += dx;
            f.y += dy;
        }
        for el in &mut edge_layouts {
            for p in &mut el.points {
                p.x += dx;
                p.y += dy;
            }
            el.label_pos.x += dx;
            el.label_pos.y += dy;
        }
        max_right += dx;
        max_bottom += dy;
    }

    ScopeLayout {
        scope_id: scope_id.to_string(),
        bounds: Bounds {
            width: (max_right + OUTER_PAD).max(420.0),
            height: (max_bottom + OUTER_PAD).max(260.0),
        },
        frame,
        nodes: node_layouts,
        edges: edge_layouts,
    }
}

fn assign_ranks(
    graph: &CompiledGraph,
    lifted: &LiftedScopeGraph,
    internal_ids: &[String],
    internal_edges: &[&LiftedEdge],
) -> (HashMap<String, usize>, usize) {
    let mut ghost_in_w: HashMap<String, f64> = HashMap::new();
    let mut ghost_out_w: HashMap<String, f64> = HashMap::new();
    for id in internal_ids {
        ghost_in_w.insert(id.clone(), 0.0);
        ghost_out_w.insert(id.clone(), 0.0);
    }
    for e in &lifted.edges {
        let w = e.underlying_edge_ids.len().max(1) as f64;
        if lifted.ghost_in_nodes.contains(&e.from) && lifted.internal_nodes.contains(&e.to) {
            *ghost_in_w.entry(e.to.clone()).or_default() += w;
        }
        if lifted.internal_nodes.contains(&e.from) && lifted.ghost_out_nodes.contains(&e.to) {
            *ghost_out_w.entry(e.from.clone()).or_default() += w;
        }
    }

    let mut in_w_total: HashMap<String, f64> = ghost_in_w.clone();
    let mut out_w_total: HashMap<String, f64> = ghost_out_w.clone();
    for e in internal_edges {
        if e.from != e.to {
            let w = e.underlying_edge_ids.len().max(1) as f64;
            *out_w_total.entry(e.from.clone()).or_default() += w;
            *in_w_total.entry(e.to.clone()).or_default() += w;
        }
    }

    let mut is_actor: HashMap<String, bool> = HashMap::new();
    let mut is_external: HashMap<String, bool> = HashMap::new();
    let mut role_bias: HashMap<String, f64> = HashMap::new();
    for id in internal_ids {
        let node = graph.nodes.get(id);
        let actor = node.map(|n| n.kind == NodeKind::Actor).unwrap_or(false);
        let ext = node.and_then(|n| n.external).unwrap_or(false);
        is_actor.insert(id.clone(), actor);
        is_external.insert(id.clone(), ext);
        let bias = if actor {
            10.0
        } else if ext && in_w_total[id] > out_w_total[id] {
            -4.0
        } else {
            0.0
        };
        role_bias.insert(id.clone(), bias);
    }

    // Deterministic Eades-Lin-Smyth greedy feedback-arc ordering
    let mut remaining: BTreeSet<String> = internal_ids.iter().cloned().collect();
    let mut left_seq: Vec<String> = Vec::new();
    let mut right_seq: Vec<String> = Vec::new();

    while !remaining.is_empty() {
        let mut out_w_rem: HashMap<String, f64> = HashMap::new();
        let mut in_w_rem: HashMap<String, f64> = HashMap::new();
        for id in &remaining {
            out_w_rem.insert(id.clone(), 0.0);
            in_w_rem.insert(id.clone(), 0.0);
        }
        for e in internal_edges {
            if e.from != e.to && remaining.contains(&e.from) && remaining.contains(&e.to) {
                let w = e.underlying_edge_ids.len().max(1) as f64;
                *out_w_rem.get_mut(&e.from).unwrap() += w;
                *in_w_rem.get_mut(&e.to).unwrap() += w;
            }
        }

        // 1. Pure sinks (excluding actors with ghost_in_w > ghost_out_w)
        let sink = remaining
            .iter()
            .filter(|id| {
                out_w_rem[*id] == 0.0
                    && !(is_actor[*id] && ghost_in_w[*id] > ghost_out_w[*id])
            })
            .max_by(|a, b| {
                let da = ghost_out_w[*a] - ghost_in_w[*a];
                let db = ghost_out_w[*b] - ghost_in_w[*b];
                da.total_cmp(&db)
                    .then_with(|| is_external[*a].cmp(&is_external[*b]))
                    .then_with(|| b.cmp(a))
            })
            .cloned();
        if let Some(u) = sink {
            remaining.remove(&u);
            right_seq.push(u);
            continue;
        }

        // 2. Pure sources
        let source = remaining
            .iter()
            .filter(|id| in_w_rem[*id] == 0.0)
            .max_by(|a, b| {
                let da = ghost_in_w[*a] - ghost_out_w[*a];
                let db = ghost_in_w[*b] - ghost_out_w[*b];
                da.total_cmp(&db)
                    .then_with(|| is_actor[*a].cmp(&is_actor[*b]))
                    .then_with(|| b.cmp(a))
            })
            .cloned();
        if let Some(u) = source {
            remaining.remove(&u);
            left_seq.push(u);
            continue;
        }

        // 3. Cycle / SCC tie-break by weighted delta
        let delta_of = |id: &String| -> f64 {
            (out_w_rem[id] - in_w_rem[id])
                + 2.5 * (ghost_in_w[id] - ghost_out_w[id])
                + role_bias[id]
        };

        let u_max = remaining
            .iter()
            .max_by(|a, b| delta_of(a).total_cmp(&delta_of(b)).then_with(|| b.cmp(a)))
            .unwrap()
            .clone();
        let u_min = remaining
            .iter()
            .min_by(|a, b| delta_of(a).total_cmp(&delta_of(b)).then_with(|| a.cmp(b)))
            .unwrap()
            .clone();

        if delta_of(&u_max).abs() >= delta_of(&u_min).abs() {
            remaining.remove(&u_max);
            left_seq.push(u_max);
        } else {
            remaining.remove(&u_min);
            right_seq.push(u_min);
        }
    }

    right_seq.reverse();
    let mut order = left_seq;
    order.extend(right_seq);
    let pos: HashMap<String, usize> = order
        .iter()
        .enumerate()
        .map(|(i, id)| (id.clone(), i))
        .collect();

    let mut dag_adj: HashMap<String, Vec<String>> = HashMap::new();
    let mut rev_dag_adj: HashMap<String, Vec<String>> = HashMap::new();
    let mut indeg: HashMap<String, usize> = HashMap::new();
    let mut outdeg: HashMap<String, usize> = HashMap::new();
    for id in internal_ids {
        dag_adj.insert(id.clone(), Vec::new());
        rev_dag_adj.insert(id.clone(), Vec::new());
        indeg.insert(id.clone(), 0);
        outdeg.insert(id.clone(), 0);
    }

    let mut has_cycles = false;
    for e in internal_edges {
        if e.from == e.to {
            continue;
        }
        if pos[&e.from] < pos[&e.to] {
            dag_adj.get_mut(&e.from).unwrap().push(e.to.clone());
            rev_dag_adj.get_mut(&e.to).unwrap().push(e.from.clone());
            *indeg.get_mut(&e.to).unwrap() += 1;
            *outdeg.get_mut(&e.from).unwrap() += 1;
        } else {
            has_cycles = true;
        }
    }

    // Forward longest-path ranks on DAG
    let mut r_fwd: HashMap<String, usize> = internal_ids.iter().map(|id| (id.clone(), 0)).collect();
    let mut rem_in = indeg.clone();
    let mut q: VecDeque<String> = order
        .iter()
        .filter(|id| rem_in[*id] == 0)
        .cloned()
        .collect();
    while let Some(u) = q.pop_front() {
        let r = r_fwd[&u];
        for v in &dag_adj[&u] {
            if r_fwd[v] < r + 1 {
                r_fwd.insert(v.clone(), r + 1);
            }
            let d = rem_in.get_mut(v).unwrap();
            *d -= 1;
            if *d == 0 {
                q.push_back(v.clone());
            }
        }
    }
    let max_r = r_fwd.values().copied().max().unwrap_or(0);

    // Backward longest-path to sinks
    let mut dist_to_sink: HashMap<String, usize> =
        internal_ids.iter().map(|id| (id.clone(), 0)).collect();
    let mut rem_out = outdeg.clone();
    let mut bq: VecDeque<String> = order
        .iter()
        .filter(|id| rem_out[*id] == 0)
        .cloned()
        .collect();
    while let Some(v) = bq.pop_front() {
        let d_v = dist_to_sink[&v];
        for u in &rev_dag_adj[&v] {
            if dist_to_sink[u] < d_v + 1 {
                dist_to_sink.insert(u.clone(), d_v + 1);
            }
            let d = rem_out.get_mut(u).unwrap();
            *d -= 1;
            if *d == 0 {
                bq.push_back(u.clone());
            }
        }
    }

    let n = internal_ids.len();
    let is_dense_or_cyclic = has_cycles || internal_edges.len() > n;
    let max_cols = if n <= 4 {
        n
    } else if is_dense_or_cyclic {
        (n as f64).sqrt().round().clamp(3.0, 5.0) as usize
    } else {
        ((n as f64).sqrt().ceil() as usize + 1).clamp(3, 5)
    };

    if max_r < max_cols {
        let mut out_internal_deg: HashMap<String, usize> =
            internal_ids.iter().map(|id| (id.clone(), 0)).collect();
        let mut in_internal_deg: HashMap<String, usize> =
            internal_ids.iter().map(|id| (id.clone(), 0)).collect();
        for e in internal_edges {
            if e.from != e.to {
                *out_internal_deg.get_mut(&e.from).unwrap() += 1;
                *in_internal_deg.get_mut(&e.to).unwrap() += 1;
            }
        }
        for id in internal_ids {
            if ghost_out_w[id] > 0.0 && ghost_in_w[id] == 0.0 && out_internal_deg[id] == 0 && max_r > 0 {
                r_fwd.insert(id.clone(), max_r);
            } else if ghost_in_w[id] > 0.0 && ghost_out_w[id] == 0.0 && in_internal_deg[id] == 0 {
                r_fwd.insert(id.clone(), 0);
            }
        }
        return compact_ranks(internal_ids, r_fwd);
    }

    // Width-balanced column compaction for dense/cyclic scopes
    let mut r_mid: HashMap<String, f64> = HashMap::new();
    for id in internal_ids {
        let mid = if ghost_in_w[id] > 0.0 && ghost_out_w[id] == 0.0 && indeg[id] == 0 {
            0.0
        } else if ghost_out_w[id] > 0.0 && ghost_in_w[id] == 0.0 && outdeg[id] == 0 {
            max_r as f64
        } else {
            let r_bwd = max_r.saturating_sub(dist_to_sink[id]);
            let base = 0.5 * (r_fwd[id] as f64 + r_bwd as f64);
            let ghost_nudge = if ghost_out_w[id] > ghost_in_w[id] {
                0.35
            } else if ghost_in_w[id] > ghost_out_w[id] {
                -0.35
            } else {
                0.0
            };
            base + ghost_nudge
        };
        r_mid.insert(id.clone(), mid);
    }

    let target_cols = max_cols.min(n).max(2);
    let max_per_col = n.div_ceil(target_cols) + 1;

    let mut sorted_ids = internal_ids.to_vec();
    sorted_ids.sort_by(|a, b| {
        r_mid[a]
            .total_cmp(&r_mid[b])
            .then_with(|| pos[a].cmp(&pos[b]))
            .then_with(|| a.cmp(b))
    });

    let mut col_of: HashMap<String, usize> = HashMap::new();
    let mut col_counts = vec![0usize; target_cols];
    let mut remaining_middle = Vec::new();

    for id in &sorted_ids {
        if ghost_in_w[id] > 0.0 && ghost_out_w[id] == 0.0 && col_counts[0] < max_per_col {
            col_of.insert(id.clone(), 0);
            col_counts[0] += 1;
        } else if ghost_out_w[id] > 0.0
            && ghost_in_w[id] == 0.0
            && col_counts[target_cols - 1] < max_per_col
        {
            col_of.insert(id.clone(), target_cols - 1);
            col_counts[target_cols - 1] += 1;
        } else {
            remaining_middle.push(id.clone());
        }
    }

    let rem_len = remaining_middle.len().max(1);
    for (idx, id) in remaining_middle.iter().enumerate() {
        let ideal = (idx * target_cols) / rem_len;
        let chosen = (0..target_cols)
            .filter(|&c| col_counts[c] < max_per_col)
            .min_by_key(|&c| (c.abs_diff(ideal), c))
            .unwrap_or(ideal.min(target_cols - 1));
        col_of.insert(id.clone(), chosen);
        col_counts[chosen] += 1;
    }

    // 3 deterministic passes of local column refinement
    for _pass in 0..3 {
        for id in &sorted_ids {
            let cur_col = col_of[id];
            if col_counts[cur_col] <= 1 {
                continue;
            }
            let score_at = |c: usize, col_map: &HashMap<String, usize>| -> f64 {
                let mut cost = 0.0;
                for e in internal_edges {
                    if e.from == e.to || (e.from != *id && e.to != *id) {
                        continue;
                    }
                    let ca = if e.from == *id { c } else { col_map[&e.from] };
                    let cb = if e.to == *id { c } else { col_map[&e.to] };
                    let w = e.underlying_edge_ids.len().max(1) as f64;
                    let dir_pen = if ca > cb {
                        1.5
                    } else if ca == cb {
                        0.8
                    } else {
                        0.0
                    };
                    cost += w * (ca.abs_diff(cb) as f64 + dir_pen);
                }
                cost += ghost_in_w[id] * (c as f64) * 3.0;
                cost += ghost_out_w[id] * ((target_cols - 1 - c) as f64) * 3.0;
                if is_actor[id] {
                    cost += (c as f64) * 4.0;
                }
                cost
            };

            let mut best_c = cur_col;
            let mut best_cost = score_at(cur_col, &col_of);
            for (cand_c, &count) in col_counts.iter().enumerate().take(target_cols) {
                if cand_c == cur_col || count >= max_per_col {
                    continue;
                }
                let cand_cost = score_at(cand_c, &col_of);
                if cand_cost + 1e-9 < best_cost {
                    best_cost = cand_cost;
                    best_c = cand_c;
                }
            }
            if best_c != cur_col {
                col_counts[cur_col] -= 1;
                col_counts[best_c] += 1;
                col_of.insert(id.clone(), best_c);
            }
        }
    }

    compact_ranks(internal_ids, col_of)
}

fn compact_ranks(
    internal_ids: &[String],
    ranks: HashMap<String, usize>,
) -> (HashMap<String, usize>, usize) {
    let mut used: BTreeSet<usize> = BTreeSet::new();
    for id in internal_ids {
        used.insert(ranks.get(id).copied().unwrap_or(0));
    }
    let remap: HashMap<usize, usize> = used
        .into_iter()
        .enumerate()
        .map(|(new_r, old_r)| (old_r, new_r))
        .collect();
    let mut out = HashMap::new();
    let mut max_r = 0usize;
    for id in internal_ids {
        let r = remap[&ranks.get(id).copied().unwrap_or(0)];
        max_r = max_r.max(r);
        out.insert(id.clone(), r);
    }
    (out, max_r)
}

fn minimize_crossings(
    ghost_in_ids: &mut Vec<String>,
    layers: &mut [Vec<String>],
    ghost_out_ids: &mut Vec<String>,
    edges: &[LiftedEdge],
) {
    let has_in = !ghost_in_ids.is_empty();
    let has_out = !ghost_out_ids.is_empty();
    let mut all_cols: Vec<Vec<String>> = Vec::new();
    if has_in {
        all_cols.push(ghost_in_ids.clone());
    }
    for l in layers.iter() {
        all_cols.push(l.clone());
    }
    if has_out {
        all_cols.push(ghost_out_ids.clone());
    }
    if all_cols.len() <= 1 {
        return;
    }

    let mut col_of: HashMap<String, usize> = HashMap::new();
    for (c, col) in all_cols.iter().enumerate() {
        for id in col {
            col_of.insert(id.clone(), c);
        }
    }

    for _pass in 0..6 {
        // Forward sweep across all columns (including ghosts)
        for c in 1..all_cols.len() {
            barycenter_reorder_col(&mut all_cols, c, c - 1, edges, &col_of);
            adjacent_transpose_col(&mut all_cols, c, edges, &col_of);
        }
        // Backward sweep across all columns (including ghosts)
        for c in (0..all_cols.len() - 1).rev() {
            barycenter_reorder_col(&mut all_cols, c, c + 1, edges, &col_of);
            adjacent_transpose_col(&mut all_cols, c, edges, &col_of);
        }
    }

    let mut idx = 0;
    if has_in {
        *ghost_in_ids = all_cols[idx].clone();
        idx += 1;
    }
    for l in layers.iter_mut() {
        *l = all_cols[idx].clone();
        idx += 1;
    }
    if has_out {
        *ghost_out_ids = all_cols[idx].clone();
    }
}

fn barycenter_reorder_col(
    all_cols: &mut [Vec<String>],
    target_col: usize,
    ref_col: usize,
    edges: &[LiftedEdge],
    col_of: &HashMap<String, usize>,
) {
    if all_cols[target_col].len() <= 1 {
        return;
    }
    let ref_pos: HashMap<&str, usize> = all_cols[ref_col]
        .iter()
        .enumerate()
        .map(|(i, id)| (id.as_str(), i))
        .collect();
    let cur_pos: HashMap<&str, usize> = all_cols[target_col]
        .iter()
        .enumerate()
        .map(|(i, id)| (id.as_str(), i))
        .collect();

    let mut scored: Vec<(f64, usize, String)> = all_cols[target_col]
        .iter()
        .map(|id| {
            let mut sum = 0.0_f64;
            let mut weight_sum = 0.0_f64;
            for e in edges {
                let other = if e.from == *id {
                    &e.to
                } else if e.to == *id {
                    &e.from
                } else {
                    continue;
                };
                if let Some(&p) = ref_pos.get(other.as_str()) {
                    let w = e.underlying_edge_ids.len().max(1) as f64;
                    sum += w * p as f64;
                    weight_sum += w;
                }
            }
            // Fallback: if no direct neighbor in ref_col, look toward any neighbor on ref_col side
            if weight_sum == 0.0 {
                let want_smaller = ref_col < target_col;
                for e in edges {
                    let other = if e.from == *id {
                        &e.to
                    } else if e.to == *id {
                        &e.from
                    } else {
                        continue;
                    };
                    if let Some(&oc) = col_of.get(other) {
                        if (want_smaller && oc < target_col) || (!want_smaller && oc > target_col) {
                            if let Some(p) = all_cols[oc].iter().position(|x| x == other) {
                                let w = e.underlying_edge_ids.len().max(1) as f64;
                                sum += w * p as f64;
                                weight_sum += w;
                            }
                        }
                    }
                }
            }
            let orig = cur_pos.get(id.as_str()).copied().unwrap_or(0);
            let bary = if weight_sum > 0.0 {
                sum / weight_sum
            } else {
                orig as f64
            };
            (bary, orig, id.clone())
        })
        .collect();

    scored.sort_by(|a, b| {
        a.0.total_cmp(&b.0)
            .then_with(|| a.1.cmp(&b.1))
            .then_with(|| a.2.cmp(&b.2))
    });
    all_cols[target_col] = scored.into_iter().map(|(_, _, id)| id).collect();
}

fn adjacent_transpose_col(
    all_cols: &mut [Vec<String>],
    c: usize,
    edges: &[LiftedEdge],
    col_of: &HashMap<String, usize>,
) {
    let n = all_cols[c].len();
    if n <= 1 {
        return;
    }
    let mut improved = true;
    let mut guard = 0;
    while improved && guard < n {
        improved = false;
        guard += 1;
        for i in 0..(n - 1) {
            let before = count_col_crossings(all_cols, c, edges, col_of);
            all_cols[c].swap(i, i + 1);
            let after = count_col_crossings(all_cols, c, edges, col_of);
            if after < before {
                improved = true;
            } else {
                all_cols[c].swap(i, i + 1);
            }
        }
    }
}

fn count_col_crossings(
    all_cols: &[Vec<String>],
    c: usize,
    edges: &[LiftedEdge],
    col_of: &HashMap<String, usize>,
) -> usize {
    let mut total = 0usize;
    if c > 0 {
        total += count_bipartite_crossings(&all_cols[c - 1], &all_cols[c], c - 1, c, edges, col_of);
    }
    if c + 1 < all_cols.len() {
        total += count_bipartite_crossings(&all_cols[c], &all_cols[c + 1], c, c + 1, edges, col_of);
    }
    total
}

fn count_bipartite_crossings(
    left_col: &[String],
    right_col: &[String],
    lc: usize,
    rc: usize,
    edges: &[LiftedEdge],
    col_of: &HashMap<String, usize>,
) -> usize {
    let l_pos: HashMap<&str, usize> = left_col
        .iter()
        .enumerate()
        .map(|(i, id)| (id.as_str(), i))
        .collect();
    let r_pos: HashMap<&str, usize> = right_col
        .iter()
        .enumerate()
        .map(|(i, id)| (id.as_str(), i))
        .collect();

    let mut pairs: Vec<(usize, usize, usize)> = Vec::new();
    for e in edges {
        let (Some(&cf), Some(&ct)) = (col_of.get(&e.from), col_of.get(&e.to)) else {
            continue;
        };
        let w = e.underlying_edge_ids.len().max(1);
        if cf == lc && ct == rc {
            if let (Some(&lp), Some(&rp)) = (l_pos.get(e.from.as_str()), r_pos.get(e.to.as_str())) {
                pairs.push((lp, rp, w));
            }
        } else if cf == rc && ct == lc {
            if let (Some(&lp), Some(&rp)) = (l_pos.get(e.to.as_str()), r_pos.get(e.from.as_str())) {
                pairs.push((lp, rp, w));
            }
        }
    }

    let mut crossings = 0usize;
    for i in 0..pairs.len() {
        for j in (i + 1)..pairs.len() {
            let (l1, r1, w1) = pairs[i];
            let (l2, r2, w2) = pairs[j];
            if (l1 < l2 && r1 > r2) || (l1 > l2 && r1 < r2) {
                crossings += w1 * w2;
            }
        }
    }
    crossings
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum EdgeKind {
    SelfLoop,
    AdjacentForward,
    SkipForward,
    AdjacentReverse,
    LongBack,
    SameCol,
}

#[derive(Clone, Copy)]
struct PortRef {
    edge_idx: usize,
    is_src: bool,
    dir_rank: u8,
}

fn route_edges(
    edges: &[LiftedEdge],
    box_map: &HashMap<String, ScopeNodeLayout>,
) -> Vec<ScopeEdgeLayout> {
    let all_boxes: Vec<&ScopeNodeLayout> = box_map.values().collect();
    let mut kinds = Vec::with_capacity(edges.len());

    // Unified left/right face port lists across Forward, Reverse, and SameCol edges
    let mut right_ports: HashMap<String, Vec<PortRef>> = HashMap::new();
    let mut left_ports: HashMap<String, Vec<PortRef>> = HashMap::new();

    for (idx, e) in edges.iter().enumerate() {
        let (Some(src), Some(dst)) = (box_map.get(&e.from), box_map.get(&e.to)) else {
            kinds.push(EdgeKind::SameCol);
            continue;
        };
        let kind = if src.node_id == dst.node_id {
            EdgeKind::SelfLoop
        } else if src.x + src.width <= dst.x + 1.0 {
            let has_mid = all_boxes.iter().any(|b| {
                b.node_id != src.node_id
                    && b.node_id != dst.node_id
                    && b.x < dst.x - 6.0
                    && b.x + b.width > src.x + src.width + 6.0
            });
            if has_mid {
                EdgeKind::SkipForward
            } else {
                EdgeKind::AdjacentForward
            }
        } else if src.x >= dst.x + dst.width - 1.0 {
            let has_mid = all_boxes.iter().any(|b| {
                b.node_id != src.node_id
                    && b.node_id != dst.node_id
                    && b.x < src.x - 6.0
                    && b.x + b.width > dst.x + dst.width + 6.0
            });
            if has_mid {
                EdgeKind::LongBack
            } else {
                EdgeKind::AdjacentReverse
            }
        } else {
            EdgeKind::SameCol
        };
        kinds.push(kind);

        match kind {
            EdgeKind::AdjacentForward | EdgeKind::SkipForward => {
                right_ports.entry(e.from.clone()).or_default().push(PortRef {
                    edge_idx: idx,
                    is_src: true,
                    dir_rank: 0,
                });
                left_ports.entry(e.to.clone()).or_default().push(PortRef {
                    edge_idx: idx,
                    is_src: false,
                    dir_rank: 0,
                });
            }
            EdgeKind::AdjacentReverse | EdgeKind::LongBack => {
                left_ports.entry(e.from.clone()).or_default().push(PortRef {
                    edge_idx: idx,
                    is_src: true,
                    dir_rank: 1,
                });
                right_ports.entry(e.to.clone()).or_default().push(PortRef {
                    edge_idx: idx,
                    is_src: false,
                    dir_rank: 1,
                });
            }
            EdgeKind::SameCol => {
                right_ports.entry(e.from.clone()).or_default().push(PortRef {
                    edge_idx: idx,
                    is_src: true,
                    dir_rank: 2,
                });
                right_ports.entry(e.to.clone()).or_default().push(PortRef {
                    edge_idx: idx,
                    is_src: false,
                    dir_rank: 2,
                });
            }
            EdgeKind::SelfLoop => {}
        }
    }

    let mut src_port_y: HashMap<usize, f64> = HashMap::new();
    let mut dst_port_y: HashMap<usize, f64> = HashMap::new();

    for (face_map, is_right_face) in [(&mut right_ports, true), (&mut left_ports, false)] {
        for (nid, list) in face_map.iter_mut() {
            let Some(node_box) = box_map.get(nid) else {
                continue;
            };
            list.sort_by(|a, b| {
                let other_id_a = if a.is_src {
                    &edges[a.edge_idx].to
                } else {
                    &edges[a.edge_idx].from
                };
                let other_id_b = if b.is_src {
                    &edges[b.edge_idx].to
                } else {
                    &edges[b.edge_idx].from
                };
                let ya = box_map
                    .get(other_id_a)
                    .map(|d| d.y + d.height / 2.0)
                    .unwrap_or(0.0);
                let yb = box_map
                    .get(other_id_b)
                    .map(|d| d.y + d.height / 2.0)
                    .unwrap_or(0.0);
                let _ = is_right_face;
                ya.total_cmp(&yb)
                    .then_with(|| a.dir_rank.cmp(&b.dir_rank))
                    .then_with(|| edges[a.edge_idx].id.cmp(&edges[b.edge_idx].id))
                    .then_with(|| a.is_src.cmp(&b.is_src))
            });
            let ys = distribute_ports(node_box.y, node_box.height, list.len());
            for (pref, py) in list.iter().zip(ys) {
                if pref.is_src {
                    src_port_y.insert(pref.edge_idx, py);
                } else {
                    dst_port_y.insert(pref.edge_idx, py);
                }
            }
        }
    }

    // Route edges in priority order (SelfLoop -> AdjacentForward -> AdjacentReverse -> SameCol -> SkipForward -> LongBack)
    // so short gutter edges claim straight tracks before long cross-scope buses route through open corridors.
    let mut route_order: Vec<usize> = (0..edges.len()).collect();
    route_order.sort_by_key(|&idx| {
        let prio = match kinds[idx] {
            EdgeKind::SelfLoop => 0,
            EdgeKind::AdjacentForward => 1,
            EdgeKind::AdjacentReverse => 2,
            EdgeKind::SameCol => 3,
            EdgeKind::SkipForward => 4,
            EdgeKind::LongBack => 5,
        };
        (prio, idx)
    });

    let mut placed_vsegs: Vec<(f64, f64, f64)> = Vec::new();
    let mut placed_hsegs: Vec<(f64, f64, f64)> = Vec::new();
    let mut routed_points: Vec<Vec<Point>> = vec![Vec::new(); edges.len()];
    let mut routed_valid = vec![false; edges.len()];

    for &idx in &route_order {
        let e = &edges[idx];
        let (Some(src), Some(dst)) = (box_map.get(&e.from), box_map.get(&e.to)) else {
            continue;
        };
        routed_valid[idx] = true;

        let points = match kinds[idx] {
            EdgeKind::SelfLoop => {
                let cx = src.x + src.width / 2.0;
                let top = src.y;
                vec![
                    Point { x: cx - 20.0, y: top },
                    Point { x: cx - 20.0, y: top - 34.0 },
                    Point { x: cx + 20.0, y: top - 34.0 },
                    Point { x: cx + 20.0, y: top },
                ]
            }
            EdgeKind::AdjacentForward => {
                let x1 = src.x + src.width;
                let x2 = dst.x;
                let y1 = src_port_y
                    .get(&idx)
                    .copied()
                    .unwrap_or(src.y + src.height / 2.0);
                let y2 = dst_port_y
                    .get(&idx)
                    .copied()
                    .unwrap_or(dst.y + dst.height / 2.0);
                route_gutter_pair(
                    x1,
                    x2,
                    y1,
                    y2,
                    right_ports.get(&e.from).map(|v| v.len()).unwrap_or(1)
                        >= left_ports.get(&e.to).map(|v| v.len()).unwrap_or(1),
                    &all_boxes,
                    &src.node_id,
                    &dst.node_id,
                    &mut placed_vsegs,
                    &mut placed_hsegs,
                )
            }
            EdgeKind::AdjacentReverse => {
                let x1 = src.x;
                let x2 = dst.x + dst.width;
                let y1 = src_port_y
                    .get(&idx)
                    .copied()
                    .unwrap_or(src.y + src.height * 0.72);
                let y2 = dst_port_y
                    .get(&idx)
                    .copied()
                    .unwrap_or(dst.y + dst.height * 0.72);
                route_gutter_pair(
                    x1,
                    x2,
                    y1,
                    y2,
                    right_ports.get(&e.to).map(|v| v.len()).unwrap_or(1)
                        >= left_ports.get(&e.from).map(|v| v.len()).unwrap_or(1),
                    &all_boxes,
                    &src.node_id,
                    &dst.node_id,
                    &mut placed_vsegs,
                    &mut placed_hsegs,
                )
            }
            EdgeKind::SameCol => {
                let x1 = src.x + src.width;
                let x2 = dst.x + dst.width;
                let y1 = src_port_y
                    .get(&idx)
                    .copied()
                    .unwrap_or(src.y + src.height / 2.0);
                let y2 = dst_port_y
                    .get(&idx)
                    .copied()
                    .unwrap_or(dst.y + dst.height / 2.0);
                let base_x = x1.max(x2);
                let detour_x = alloc_vert_track(
                    base_x + 28.0,
                    base_x + 260.0,
                    true,
                    y1,
                    y2,
                    &all_boxes,
                    &src.node_id,
                    &dst.node_id,
                    &mut placed_vsegs,
                );
                record_hseg(&mut placed_hsegs, y1, x1, detour_x);
                record_hseg(&mut placed_hsegs, y2, detour_x, x2);
                vec![
                    Point { x: x1, y: y1 },
                    Point { x: detour_x, y: y1 },
                    Point { x: detour_x, y: y2 },
                    Point { x: x2, y: y2 },
                ]
            }
            EdgeKind::SkipForward => {
                let x1 = src.x + src.width;
                let x2 = dst.x;
                let y1 = src_port_y
                    .get(&idx)
                    .copied()
                    .unwrap_or(src.y + src.height / 2.0);
                let y2 = dst_port_y
                    .get(&idx)
                    .copied()
                    .unwrap_or(dst.y + dst.height / 2.0);

                // Check if direct 4-point Manhattan route through an open gap works cleanly
                let mid_x = (x1 + x2) / 2.0;
                let can_straight = (y1 - y2).abs() < 2.0
                    && !horiz_hits_box(&all_boxes, x1, x2, y1, &src.node_id, &dst.node_id)
                    && !horiz_hits_placed(&placed_hsegs, (y1 + y2) / 2.0, x1, x2);
                if can_straight {
                    let avg_y = (y1 + y2) / 2.0;
                    record_hseg(&mut placed_hsegs, avg_y, x1, x2);
                    vec![Point { x: x1, y: avg_y }, Point { x: x2, y: avg_y }]
                } else {
                    let mut direct_pts: Option<Vec<Point>> = None;
                    if !horiz_hits_box(&all_boxes, x1, mid_x, y1, &src.node_id, &dst.node_id)
                        && !horiz_hits_box(&all_boxes, mid_x, x2, y2, &src.node_id, &dst.node_id)
                        && !vert_hits_box(&all_boxes, mid_x, y1, y2, &src.node_id, &dst.node_id)
                    {
                        let bx = alloc_vert_track(
                            (mid_x - 64.0).max(x1 + 18.0),
                            (mid_x + 64.0).min(x2 - 18.0),
                            true,
                            y1,
                            y2,
                            &all_boxes,
                            &src.node_id,
                            &dst.node_id,
                            &mut placed_vsegs,
                        );
                        if !horiz_hits_box(&all_boxes, x1, bx, y1, &src.node_id, &dst.node_id)
                            && !horiz_hits_box(&all_boxes, bx, x2, y2, &src.node_id, &dst.node_id)
                        {
                            record_hseg(&mut placed_hsegs, y1, x1, bx);
                            record_hseg(&mut placed_hsegs, y2, bx, x2);
                            direct_pts = Some(vec![
                                Point { x: x1, y: y1 },
                                Point { x: bx, y: y1 },
                                Point { x: bx, y: y2 },
                                Point { x: x2, y: y2 },
                            ]);
                        }
                    }
                    if let Some(pts) = direct_pts {
                        pts
                    } else {
                        let min_obs_right = all_boxes
                            .iter()
                            .filter(|b| {
                                b.node_id != src.node_id
                                    && b.node_id != dst.node_id
                                    && b.x > x1 + 4.0
                            })
                            .map(|b| b.x)
                            .fold(x2, f64::min);
                        let max_obs_left = all_boxes
                            .iter()
                            .filter(|b| {
                                b.node_id != src.node_id
                                    && b.node_id != dst.node_id
                                    && b.x + b.width < x2 - 4.0
                            })
                            .map(|b| b.x + b.width)
                            .fold(x1, f64::max);
                        route_corridor_bypass(
                            x1,
                            y1,
                            x2,
                            y2,
                            (x1, min_obs_right, true),
                            (max_obs_left, x2, false),
                            &all_boxes,
                            &src.node_id,
                            &dst.node_id,
                            &mut placed_vsegs,
                            &mut placed_hsegs,
                        )
                    }
                }
            }
            EdgeKind::LongBack => {
                let x1 = src.x;
                let x2 = dst.x + dst.width;
                let y1 = src_port_y
                    .get(&idx)
                    .copied()
                    .unwrap_or(src.y + src.height * 0.72);
                let y2 = dst_port_y
                    .get(&idx)
                    .copied()
                    .unwrap_or(dst.y + dst.height * 0.72);

                let max_obs_left = all_boxes
                    .iter()
                    .filter(|b| {
                        b.node_id != src.node_id
                            && b.node_id != dst.node_id
                            && b.x + b.width < x1 - 4.0
                    })
                    .map(|b| b.x + b.width)
                    .fold(x2, f64::max);
                let min_obs_right = all_boxes
                    .iter()
                    .filter(|b| {
                        b.node_id != src.node_id
                            && b.node_id != dst.node_id
                            && b.x > x2 + 4.0
                    })
                    .map(|b| b.x)
                    .fold(x1, f64::min);

                route_corridor_bypass(
                    x1,
                    y1,
                    x2,
                    y2,
                    (max_obs_left, x1, false),
                    (x2, min_obs_right, true),
                    &all_boxes,
                    &src.node_id,
                    &dst.node_id,
                    &mut placed_vsegs,
                    &mut placed_hsegs,
                )
            }
        };

        routed_points[idx] = points;
    }

    // Place edge labels in original edge order, avoiding node boxes and other pills
    let mut used_label_rects: Vec<(f64, f64, f64, f64)> = Vec::new();
    let mut out = Vec::new();
    for (idx, e) in edges.iter().enumerate() {
        if !routed_valid[idx] {
            continue;
        }
        let label = e.merged_label();
        let points = std::mem::take(&mut routed_points[idx]);
        let label_pos = place_edge_label(
            &points,
            &label,
            e.underlying_edge_ids.len(),
            &all_boxes,
            &mut used_label_rects,
        );
        out.push(ScopeEdgeLayout {
            id: e.id.clone(),
            from: e.from.clone(),
            to: e.to.clone(),
            underlying_edge_ids: e.underlying_edge_ids.clone(),
            label,
            protocol: e.protocol.clone(),
            r#async: if e.r#async { Some(true) } else { None },
            points,
            label_pos,
        });
    }

    out
}

#[allow(clippy::too_many_arguments)]
fn route_gutter_pair(
    x1: f64,
    x2: f64,
    y1: f64,
    y2: f64,
    prefer_left: bool,
    all_boxes: &[&ScopeNodeLayout],
    src_id: &str,
    dst_id: &str,
    placed_vsegs: &mut Vec<(f64, f64, f64)>,
    placed_hsegs: &mut Vec<(f64, f64, f64)>,
) -> Vec<Point> {
    let gx_left = x1.min(x2);
    let gx_right = x1.max(x2);
    let avg_y = (y1 + y2) / 2.0;

    if (y1 - y2).abs() < 2.0
        && !horiz_hits_box(all_boxes, gx_left, gx_right, avg_y, src_id, dst_id)
        && !horiz_hits_placed(placed_hsegs, avg_y, gx_left, gx_right)
    {
        record_hseg(placed_hsegs, avg_y, gx_left, gx_right);
        return vec![Point { x: x1, y: avg_y }, Point { x: x2, y: avg_y }];
    }

    let bend_x = alloc_vert_track(
        gx_left,
        gx_right,
        prefer_left,
        y1,
        y2,
        all_boxes,
        src_id,
        dst_id,
        placed_vsegs,
    );
    record_hseg(placed_hsegs, y1, x1, bend_x);
    record_hseg(placed_hsegs, y2, bend_x, x2);
    vec![
        Point { x: x1, y: y1 },
        Point { x: bend_x, y: y1 },
        Point { x: bend_x, y: y2 },
        Point { x: x2, y: y2 },
    ]
}

#[allow(clippy::too_many_arguments)]
fn route_corridor_bypass(
    x1: f64,
    y1: f64,
    x2: f64,
    y2: f64,
    stub1_span: (f64, f64, bool),
    stub2_span: (f64, f64, bool),
    all_boxes: &[&ScopeNodeLayout],
    src_id: &str,
    dst_id: &str,
    placed_vsegs: &mut Vec<(f64, f64, f64)>,
    placed_hsegs: &mut Vec<(f64, f64, f64)>,
) -> Vec<Point> {
    let span_lo = x1.min(x2);
    let span_hi = x1.max(x2);
    let lane_y = alloc_horiz_corridor(
        span_lo,
        span_hi,
        y1,
        y2,
        all_boxes,
        src_id,
        dst_id,
        placed_hsegs,
    );

    let stub_x1 = alloc_vert_track(
        stub1_span.0,
        stub1_span.1,
        stub1_span.2,
        y1,
        lane_y,
        all_boxes,
        src_id,
        dst_id,
        placed_vsegs,
    );
    let stub_x2 = alloc_vert_track(
        stub2_span.0,
        stub2_span.1,
        stub2_span.2,
        lane_y,
        y2,
        all_boxes,
        src_id,
        dst_id,
        placed_vsegs,
    );

    record_hseg(placed_hsegs, y1, x1, stub_x1);
    record_hseg(placed_hsegs, lane_y, stub_x1, stub_x2);
    record_hseg(placed_hsegs, y2, stub_x2, x2);

    vec![
        Point { x: x1, y: y1 },
        Point { x: stub_x1, y: y1 },
        Point { x: stub_x1, y: lane_y },
        Point { x: stub_x2, y: lane_y },
        Point { x: stub_x2, y: y2 },
        Point { x: x2, y: y2 },
    ]
}

#[allow(clippy::too_many_arguments)]
fn alloc_vert_track(
    gx_left: f64,
    gx_right: f64,
    prefer_left: bool,
    y_a: f64,
    y_b: f64,
    all_boxes: &[&ScopeNodeLayout],
    src_id: &str,
    dst_id: &str,
    placed_vsegs: &mut Vec<(f64, f64, f64)>,
) -> f64 {
    let min_y = y_a.min(y_b);
    let max_y = y_a.max(y_b);
    let lo = gx_left + 18.0;
    let hi = gx_right - 18.0;

    if lo > hi {
        let mid = (gx_left + gx_right) / 2.0;
        placed_vsegs.push((mid, min_y, max_y));
        return mid;
    }

    for (step, min_sep) in [(16.0_f64, 12.0_f64), (8.0_f64, 7.0_f64)] {
        let mut x = if prefer_left {
            (gx_left + 26.0).min(hi)
        } else {
            (gx_right - 26.0).max(lo)
        };
        let mut candidates = Vec::new();
        while x >= lo - 0.5 && x <= hi + 0.5 {
            candidates.push(x.clamp(lo, hi));
            x += if prefer_left { step } else { -step };
        }
        for cx in candidates {
            if vert_hits_box(all_boxes, cx, y_a, y_b, src_id, dst_id) {
                continue;
            }
            let collides = placed_vsegs.iter().any(|&(vx, vy1, vy2)| {
                (vx - cx).abs() < min_sep && !(max_y + 6.0 < vy1 || min_y - 6.0 > vy2)
            });
            if !collides {
                placed_vsegs.push((cx, min_y, max_y));
                return cx;
            }
        }
    }

    // Fallback: pick candidate minimizing box & segment overlap
    let mut best_x = (lo + hi) / 2.0;
    let mut best_score = f64::INFINITY;
    let mut x = lo;
    while x <= hi + 0.5 {
        let cx = x.clamp(lo, hi);
        let box_pen = if vert_hits_box(all_boxes, cx, y_a, y_b, src_id, dst_id) {
            10000.0
        } else {
            0.0
        };
        let seg_pen: f64 = placed_vsegs
            .iter()
            .filter(|&&(vx, vy1, vy2)| {
                (vx - cx).abs() < 8.0 && !(max_y + 4.0 < vy1 || min_y - 4.0 > vy2)
            })
            .map(|&(vx, vy1, vy2)| {
                let ov_y = (max_y.min(vy2) - min_y.max(vy1)).max(1.0);
                (8.0 - (vx - cx).abs()) * ov_y
            })
            .sum();
        let score = box_pen + seg_pen;
        if score < best_score {
            best_score = score;
            best_x = cx;
        }
        x += 8.0;
    }

    placed_vsegs.push((best_x, min_y, max_y));
    best_x
}

#[allow(clippy::too_many_arguments)]
fn alloc_horiz_corridor(
    span_lo: f64,
    span_hi: f64,
    y1: f64,
    y2: f64,
    all_boxes: &[&ScopeNodeLayout],
    src_id: &str,
    dst_id: &str,
    placed_hsegs: &[(f64, f64, f64)],
) -> f64 {
    let mut intervals: Vec<(f64, f64)> = all_boxes
        .iter()
        .filter(|b| {
            b.node_id != src_id
                && b.node_id != dst_id
                && b.x < span_hi - 6.0
                && b.x + b.width > span_lo + 6.0
        })
        .map(|b| (b.y - 12.0, b.y + b.height + 12.0))
        .collect();

    if intervals.is_empty() {
        let target_y = (y1 + y2) / 2.0;
        let mut cands = vec![target_y];
        for k in 1..=8 {
            cands.push(target_y - k as f64 * 16.0);
            cands.push(target_y + k as f64 * 16.0);
        }
        for cy in cands {
            if !horiz_hits_box(all_boxes, span_lo, span_hi, cy, src_id, dst_id)
                && !horiz_hits_placed(placed_hsegs, cy, span_lo, span_hi)
            {
                return cy;
            }
        }
        return target_y;
    }

    intervals.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.total_cmp(&b.1)));
    let mut merged: Vec<(f64, f64)> = Vec::new();
    for (s, e) in intervals {
        if let Some(last) = merged.last_mut() {
            if s <= last.1 {
                last.1 = last.1.max(e);
                continue;
            }
        }
        merged.push((s, e));
    }

    let min_obs_y = merged.first().map(|x| x.0 + 12.0).unwrap_or(y1.min(y2));
    let max_obs_y = merged.last().map(|x| x.1 - 12.0).unwrap_or(y1.max(y2));

    let mut cands: Vec<(f64, bool)> = Vec::new();
    for pair in merged.windows(2) {
        let gap_start = pair[0].1;
        let gap_end = pair[1].0;
        if gap_end - gap_start >= 16.0 {
            let center = (gap_start + gap_end) / 2.0;
            cands.push((center, true));
            for offset in [18.0, -18.0, 36.0, -36.0] {
                let cy = center + offset;
                if cy >= gap_start + 6.0 && cy <= gap_end - 6.0 {
                    cands.push((cy, true));
                }
            }
        }
    }
    for k in 0..10 {
        cands.push((min_obs_y - 26.0 - k as f64 * 20.0, false));
        cands.push((max_obs_y + 26.0 + k as f64 * 20.0, false));
    }

    let mid_y = (y1 + y2) / 2.0;
    cands.sort_by(|a, b| {
        let sa = (a.0 - mid_y).abs() + if a.1 { 0.0 } else { 40.0 };
        let sb = (b.0 - mid_y).abs() + if b.1 { 0.0 } else { 40.0 };
        sa.total_cmp(&sb)
    });

    for &(cy, _) in &cands {
        if !horiz_hits_box(all_boxes, span_lo, span_hi, cy, src_id, dst_id)
            && !horiz_hits_placed(placed_hsegs, cy, span_lo, span_hi)
        {
            return cy;
        }
    }

    cands.first().map(|x| x.0).unwrap_or(max_obs_y + 26.0)
}

fn horiz_hits_placed(placed_hsegs: &[(f64, f64, f64)], y: f64, x_a: f64, x_b: f64) -> bool {
    let min_x = x_a.min(x_b);
    let max_x = x_a.max(x_b);
    placed_hsegs.iter().any(|&(hy, hx1, hx2)| {
        (hy - y).abs() < 14.0 && !(max_x + 6.0 < hx1 || min_x - 6.0 > hx2)
    })
}

fn record_hseg(placed_hsegs: &mut Vec<(f64, f64, f64)>, y: f64, x_a: f64, x_b: f64) {
    let lo = x_a.min(x_b);
    let hi = x_a.max(x_b);
    if hi - lo > 1.0 {
        placed_hsegs.push((y, lo, hi));
    }
}

fn place_edge_label(
    points: &[Point],
    label: &str,
    underlying_count: usize,
    all_boxes: &[&ScopeNodeLayout],
    used_label_rects: &mut Vec<(f64, f64, f64, f64)>,
) -> Point {
    let pill_w = estimate_pill_width(label, underlying_count);
    let half_w = pill_w / 2.0 + 4.0;
    let half_h = PILL_HALF_H;

    let mut h_segs: Vec<(f64, f64, f64)> = Vec::new();
    let mut v_segs: Vec<(f64, f64, f64)> = Vec::new();
    let mut longest_seg: Option<(Point, Point, f64)> = None;
    for pair in points.windows(2) {
        let len = (pair[0].x - pair[1].x).hypot(pair[0].y - pair[1].y);
        if longest_seg.as_ref().map(|x| len > x.2).unwrap_or(true) {
            longest_seg = Some((pair[0], pair[1], len));
        }
        if (pair[0].y - pair[1].y).abs() < 1.0 {
            let x1 = pair[0].x.min(pair[1].x);
            let x2 = pair[0].x.max(pair[1].x);
            if x2 - x1 >= 36.0 {
                h_segs.push((x1, x2, pair[0].y));
            }
        } else if (pair[0].x - pair[1].x).abs() < 1.0 {
            let y1 = pair[0].y.min(pair[1].y);
            let y2 = pair[0].y.max(pair[1].y);
            if y2 - y1 >= 24.0 {
                v_segs.push((pair[0].x, y1, y2));
            }
        }
    }
    h_segs.sort_by(|a, b| (b.1 - b.0).total_cmp(&(a.1 - a.0)));
    v_segs.sort_by(|a, b| (b.2 - b.1).total_cmp(&(a.2 - a.1)));

    let primary_center = h_segs
        .first()
        .map(|&(x1, x2, y)| Point {
            x: (x1 + x2) / 2.0,
            y,
        })
        .or_else(|| {
            longest_seg.map(|(a, b, _)| Point {
                x: (a.x + b.x) / 2.0,
                y: (a.y + b.y) / 2.0,
            })
        })
        .unwrap_or(Point { x: 0.0, y: 0.0 });

    let mut candidates: Vec<(f64, f64)> = Vec::new();
    for &(seg_x1, seg_x2, seg_y) in &h_segs {
        let mid_x = (seg_x1 + seg_x2) / 2.0;
        let lo_x = (seg_x1 + 10.0).min(mid_x);
        let hi_x = (seg_x2 - 10.0).max(mid_x);
        for off in [0.0, 20.0, -20.0, 40.0, -40.0, 60.0, -60.0, 84.0, -84.0, 110.0, -110.0] {
            candidates.push(((mid_x + off).clamp(lo_x, hi_x), seg_y));
        }
    }
    for &(vx, vy1, vy2) in &v_segs {
        let mid_y = (vy1 + vy2) / 2.0;
        for dy in [0.0, 24.0, -24.0, 48.0, -48.0] {
            let cy = (mid_y + dy).clamp(vy1 + 8.0, vy2 - 8.0);
            candidates.push((vx, cy));
            candidates.push((vx + half_w + 6.0, cy));
            candidates.push((vx - half_w - 6.0, cy));
        }
    }
    for &(seg_x1, seg_x2, seg_y) in &h_segs {
        let mid_x = (seg_x1 + seg_x2) / 2.0;
        let lo_x = (seg_x1 + 10.0).min(mid_x);
        let hi_x = (seg_x2 - 10.0).max(mid_x);
        for dy in [16.0, -16.0, 28.0, -28.0] {
            for dx in [0.0, 28.0, -28.0] {
                candidates.push(((mid_x + dx).clamp(lo_x, hi_x), seg_y + dy));
            }
        }
    }
    if candidates.is_empty() {
        candidates.push((primary_center.x, primary_center.y));
        for dy in [18.0, -18.0, 32.0, -32.0] {
            candidates.push((primary_center.x, primary_center.y + dy));
        }
    }

    let mut best_pos = primary_center;
    let mut best_score = f64::INFINITY;
    for (cx, cy) in candidates {
        let mut box_overlap = 0.0_f64;
        for b in all_boxes {
            let ix = ((cx + half_w).min(b.x + b.width + 6.0) - (cx - half_w).max(b.x - 6.0)).max(0.0);
            let iy = ((cy + half_h).min(b.y + b.height + 6.0) - (cy - half_h).max(b.y - 6.0)).max(0.0);
            box_overlap += ix * iy;
        }
        let mut pill_overlap = 0.0_f64;
        for &(ux, uy, uhw, uhh) in used_label_rects.iter() {
            let ix = ((cx + half_w).min(ux + uhw) - (cx - half_w).max(ux - uhw)).max(0.0);
            let iy = ((cy + half_h).min(uy + uhh) - (cy - half_h).max(uy - uhh)).max(0.0);
            pill_overlap += ix * iy;
        }

        if box_overlap == 0.0 && pill_overlap == 0.0 {
            used_label_rects.push((cx, cy, half_w, half_h));
            return Point { x: cx, y: cy };
        }
        let dist = (cx - primary_center.x).hypot(cy - primary_center.y);
        let score = 100.0 * box_overlap + pill_overlap + 0.001 * dist;
        if score < best_score {
            best_score = score;
            best_pos = Point { x: cx, y: cy };
        }
    }

    used_label_rects.push((best_pos.x, best_pos.y, half_w, half_h));
    best_pos
}

fn distribute_ports(start_y: f64, height: f64, count: usize) -> Vec<f64> {
    if count == 0 {
        return Vec::new();
    }
    if count == 1 {
        return vec![start_y + height / 2.0];
    }
    let pad = 18.0_f64.min(height * 0.22);
    let top = start_y + pad;
    let bot = start_y + height - pad;
    let span = (bot - top).max(1.0);
    (0..count)
        .map(|i| top + span * (i as f64) / ((count - 1) as f64))
        .collect()
}

fn horiz_hits_box(
    boxes: &[&ScopeNodeLayout],
    x_a: f64,
    x_b: f64,
    y: f64,
    src_id: &str,
    dst_id: &str,
) -> bool {
    let min_x = x_a.min(x_b);
    let max_x = x_a.max(x_b);
    let pad = 12.0;
    boxes.iter().any(|b| {
        b.node_id != src_id
            && b.node_id != dst_id
            && max_x > b.x - pad
            && min_x < b.x + b.width + pad
            && y > b.y - pad
            && y < b.y + b.height + pad
    })
}

fn vert_hits_box(
    boxes: &[&ScopeNodeLayout],
    x: f64,
    y_a: f64,
    y_b: f64,
    src_id: &str,
    dst_id: &str,
) -> bool {
    let min_y = y_a.min(y_b);
    let max_y = y_a.max(y_b);
    let pad = 12.0;
    boxes.iter().any(|b| {
        b.node_id != src_id
            && b.node_id != dst_id
            && x > b.x - pad
            && x < b.x + b.width + pad
            && max_y > b.y - pad
            && min_y < b.y + b.height + pad
    })
}
