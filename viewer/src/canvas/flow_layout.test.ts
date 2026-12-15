import assert from "node:assert/strict";
import { describe, it } from "node:test";
import type { CompiledGraph, ScopeNodeLayout } from "../model/types.ts";
import { analyzeScopeFlow } from "../state/store.ts";
import { computeFlowMapLayout, isFlowMapLayout } from "./flow_layout.ts";

function overlaps(a: ScopeNodeLayout, b: ScopeNodeLayout): boolean {
  return (
    a.x < b.x + b.width &&
    a.x + a.width > b.x &&
    a.y < b.y + b.height &&
    a.y + a.height > b.y
  );
}

describe("unfolded flow map layout", () => {
  it("lays out cross-hierarchy cyclic flows without overlapping cards, groups, or non-orthogonal wires", () => {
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
      meta: { id: "g", name: "Demo", generatedAt: "", theme: { default: "dark" } },
      nodes: {
        user: {
          id: "user",
          parent: null,
          children: [],
          kind: "actor",
          shape: "person",
          name: "Architect",
          tech: [],
          tags: [],
          docIds: [],
          specIds: [],
          health: emptyHealth,
        },
        sys: {
          id: "sys",
          parent: null,
          children: ["sys.cli", "sys.viewer"],
          kind: "system",
          shape: "box",
          name: "Platform",
          tech: [],
          tags: [],
          docIds: [],
          specIds: [],
          health: emptyHealth,
        },
        "sys.cli": {
          id: "sys.cli",
          parent: "sys",
          children: ["sys.cli.watch", "sys.cli.srv"],
          kind: "container",
          shape: "cli",
          name: "CLI",
          tech: ["Rust"],
          tags: [],
          docIds: [],
          specIds: [],
          health: emptyHealth,
        },
        "sys.cli.watch": {
          id: "sys.cli.watch",
          parent: "sys.cli",
          children: [],
          kind: "component",
          shape: "queue",
          name: "FS Watcher",
          summary: "Watches workspace files",
          tech: [],
          tags: [],
          docIds: [],
          specIds: [],
          health: emptyHealth,
        },
        "sys.cli.srv": {
          id: "sys.cli.srv",
          parent: "sys.cli",
          children: [],
          kind: "component",
          shape: "box",
          name: "Dev Server",
          summary: "Serves hot-reloaded bundle",
          tech: [],
          tags: [],
          docIds: [],
          specIds: [],
          health: emptyHealth,
        },
        "sys.viewer": {
          id: "sys.viewer",
          parent: "sys",
          children: [],
          kind: "container",
          shape: "browser",
          name: "Viewer",
          tech: ["TS"],
          tags: [],
          docIds: [],
          specIds: [],
          health: emptyHealth,
        },
      },
      edges: {
        e1: { id: "e1", from: "sys.cli.watch", to: "sys.cli.srv", label: "Trigger rebuild", tags: [], docIds: [], specIds: [], health: emptyHealth },
        e2: { id: "e2", from: "user", to: "sys.cli.srv", label: "Save layout", tags: [], docIds: [], specIds: [], health: emptyHealth },
        e3: { id: "e3", from: "sys.viewer", to: "sys.cli.srv", label: "Poll reload", tags: [], docIds: [], specIds: [], health: emptyHealth },
        e4: { id: "e4", from: "sys.cli.srv", to: "sys.viewer", label: "Push bundle", tags: [], docIds: [], specIds: [], health: emptyHealth },
      },
      specs: {},
      flows: {
        empty: {
          id: "empty",
          name: "Empty",
          tags: [],
          steps: [],
          specIds: [],
          health: emptyHealth,
        },
        live: {
          id: "live",
          name: "Live Dev Flow",
          tags: [],
          steps: [
            { index: 0, from: "sys.cli.watch", to: "sys.cli.srv", edgeId: "e1", label: "Emit change" },
            { index: 1, from: "user", to: "sys.cli.srv", edgeId: "e2", label: "Drag & Save" },
            { index: 2, from: "sys.cli.srv", to: "sys.viewer", edgeId: "e4", label: "Reload page" },
            { index: 3, from: "sys.viewer", to: "sys.cli.srv", edgeId: "e3", label: "Poll /__reload" },
          ],
          specIds: [],
          health: emptyHealth,
        },
      },
      docs: {},
      scopes: {},
      facets: { tags: [], kinds: [], tech: [] },
    };

    const emptyMap = computeFlowMapLayout(graph, graph.flows.empty);
    assert.equal(emptyMap.nodes.length, 0);
    assert.equal(isFlowMapLayout(emptyMap), true);

    const layout = computeFlowMapLayout(graph, graph.flows.live);
    assert.equal(isFlowMapLayout(layout), true);
    assert.equal(layout.scopeId, "__flow__:live");
    assert.equal(layout.nodes.length, 4);
    assert.equal(layout.edges.length, 4);

    // Hierarchy breadcrumbs present for nested nodes, omitted for root actor
    assert.equal(layout.nodeBreadcrumbs["user"], undefined);
    assert.equal(layout.nodeBreadcrumbs["sys.cli.watch"], "Platform › CLI");
    assert.equal(layout.nodeBreadcrumbs["sys.viewer"], "Platform");

    // Zero overlapping cards
    for (let i = 0; i < layout.nodes.length; i++) {
      for (let j = i + 1; j < layout.nodes.length; j++) {
        assert.equal(
          overlaps(layout.nodes[i], layout.nodes[j]),
          false,
          `Overlap between ${layout.nodes[i].nodeId} and ${layout.nodes[j].nodeId}`,
        );
      }
    }

    // All wires remain orthogonal
    for (const edge of layout.edges) {
      for (let k = 0; k + 1 < edge.points.length; k++) {
        const dx = Math.abs(edge.points[k].x - edge.points[k + 1].x);
        const dy = Math.abs(edge.points[k].y - edge.points[k + 1].y);
        assert.equal(dx < 1e-6 || dy < 1e-6, true, `Non-orthogonal segment on ${edge.id}`);
      }
    }

    // Group frames must never overlap non-member cards or include participant parents
    for (const grp of layout.groups) {
      assert.equal(
        layout.nodes.some((n) => n.nodeId === grp.parentId),
        false,
        `Participant ${grp.parentId} should not also be drawn as a group frame`,
      );
      for (const n of layout.nodes) {
        const isMember =
          n.nodeId === grp.parentId ||
          graph.nodes[n.nodeId]?.parent === grp.parentId ||
          graph.nodes[graph.nodes[n.nodeId]?.parent ?? ""]?.parent === grp.parentId;
        if (!isMember) {
          const hit =
            grp.x < n.x + n.width &&
            grp.x + grp.width > n.x &&
            grp.y < n.y + n.height &&
            grp.y + grp.height > n.y;
          assert.equal(hit, false, `Group ${grp.parentId} overlapped non-member ${n.nodeId}`);
        }
      }
    }

    // Flow analysis maps each flow-step edge strictly to its step index
    const analysis = analyzeScopeFlow(graph, layout, graph.flows.live, 2);
    assert.equal(analysis.edgeFlowMeta.get("flow-step:0")?.state, "done");
    assert.equal(analysis.edgeFlowMeta.get("flow-step:1")?.state, "done");
    assert.equal(analysis.edgeFlowMeta.get("flow-step:2")?.state, "current");
    assert.equal(analysis.edgeFlowMeta.get("flow-step:3")?.state, "upcoming");
  });
});
