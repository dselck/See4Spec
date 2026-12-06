import assert from "node:assert/strict";
import { describe, it } from "node:test";
import type { CompiledGraph, ScopeNodeLayout } from "../model/types.ts";
import { computeFilteredLayout } from "./filter_layout.ts";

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
});
