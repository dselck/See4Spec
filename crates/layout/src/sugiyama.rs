use crate::lifting::{build_lifted_scope_graph, LiftedEdge};
use crate::metrics::{measure_node, GHOST_HEIGHT, GHOST_WIDTH};
use crate::overrides::{LayoutOverrides, ScopeLayoutOverride};
use see4spec_core::ir::{
    Bounds, CompiledGraph, FrameRect, Point, ScopeEdgeLayout, ScopeLayout, ScopeNodeLayout,
    ScopeNodeRole,
};
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};

const OUTER_PAD: f64 = 48.0;
const FRAME_PAD_X: f64 = 40.0;
const FRAME_PAD_TOP: f64 = 54.0;
const FRAME_PAD_BOTTOM: f64 = 40.0;
const GHOST_GAP_X: f64 = 248.0;
const H_GAP: f64 = 256.0;
const V_GAP: f64 = 54.0;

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

    // Internal-only edges for Sugiyama ranking
    let internal_edges: Vec<&LiftedEdge> = lifted
        .edges
        .iter()
        .filter(|e| lifted.internal_nodes.contains(&e.from) && lifted.internal_nodes.contains(&e.to))
        .collect();

    let is_edgeless_grid = internal_edges.is_empty() && internal_ids.len() > 3;
    let layers: Vec<Vec<String>> = if is_edgeless_grid {
        let num_cols = (internal_ids.len() as f64).sqrt().ceil().clamp(2.0, 4.0) as usize;
        let mut grid = vec![Vec::new(); num_cols];
        for (idx, id) in internal_ids.iter().enumerate() {
            grid[idx % num_cols].push(id.clone());
        }
        grid
    } else {
        let (ranks, max_rank) = assign_ranks(&internal_ids, &internal_edges);
        let mut l = vec![Vec::new(); max_rank + 1];
        for id in &internal_ids {
            let r = ranks.get(id).copied().unwrap_or(0);
            l[r].push(id.clone());
        }
        // Multi-pass barycenter crossing minimization (4 sweeps)
        minimize_crossings(&mut l, &internal_edges);
        l
    };

    let effective_h_gap = if is_edgeless_grid { 40.0 } else { H_GAP };
    let effective_v_gap = if is_edgeless_grid { 32.0 } else { V_GAP };

    // Measure internal cards and compute column widths/heights
    let mut sizes: HashMap<String, (f64, f64)> = HashMap::new();
    for id in &internal_ids {
        let sz = graph
            .nodes
            .get(id)
            .map(|n| measure_node(n, ScopeNodeRole::Internal))
            .unwrap_or((240.0, 100.0));
        sizes.insert(id.clone(), sz);
    }

    let mut col_widths = vec![0.0_f64; layers.len()];
    let mut col_heights = vec![0.0_f64; layers.len()];
    for (r, col) in layers.iter().enumerate() {
        let mut w_max = 0.0_f64;
        let mut h_sum = 0.0_f64;
        for (i, id) in col.iter().enumerate() {
            let (w, h) = sizes[id];
            w_max = w_max.max(w);
            h_sum += h + if i > 0 { effective_v_gap } else { 0.0 };
        }
        col_widths[r] = w_max;
        col_heights[r] = h_sum;
    }

    let internal_w: f64 = col_widths.iter().sum::<f64>()
        + if layers.len() > 1 {
            (layers.len() - 1) as f64 * effective_h_gap
        } else {
            0.0
        };
    let max_internal_h = col_heights.iter().copied().fold(0.0_f64, f64::max);

    let ghost_in_ids: Vec<String> = lifted.ghost_in_nodes.iter().cloned().collect();
    let ghost_out_ids: Vec<String> = lifted.ghost_out_nodes.iter().cloned().collect();

    let ghost_in_h = stack_height(ghost_in_ids.len(), GHOST_HEIGHT, V_GAP * 0.75);
    let ghost_out_h = stack_height(ghost_out_ids.len(), GHOST_HEIGHT, V_GAP * 0.75);

    let has_frame = scope_id != "root";
    let frame_inner_top = if has_frame { FRAME_PAD_TOP } else { 0.0 };
    let frame_inner_side = if has_frame { FRAME_PAD_X } else { 0.0 };
    let frame_inner_bottom = if has_frame { FRAME_PAD_BOTTOM } else { 0.0 };

    let frame_w = internal_w + frame_inner_side * 2.0;
    let frame_h = max_internal_h + frame_inner_top + frame_inner_bottom;
    let total_content_h = frame_h.max(ghost_in_h).max(ghost_out_h);

    let mut x_cursor = OUTER_PAD;
    let mut node_layouts = Vec::new();
    let mut box_map: HashMap<String, ScopeNodeLayout> = HashMap::new();

    // Zone 1: Inbound Ghosts
    if !ghost_in_ids.is_empty() {
        let mut gy = OUTER_PAD + (total_content_h - ghost_in_h) / 2.0;
        for gid in &ghost_in_ids {
            let layout = ScopeNodeLayout {
                node_id: gid.clone(),
                role: ScopeNodeRole::GhostIn,
                x: x_cursor,
                y: gy,
                width: GHOST_WIDTH,
                height: GHOST_HEIGHT,
            };
            box_map.insert(gid.clone(), layout.clone());
            node_layouts.push(layout);
            gy += GHOST_HEIGHT + V_GAP * 0.75;
        }
        x_cursor += GHOST_WIDTH + GHOST_GAP_X;
    }

    // Zone 2: Internal Frame + Sugiyama DAG
    let frame_x = x_cursor;
    let frame_y = OUTER_PAD + (total_content_h - frame_h) / 2.0;
    let mut col_x = frame_x + frame_inner_side;
    for (r, col) in layers.iter().enumerate() {
        let mut cy = frame_y + frame_inner_top + (max_internal_h - col_heights[r]) / 2.0;
        for id in col {
            let (w, h) = sizes[id];
            let layout = ScopeNodeLayout {
                node_id: id.clone(),
                role: ScopeNodeRole::Internal,
                x: col_x + (col_widths[r] - w) / 2.0,
                y: cy,
                width: w,
                height: h,
            };
            box_map.insert(id.clone(), layout.clone());
            node_layouts.push(layout);
            cy += h + effective_v_gap;
        }
        col_x += col_widths[r] + effective_h_gap;
    }
    x_cursor += frame_w;

    // Zone 3: Outbound Ghosts
    if !ghost_out_ids.is_empty() {
        x_cursor += GHOST_GAP_X;
        let mut gy = OUTER_PAD + (total_content_h - ghost_out_h) / 2.0;
        for gid in &ghost_out_ids {
            let layout = ScopeNodeLayout {
                node_id: gid.clone(),
                role: ScopeNodeRole::GhostOut,
                x: x_cursor,
                y: gy,
                width: GHOST_WIDTH,
                height: GHOST_HEIGHT,
            };
            box_map.insert(gid.clone(), layout.clone());
            node_layouts.push(layout);
            gy += GHOST_HEIGHT + V_GAP * 0.75;
        }
        x_cursor += GHOST_WIDTH;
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

    let edge_layouts = route_edges(&lifted.edges, &box_map);

    let frame = if has_frame {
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
        if any_internal {
            Some(FrameRect {
                x: min_x - FRAME_PAD_X,
                y: min_y - FRAME_PAD_TOP,
                width: (max_x - min_x) + FRAME_PAD_X * 2.0,
                height: (max_y - min_y) + FRAME_PAD_TOP + FRAME_PAD_BOTTOM,
            })
        } else {
            Some(FrameRect {
                x: frame_x,
                y: frame_y,
                width: frame_w,
                height: frame_h,
            })
        }
    } else {
        None
    };

    let mut max_right = x_cursor;
    let mut max_bottom = OUTER_PAD + total_content_h;
    for sn in &node_layouts {
        max_right = max_right.max(sn.x + sn.width);
        max_bottom = max_bottom.max(sn.y + sn.height);
    }
    if let Some(ref f) = frame {
        max_right = max_right.max(f.x + f.width);
        max_bottom = max_bottom.max(f.y + f.height);
    }
    for el in &edge_layouts {
        for p in &el.points {
            max_right = max_right.max(p.x);
            max_bottom = max_bottom.max(p.y);
        }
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

fn stack_height(count: usize, item_h: f64, gap: f64) -> f64 {
    if count == 0 {
        0.0
    } else {
        count as f64 * item_h + (count - 1) as f64 * gap
    }
}

fn assign_ranks(ids: &[String], edges: &[&LiftedEdge]) -> (HashMap<String, usize>, usize) {
    let mut adj: HashMap<&str, Vec<&str>> = HashMap::new();
    for id in ids {
        adj.insert(id.as_str(), Vec::new());
    }
    for e in edges {
        if e.from != e.to {
            if let Some(list) = adj.get_mut(e.from.as_str()) {
                list.push(e.to.as_str());
            }
        }
    }

    // DFS cycle breaking
    let mut state: HashMap<&str, u8> = HashMap::new();
    let mut dag_adj: HashMap<&str, Vec<&str>> = HashMap::new();
    let mut indeg: HashMap<&str, usize> = HashMap::new();
    for id in ids {
        state.insert(id.as_str(), 0);
        dag_adj.insert(id.as_str(), Vec::new());
        indeg.insert(id.as_str(), 0);
    }

    fn dfs<'a>(
        u: &'a str,
        adj: &HashMap<&'a str, Vec<&'a str>>,
        state: &mut HashMap<&'a str, u8>,
        dag_adj: &mut HashMap<&'a str, Vec<&'a str>>,
        indeg: &mut HashMap<&'a str, usize>,
    ) {
        state.insert(u, 1);
        if let Some(neighbors) = adj.get(u) {
            for &v in neighbors {
                let s = state.get(v).copied().unwrap_or(0);
                if s == 0 {
                    dag_adj.get_mut(u).unwrap().push(v);
                    *indeg.get_mut(v).unwrap() += 1;
                    dfs(v, adj, state, dag_adj, indeg);
                } else if s == 2 {
                    dag_adj.get_mut(u).unwrap().push(v);
                    *indeg.get_mut(v).unwrap() += 1;
                }
            }
        }
        state.insert(u, 2);
    }

    for id in ids {
        if state[id.as_str()] == 0 {
            dfs(id.as_str(), &adj, &mut state, &mut dag_adj, &mut indeg);
        }
    }

    let mut ranks: HashMap<String, usize> = ids.iter().map(|id| (id.clone(), 0)).collect();
    let mut q: VecDeque<&str> = ids
        .iter()
        .map(|s| s.as_str())
        .filter(|id| indeg[id] == 0)
        .collect();

    while let Some(u) = q.pop_front() {
        let r = ranks[u];
        for &v in &dag_adj[u] {
            let next_r = r + 1;
            if ranks[v] < next_r {
                ranks.insert(v.to_string(), next_r);
            }
            let d = indeg.get_mut(v).unwrap();
            *d -= 1;
            if *d == 0 {
                q.push_back(v);
            }
        }
    }

    let max_rank = ranks.values().copied().max().unwrap_or(0);
    (ranks, max_rank)
}

fn minimize_crossings(layers: &mut [Vec<String>], edges: &[&LiftedEdge]) {
    if layers.len() <= 1 {
        return;
    }
    for _pass in 0..4 {
        // Forward sweep
        for r in 1..layers.len() {
            let prev_pos: HashMap<&str, usize> = layers[r - 1]
                .iter()
                .enumerate()
                .map(|(i, id)| (id.as_str(), i))
                .collect();
            let mut scored: Vec<(f64, String)> = layers[r]
                .iter()
                .map(|id| {
                    let sum_and_count = edges
                        .iter()
                        .filter(|e| e.to == *id)
                        .filter_map(|e| prev_pos.get(e.from.as_str()))
                        .fold((0.0_f64, 0usize), |(s, c), &p| (s + p as f64, c + 1));
                    let bary = if sum_and_count.1 > 0 {
                        sum_and_count.0 / sum_and_count.1 as f64
                    } else {
                        f64::MAX
                    };
                    (bary, id.clone())
                })
                .collect();
            scored.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
            layers[r] = scored.into_iter().map(|(_, id)| id).collect();
        }
        // Backward sweep
        for r in (0..layers.len() - 1).rev() {
            let next_pos: HashMap<&str, usize> = layers[r + 1]
                .iter()
                .enumerate()
                .map(|(i, id)| (id.as_str(), i))
                .collect();
            let mut scored: Vec<(f64, String)> = layers[r]
                .iter()
                .map(|id| {
                    let sum_and_count = edges
                        .iter()
                        .filter(|e| e.from == *id)
                        .filter_map(|e| next_pos.get(e.to.as_str()))
                        .fold((0.0_f64, 0usize), |(s, c), &p| (s + p as f64, c + 1));
                    let bary = if sum_and_count.1 > 0 {
                        sum_and_count.0 / sum_and_count.1 as f64
                    } else {
                        f64::MAX
                    };
                    (bary, id.clone())
                })
                .collect();
            scored.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
            layers[r] = scored.into_iter().map(|(_, id)| id).collect();
        }
    }
}

fn route_edges(
    edges: &[LiftedEdge],
    box_map: &HashMap<String, ScopeNodeLayout>,
) -> Vec<ScopeEdgeLayout> {
    // Partition forward edges so we can distribute ports along right/left card faces
    let mut out_forward: HashMap<String, Vec<usize>> = HashMap::new();
    let mut in_forward: HashMap<String, Vec<usize>> = HashMap::new();

    for (idx, e) in edges.iter().enumerate() {
        let (Some(src), Some(dst)) = (box_map.get(&e.from), box_map.get(&e.to)) else {
            continue;
        };
        if src.node_id != dst.node_id && src.x + src.width <= dst.x + 1.0 {
            out_forward.entry(e.from.clone()).or_default().push(idx);
            in_forward.entry(e.to.clone()).or_default().push(idx);
        }
    }

    // Sort outgoing forward edges by target center Y, incoming by source center Y
    let mut src_port_y: HashMap<usize, f64> = HashMap::new();
    for (nid, indices) in &mut out_forward {
        let Some(src) = box_map.get(nid) else {
            continue;
        };
        indices.sort_by(|&a, &b| {
            let ya = box_map
                .get(&edges[a].to)
                .map(|d| d.y + d.height / 2.0)
                .unwrap_or(0.0);
            let yb = box_map
                .get(&edges[b].to)
                .map(|d| d.y + d.height / 2.0)
                .unwrap_or(0.0);
            ya.total_cmp(&yb).then_with(|| edges[a].id.cmp(&edges[b].id))
        });
        let ys = distribute_ports(src.y, src.height, indices.len());
        for (&edge_idx, py) in indices.iter().zip(ys) {
            src_port_y.insert(edge_idx, py);
        }
    }

    let mut dst_port_y: HashMap<usize, f64> = HashMap::new();
    for (nid, indices) in &mut in_forward {
        let Some(dst) = box_map.get(nid) else {
            continue;
        };
        indices.sort_by(|&a, &b| {
            let ya = box_map
                .get(&edges[a].from)
                .map(|s| s.y + s.height / 2.0)
                .unwrap_or(0.0);
            let yb = box_map
                .get(&edges[b].from)
                .map(|s| s.y + s.height / 2.0)
                .unwrap_or(0.0);
            ya.total_cmp(&yb).then_with(|| edges[a].id.cmp(&edges[b].id))
        });
        let ys = distribute_ports(dst.y, dst.height, indices.len());
        for (&edge_idx, py) in indices.iter().zip(ys) {
            dst_port_y.insert(edge_idx, py);
        }
    }

    let all_boxes: Vec<&ScopeNodeLayout> = box_map.values().collect();
    let global_min_y = all_boxes
        .iter()
        .map(|b| b.y)
        .fold(f64::INFINITY, f64::min);
    let global_max_y = all_boxes
        .iter()
        .map(|b| b.y + b.height)
        .fold(0.0_f64, f64::max);

    let mut out = Vec::new();
    let mut bypass_top_count = 0usize;
    let mut bypass_bot_count = 0usize;
    let mut back_count = 0usize;
    let mut same_col_count = 0usize;
    let mut used_label_boxes: Vec<(f64, f64)> = Vec::new();

    for (idx, e) in edges.iter().enumerate() {
        let (Some(src), Some(dst)) = (box_map.get(&e.from), box_map.get(&e.to)) else {
            continue;
        };

        let (points, mut label_pos) = if src.node_id == dst.node_id {
            // Self-loop: clean orthogonal top bracket
            let cx = src.x + src.width / 2.0;
            let top = src.y;
            let pts = vec![
                Point { x: cx - 20.0, y: top },
                Point {
                    x: cx - 20.0,
                    y: top - 34.0,
                },
                Point {
                    x: cx + 20.0,
                    y: top - 34.0,
                },
                Point { x: cx + 20.0, y: top },
            ];
            (pts, Point { x: cx, y: top - 34.0 })
        } else if src.x + src.width <= dst.x + 1.0 {
            // Forward orthogonal Manhattan route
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

            let src_out_count = out_forward.get(&e.from).map(|v| v.len()).unwrap_or(1);
            let dst_in_count = in_forward.get(&e.to).map(|v| v.len()).unwrap_or(1);
            let out_slot = out_forward
                .get(&e.from)
                .and_then(|v| v.iter().position(|&i| i == idx))
                .unwrap_or(0);
            let in_slot = in_forward
                .get(&e.to)
                .and_then(|v| v.iter().position(|&i| i == idx))
                .unwrap_or(0);

            let span_x = x2 - x1;
            let mid_x = (x1 + x2) / 2.0;

            let bend_x = if dst_in_count > src_out_count {
                // Fan-in: keep vertical bend near destination so longer leg exits source cleanly
                let right_margin = (26.0 + (in_slot as f64) * 12.0).min(64.0);
                (x2 - right_margin).clamp(x1 + 184.0_f64.min(span_x * 0.72), x2 - 22.0)
            } else if src_out_count > dst_in_count {
                // Fan-out: keep vertical bend near source so longer leg enters destination cleanly
                let left_margin = (26.0 + (out_slot as f64) * 12.0).min(64.0);
                (x1 + left_margin).clamp(x1 + 22.0, x2 - 184.0_f64.min(span_x * 0.72))
            } else {
                let stagger = (out_slot as f64 - (src_out_count as f64 - 1.0) / 2.0) * 16.0;
                (mid_x + stagger).clamp(x1 + 24.0, x2 - 24.0)
            };

            let straight_clear = (y1 - y2).abs() < 2.0
                && !horiz_hits_box(&all_boxes, x1, x2, y1, &src.node_id, &dst.node_id);

            if straight_clear {
                let avg_y = (y1 + y2) / 2.0;
                (
                    vec![Point { x: x1, y: avg_y }, Point { x: x2, y: avg_y }],
                    Point { x: mid_x, y: avg_y },
                )
            } else {
                let direct_blocked = horiz_hits_box(
                    &all_boxes,
                    x1,
                    bend_x,
                    y1,
                    &src.node_id,
                    &dst.node_id,
                ) || horiz_hits_box(
                    &all_boxes,
                    bend_x,
                    x2,
                    y2,
                    &src.node_id,
                    &dst.node_id,
                ) || vert_hits_box(&all_boxes, bend_x, y1, y2, &src.node_id, &dst.node_id);

                if !direct_blocked {
                    let pts = vec![
                        Point { x: x1, y: y1 },
                        Point { x: bend_x, y: y1 },
                        Point { x: bend_x, y: y2 },
                        Point { x: x2, y: y2 },
                    ];
                    let leg1 = (bend_x - x1).abs();
                    let leg2 = (x2 - bend_x).abs();
                    let lbl = if leg1 >= leg2 {
                        Point {
                            x: (x1 + bend_x) / 2.0,
                            y: y1,
                        }
                    } else {
                        Point {
                            x: (bend_x + x2) / 2.0,
                            y: y2,
                        }
                    };
                    (pts, lbl)
                } else {
                    // Skip-column obstruction: clean 6-point bypass above or below blockers
                    let go_above = (y1 + y2) / 2.0 <= (global_min_y + global_max_y) / 2.0;
                    let clear_y = if go_above {
                        let slot = bypass_top_count;
                        bypass_top_count += 1;
                        (global_min_y - 26.0) - slot as f64 * 26.0
                    } else {
                        let slot = bypass_bot_count;
                        bypass_bot_count += 1;
                        (global_max_y + 26.0) + slot as f64 * 26.0
                    };
                    let stub_x1 = x1 + 26.0 + (out_slot as f64) * 10.0;
                    let stub_x2 = x2 - 26.0 - (in_slot as f64) * 10.0;
                    let pts = vec![
                        Point { x: x1, y: y1 },
                        Point { x: stub_x1, y: y1 },
                        Point { x: stub_x1, y: clear_y },
                        Point { x: stub_x2, y: clear_y },
                        Point { x: stub_x2, y: y2 },
                        Point { x: x2, y: y2 },
                    ];
                    (
                        pts,
                        Point {
                            x: (stub_x1 + stub_x2) / 2.0,
                            y: clear_y,
                        },
                    )
                }
            }
        } else if src.x >= dst.x + dst.width - 1.0 {
            // Back-edge: clean orthogonal bottom loop below cards
            let slot = back_count;
            back_count += 1;
            let x1 = src.x;
            let y1 = src.y + src.height * 0.72;
            let x2 = dst.x + dst.width;
            let y2 = dst.y + dst.height * 0.72;
            let stub = 28.0 + (slot as f64) * 12.0;
            let clear_y = global_max_y + 30.0 + (slot as f64) * 28.0;
            let pts = vec![
                Point { x: x1, y: y1 },
                Point { x: x1 - stub, y: y1 },
                Point {
                    x: x1 - stub,
                    y: clear_y,
                },
                Point {
                    x: x2 + stub,
                    y: clear_y,
                },
                Point { x: x2 + stub, y: y2 },
                Point { x: x2, y: y2 },
            ];
            (
                pts,
                Point {
                    x: (x1 - stub + x2 + stub) / 2.0,
                    y: clear_y,
                },
            )
        } else {
            // Same column: right-side orthogonal U-bracket
            let slot = same_col_count;
            same_col_count += 1;
            let x1 = src.x + src.width;
            let y1 = src.y + src.height / 2.0;
            let x2 = dst.x + dst.width;
            let y2 = dst.y + dst.height / 2.0;
            let detour_x = x1.max(x2) + 46.0 + (slot as f64) * 24.0;
            let pts = vec![
                Point { x: x1, y: y1 },
                Point { x: detour_x, y: y1 },
                Point { x: detour_x, y: y2 },
                Point { x: x2, y: y2 },
            ];
            (
                pts,
                Point {
                    x: detour_x,
                    y: (y1 + y2) / 2.0,
                },
            )
        };

        // Light label-on-wire de-collision along horizontal direction (or minimal vertical)
        let mut attempts = 0;
        let mut seen_x: BTreeSet<i32> = BTreeSet::new();
        while attempts < 6
            && used_label_boxes
                .iter()
                .any(|(ux, uy)| (ux - label_pos.x).abs() < 126.0 && (uy - label_pos.y).abs() < 22.0)
        {
            let dir = if attempts % 2 == 0 { 1.0 } else { -1.0 };
            let step = ((attempts / 2) + 1) as f64 * 28.0;
            let cand_x = label_pos.x + dir * step;
            let key = cand_x.round() as i32;
            if seen_x.insert(key) {
                label_pos.x = cand_x;
            }
            attempts += 1;
        }
        used_label_boxes.push((label_pos.x, label_pos.y));

        out.push(ScopeEdgeLayout {
            id: e.id.clone(),
            from: e.from.clone(),
            to: e.to.clone(),
            underlying_edge_ids: e.underlying_edge_ids.clone(),
            label: e.merged_label(),
            protocol: e.protocol.clone(),
            r#async: if e.r#async { Some(true) } else { None },
            points,
            label_pos,
        });
    }

    out
}

fn distribute_ports(start_y: f64, height: f64, count: usize) -> Vec<f64> {
    if count == 0 {
        return Vec::new();
    }
    if count == 1 {
        return vec![start_y + height / 2.0];
    }
    let pad = 20.0_f64.min(height * 0.22);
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
