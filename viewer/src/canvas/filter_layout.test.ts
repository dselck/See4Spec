import assert from "node:assert/strict";
import { describe, it } from "node:test";
import type { CompiledGraph, ScopeNodeLayout } from "../model/types.ts";
import { computeFilteredLayout, routeScopeEdges } from "./filter_layout.ts";

function overlaps(a: ScopeNodeLayout, b: ScopeNodeLayout): boolean {
  return (
    a.x < b.x + b.width &&
    a.x + a.width > b.x &&
    a.y < b.y + b.height &&
    a.y + a.height > b.y
  );
}

describe("client filtered layout", () => {
  // @spec VWR-LAY-01
  it("packs filtered cyclic subgraphs without overlapping node bounding boxes", () => {
    const emptyHealth = {
      total: 0,
      passed: 0,
      failed: 0,
      skipped: 0,
      linked: 0,
      untraced: 0,
    };
    const graph: CompiledGraph = {
      v: 1,
      meta: { id: "g", name: "G", generatedAt: "", theme: { default: "dark" } },
      nodes: {
        a: { id: "a", parent: null, children: [], kind: "container", shape: "box", name: "Node A", summary: "Handles ingress", tech: ["Rust"], tags: [], docIds: [], specIds: [], health: emptyHealth },
        b: { id: "b", parent: null, children: [], kind: "container", shape: "box", name: "Node B", summary: "Processes jobs", tech: ["Go"], tags: [], docIds: [], specIds: [], health: emptyHealth },
        c: { id: "c", parent: null, children: [], kind: "container", shape: "database", name: "Node C", summary: "Stores state", tech: ["PG"], tags: [], docIds: [], specIds: [], health: emptyHealth },
      },
      edges: {
        ab: { id: "ab", from: "a", to: "b", label: "Dispatch", tags: [], docIds: [], specIds: [], health: emptyHealth },
        bc: { id: "bc", from: "b", to: "c", label: "Persist", tags: [], docIds: [], specIds: [], health: emptyHealth },
        ca: { id: "ca", from: "c", to: "a", label: "Notify", tags: [], docIds: [], specIds: [], health: emptyHealth },
      },
      specs: {},
      flows: {},
      docs: {},
      scopes: {},
      facets: { tags: [], kinds: [], tech: [] },
    };

    const layout = computeFilteredLayout(
      graph,
      new Set(["a", "b", "c"]),
      Object.values(graph.edges),
    );

    assert.equal(layout.nodes.length, 3);
    assert.equal(layout.edges.length, 3);
    for (let i = 0; i < layout.nodes.length; i++) {
      for (let j = i + 1; j < layout.nodes.length; j++) {
        assert.equal(
          overlaps(layout.nodes[i], layout.nodes[j]),
          false,
          `Expected ${layout.nodes[i].nodeId} and ${layout.nodes[j].nodeId} not to overlap`,
        );
      }
    }

    for (const edge of layout.edges) {
      for (let k = 0; k + 1 < edge.points.length; k++) {
        const dx = Math.abs(edge.points[k].x - edge.points[k + 1].x);
        const dy = Math.abs(edge.points[k].y - edge.points[k + 1].y);
        assert.equal(dx < 1e-6 || dy < 1e-6, true, `Non-orthogonal segment on ${edge.id}`);
      }
    }
  });

  // @spec VWR-LAY-01
  it("handles empty subgraphs, self-loops, same-column edges, and deterministic routing", () => {
    const emptyHealth = {
      total: 0,
      passed: 0,
      failed: 0,
      skipped: 0,
      linked: 0,
      untraced: 0,
    };
    const graph: CompiledGraph = {
      v: 1,
      meta: { id: "g", name: "G", generatedAt: "", theme: { default: "dark" } },
      nodes: {
        a: { id: "a", parent: null, children: [], kind: "container", shape: "box", name: "A", tech: [], tags: [], docIds: [], specIds: [], health: emptyHealth },
        b: { id: "b", parent: null, children: [], kind: "container", shape: "box", name: "B", tech: [], tags: [], docIds: [], specIds: [], health: emptyHealth },
        c: { id: "c", parent: null, children: [], kind: "container", shape: "box", name: "C", tech: [], tags: [], docIds: [], specIds: [], health: emptyHealth },
      },
      edges: {
        self_a: { id: "self_a", from: "a", to: "a", label: "Retry", tags: [], docIds: [], specIds: [], health: emptyHealth },
        ab1: { id: "ab1", from: "a", to: "b", label: "Call 1", tags: [], docIds: [], specIds: [], health: emptyHealth },
        ac1: { id: "ac1", from: "a", to: "c", label: "Call 2", tags: [], docIds: [], specIds: [], health: emptyHealth },
      },
      specs: {},
      flows: {},
      docs: {},
      scopes: {},
      facets: { tags: [], kinds: [], tech: [] },
    };

    const emptyLayout = computeFilteredLayout(graph, new Set(), []);
    assert.equal(emptyLayout.nodes.length, 0);
    assert.equal(emptyLayout.bounds.width, 400);

    const l1 = computeFilteredLayout(graph, new Set(["a", "b", "c"]), Object.values(graph.edges));
    const l2 = computeFilteredLayout(graph, new Set(["a", "b", "c"]), Object.values(graph.edges));
    assert.deepEqual(l1, l2);

    // Verify label de-collision and same-column detour routing via routeScopeEdges
    const stackedNodes: ScopeNodeLayout[] = [
      { nodeId: "a", role: "internal", x: 48, y: 48, width: 240, height: 100 },
      { nodeId: "b", role: "internal", x: 48, y: 200, width: 240, height: 100 },
      { nodeId: "c", role: "internal", x: 500, y: 48, width: 240, height: 100 },
    ];
    const routed = routeScopeEdges(
      [
        { id: "e1", from: "a", to: "b", underlyingEdgeIds: ["e1"], label: "Same Col" },
        { id: "e2", from: "a", to: "c", underlyingEdgeIds: ["e2"], label: "Forward 1" },
        { id: "e3", from: "a", to: "c", underlyingEdgeIds: ["e3"], label: "Forward 2" },
      ],
      stackedNodes,
    );
    assert.equal(routed.length, 3);
    assert.notDeepEqual(routed[1].labelPos, routed[2].labelPos);

    // Adjacent reverse edge routes directly across the gutter (no bottom U-turn) and avoids node/pill overlap
    const revNodes: ScopeNodeLayout[] = [
      { nodeId: "left", role: "internal", x: 48, y: 100, width: 200, height: 100 },
      { nodeId: "right", role: "internal", x: 520, y: 100, width: 240, height: 120 },
    ];
    const revRouted = routeScopeEdges(
      [
        { id: "fwd1", from: "left", to: "right", underlyingEdgeIds: ["fwd1"], label: "Inbound request" },
        { id: "fwd2", from: "left", to: "right", underlyingEdgeIds: ["fwd2"], label: "Sync stream" },
        { id: "rev1", from: "right", to: "left", underlyingEdgeIds: ["rev1"], label: "Outbound response" },
      ],
      revNodes,
    );
    assert.equal(revRouted.length, 3);
    const revEdge = revRouted[2];
    for (const p of revEdge.points) {
      assert.ok(p.y >= 100 && p.y <= 220, `Expected direct gutter reverse route, got y=${p.y}`);
    }
    const vSegs: Array<{ edgeIdx: number; x: number; minY: number; maxY: number }> = [];
    revRouted.forEach((e, edgeIdx) => {
      for (let i = 1; i < e.points.length; i++) {
        const a = e.points[i - 1];
        const b = e.points[i];
        if (Math.abs(a.x - b.x) < 1e-3 && Math.abs(a.y - b.y) > 1) {
          vSegs.push({
            edgeIdx,
            x: a.x,
            minY: Math.min(a.y, b.y),
            maxY: Math.max(a.y, b.y),
          });
        }
      }
    });
    for (let i = 0; i < vSegs.length; i++) {
      for (let j = i + 1; j < vSegs.length; j++) {
        if (vSegs[i].edgeIdx === vSegs[j].edgeIdx) continue;
        const yOv = vSegs[i].maxY > vSegs[j].minY + 1 && vSegs[i].minY < vSegs[j].maxY - 1;
        if (yOv) {
          assert.ok(
            Math.abs(vSegs[i].x - vSegs[j].x) >= 6,
            `Fused vertical track ${vSegs[i].x} vs ${vSegs[j].x}`,
          );
        }
      }
    }
    for (const e of revRouted) {
      for (const n of revNodes) {
        const hw = Math.max(58, Math.min(24, e.label.length) * 6.3 + 26) / 2;
        const ovX = e.labelPos.x - hw < n.x + n.width && e.labelPos.x + hw > n.x;
        const ovY = e.labelPos.y - 11 < n.y + n.height && e.labelPos.y + 11 > n.y;
        assert.equal(ovX && ovY, false, `Pill "${e.label}" overlapped node "${n.nodeId}"`);
      }
    }
  });
});
