import type {
  CompiledGraph,
  FlowStep,
  GraphEdge,
  GraphFlow,
  GraphNode,
  GraphSpec,
  NodeId,
  NodeKind,
  ScopeEdgeLayout,
  ScopeId,
  ScopeLayout,
  ScopeNodeLayout,
  ThemeName,
  VerificationRollup,
} from "../model/types.ts";

export interface NodePositionOverride {
  x: number;
  y: number;
}

export interface LayoutOverridesPayload {
  v: 1;
  scopes: Record<ScopeId, { nodes: Record<NodeId, NodePositionOverride> }>;
}

export type VerifyFilter = "all" | "failing" | "untraced" | "passed";
export type EdgeLabelMode = "auto" | "always" | "hover";

export type Selection =
  | { type: "node"; id: string; highlightSpecId?: string }
  | { type: "edge"; id: string; highlightSpecId?: string; underlyingEdgeIds?: string[] }
  | { type: "flow"; id: string; highlightSpecId?: string }
  | null;

export interface FilterState {
  tags: string[];
  kinds: NodeKind[];
  verify: VerifyFilter;
  focusNodeId: string | null;
  focusHops: 1 | 2;
  changesOnly: boolean;
}

export type FlowViewMode = "walkthrough" | "map";
export type FlowSpeed = 0.75 | 1 | 1.5 | 2;

export interface FlowPlaybackState {
  activeFlowId: string | null;
  stepIndex: number;
  playing: boolean;
  mode: FlowViewMode;
  autoFollow: boolean;
  speed: FlowSpeed;
  returnScopeId: ScopeId | null;
}

export interface ViewerState {
  scopeId: ScopeId;
  selection: Selection;
  filters: FilterState;
  flow: FlowPlaybackState;
  theme: ThemeName;
  edgeLabelMode: EdgeLabelMode;
  paletteOpen: boolean;
  filterPopoverOpen: boolean;
  inspectorTab: "overview" | "specs" | "docs";
  layoutEditMode: boolean;
  layoutDraft: Record<ScopeId, Record<NodeId, NodePositionOverride>>;
  layoutDirty: boolean;
  layoutStatus: string | null;
}

export interface BreadcrumbItem {
  id: ScopeId;
  name: string;
}

export interface VisibleSubgraph {
  isFiltered: boolean;
  nodeIds: Set<NodeId>;
  edges: GraphEdge[];
  ghostInIds: Set<NodeId>;
  ghostOutIds: Set<NodeId>;
}

export interface SearchHit {
  kind: "node" | "spec" | "flow";
  id: string;
  title: string;
  subtitle: string;
  badge: string;
  score: number;
}

export type StoreListener = (state: ViewerState, prev: ViewerState) => void;

export function createInitialState(defaultTheme: ThemeName = "dark"): ViewerState {
  return {
    scopeId: "root",
    selection: null,
    filters: {
      tags: [],
      kinds: [],
      verify: "all",
      focusNodeId: null,
      focusHops: 1,
      changesOnly: false,
    },
    flow: {
      activeFlowId: null,
      stepIndex: 0,
      playing: false,
      mode: "walkthrough",
      autoFollow: true,
      speed: 1,
      returnScopeId: null,
    },
    theme: defaultTheme,
    edgeLabelMode: "auto",
    paletteOpen: false,
    filterPopoverOpen: false,
    inspectorTab: "overview",
    layoutEditMode: false,
    layoutDraft: {},
    layoutDirty: false,
    layoutStatus: null,
  };
}

export class Store {
  private state: ViewerState;
  private listeners = new Set<StoreListener>();

  constructor(initial: ViewerState) {
    this.state = initial;
  }

  getState(): ViewerState {
    return this.state;
  }

  setState(updater: Partial<ViewerState> | ((prev: ViewerState) => ViewerState)): void {
    const prev = this.state;
    const next =
      typeof updater === "function" ? updater(prev) : { ...prev, ...updater };
    if (next === prev) return;
    this.state = next;
    for (const fn of this.listeners) {
      fn(next, prev);
    }
  }

  subscribe(fn: StoreListener): () => void {
    this.listeners.add(fn);
    return () => this.listeners.delete(fn);
  }
}

export function getBreadcrumbs(graph: CompiledGraph, scopeId: ScopeId): BreadcrumbItem[] {
  const crumbs: BreadcrumbItem[] = [];
  let current: string | null = scopeId === "root" ? null : scopeId;
  const visited = new Set<string>();
  while (current && !visited.has(current)) {
    visited.add(current);
    const node: GraphNode | undefined = graph.nodes[current];
    if (!node) break;
    crumbs.push({ id: node.id, name: node.name });
    current = node.parent;
  }
  crumbs.reverse();
  return [{ id: "root", name: graph.meta.name || "Landscape" }, ...crumbs];
}

export function hasActiveFilters(filters: FilterState): boolean {
  return countActiveFilters(filters) > 0;
}

export function countActiveFilters(filters: FilterState): number {
  return (
    filters.tags.length +
    filters.kinds.length +
    (filters.verify !== "all" ? 1 : 0) +
    (filters.focusNodeId !== null ? 1 : 0) +
    (filters.changesOnly ? 1 : 0)
  );
}

function matchesVerify(health: VerificationRollup, verify: VerifyFilter): boolean {
  if (verify === "all") return true;
  if (verify === "failing") return health.failed > 0;
  if (verify === "untraced") return health.untraced > 0;
  if (verify === "passed") return health.total > 0 && health.failed === 0 && health.untraced === 0;
  return true;
}

function nodeMatchesFilters(node: GraphNode, filters: FilterState): boolean {
  if (filters.kinds.length > 0 && !filters.kinds.includes(node.kind)) {
    return false;
  }
  if (
    filters.tags.length > 0 &&
    !filters.tags.some((t) => node.tags.includes(t))
  ) {
    return false;
  }
  if (!matchesVerify(node.health, filters.verify)) {
    return false;
  }
  return true;
}

/**
 * Computes the visible subgraph for either the current scope or a dynamic filter /
 * blast-radius slice across the graph.
 */
export function computeVisibleSubgraph(
  graph: CompiledGraph,
  scopeId: ScopeId,
  filters: FilterState,
): VisibleSubgraph {
  const active = hasActiveFilters(filters);
  const scope = graph.scopes[scopeId];

  if (!active && scope) {
    const nodeIds = new Set<NodeId>();
    const ghostInIds = new Set<NodeId>();
    const ghostOutIds = new Set<NodeId>();
    for (const sn of scope.nodes) {
      if (sn.role === "internal") nodeIds.add(sn.nodeId);
      else if (sn.role === "ghost_in") ghostInIds.add(sn.nodeId);
      else if (sn.role === "ghost_out") ghostOutIds.add(sn.nodeId);
    }
    const edgeSet = new Map<string, GraphEdge>();
    for (const se of scope.edges) {
      for (const eid of se.underlyingEdgeIds) {
        const edge = graph.edges[eid];
        if (edge) edgeSet.set(eid, edge);
      }
    }
    return {
      isFiltered: false,
      nodeIds,
      edges: Array.from(edgeSet.values()),
      ghostInIds,
      ghostOutIds,
    };
  }

  // Blast-radius BFS from focusNodeId across canonical graph edges
  if (filters.focusNodeId && graph.nodes[filters.focusNodeId]) {
    const visited = new Set<NodeId>([filters.focusNodeId]);
    let frontier = [filters.focusNodeId];
    const allEdges = Object.values(graph.edges);
    for (let hop = 0; hop < filters.focusHops; hop++) {
      const nextFrontier: NodeId[] = [];
      for (const curr of frontier) {
        for (const e of allEdges) {
          if (e.from === curr && !visited.has(e.to)) {
            visited.add(e.to);
            nextFrontier.push(e.to);
          }
          if (e.to === curr && !visited.has(e.from)) {
            visited.add(e.from);
            nextFrontier.push(e.from);
          }
        }
      }
      frontier = nextFrontier;
    }

    // Apply any secondary tag/kind/verify filters except always keeping focusNodeId
    const kept = new Set<NodeId>();
    for (const id of visited) {
      const node = graph.nodes[id];
      if (!node) continue;
      if (id === filters.focusNodeId || nodeMatchesFilters(node, filters)) {
        kept.add(id);
      }
    }
    const edges = allEdges.filter((e) => kept.has(e.from) && kept.has(e.to));
    return {
      isFiltered: true,
      nodeIds: kept,
      edges,
      ghostInIds: new Set(),
      ghostOutIds: new Set(),
    };
  }

  // Diff changesOnly filter
  if (filters.changesOnly && graph.diff) {
    const changedNodes = new Set<NodeId>(Object.keys(graph.diff.nodes));
    for (const eid of Object.keys(graph.diff.edges)) {
      const e = graph.edges[eid];
      if (e) {
        changedNodes.add(e.from);
        changedNodes.add(e.to);
      }
    }
    const matched = new Set<NodeId>();
    for (const id of changedNodes) {
      const node = graph.nodes[id];
      if (node && nodeMatchesFilters(node, filters)) {
        matched.add(id);
      }
    }
    const edges = Object.values(graph.edges).filter(
      (e) =>
        matched.has(e.from) &&
        matched.has(e.to) &&
        (graph.diff?.edges[e.id] !== undefined ||
          graph.diff?.nodes[e.from] !== undefined ||
          graph.diff?.nodes[e.to] !== undefined),
    );
    return {
      isFiltered: true,
      nodeIds: matched,
      edges,
      ghostInIds: new Set(),
      ghostOutIds: new Set(),
    };
  }

  // Tag / kind / verify filtering across current scope (or entire graph if scope has no matches)
  const scopedNodeIds = scope
    ? scope.nodes.filter((n) => n.role === "internal").map((n) => n.nodeId)
    : Object.keys(graph.nodes);

  const matched = new Set<NodeId>();
  for (const id of scopedNodeIds) {
    const node = graph.nodes[id];
    if (node && nodeMatchesFilters(node, filters)) {
      matched.add(id);
    }
  }

  // If filtering inside a scope yields nothing, broaden across all nodes so filtering never feels broken
  if (matched.size === 0 && scopeId !== "root") {
    for (const node of Object.values(graph.nodes)) {
      if (nodeMatchesFilters(node, filters)) {
        matched.add(node.id);
      }
    }
  }

  const edges = Object.values(graph.edges).filter(
    (e) => matched.has(e.from) && matched.has(e.to),
  );

  return {
    isFiltered: true,
    nodeIds: matched,
    edges,
    ghostInIds: new Set(),
    ghostOutIds: new Set(),
  };
}

function fuzzyScore(haystack: string, query: string): number {
  const h = haystack.toLowerCase();
  const q = query.trim().toLowerCase();
  if (!q) return 1;
  if (h === q) return 100;
  if (h.startsWith(q)) return 80;
  const idx = h.indexOf(q);
  if (idx >= 0) return 60 - Math.min(idx, 30);

  // Subsequence match
  let qi = 0;
  let consecutive = 0;
  let maxConsecutive = 0;
  for (let hi = 0; hi < h.length && qi < q.length; hi++) {
    if (h[hi] === q[qi]) {
      qi++;
      consecutive++;
      if (consecutive > maxConsecutive) maxConsecutive = consecutive;
    } else {
      consecutive = 0;
    }
  }
  if (qi === q.length) {
    return 20 + maxConsecutive * 3;
  }
  return 0;
}

export function searchGraph(graph: CompiledGraph, query: string, limit = 24): SearchHit[] {
  const q = query.trim();
  const hits: SearchHit[] = [];

  for (const node of Object.values(graph.nodes)) {
    const s = Math.max(
      fuzzyScore(node.name, q),
      fuzzyScore(node.id, q) - 5,
      fuzzyScore(node.tech.join(" "), q) - 15,
    );
    if (s > 0) {
      hits.push({
        kind: "node",
        id: node.id,
        title: node.name,
        subtitle: node.id,
        badge: node.kind.toUpperCase(),
        score: s,
      });
    }
  }

  for (const spec of Object.values(graph.specs)) {
    const s = Math.max(
      fuzzyScore(spec.id, q) + 5,
      fuzzyScore(spec.title, q),
    );
    if (s > 0) {
      hits.push({
        kind: "spec",
        id: spec.id,
        title: `${spec.id} — ${spec.title}`,
        subtitle: `${spec.target.type}: ${spec.target.id}`,
        badge: spec.verifyState.toUpperCase(),
        score: s,
      });
    }
  }

  for (const flow of Object.values(graph.flows)) {
    const s = Math.max(fuzzyScore(flow.name, q), fuzzyScore(flow.id, q) - 5);
    if (s > 0) {
      hits.push({
        kind: "flow",
        id: flow.id,
        title: flow.name,
        subtitle: `${flow.steps.length} steps`,
        badge: "FLOW",
        score: s,
      });
    }
  }

  hits.sort((a, b) => b.score - a.score || a.title.localeCompare(b.title));
  return hits.slice(0, limit);
}

export function findSpecTargetScope(
  graph: CompiledGraph,
  spec: GraphSpec,
): { scopeId: ScopeId; selection: Selection } {
  if (spec.target.type === "node") {
    const node = graph.nodes[spec.target.id];
    const scopeId = node?.parent ?? "root";
    return {
      scopeId,
      selection: { type: "node", id: spec.target.id, highlightSpecId: spec.id },
    };
  }
  if (spec.target.type === "edge") {
    const edge = graph.edges[spec.target.id];
    const fromNode = edge ? graph.nodes[edge.from] : undefined;
    const toNode = edge ? graph.nodes[edge.to] : undefined;
    const scopeId =
      fromNode && toNode && fromNode.parent === toNode.parent
        ? (fromNode.parent ?? "root")
        : "root";
    return {
      scopeId,
      selection: {
        type: "edge",
        id: spec.target.id,
        highlightSpecId: spec.id,
        underlyingEdgeIds: [spec.target.id],
      },
    };
  }
  const flow: GraphFlow | undefined = graph.flows[spec.target.id];
  return {
    scopeId: "root",
    selection: flow
      ? { type: "flow", id: flow.id, highlightSpecId: spec.id }
      : null,
  };
}

export function buildLayoutOverridesPayload(
  draft: Record<ScopeId, Record<NodeId, NodePositionOverride>>,
): LayoutOverridesPayload {
  const scopes: Record<ScopeId, { nodes: Record<NodeId, NodePositionOverride> }> = {};
  for (const [scopeId, nodesMap] of Object.entries(draft)) {
    const entries = Object.entries(nodesMap);
    if (entries.length === 0) continue;
    const cleaned: Record<NodeId, NodePositionOverride> = {};
    for (const [nid, pos] of entries) {
      if (Number.isFinite(pos.x) && Number.isFinite(pos.y)) {
        cleaned[nid] = {
          x: Math.round(pos.x * 100) / 100,
          y: Math.round(pos.y * 100) / 100,
        };
      }
    }
    if (Object.keys(cleaned).length > 0) {
      scopes[scopeId] = { nodes: cleaned };
    }
  }
  return { v: 1, scopes };
}

export function applyLayoutDraftToScope(
  base: ScopeLayout,
  draftForScope: Record<NodeId, NodePositionOverride> | undefined,
  routeEdges: (edges: ScopeEdgeLayout[], nodes: ScopeNodeLayout[]) => ScopeEdgeLayout[],
): ScopeLayout {
  if (!draftForScope || Object.keys(draftForScope).length === 0) {
    return base;
  }

  const nextNodes: ScopeNodeLayout[] = base.nodes.map((sn) => {
    const ovr = draftForScope[sn.nodeId];
    return ovr ? { ...sn, x: ovr.x, y: ovr.y } : { ...sn };
  });

  const nextEdges = routeEdges(base.edges, nextNodes);

  let nextFrame = base.frame;
  if (base.frame) {
    const internals = nextNodes.filter((n) => n.role === "internal");
    const internalIds = new Set(internals.map((n) => n.nodeId));
    if (internals.length > 0) {
      let minX = Infinity;
      let minY = Infinity;
      let maxX = -Infinity;
      let maxY = -Infinity;
      for (const n of internals) {
        if (n.x < minX) minX = n.x;
        if (n.y < minY) minY = n.y;
        if (n.x + n.width > maxX) maxX = n.x + n.width;
        if (n.y + n.height > maxY) maxY = n.y + n.height;
      }
      for (const e of nextEdges) {
        if (internalIds.has(e.from) && internalIds.has(e.to)) {
          for (const p of e.points) {
            if (p.x < minX) minX = p.x;
            if (p.y < minY) minY = p.y;
            if (p.x > maxX) maxX = p.x;
            if (p.y > maxY) maxY = p.y;
          }
          const hw = Math.max(58, Math.min(24, e.label.length) * 6.3 + 26) / 2 + 4;
          if (e.labelPos.x - hw < minX) minX = e.labelPos.x - hw;
          if (e.labelPos.x + hw > maxX) maxX = e.labelPos.x + hw;
          if (e.labelPos.y - 14 < minY) minY = e.labelPos.y - 14;
          if (e.labelPos.y + 14 > maxY) maxY = e.labelPos.y + 14;
        }
      }
      nextFrame = {
        x: minX - 36,
        y: minY - 54,
        width: maxX - minX + 72,
        height: maxY - minY + 90,
      };
    }
  }

  let maxRight = base.bounds.width - 48;
  let maxBottom = base.bounds.height - 48;
  for (const n of nextNodes) {
    if (n.x + n.width > maxRight) maxRight = n.x + n.width;
    if (n.y + n.height > maxBottom) maxBottom = n.y + n.height;
  }
  if (nextFrame) {
    if (nextFrame.x + nextFrame.width > maxRight) maxRight = nextFrame.x + nextFrame.width;
    if (nextFrame.y + nextFrame.height > maxBottom) maxBottom = nextFrame.y + nextFrame.height;
  }
  for (const e of nextEdges) {
    for (const p of e.points) {
      if (p.x > maxRight) maxRight = p.x;
      if (p.y > maxBottom) maxBottom = p.y;
    }
    const hw = Math.max(58, Math.min(24, e.label.length) * 6.3 + 26) / 2 + 4;
    if (e.labelPos.x + hw > maxRight) maxRight = e.labelPos.x + hw;
    if (e.labelPos.y + 14 > maxBottom) maxBottom = e.labelPos.y + 14;
  }

  return {
    ...base,
    frame: nextFrame,
    nodes: nextNodes,
    edges: nextEdges,
    bounds: {
      width: Math.max(420, maxRight + 48),
      height: Math.max(260, maxBottom + 48),
    },
  };
}

export function isAncestorOrSelf(
  graph: CompiledGraph,
  ancestorId: NodeId,
  nodeId: NodeId,
): boolean {
  let curr: NodeId | null = nodeId;
  const visited = new Set<NodeId>();
  while (curr && !visited.has(curr)) {
    if (curr === ancestorId) return true;
    visited.add(curr);
    curr = graph.nodes[curr]?.parent ?? null;
  }
  return false;
}

export function getNodeHierarchyPath(
  graph: CompiledGraph,
  nodeId: NodeId,
): string[] {
  const path: string[] = [];
  let curr: NodeId | null = graph.nodes[nodeId]?.parent ?? null;
  const visited = new Set<NodeId>();
  while (curr && !visited.has(curr)) {
    visited.add(curr);
    const node: GraphNode | undefined = graph.nodes[curr];
    if (!node) break;
    path.push(node.name);
    curr = node.parent;
  }
  path.reverse();
  return path;
}

export function getNodeDisplayName(
  graph: CompiledGraph,
  nodeId: NodeId,
): string {
  return graph.nodes[nodeId]?.name ?? nodeId;
}

export function getScopeDisplayName(
  graph: CompiledGraph,
  scopeId: ScopeId,
): string {
  if (scopeId === "root") return graph.meta.name || "Landscape";
  return graph.nodes[scopeId]?.name ?? scopeId;
}

function getNodeDepth(graph: CompiledGraph, nodeId: NodeId): number {
  let depth = 0;
  let curr: NodeId | null = graph.nodes[nodeId]?.parent ?? null;
  const visited = new Set<NodeId>();
  while (curr && !visited.has(curr)) {
    visited.add(curr);
    depth++;
    curr = graph.nodes[curr]?.parent ?? null;
  }
  return depth;
}

export function findCommonScope(
  graph: CompiledGraph,
  nodeA: NodeId,
  nodeB: NodeId,
): ScopeId {
  const ancestorsA = new Set<ScopeId>();
  let curr: NodeId | null = graph.nodes[nodeA]?.parent ?? null;
  const visitedA = new Set<NodeId>();
  while (curr && !visitedA.has(curr)) {
    visitedA.add(curr);
    ancestorsA.add(curr);
    curr = graph.nodes[curr]?.parent ?? null;
  }

  let currB: NodeId | null = graph.nodes[nodeB]?.parent ?? null;
  const visitedB = new Set<NodeId>();
  while (currB && !visitedB.has(currB)) {
    visitedB.add(currB);
    if (ancestorsA.has(currB)) return currB;
    currB = graph.nodes[currB]?.parent ?? null;
  }
  return "root";
}

export function resolveStepScope(
  graph: CompiledGraph,
  step: FlowStep,
  currentScopeId?: ScopeId,
): ScopeId {
  const hasDirectEndpoints = (sid: ScopeId): boolean => {
    const scope = graph.scopes[sid];
    if (!scope) return false;
    let hasFrom = false;
    let hasTo = false;
    for (const sn of scope.nodes) {
      if (sn.nodeId === step.from) hasFrom = true;
      if (sn.nodeId === step.to) hasTo = true;
      if (hasFrom && hasTo) return true;
    }
    return false;
  };

  const hasStepEdge = (sid: ScopeId): boolean => {
    const scope = graph.scopes[sid];
    if (!scope) return false;
    return scope.edges.some(
      (e) =>
        (step.edgeId !== undefined && e.underlyingEdgeIds.includes(step.edgeId)) ||
        (isAncestorOrSelf(graph, e.from, step.from) &&
          isAncestorOrSelf(graph, e.to, step.to)),
    );
  };

  // 1. Hysteresis: stay in current scope when both endpoints and edge are directly visible
  if (
    currentScopeId &&
    hasDirectEndpoints(currentScopeId) &&
    (!step.edgeId || hasStepEdge(currentScopeId))
  ) {
    return currentScopeId;
  }

  const fromParent: ScopeId = graph.nodes[step.from]?.parent ?? "root";
  const toParent: ScopeId = graph.nodes[step.to]?.parent ?? "root";

  // 2. Same parent
  if (fromParent === toParent && graph.scopes[fromParent]) {
    return fromParent;
  }

  // 3. Deeper-endpoint parent first (preferring non-"root" first)
  const fromDepth = getNodeDepth(graph, step.from);
  const toDepth = getNodeDepth(graph, step.to);
  const rawOrder =
    toDepth >= fromDepth ? [toParent, fromParent] : [fromParent, toParent];
  const candidates: ScopeId[] = [];
  for (const c of rawOrder) {
    if (c !== "root" && !candidates.includes(c)) candidates.push(c);
  }
  for (const c of rawOrder) {
    if (!candidates.includes(c)) candidates.push(c);
  }
  for (const cand of candidates) {
    if (graph.scopes[cand] && hasDirectEndpoints(cand)) {
      return cand;
    }
  }

  // 4. Cross-subtree fallback
  if (currentScopeId && hasStepEdge(currentScopeId)) {
    const scope = graph.scopes[currentScopeId];
    if (
      scope?.nodes.some(
        (n) =>
          n.role === "internal" &&
          (n.nodeId === step.from || n.nodeId === step.to),
      )
    ) {
      return currentScopeId;
    }
  }

  if (toParent !== "root" && hasStepEdge(toParent)) {
    return toParent;
  }
  if (fromParent !== "root" && hasStepEdge(fromParent)) {
    return fromParent;
  }

  const common = findCommonScope(graph, step.from, step.to);
  return graph.scopes[common] ? common : "root";
}

export interface EdgeFlowMeta {
  state: "current" | "done" | "upcoming";
  stepNumbers: number[];
  activeStepNumber?: number;
  activeStepLabel?: string;
}

export interface ScopeFlowAnalysis {
  participantNodeIds: Set<NodeId>;
  currentEndpointNodeIds: Set<NodeId>;
  completedEndpointNodeIds: Set<NodeId>;
  collapsedActiveNodeId: NodeId | null;
  edgeFlowMeta: Map<string, EdgeFlowMeta>;
  activeStepMatchedEdgeId: string | null;
}

export function analyzeScopeFlow(
  graph: CompiledGraph,
  layout: ScopeLayout,
  flow: GraphFlow,
  stepIndex: number,
): ScopeFlowAnalysis {
  const participantNodeIds = new Set<NodeId>();
  const currentEndpointNodeIds = new Set<NodeId>();
  const completedEndpointNodeIds = new Set<NodeId>();
  const activeStep = flow.steps[stepIndex];

  for (const sn of layout.nodes) {
    for (let i = 0; i < flow.steps.length; i++) {
      const s = flow.steps[i];
      const matchesStep =
        isAncestorOrSelf(graph, sn.nodeId, s.from) ||
        isAncestorOrSelf(graph, sn.nodeId, s.to);
      if (!matchesStep) continue;
      participantNodeIds.add(sn.nodeId);
      if (i === stepIndex) {
        currentEndpointNodeIds.add(sn.nodeId);
      } else if (i < stepIndex) {
        completedEndpointNodeIds.add(sn.nodeId);
      }
    }
  }

  let collapsedActiveNodeId: NodeId | null = null;
  if (activeStep && activeStep.from !== activeStep.to) {
    for (const sn of layout.nodes) {
      if (
        isAncestorOrSelf(graph, sn.nodeId, activeStep.from) &&
        isAncestorOrSelf(graph, sn.nodeId, activeStep.to)
      ) {
        collapsedActiveNodeId = sn.nodeId;
        break;
      }
    }
  }

  const isFlowMap = layout.scopeId.startsWith("__flow__:");
  const edgeFlowMeta = new Map<string, EdgeFlowMeta>();
  let activeStepMatchedEdgeId: string | null = null;

  for (const edge of layout.edges) {
    const matchedIndices: number[] = [];
    if (isFlowMap) {
      const prefix = "flow-step:";
      if (edge.id.startsWith(prefix)) {
        const idx = Number(edge.id.slice(prefix.length));
        if (Number.isInteger(idx) && idx >= 0 && idx < flow.steps.length) {
          matchedIndices.push(idx);
        }
      }
    } else {
      for (let i = 0; i < flow.steps.length; i++) {
        const s = flow.steps[i];
        const matches =
          (s.edgeId !== undefined && edge.underlyingEdgeIds.includes(s.edgeId)) ||
          (s.edgeId === undefined &&
            edge.from !== edge.to &&
            isAncestorOrSelf(graph, edge.from, s.from) &&
            isAncestorOrSelf(graph, edge.to, s.to));
        if (matches) matchedIndices.push(i);
      }
    }

    if (matchedIndices.length === 0) continue;

    const stepNumbers = Array.from(
      new Set(matchedIndices.map((idx) => idx + 1)),
    ).sort((a, b) => a - b);

    let state: "current" | "done" | "upcoming" = "upcoming";
    let activeStepNumber: number | undefined;
    let activeStepLabel: string | undefined;

    if (matchedIndices.includes(stepIndex)) {
      state = "current";
      activeStepNumber = stepIndex + 1;
      activeStepLabel = activeStep?.label;
      if (activeStepMatchedEdgeId === null) {
        activeStepMatchedEdgeId = edge.id;
      }
    } else if (matchedIndices.some((idx) => idx < stepIndex)) {
      state = "done";
    }

    edgeFlowMeta.set(edge.id, {
      state,
      stepNumbers,
      activeStepNumber,
      activeStepLabel,
    });
  }

  return {
    participantNodeIds,
    currentEndpointNodeIds,
    completedEndpointNodeIds,
    collapsedActiveNodeId,
    edgeFlowMeta,
    activeStepMatchedEdgeId,
  };
}
