import type {
  CompiledGraph,
  GraphEdge,
  NodeId,
  Point,
  ScopeEdgeLayout,
  ScopeLayout,
  ScopeNodeLayout,
} from "../model/types.ts";
import { formatEdgePillText } from "./renderer.ts";

const CARD_WIDTH = 240;
const BASE_CARD_HEIGHT = 96;
const H_GAP = 280;
const V_GAP = 64;
const PADDING = 48;
const PILL_HALF_H = 14;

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
  const pad = Math.min(18, height * 0.22);
  const top = startY + pad;
  const bot = startY + height - pad;
  const span = Math.max(1, bot - top);
  const out: number[] = [];
  for (let i = 0; i < count; i++) {
    out.push(top + (span * i) / (count - 1));
  }
  return out;
}

function estimatePillWidth(label: string, underlyingCount: number): number {
  const display = formatEdgePillText(label, underlyingCount);
  return Math.max(58, display.length * 6.3 + 26);
}

function horizHitsBox(
  boxes: ScopeNodeLayout[],
  xA: number,
  xB: number,
  y: number,
  srcId: string,
  dstId: string,
): boolean {
  const minX = Math.min(xA, xB);
  const maxX = Math.max(xA, xB);
  const pad = 12;
  return boxes.some(
    (b) =>
      b.nodeId !== srcId &&
      b.nodeId !== dstId &&
      maxX > b.x - pad &&
      minX < b.x + b.width + pad &&
      y > b.y - pad &&
      y < b.y + b.height + pad,
  );
}

function vertHitsBox(
  boxes: ScopeNodeLayout[],
  x: number,
  yA: number,
  yB: number,
  srcId: string,
  dstId: string,
): boolean {
  const minY = Math.min(yA, yB);
  const maxY = Math.max(yA, yB);
  const pad = 12;
  return boxes.some(
    (b) =>
      b.nodeId !== srcId &&
      b.nodeId !== dstId &&
      x > b.x - pad &&
      x < b.x + b.width + pad &&
      maxY > b.y - pad &&
      minY < b.y + b.height + pad,
  );
}

type VSeg = { x: number; minY: number; maxY: number };
type HSeg = { y: number; minX: number; maxX: number };

function horizHitsPlaced(placedHSegs: HSeg[], y: number, xA: number, xB: number): boolean {
  const minX = Math.min(xA, xB);
  const maxX = Math.max(xA, xB);
  return placedHSegs.some(
    (s) => Math.abs(s.y - y) < 14 && !(maxX + 6 < s.minX || minX - 6 > s.maxX),
  );
}

function recordHSeg(placedHSegs: HSeg[], y: number, xA: number, xB: number): void {
  const minX = Math.min(xA, xB);
  const maxX = Math.max(xA, xB);
  if (maxX - minX > 1) {
    placedHSegs.push({ y, minX, maxX });
  }
}

function allocVertTrack(
  gxLeft: number,
  gxRight: number,
  preferLeft: boolean,
  yA: number,
  yB: number,
  allBoxes: ScopeNodeLayout[],
  srcId: string,
  dstId: string,
  placedVSegs: VSeg[],
): number {
  const minY = Math.min(yA, yB);
  const maxY = Math.max(yA, yB);
  const lo = gxLeft + 18;
  const hi = gxRight - 18;

  if (lo > hi) {
    const mid = (gxLeft + gxRight) / 2;
    placedVSegs.push({ x: mid, minY, maxY });
    return mid;
  }

  for (const [step, minSep] of [
    [16, 12],
    [8, 7],
  ] as const) {
    let x = preferLeft ? Math.min(hi, gxLeft + 26) : Math.max(lo, gxRight - 26);
    const candidates: number[] = [];
    while (x >= lo - 0.5 && x <= hi + 0.5) {
      candidates.push(Math.max(lo, Math.min(hi, x)));
      x += preferLeft ? step : -step;
    }
    for (const cx of candidates) {
      if (vertHitsBox(allBoxes, cx, yA, yB, srcId, dstId)) continue;
      const collides = placedVSegs.some(
        (s) => Math.abs(s.x - cx) < minSep && !(maxY + 6 < s.minY || minY - 6 > s.maxY),
      );
      if (!collides) {
        placedVSegs.push({ x: cx, minY, maxY });
        return cx;
      }
    }
  }

  let bestX = (lo + hi) / 2;
  let bestScore = Infinity;
  for (let x = lo; x <= hi + 0.5; x += 8) {
    const cx = Math.max(lo, Math.min(hi, x));
    const boxPen = vertHitsBox(allBoxes, cx, yA, yB, srcId, dstId) ? 10000 : 0;
    let segPen = 0;
    for (const s of placedVSegs) {
      if (Math.abs(s.x - cx) < 8 && !(maxY + 4 < s.minY || minY - 4 > s.maxY)) {
        const ovY = Math.max(1, Math.min(maxY, s.maxY) - Math.max(minY, s.minY));
        segPen += (8 - Math.abs(s.x - cx)) * ovY;
      }
    }
    const score = boxPen + segPen;
    if (score < bestScore) {
      bestScore = score;
      bestX = cx;
    }
  }

  placedVSegs.push({ x: bestX, minY, maxY });
  return bestX;
}

function allocHorizCorridor(
  spanLo: number,
  spanHi: number,
  y1: number,
  y2: number,
  allBoxes: ScopeNodeLayout[],
  srcId: string,
  dstId: string,
  placedHSegs: HSeg[],
): number {
  const intervals = allBoxes
    .filter(
      (b) =>
        b.nodeId !== srcId &&
        b.nodeId !== dstId &&
        b.x < spanHi - 6 &&
        b.x + b.width > spanLo + 6,
    )
    .map((b) => ({ s: b.y - 12, e: b.y + b.height + 12 }))
    .sort((a, b) => a.s - b.s || a.e - b.e);

  if (intervals.length === 0) {
    const targetY = (y1 + y2) / 2;
    const cands = [targetY];
    for (let k = 1; k <= 8; k++) {
      cands.push(targetY - k * 16, targetY + k * 16);
    }
    for (const cy of cands) {
      if (
        !horizHitsBox(allBoxes, spanLo, spanHi, cy, srcId, dstId) &&
        !horizHitsPlaced(placedHSegs, cy, spanLo, spanHi)
      ) {
        return cy;
      }
    }
    return targetY;
  }

  const merged: Array<{ s: number; e: number }> = [];
  for (const iv of intervals) {
    const last = merged[merged.length - 1];
    if (last && iv.s <= last.e) {
      last.e = Math.max(last.e, iv.e);
    } else {
      merged.push({ ...iv });
    }
  }

  const minObsY = merged[0].s + 12;
  const maxObsY = merged[merged.length - 1].e - 12;
  const cands: Array<{ y: number; internal: boolean }> = [];

  for (let i = 0; i + 1 < merged.length; i++) {
    const gs = merged[i].e;
    const ge = merged[i + 1].s;
    if (ge - gs >= 16) {
      const center = (gs + ge) / 2;
      cands.push({ y: center, internal: true });
      for (const off of [18, -18, 36, -36]) {
        const cy = center + off;
        if (cy >= gs + 6 && cy <= ge - 6) {
          cands.push({ y: cy, internal: true });
        }
      }
    }
  }
  for (let k = 0; k < 10; k++) {
    cands.push({ y: minObsY - 26 - k * 20, internal: false });
    cands.push({ y: maxObsY + 26 + k * 20, internal: false });
  }

  const midY = (y1 + y2) / 2;
  cands.sort((a, b) => {
    const sa = Math.abs(a.y - midY) + (a.internal ? 0 : 40);
    const sb = Math.abs(b.y - midY) + (b.internal ? 0 : 40);
    return sa - sb;
  });

  for (const c of cands) {
    if (
      !horizHitsBox(allBoxes, spanLo, spanHi, c.y, srcId, dstId) &&
      !horizHitsPlaced(placedHSegs, c.y, spanLo, spanHi)
    ) {
      return c.y;
    }
  }

  return cands[0]?.y ?? maxObsY + 26;
}

function routeGutterPair(
  x1: number,
  x2: number,
  y1: number,
  y2: number,
  preferLeft: boolean,
  allBoxes: ScopeNodeLayout[],
  srcId: string,
  dstId: string,
  placedVSegs: VSeg[],
  placedHSegs: HSeg[],
): Point[] {
  const gxLeft = Math.min(x1, x2);
  const gxRight = Math.max(x1, x2);
  const avgY = (y1 + y2) / 2;

  if (
    Math.abs(y1 - y2) < 2 &&
    !horizHitsBox(allBoxes, gxLeft, gxRight, avgY, srcId, dstId) &&
    !horizHitsPlaced(placedHSegs, avgY, gxLeft, gxRight)
  ) {
    recordHSeg(placedHSegs, avgY, gxLeft, gxRight);
    return [
      { x: x1, y: avgY },
      { x: x2, y: avgY },
    ];
  }

  const bendX = allocVertTrack(
    gxLeft,
    gxRight,
    preferLeft,
    y1,
    y2,
    allBoxes,
    srcId,
    dstId,
    placedVSegs,
  );
  recordHSeg(placedHSegs, y1, x1, bendX);
  recordHSeg(placedHSegs, y2, bendX, x2);
  return [
    { x: x1, y: y1 },
    { x: bendX, y: y1 },
    { x: bendX, y: y2 },
    { x: x2, y: y2 },
  ];
}

function routeCorridorBypass(
  x1: number,
  y1: number,
  x2: number,
  y2: number,
  stub1Span: { lo: number; hi: number; preferLeft: boolean },
  stub2Span: { lo: number; hi: number; preferLeft: boolean },
  allBoxes: ScopeNodeLayout[],
  srcId: string,
  dstId: string,
  placedVSegs: VSeg[],
  placedHSegs: HSeg[],
): Point[] {
  const spanLo = Math.min(x1, x2);
  const spanHi = Math.max(x1, x2);
  const laneY = allocHorizCorridor(
    spanLo,
    spanHi,
    y1,
    y2,
    allBoxes,
    srcId,
    dstId,
    placedHSegs,
  );
  const stubX1 = allocVertTrack(
    stub1Span.lo,
    stub1Span.hi,
    stub1Span.preferLeft,
    y1,
    laneY,
    allBoxes,
    srcId,
    dstId,
    placedVSegs,
  );
  const stubX2 = allocVertTrack(
    stub2Span.lo,
    stub2Span.hi,
    stub2Span.preferLeft,
    laneY,
    y2,
    allBoxes,
    srcId,
    dstId,
    placedVSegs,
  );
  recordHSeg(placedHSegs, y1, x1, stubX1);
  recordHSeg(placedHSegs, laneY, stubX1, stubX2);
  recordHSeg(placedHSegs, y2, stubX2, x2);
  return [
    { x: x1, y: y1 },
    { x: stubX1, y: y1 },
    { x: stubX1, y: laneY },
    { x: stubX2, y: laneY },
    { x: stubX2, y: y2 },
    { x: x2, y: y2 },
  ];
}

type LabelRect = { cx: number; cy: number; hw: number; hh: number };

function placeEdgeLabel(
  points: Point[],
  label: string,
  underlyingCount: number,
  allBoxes: ScopeNodeLayout[],
  usedLabelRects: LabelRect[],
): Point {
  const pillW = estimatePillWidth(label, underlyingCount);
  const hw = pillW / 2 + 4;
  const hh = PILL_HALF_H;

  const hSegs: Array<{ x1: number; x2: number; y: number }> = [];
  const vSegs: Array<{ x: number; y1: number; y2: number }> = [];
  let longestSeg: { a: Point; b: Point; len: number } | null = null;
  for (let i = 0; i + 1 < points.length; i++) {
    const a = points[i];
    const b = points[i + 1];
    const len = Math.hypot(a.x - b.x, a.y - b.y);
    if (!longestSeg || len > longestSeg.len) {
      longestSeg = { a, b, len };
    }
    if (Math.abs(a.y - b.y) < 1) {
      const x1 = Math.min(a.x, b.x);
      const x2 = Math.max(a.x, b.x);
      if (x2 - x1 >= 36) {
        hSegs.push({ x1, x2, y: a.y });
      }
    } else if (Math.abs(a.x - b.x) < 1) {
      const y1 = Math.min(a.y, b.y);
      const y2 = Math.max(a.y, b.y);
      if (y2 - y1 >= 24) {
        vSegs.push({ x: a.x, y1, y2 });
      }
    }
  }
  hSegs.sort((a, b) => b.x2 - b.x1 - (a.x2 - a.x1));
  vSegs.sort((a, b) => b.y2 - b.y1 - (a.y2 - a.y1));

  const primaryCenter: Point =
    hSegs.length > 0
      ? { x: (hSegs[0].x1 + hSegs[0].x2) / 2, y: hSegs[0].y }
      : longestSeg
        ? {
            x: (longestSeg.a.x + longestSeg.b.x) / 2,
            y: (longestSeg.a.y + longestSeg.b.y) / 2,
          }
        : { x: 0, y: 0 };

  const candidates: Point[] = [];
  const clampX = (val: number, lo: number, hi: number) =>
    Math.max(lo, Math.min(hi, val));

  for (const seg of hSegs) {
    const midX = (seg.x1 + seg.x2) / 2;
    const loX = Math.min(midX, seg.x1 + 10);
    const hiX = Math.max(midX, seg.x2 - 10);
    for (const off of [0, 20, -20, 40, -40, 60, -60, 84, -84, 110, -110]) {
      candidates.push({ x: clampX(midX + off, loX, hiX), y: seg.y });
    }
  }
  for (const seg of vSegs) {
    const midY = (seg.y1 + seg.y2) / 2;
    for (const dy of [0, 24, -24, 48, -48]) {
      const cy = Math.max(seg.y1 + 8, Math.min(seg.y2 - 8, midY + dy));
      candidates.push({ x: seg.x, y: cy });
      candidates.push({ x: seg.x + hw + 6, y: cy });
      candidates.push({ x: seg.x - hw - 6, y: cy });
    }
  }
  for (const seg of hSegs) {
    const midX = (seg.x1 + seg.x2) / 2;
    const loX = Math.min(midX, seg.x1 + 10);
    const hiX = Math.max(midX, seg.x2 - 10);
    for (const dy of [16, -16, 28, -28]) {
      for (const dx of [0, 28, -28]) {
        candidates.push({ x: clampX(midX + dx, loX, hiX), y: seg.y + dy });
      }
    }
  }
  if (candidates.length === 0) {
    candidates.push(primaryCenter);
    for (const dy of [18, -18, 32, -32]) {
      candidates.push({ x: primaryCenter.x, y: primaryCenter.y + dy });
    }
  }

  let bestPos = primaryCenter;
  let bestScore = Infinity;

  for (const cand of candidates) {
    let boxOverlap = 0;
    for (const b of allBoxes) {
      const ix = Math.max(0, Math.min(cand.x + hw, b.x + b.width + 6) - Math.max(cand.x - hw, b.x - 6));
      const iy = Math.max(0, Math.min(cand.y + hh, b.y + b.height + 6) - Math.max(cand.y - hh, b.y - 6));
      boxOverlap += ix * iy;
    }
    let pillOverlap = 0;
    for (const u of usedLabelRects) {
      const ix = Math.max(0, Math.min(cand.x + hw, u.cx + u.hw) - Math.max(cand.x - hw, u.cx - u.hw));
      const iy = Math.max(0, Math.min(cand.y + hh, u.cy + u.hh) - Math.max(cand.y - hh, u.cy - u.hh));
      pillOverlap += ix * iy;
    }
    if (boxOverlap === 0 && pillOverlap === 0) {
      usedLabelRects.push({ cx: cand.x, cy: cand.y, hw, hh });
      return cand;
    }
    const dist = Math.hypot(cand.x - primaryCenter.x, cand.y - primaryCenter.y);
    const score = 100 * boxOverlap + pillOverlap + 0.001 * dist;
    if (score < bestScore) {
      bestScore = score;
      bestPos = cand;
    }
  }

  usedLabelRects.push({ cx: bestPos.x, cy: bestPos.y, hw, hh });
  return bestPos;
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

type EdgeKind =
  | "self_loop"
  | "adjacent_forward"
  | "skip_forward"
  | "adjacent_reverse"
  | "long_back"
  | "same_col";

interface PortRef {
  edgeIdx: number;
  isSrc: boolean;
  dirRank: number;
}

/**
 * Shared orthogonal Manhattan port router used by dynamic filters and drag-mode re-routing.
 */
export function routeScopeEdges(
  edges: EdgeRouteInput[],
  nodeLayouts: ScopeNodeLayout[],
): ScopeEdgeLayout[] {
  const boxMap = new Map<NodeId, ScopeNodeLayout>();
  for (const b of nodeLayouts) {
    boxMap.set(b.nodeId, b);
  }

  const kinds: EdgeKind[] = [];
  const rightPorts = new Map<string, PortRef[]>();
  const leftPorts = new Map<string, PortRef[]>();
  const pushPort = (map: Map<string, PortRef[]>, nid: string, ref: PortRef) => {
    let list = map.get(nid);
    if (!list) {
      list = [];
      map.set(nid, list);
    }
    list.push(ref);
  };

  edges.forEach((e, idx) => {
    const src = boxMap.get(e.from);
    const dst = boxMap.get(e.to);
    if (!src || !dst) {
      kinds.push("same_col");
      return;
    }
    let kind: EdgeKind;
    if (src.nodeId === dst.nodeId) {
      kind = "self_loop";
    } else if (src.x + src.width <= dst.x + 1) {
      const hasMid = nodeLayouts.some(
        (b) =>
          b.nodeId !== src.nodeId &&
          b.nodeId !== dst.nodeId &&
          b.x < dst.x - 6 &&
          b.x + b.width > src.x + src.width + 6,
      );
      kind = hasMid ? "skip_forward" : "adjacent_forward";
    } else if (src.x >= dst.x + dst.width - 1) {
      const hasMid = nodeLayouts.some(
        (b) =>
          b.nodeId !== src.nodeId &&
          b.nodeId !== dst.nodeId &&
          b.x < src.x - 6 &&
          b.x + b.width > dst.x + dst.width + 6,
      );
      kind = hasMid ? "long_back" : "adjacent_reverse";
    } else {
      kind = "same_col";
    }
    kinds.push(kind);

    if (kind === "adjacent_forward" || kind === "skip_forward") {
      pushPort(rightPorts, e.from, { edgeIdx: idx, isSrc: true, dirRank: 0 });
      pushPort(leftPorts, e.to, { edgeIdx: idx, isSrc: false, dirRank: 0 });
    } else if (kind === "adjacent_reverse" || kind === "long_back") {
      pushPort(leftPorts, e.from, { edgeIdx: idx, isSrc: true, dirRank: 1 });
      pushPort(rightPorts, e.to, { edgeIdx: idx, isSrc: false, dirRank: 1 });
    } else if (kind === "same_col") {
      pushPort(rightPorts, e.from, { edgeIdx: idx, isSrc: true, dirRank: 2 });
      pushPort(rightPorts, e.to, { edgeIdx: idx, isSrc: false, dirRank: 2 });
    }
  });

  const srcPortY = new Map<number, number>();
  const dstPortY = new Map<number, number>();

  for (const faceMap of [rightPorts, leftPorts]) {
    for (const [nid, list] of faceMap.entries()) {
      const nodeBox = boxMap.get(nid);
      if (!nodeBox) continue;
      list.sort((a, b) => {
        const otherA = a.isSrc ? edges[a.edgeIdx].to : edges[a.edgeIdx].from;
        const otherB = b.isSrc ? edges[b.edgeIdx].to : edges[b.edgeIdx].from;
        const boxA = boxMap.get(otherA);
        const boxB = boxMap.get(otherB);
        const ya = boxA ? boxA.y + boxA.height / 2 : 0;
        const yb = boxB ? boxB.y + boxB.height / 2 : 0;
        return (
          ya - yb ||
          a.dirRank - b.dirRank ||
          edges[a.edgeIdx].id.localeCompare(edges[b.edgeIdx].id) ||
          Number(a.isSrc) - Number(b.isSrc)
        );
      });
      const ys = distributePorts(nodeBox.y, nodeBox.height, list.length);
      list.forEach((pref, k) => {
        if (pref.isSrc) srcPortY.set(pref.edgeIdx, ys[k]);
        else dstPortY.set(pref.edgeIdx, ys[k]);
      });
    }
  }

  const priorityOf = (k: EdgeKind): number => {
    switch (k) {
      case "self_loop":
        return 0;
      case "adjacent_forward":
        return 1;
      case "adjacent_reverse":
        return 2;
      case "same_col":
        return 3;
      case "skip_forward":
        return 4;
      case "long_back":
        return 5;
    }
  };
  const routeOrder = edges
    .map((_, idx) => idx)
    .sort((a, b) => priorityOf(kinds[a]) - priorityOf(kinds[b]) || a - b);

  const placedVSegs: VSeg[] = [];
  const placedHSegs: HSeg[] = [];
  const routedPoints: Point[][] = edges.map(() => []);
  const routedValid: boolean[] = edges.map(() => false);

  for (const idx of routeOrder) {
    const e = edges[idx];
    const src = boxMap.get(e.from);
    const dst = boxMap.get(e.to);
    if (!src || !dst) continue;
    routedValid[idx] = true;

    const kind = kinds[idx];
    if (kind === "self_loop") {
      const cx = src.x + src.width / 2;
      const top = src.y;
      routedPoints[idx] = [
        { x: cx - 20, y: top },
        { x: cx - 20, y: top - 34 },
        { x: cx + 20, y: top - 34 },
        { x: cx + 20, y: top },
      ];
    } else if (kind === "adjacent_forward") {
      const x1 = src.x + src.width;
      const x2 = dst.x;
      const y1 = srcPortY.get(idx) ?? src.y + src.height / 2;
      const y2 = dstPortY.get(idx) ?? dst.y + dst.height / 2;
      const preferLeft =
        (rightPorts.get(e.from)?.length ?? 1) >= (leftPorts.get(e.to)?.length ?? 1);
      routedPoints[idx] = routeGutterPair(
        x1,
        x2,
        y1,
        y2,
        preferLeft,
        nodeLayouts,
        src.nodeId,
        dst.nodeId,
        placedVSegs,
        placedHSegs,
      );
    } else if (kind === "adjacent_reverse") {
      const x1 = src.x;
      const x2 = dst.x + dst.width;
      const y1 = srcPortY.get(idx) ?? src.y + src.height * 0.72;
      const y2 = dstPortY.get(idx) ?? dst.y + dst.height * 0.72;
      const preferLeft =
        (rightPorts.get(e.to)?.length ?? 1) >= (leftPorts.get(e.from)?.length ?? 1);
      routedPoints[idx] = routeGutterPair(
        x1,
        x2,
        y1,
        y2,
        preferLeft,
        nodeLayouts,
        src.nodeId,
        dst.nodeId,
        placedVSegs,
        placedHSegs,
      );
    } else if (kind === "same_col") {
      const x1 = src.x + src.width;
      const x2 = dst.x + dst.width;
      const y1 = srcPortY.get(idx) ?? src.y + src.height / 2;
      const y2 = dstPortY.get(idx) ?? dst.y + dst.height / 2;
      const baseX = Math.max(x1, x2);
      const detourX = allocVertTrack(
        baseX + 28,
        baseX + 260,
        true,
        y1,
        y2,
        nodeLayouts,
        src.nodeId,
        dst.nodeId,
        placedVSegs,
      );
      recordHSeg(placedHSegs, y1, x1, detourX);
      recordHSeg(placedHSegs, y2, detourX, x2);
      routedPoints[idx] = [
        { x: x1, y: y1 },
        { x: detourX, y: y1 },
        { x: detourX, y: y2 },
        { x: x2, y: y2 },
      ];
    } else if (kind === "skip_forward") {
      const x1 = src.x + src.width;
      const x2 = dst.x;
      const y1 = srcPortY.get(idx) ?? src.y + src.height / 2;
      const y2 = dstPortY.get(idx) ?? dst.y + dst.height / 2;
      const midX = (x1 + x2) / 2;
      const avgY = (y1 + y2) / 2;
      if (
        Math.abs(y1 - y2) < 2 &&
        !horizHitsBox(nodeLayouts, x1, x2, avgY, src.nodeId, dst.nodeId) &&
        !horizHitsPlaced(placedHSegs, avgY, x1, x2)
      ) {
        recordHSeg(placedHSegs, avgY, x1, x2);
        routedPoints[idx] = [
          { x: x1, y: avgY },
          { x: x2, y: avgY },
        ];
      } else {
        let directPts: Point[] | null = null;
        if (
          !horizHitsBox(nodeLayouts, x1, midX, y1, src.nodeId, dst.nodeId) &&
          !horizHitsBox(nodeLayouts, midX, x2, y2, src.nodeId, dst.nodeId) &&
          !vertHitsBox(nodeLayouts, midX, y1, y2, src.nodeId, dst.nodeId)
        ) {
          const bx = allocVertTrack(
            Math.max(x1 + 18, midX - 64),
            Math.min(x2 - 18, midX + 64),
            true,
            y1,
            y2,
            nodeLayouts,
            src.nodeId,
            dst.nodeId,
            placedVSegs,
          );
          if (
            !horizHitsBox(nodeLayouts, x1, bx, y1, src.nodeId, dst.nodeId) &&
            !horizHitsBox(nodeLayouts, bx, x2, y2, src.nodeId, dst.nodeId)
          ) {
            recordHSeg(placedHSegs, y1, x1, bx);
            recordHSeg(placedHSegs, y2, bx, x2);
            directPts = [
              { x: x1, y: y1 },
              { x: bx, y: y1 },
              { x: bx, y: y2 },
              { x: x2, y: y2 },
            ];
          }
        }
        if (directPts) {
          routedPoints[idx] = directPts;
        } else {
          let minObsRight = x2;
          let maxObsLeft = x1;
          for (const b of nodeLayouts) {
            if (b.nodeId === src.nodeId || b.nodeId === dst.nodeId) continue;
            if (b.x > x1 + 4 && b.x < minObsRight) minObsRight = b.x;
            if (b.x + b.width < x2 - 4 && b.x + b.width > maxObsLeft) {
              maxObsLeft = b.x + b.width;
            }
          }
          routedPoints[idx] = routeCorridorBypass(
            x1,
            y1,
            x2,
            y2,
            { lo: x1, hi: minObsRight, preferLeft: true },
            { lo: maxObsLeft, hi: x2, preferLeft: false },
            nodeLayouts,
            src.nodeId,
            dst.nodeId,
            placedVSegs,
            placedHSegs,
          );
        }
      }
    } else {
      // long_back
      const x1 = src.x;
      const x2 = dst.x + dst.width;
      const y1 = srcPortY.get(idx) ?? src.y + src.height * 0.72;
      const y2 = dstPortY.get(idx) ?? dst.y + dst.height * 0.72;
      let maxObsLeft = x2;
      let minObsRight = x1;
      for (const b of nodeLayouts) {
        if (b.nodeId === src.nodeId || b.nodeId === dst.nodeId) continue;
        if (b.x + b.width < x1 - 4 && b.x + b.width > maxObsLeft) {
          maxObsLeft = b.x + b.width;
        }
        if (b.x > x2 + 4 && b.x < minObsRight) minObsRight = b.x;
      }
      routedPoints[idx] = routeCorridorBypass(
        x1,
        y1,
        x2,
        y2,
        { lo: maxObsLeft, hi: x1, preferLeft: false },
        { lo: x2, hi: minObsRight, preferLeft: true },
        nodeLayouts,
        src.nodeId,
        dst.nodeId,
        placedVSegs,
        placedHSegs,
      );
    }
  }

  const usedLabelRects: LabelRect[] = [];
  const edgeLayouts: ScopeEdgeLayout[] = [];
  edges.forEach((e, idx) => {
    if (!routedValid[idx]) return;
    const points = routedPoints[idx];
    const labelPos = placeEdgeLabel(
      points,
      e.label,
      e.underlyingEdgeIds.length,
      nodeLayouts,
      usedLabelRects,
    );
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

  let minX = Infinity;
  let minY = Infinity;
  let maxRight = PADDING + (maxRank + 1) * CARD_WIDTH + maxRank * H_GAP;
  let maxBottom = Math.max(PADDING + maxColHeight, maxBoxY + 40);
  for (const n of nodeLayouts) {
    if (n.x < minX) minX = n.x;
    if (n.y < minY) minY = n.y;
    if (n.x + n.width > maxRight) maxRight = n.x + n.width;
    if (n.y + n.height > maxBottom) maxBottom = n.y + n.height;
  }
  for (const e of edgeLayouts) {
    for (const p of e.points) {
      if (p.x < minX) minX = p.x;
      if (p.y < minY) minY = p.y;
      if (p.x > maxRight) maxRight = p.x;
      if (p.y > maxBottom) maxBottom = p.y;
    }
    const hw = estimatePillWidth(e.label, e.underlyingEdgeIds.length) / 2 + 4;
    if (e.labelPos.x - hw < minX) minX = e.labelPos.x - hw;
    if (e.labelPos.x + hw > maxRight) maxRight = e.labelPos.x + hw;
    if (e.labelPos.y - PILL_HALF_H < minY) minY = e.labelPos.y - PILL_HALF_H;
    if (e.labelPos.y + PILL_HALF_H > maxBottom) maxBottom = e.labelPos.y + PILL_HALF_H;
  }

  const dx = Math.max(0, PADDING - minX);
  const dy = Math.max(0, PADDING - minY);
  if (dx > 0 || dy > 0) {
    for (const n of nodeLayouts) {
      n.x += dx;
      n.y += dy;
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
    scopeId: "__filtered__",
    bounds: {
      width: Math.max(420, maxRight + PADDING),
      height: Math.max(260, maxBottom + PADDING),
    },
    nodes: nodeLayouts,
    edges: edgeLayouts,
  };
}
