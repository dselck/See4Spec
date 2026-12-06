import type {
  CompiledGraph,
  GraphEdge,
  NodeId,
  Point,
  ScopeEdgeLayout,
  ScopeLayout,
  ScopeNodeLayout,
} from "../model/types.ts";

const CARD_WIDTH = 240;
const BASE_CARD_HEIGHT = 96;
const H_GAP = 224;
const V_GAP = 50;
const PADDING = 48;

function estimateNodeHeight(graph: CompiledGraph, id: NodeId): number {
  const node = graph.nodes[id];
  if (!node) return BASE_CARD_HEIGHT;
  let h = BASE_CARD_HEIGHT;
  if (node.summary) {
    const lines = Math.min(3, Math.ceil(node.summary.length / 32));
    h += lines * 15;
  }
  if (node.tech.length > 0) {
    h += 24;
  }
  return h;
}

function distributePorts(startY: number, height: number, count: number): number[] {
  if (count <= 0) return [];
  if (count === 1) return [startY + height / 2];
  const pad = Math.min(20, height * 0.22);
  const top = startY + pad;
  const bot = startY + height - pad;
  const span = Math.max(1, bot - top);
  const out: number[] = [];
  for (let i = 0; i < count; i++) {
    out.push(top + (span * i) / (count - 1));
  }
  return out;
}

export interface EdgeRouteInput {
  id: string;
  from: string;
  to: string;
  underlyingEdgeIds: string[];
  label: string;
  protocol?: string;
  async?: boolean;
}

/**
 * Shared orthogonal Manhattan port router used by dynamic filters and drag-mode re-routing.
 */
export function routeScopeEdges(
  edges: EdgeRouteInput[],
  nodeLayouts: ScopeNodeLayout[],
): ScopeEdgeLayout[] {
  const boxMap = new Map<NodeId, ScopeNodeLayout>();
  let maxBoxY = 0;
  for (const b of nodeLayouts) {
    boxMap.set(b.nodeId, b);
    if (b.y + b.height > maxBoxY) maxBoxY = b.y + b.height;
  }

  const outForward = new Map<string, number[]>();
  const inForward = new Map<string, number[]>();
  edges.forEach((e, idx) => {
    const src = boxMap.get(e.from);
    const dst = boxMap.get(e.to);
    if (!src || !dst) return;
    if (src.nodeId !== dst.nodeId && src.x + src.width <= dst.x + 1) {
      if (!outForward.has(e.from)) outForward.set(e.from, []);
      outForward.get(e.from)!.push(idx);
      if (!inForward.has(e.to)) inForward.set(e.to, []);
      inForward.get(e.to)!.push(idx);
    }
  });

  const srcPortY = new Map<number, number>();
  for (const [nid, indices] of outForward.entries()) {
    const src = boxMap.get(nid)!;
    indices.sort((a, b) => {
      const da = boxMap.get(edges[a].to)!;
      const db = boxMap.get(edges[b].to)!;
      return (
        da.y +
        da.height / 2 -
        (db.y + db.height / 2) ||
        edges[a].id.localeCompare(edges[b].id)
      );
    });
    const ys = distributePorts(src.y, src.height, indices.length);
    indices.forEach((ei, k) => srcPortY.set(ei, ys[k]));
  }

  const dstPortY = new Map<number, number>();
  for (const [nid, indices] of inForward.entries()) {
    const dst = boxMap.get(nid)!;
    indices.sort((a, b) => {
      const sa = boxMap.get(edges[a].from)!;
      const sb = boxMap.get(edges[b].from)!;
      return (
        sa.y +
        sa.height / 2 -
        (sb.y + sb.height / 2) ||
        edges[a].id.localeCompare(edges[b].id)
      );
    });
    const ys = distributePorts(dst.y, dst.height, indices.length);
    indices.forEach((ei, k) => dstPortY.set(ei, ys[k]));
  }

  const edgeLayouts: ScopeEdgeLayout[] = [];
  let backSlot = 0;
  let sameColSlot = 0;
  const usedLabels: Array<{ x: number; y: number }> = [];

  edges.forEach((e, idx) => {
    const src = boxMap.get(e.from);
    const dst = boxMap.get(e.to);
    if (!src || !dst) return;

    let points: Point[];
    let labelPos: Point;

    if (src.nodeId === dst.nodeId) {
      const cx = src.x + src.width / 2;
      const top = src.y;
      points = [
        { x: cx - 20, y: top },
        { x: cx - 20, y: top - 34 },
        { x: cx + 20, y: top - 34 },
        { x: cx + 20, y: top },
      ];
      labelPos = { x: cx, y: top - 34 };
    } else if (src.x + src.width <= dst.x + 1) {
      const x1 = src.x + src.width;
      const x2 = dst.x;
      const y1 = srcPortY.get(idx) ?? src.y + src.height / 2;
      const y2 = dstPortY.get(idx) ?? dst.y + dst.height / 2;
      const srcCount = outForward.get(e.from)?.length ?? 1;
      const dstCount = inForward.get(e.to)?.length ?? 1;
      const outSlot = outForward.get(e.from)?.indexOf(idx) ?? 0;
      const inSlot = inForward.get(e.to)?.indexOf(idx) ?? 0;
      const midX = (x1 + x2) / 2;

      if (Math.abs(y1 - y2) < 2) {
        const y = (y1 + y2) / 2;
        points = [
          { x: x1, y },
          { x: x2, y },
        ];
        labelPos = { x: midX, y };
      } else {
        let bendX = midX;
        if (dstCount > srcCount) {
          bendX = Math.max(x1 + 110, Math.min(x2 - 22, x2 - 30 - inSlot * 14));
        } else if (srcCount > dstCount) {
          bendX = Math.min(x2 - 110, Math.max(x1 + 22, x1 + 30 + outSlot * 14));
        } else {
          const stagger = (outSlot - (srcCount - 1) / 2) * 16;
          bendX = Math.max(x1 + 24, Math.min(x2 - 24, midX + stagger));
        }
        points = [
          { x: x1, y: y1 },
          { x: bendX, y: y1 },
          { x: bendX, y: y2 },
          { x: x2, y: y2 },
        ];
        labelPos =
          Math.abs(bendX - x1) >= Math.abs(x2 - bendX)
            ? { x: (x1 + bendX) / 2, y: y1 }
            : { x: (bendX + x2) / 2, y: y2 };
      }
    } else if (src.x >= dst.x + dst.width - 1) {
      const slot = backSlot++;
      const x1 = src.x;
      const y1 = src.y + src.height * 0.72;
      const x2 = dst.x + dst.width;
      const y2 = dst.y + dst.height * 0.72;
      const stub = 28 + slot * 12;
      const clearY = maxBoxY + 30 + slot * 28;
      points = [
        { x: x1, y: y1 },
        { x: x1 - stub, y: y1 },
        { x: x1 - stub, y: clearY },
        { x: x2 + stub, y: clearY },
        { x: x2 + stub, y: y2 },
        { x: x2, y: y2 },
      ];
      labelPos = { x: (x1 - stub + x2 + stub) / 2, y: clearY };
    } else {
      const slot = sameColSlot++;
      const x1 = src.x + src.width;
      const y1 = src.y + src.height / 2;
      const x2 = dst.x + dst.width;
      const y2 = dst.y + dst.height / 2;
      const detourX = Math.max(x1, x2) + 46 + slot * 24;
      points = [
        { x: x1, y: y1 },
        { x: detourX, y: y1 },
        { x: detourX, y: y2 },
        { x: x2, y: y2 },
      ];
      labelPos = { x: detourX, y: (y1 + y2) / 2 };
    }

    let attempts = 0;
    while (
      attempts < 6 &&
      usedLabels.some(
        (u) => Math.abs(u.x - labelPos.x) < 120 && Math.abs(u.y - labelPos.y) < 22,
      )
    ) {
      const dir = attempts % 2 === 0 ? 1 : -1;
      labelPos = {
        ...labelPos,
        x: labelPos.x + dir * ((Math.floor(attempts / 2) + 1) * 26),
      };
      attempts++;
    }
    usedLabels.push(labelPos);

    edgeLayouts.push({
      id: e.id,
      from: e.from,
      to: e.to,
      underlyingEdgeIds: e.underlyingEdgeIds,
      label: e.label,
      protocol: e.protocol,
      async: e.async,
      points,
      labelPos,
    });
  });

  return edgeLayouts;
}

/**
 * Lightweight client-side layered layout used ONLY when dynamic visualization
 * filters or blast-radius focus create an ad-hoc subset of nodes/edges.
 */
export function computeFilteredLayout(
  graph: CompiledGraph,
  nodeIds: Set<NodeId>,
  edges: GraphEdge[],
): ScopeLayout {
  const ids = Array.from(nodeIds).sort();
  if (ids.length === 0) {
    return {
      scopeId: "__filtered__",
      bounds: { width: 400, height: 240 },
      nodes: [],
      edges: [],
    };
  }

  const adj = new Map<NodeId, NodeId[]>();
  const indeg = new Map<NodeId, number>();
  for (const id of ids) {
    adj.set(id, []);
    indeg.set(id, 0);
  }
  for (const e of edges) {
    if (e.from !== e.to && nodeIds.has(e.from) && nodeIds.has(e.to)) {
      adj.get(e.from)!.push(e.to);
      indeg.set(e.to, (indeg.get(e.to) ?? 0) + 1);
    }
  }

  const state = new Map<NodeId, 0 | 1 | 2>();
  const dagAdj = new Map<NodeId, NodeId[]>();
  const dagIndeg = new Map<NodeId, number>();
  for (const id of ids) {
    state.set(id, 0);
    dagAdj.set(id, []);
    dagIndeg.set(id, 0);
  }
  const dfs = (u: NodeId) => {
    state.set(u, 1);
    for (const v of adj.get(u) ?? []) {
      const s = state.get(v) ?? 0;
      if (s === 0) {
        dagAdj.get(u)!.push(v);
        dagIndeg.set(v, (dagIndeg.get(v) ?? 0) + 1);
        dfs(v);
      } else if (s === 2) {
        dagAdj.get(u)!.push(v);
        dagIndeg.set(v, (dagIndeg.get(v) ?? 0) + 1);
      }
    }
    state.set(u, 2);
  };
  for (const id of ids) {
    if (state.get(id) === 0) dfs(id);
  }

  const rank = new Map<NodeId, number>();
  for (const id of ids) rank.set(id, 0);
  const queue: NodeId[] = ids.filter((id) => (dagIndeg.get(id) ?? 0) === 0);
  let head = 0;
  while (head < queue.length) {
    const u = queue[head++];
    const r = rank.get(u) ?? 0;
    for (const v of dagAdj.get(u) ?? []) {
      if ((rank.get(v) ?? 0) < r + 1) {
        rank.set(v, r + 1);
      }
      const nextIn = (dagIndeg.get(v) ?? 1) - 1;
      dagIndeg.set(v, nextIn);
      if (nextIn === 0) queue.push(v);
    }
  }

  let maxRank = 0;
  const layers = new Map<number, NodeId[]>();
  for (const id of ids) {
    const r = rank.get(id) ?? 0;
    if (r > maxRank) maxRank = r;
    if (!layers.has(r)) layers.set(r, []);
    layers.get(r)!.push(id);
  }

  for (let pass = 0; pass < 2; pass++) {
    for (let r = 1; r <= maxRank; r++) {
      const layer = layers.get(r) ?? [];
      const prev = layers.get(r - 1) ?? [];
      const pos = new Map<NodeId, number>();
      prev.forEach((id, i) => pos.set(id, i));
      layer.sort((a, b) => {
        const avg = (target: NodeId) => {
          const parents = edges
            .filter((e) => e.to === target && pos.has(e.from))
            .map((e) => pos.get(e.from)!);
          if (parents.length === 0) return Number.MAX_SAFE_INTEGER;
          return parents.reduce((s, v) => s + v, 0) / parents.length;
        };
        return avg(a) - avg(b) || a.localeCompare(b);
      });
    }
  }

  const heights = new Map<NodeId, number>();
  let maxColHeight = 0;
  for (let r = 0; r <= maxRank; r++) {
    const col = layers.get(r) ?? [];
    let colH = 0;
    col.forEach((id, idx) => {
      const h = estimateNodeHeight(graph, id);
      heights.set(id, h);
      colH += h + (idx > 0 ? V_GAP : 0);
    });
    if (colH > maxColHeight) maxColHeight = colH;
  }

  const nodeLayouts: ScopeNodeLayout[] = [];
  for (let r = 0; r <= maxRank; r++) {
    const col = layers.get(r) ?? [];
    let colH = 0;
    col.forEach((id, idx) => {
      colH += (heights.get(id) ?? BASE_CARD_HEIGHT) + (idx > 0 ? V_GAP : 0);
    });
    let y = PADDING + (maxColHeight - colH) / 2;
    const x = PADDING + r * (CARD_WIDTH + H_GAP);
    for (const id of col) {
      const height = heights.get(id) ?? BASE_CARD_HEIGHT;
      const layout: ScopeNodeLayout = {
        nodeId: id,
        role: "internal",
        x,
        y,
        width: CARD_WIDTH,
        height,
      };
      nodeLayouts.push(layout);
      y += height + V_GAP;
    }
  }

  let maxBoxY = 0;
  for (const b of nodeLayouts) {
    if (b.y + b.height > maxBoxY) maxBoxY = b.y + b.height;
  }

  const edgeLayouts = routeScopeEdges(
    edges.map((e) => ({
      id: `filtered:${e.id}`,
      from: e.from,
      to: e.to,
      underlyingEdgeIds: [e.id],
      label: e.label,
      protocol: e.protocol,
      async: e.async,
    })),
    nodeLayouts,
  );

  const width = PADDING * 2 + (maxRank + 1) * CARD_WIDTH + maxRank * H_GAP;
  const height = PADDING * 2 + Math.max(maxColHeight, maxBoxY - PADDING + 40);

  return {
    scopeId: "__filtered__",
    bounds: { width: Math.max(420, width), height: Math.max(260, height) },
    nodes: nodeLayouts,
    edges: edgeLayouts,
  };
}
