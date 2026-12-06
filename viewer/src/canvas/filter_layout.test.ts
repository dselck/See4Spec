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
  });
});
