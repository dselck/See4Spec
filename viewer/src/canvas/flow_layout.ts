import type {
  CompiledGraph,
  GraphFlow,
  NodeId,
  ScopeLayout,
  ScopeNodeLayout,
} from "../model/types.ts";
import { getNodeHierarchyPath, isAncestorOrSelf } from "../state/store.ts";
import { type EdgeRouteInput, routeScopeEdges } from "./filter_layout.ts";
import { formatEdgePillText } from "./renderer.ts";

const CARD_WIDTH = 248;
const BASE_CARD_HEIGHT = 96;
const H_GAP = 300;
const V_GAP = 72;
const PADDING = 64;
const PILL_HALF_H = 14;

export interface FlowGroupFrame {
  parentId: NodeId;
  title: string;
  subtitle: string;
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface FlowMapLayout extends ScopeLayout {
  groups: FlowGroupFrame[];
  nodeBreadcrumbs: Record<NodeId, string>;
}

export function isFlowMapLayout(layout: ScopeLayout): layout is FlowMapLayout {
  return (
    "groups" in layout &&
    Array.isArray((layout as FlowMapLayout).groups) &&
    "nodeBreadcrumbs" in layout
  );
}

function estimateFlowCardHeight(
  graph: CompiledGraph,
  id: NodeId,
  hasBreadcrumb: boolean,
): number {
  const node = graph.nodes[id];
  if (!node) return BASE_CARD_HEIGHT;
  let h = BASE_CARD_HEIGHT;
  if (hasBreadcrumb) {
    h += 14;
  }
  if (node.summary) {
    const lines = Math.min(2, Math.ceil(node.summary.length / 32));
    h += lines * 15;
  }
  if (node.tech.length > 0) {
    h += 24;
  }
  return h;
}

function canReach(
  adj: Map<NodeId, Set<NodeId>>,
  start: NodeId,
  target: NodeId,
): boolean {
  if (start === target) return true;
  const visited = new Set<NodeId>([start]);
  const queue: NodeId[] = [start];
  let head = 0;
  while (head < queue.length) {
    const curr = queue[head++];
    for (const next of adj.get(curr) ?? []) {
      if (next === target) return true;
      if (!visited.has(next)) {
        visited.add(next);
        queue.push(next);
      }
    }
  }
  return false;
}

function rectsOverlap(
  ax: number,
  ay: number,
  aw: number,
  ah: number,
  bx: number,
  by: number,
  bw: number,
  bh: number,
  pad = 0,
): boolean {
  return (
    ax - pad < bx + bw &&
    ax + aw + pad > bx &&
    ay - pad < by + bh &&
    ay + ah + pad > by
  );
}

/**
 * Computes an unfolded left-to-right Flow Map layout across all C4 hierarchy depths
 * for a given flow, preserving parent context frames and distinct numbered step wires.
 */
export function computeFlowMapLayout(
  graph: CompiledGraph,
  flow: GraphFlow,
): FlowMapLayout {
  const participantIds: NodeId[] = [];
  const firstSeenStep = new Map<NodeId, number>();

  const registerParticipant = (id: NodeId, stepIdx: number) => {
    if (!graph.nodes[id]) return;
    if (!firstSeenStep.has(id)) {
      firstSeenStep.set(id, stepIdx);
      participantIds.push(id);
    }
  };

  flow.steps.forEach((step, idx) => {
    registerParticipant(step.from, idx);
    registerParticipant(step.to, idx);
  });

  if (participantIds.length === 0) {
    return {
      scopeId: `__flow__:${flow.id}`,
      bounds: { width: 420, height: 260 },
      nodes: [],
      edges: [],
      groups: [],
      nodeBreadcrumbs: {},
    };
  }

  // Build forward narrative DAG in step order; skip edges that would create a cycle
  const dagAdj = new Map<NodeId, Set<NodeId>>();
  const dagIndeg = new Map<NodeId, number>();
  for (const id of participantIds) {
    dagAdj.set(id, new Set());
    dagIndeg.set(id, 0);
  }

  for (const step of flow.steps) {
    if (
      step.from === step.to ||
      !dagAdj.has(step.from) ||
      !dagAdj.has(step.to)
    ) {
      continue;
    }
    const edgesFrom = dagAdj.get(step.from)!;
    if (edgesFrom.has(step.to)) continue;
    if (canReach(dagAdj, step.to, step.from)) {
      continue;
    }
    edgesFrom.add(step.to);
    dagIndeg.set(step.to, (dagIndeg.get(step.to) ?? 0) + 1);
  }

  // Longest-path topological ranking
  const rank = new Map<NodeId, number>();
  for (const id of participantIds) rank.set(id, 0);
  const queue = participantIds.filter((id) => (dagIndeg.get(id) ?? 0) === 0);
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
  for (const id of participantIds) {
    const r = rank.get(id) ?? 0;
    if (r > maxRank) maxRank = r;
    let col = layers.get(r);
    if (!col) {
      col = [];
      layers.set(r, col);
    }
    col.push(id);
  }

  // Earliest step seen per parent key so siblings stay vertically clustered
  const parentEarliestStep = new Map<string, number>();
  for (const id of participantIds) {
    const pKey = graph.nodes[id]?.parent ?? id;
    const seen = firstSeenStep.get(id) ?? 0;
    const prev = parentEarliestStep.get(pKey);
    if (prev === undefined || seen < prev) {
      parentEarliestStep.set(pKey, seen);
    }
  }

  for (let r = 0; r <= maxRank; r++) {
    const col = layers.get(r);
    if (!col) continue;
    col.sort((a, b) => {
      const pa = graph.nodes[a]?.parent ?? "";
      const pb = graph.nodes[b]?.parent ?? "";
      const pea = parentEarliestStep.get(pa || a) ?? 0;
      const peb = parentEarliestStep.get(pb || b) ?? 0;
      return (
        pea - peb ||
        pa.localeCompare(pb) ||
        (firstSeenStep.get(a) ?? 0) - (firstSeenStep.get(b) ?? 0) ||
        a.localeCompare(b)
      );
    });
  }

  const nodeBreadcrumbs: Record<NodeId, string> = {};
  const heights = new Map<NodeId, number>();
  let maxColHeight = 0;

  for (let r = 0; r <= maxRank; r++) {
    const col = layers.get(r) ?? [];
    let colH = 0;
    col.forEach((id, idx) => {
      const crumb = getNodeHierarchyPath(graph, id).join(" › ");
      if (crumb) nodeBreadcrumbs[id] = crumb;
      const h = estimateFlowCardHeight(graph, id, Boolean(crumb));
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
      nodeLayouts.push({
        nodeId: id,
        role: "internal",
        x,
        y,
        width: CARD_WIDTH,
        height,
      });
      y += height + V_GAP;
    }
  }

  const participantSet = new Set(participantIds);
  const edgeInputs: EdgeRouteInput[] = [];
  flow.steps.forEach((step, idx) => {
    if (!participantSet.has(step.from) || !participantSet.has(step.to)) return;
    const underlying = step.edgeId ? graph.edges[step.edgeId] : undefined;
    edgeInputs.push({
      id: `flow-step:${idx}`,
      from: step.from,
      to: step.to,
      underlyingEdgeIds: step.edgeId ? [step.edgeId] : [],
      label: step.label,
      protocol: underlying?.protocol,
      async: step.async ?? underlying?.async,
    });
  });

  const edgeLayouts = routeScopeEdges(edgeInputs, nodeLayouts);

  // Compute non-overlapping parent group frames (innermost ancestors first so outer frames expand cleanly)
  const ancestorMembers = new Map<NodeId, ScopeNodeLayout[]>();
  for (const nl of nodeLayouts) {
    let curr = graph.nodes[nl.nodeId]?.parent ?? null;
    const visited = new Set<NodeId>();
    while (curr && !visited.has(curr)) {
      visited.add(curr);
      if (!participantSet.has(curr) && graph.nodes[curr]) {
        let list = ancestorMembers.get(curr);
        if (!list) {
          list = [];
          ancestorMembers.set(curr, list);
        }
        list.push(nl);
      }
      curr = graph.nodes[curr]?.parent ?? null;
    }
  }

  const depthOf = (id: NodeId): number => getNodeHierarchyPath(graph, id).length;
  const candidateParents = Array.from(ancestorMembers.entries())
    .filter(([, members]) => members.length >= 2)
    .sort((a, b) => depthOf(b[0]) - depthOf(a[0]) || a[0].localeCompare(b[0]));

  const groups: FlowGroupFrame[] = [];
  for (const [parentId, members] of candidateParents) {
    const parentNode = graph.nodes[parentId];
    if (!parentNode) continue;

    let minX = Infinity;
    let minY = Infinity;
    let maxX = -Infinity;
    let maxY = -Infinity;

    for (const m of members) {
      if (m.x < minX) minX = m.x;
      if (m.y < minY) minY = m.y;
      if (m.x + m.width > maxX) maxX = m.x + m.width;
      if (m.y + m.height > maxY) maxY = m.y + m.height;
    }

    // Include any already-accepted inner frames belonging to descendants of parentId
    for (const inner of groups) {
      if (isAncestorOrSelf(graph, parentId, inner.parentId)) {
        if (inner.x < minX) minX = inner.x;
        if (inner.y < minY) minY = inner.y;
        if (inner.x + inner.width > maxX) maxX = inner.x + inner.width;
        if (inner.y + inner.height > maxY) maxY = inner.y + inner.height;
      }
    }

    const fx = minX - 22;
    const fy = minY - 38;
    const fw = maxX - minX + 44;
    const fh = maxY - minY + 58;

    const memberIds = new Set(members.map((m) => m.nodeId));
    const hitsNonMember = nodeLayouts.some(
      (nl) =>
        !memberIds.has(nl.nodeId) &&
        rectsOverlap(fx, fy, fw, fh, nl.x, nl.y, nl.width, nl.height, 8),
    );
    if (hitsNonMember) continue;

    groups.push({
      parentId,
      title: parentNode.name,
      subtitle: parentNode.kind.toUpperCase(),
      x: fx,
      y: fy,
      width: fw,
      height: fh,
    });
  }

  // Sort largest area first so outer frames paint beneath inner frames
  groups.sort((a, b) => b.width * b.height - a.width * a.height);

  // Normalize all coordinates so everything sits cleanly inside >= PADDING
  let minX = Infinity;
  let minY = Infinity;
  let maxRight = 0;
  let maxBottom = 0;

  const expandBounds = (x1: number, y1: number, x2: number, y2: number) => {
    if (x1 < minX) minX = x1;
    if (y1 < minY) minY = y1;
    if (x2 > maxRight) maxRight = x2;
    if (y2 > maxBottom) maxBottom = y2;
  };

  for (const n of nodeLayouts) {
    expandBounds(n.x, n.y, n.x + n.width, n.y + n.height);
  }
  for (const g of groups) {
    expandBounds(g.x, g.y, g.x + g.width, g.y + g.height);
  }
  for (const e of edgeLayouts) {
    for (const p of e.points) {
      expandBounds(p.x, p.y, p.x, p.y);
    }
    const display = formatEdgePillText(e.label, e.underlyingEdgeIds.length);
    const hw = Math.max(58, display.length * 6.3 + 48) / 2;
    expandBounds(
      e.labelPos.x - hw,
      e.labelPos.y - PILL_HALF_H,
      e.labelPos.x + hw,
      e.labelPos.y + PILL_HALF_H,
    );
  }

  const dx = Number.isFinite(minX) ? Math.max(0, PADDING - minX) : 0;
  const dy = Number.isFinite(minY) ? Math.max(0, PADDING - minY) : 0;
  if (dx > 0 || dy > 0) {
    for (const n of nodeLayouts) {
      n.x += dx;
      n.y += dy;
    }
    for (const g of groups) {
      g.x += dx;
      g.y += dy;
    }
    for (const e of edgeLayouts) {
      for (const p of e.points) {
        p.x += dx;
        p.y += dy;
      }
      e.labelPos.x += dx;
      e.labelPos.y += dy;
    }
    maxRight += dx;
    maxBottom += dy;
  }

  return {
    scopeId: `__flow__:${flow.id}`,
    bounds: {
      width: Math.max(420, maxRight + PADDING),
      height: Math.max(260, maxBottom + PADDING),
    },
    nodes: nodeLayouts,
    edges: edgeLayouts,
    groups,
    nodeBreadcrumbs,
  };
}
