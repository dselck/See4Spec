import assert from "node:assert/strict";
import { describe, it } from "node:test";
import type { CompiledGraph } from "../model/types.ts";
import { routeScopeEdges } from "../canvas/filter_layout.ts";
import {
  applyLayoutDraftToScope,
  buildLayoutOverridesPayload,
  computeVisibleSubgraph,
  countActiveFilters,
  createInitialState,
  findSpecTargetScope,
  getBreadcrumbs,
  searchGraph,
  Store,
} from "./store.ts";

function sampleGraph(): CompiledGraph {
  const emptyHealth = {
    total: 0,
    passed: 0,
    failed: 0,
    skipped: 0,
    linked: 0,
    untraced: 0,
  };
  return {
    v: 1,
    meta: {
      id: "demo",
      name: "Demo System",
      generatedAt: "2026-12-05T00:00:00Z",
      theme: { default: "dark" },
    },
    nodes: {
      sys: {
        id: "sys",
        parent: null,
        children: ["sys.api", "sys.db"],
        kind: "system",
        shape: "box",
        name: "Platform",
        tech: [],
        tags: ["core"],
        docIds: [],
        specIds: [],
        health: { total: 1, passed: 1, failed: 0, skipped: 0, linked: 0, untraced: 0 },
      },
      "sys.api": {
        id: "sys.api",
        parent: "sys",
        children: [],
        kind: "container",
        shape: "box",
        name: "API Server",
        tech: ["Rust"],
        tags: ["core", "backend"],
        docIds: [],
        specIds: ["API-01"],
        health: { total: 1, passed: 1, failed: 0, skipped: 0, linked: 0, untraced: 0 },
      },
      "sys.db": {
        id: "sys.db",
        parent: "sys",
        children: [],
        kind: "container",
        shape: "database",
        name: "Postgres",
        tech: ["PostgreSQL"],
        tags: ["storage"],
        docIds: [],
        specIds: [],
        health: emptyHealth,
      },
      ext: {
        id: "ext",
        parent: null,
        children: [],
        kind: "actor",
        shape: "person",
        external: true,
        name: "Developer",
        tech: [],
        tags: ["user"],
        docIds: [],
        specIds: [],
        health: emptyHealth,
      },
    },
    edges: {
      e1: {
        id: "e1",
        from: "ext",
        to: "sys.api",
        label: "Calls",
        tags: [],
        docIds: [],
        specIds: [],
        health: emptyHealth,
      },
      e2: {
        id: "e2",
        from: "sys.api",
        to: "sys.db",
        label: "Queries",
        tags: [],
        docIds: [],
        specIds: [],
        health: emptyHealth,
      },
    },
    specs: {
      "API-01": {
        id: "API-01",
        title: "Respond to healthcheck",
        kind: "functional",
        status: "accepted",
        level: "container",
        target: { type: "node", id: "sys.api" },
        text: "Returns 200 OK",
        docIds: [],
        traces: [],
        verifyState: "passed",
      },
    },
    flows: {
      "req-flow": {
        id: "req-flow",
        name: "Request Flow",
        tags: [],
        steps: [
          { index: 0, from: "ext", to: "sys.api", edgeId: "e1", label: "Send" },
          { index: 1, from: "sys.api", to: "sys.db", edgeId: "e2", label: "Read" },
        ],
        specIds: [],
        health: emptyHealth,
      },
    },
    docs: {},
    scopes: {
      root: {
        scopeId: "root",
        bounds: { width: 800, height: 400 },
        nodes: [
          { nodeId: "ext", role: "internal", x: 0, y: 0, width: 240, height: 100 },
          { nodeId: "sys", role: "internal", x: 300, y: 0, width: 240, height: 100 },
        ],
        edges: [],
      },
      sys: {
        scopeId: "sys",
        bounds: { width: 800, height: 400 },
        nodes: [
          { nodeId: "ext", role: "ghost_in", x: 0, y: 0, width: 200, height: 80 },
          { nodeId: "sys.api", role: "internal", x: 260, y: 0, width: 240, height: 100 },
          { nodeId: "sys.db", role: "internal", x: 560, y: 0, width: 240, height: 100 },
        ],
        edges: [],
      },
    },
    facets: {
      tags: ["core", "backend", "storage", "user"],
      kinds: ["actor", "system", "container"],
      tech: ["Rust", "PostgreSQL"],
    },
  };
}

describe("viewer store navigation and filtering", () => {
  // @spec VWR-NAV-01
  it("computes C4 breadcrumb hierarchy and resolves spec target scopes", () => {
    const graph = sampleGraph();
    const crumbs = getBreadcrumbs(graph, "sys.api");
    assert.deepEqual(
      crumbs.map((c) => c.id),
      ["root", "sys", "sys.api"],
    );

    const specTarget = findSpecTargetScope(graph, graph.specs["API-01"]);
    assert.equal(specTarget.scopeId, "sys");
    assert.deepEqual(specTarget.selection, {
      type: "node",
      id: "sys.api",
      highlightSpecId: "API-01",
    });
  });

  // @spec VWR-FILT-01
  it("filters nodes by tag/verification and slices 1-hop blast radius", () => {
    const graph = sampleGraph();
    const state = createInitialState("dark");

    // Tag filter inside sys scope
    const byTag = computeVisibleSubgraph(graph, "sys", {
      ...state.filters,
      tags: ["storage"],
    });
    assert.equal(byTag.isFiltered, true);
    assert.deepEqual(Array.from(byTag.nodeIds), ["sys.db"]);

    // 1-hop blast radius from ext reaches sys.api but not sys.db
    const hop1 = computeVisibleSubgraph(graph, "root", {
      ...state.filters,
      focusNodeId: "ext",
      focusHops: 1,
    });
    assert.equal(hop1.nodeIds.has("ext"), true);
    assert.equal(hop1.nodeIds.has("sys.api"), true);
    assert.equal(hop1.nodeIds.has("sys.db"), false);

    // Fuzzy search finds spec by ID
    const hits = searchGraph(graph, "API-01");
    assert.equal(hits[0]?.kind, "spec");
    assert.equal(hits[0]?.id, "API-01");

    // Diff changesOnly filter slices down to changed nodes & edges
    graph.diff = {
      baseLabel: "main",
      headLabel: "HEAD",
      counts: { added: 1, modified: 0, removed: 0 },
      nodes: {
        "sys.db": { status: "added", changes: ["Added Database"] },
      },
      edges: {
        e2: { status: "added", changes: ["Added edge"] },
      },
      specs: {},
      flows: {},
    };
    const diffOnly = computeVisibleSubgraph(graph, "root", {
      ...state.filters,
      changesOnly: true,
    });
    assert.equal(diffOnly.isFiltered, true);
    assert.equal(diffOnly.nodeIds.has("sys.db"), true);
    assert.equal(diffOnly.nodeIds.has("sys.api"), true);
    assert.equal(diffOnly.nodeIds.has("ext"), false);
  });

  // @spec VWR-EDIT-01
  it("applies layout draft overrides cleanly and serializes .arch-layout.json payloads", () => {
    const graph = sampleGraph();
    const draft = {
      root: {
        ext: { x: 40, y: 240 },
      },
      emptyScope: {},
    };
    const payload = buildLayoutOverridesPayload(draft);
    assert.equal(payload.v, 1);
    assert.deepEqual(payload.scopes, {
      root: { nodes: { ext: { x: 40, y: 240 } } },
    });

    const baseScope = {
      ...graph.scopes.root,
      edges: [
        {
          id: "e_root",
          from: "ext",
          to: "sys",
          underlyingEdgeIds: ["e1"],
          label: "Calls",
          points: [
            { x: 240, y: 50 },
            { x: 300, y: 50 },
          ],
          labelPos: { x: 270, y: 50 },
        },
      ],
    };
    const nextScope = applyLayoutDraftToScope(
      baseScope,
      draft.root,
      routeScopeEdges,
    );
    const movedExt = nextScope.nodes.find((n) => n.nodeId === "ext")!;
    assert.equal(movedExt.x, 40);
    assert.equal(movedExt.y, 240);

    const rerouted = nextScope.edges[0];
    assert.equal(rerouted.points[0].x, movedExt.x + movedExt.width);
    assert.ok(
      rerouted.points[0].y >= movedExt.y &&
        rerouted.points[0].y <= movedExt.y + movedExt.height,
    );
    for (let i = 1; i < rerouted.points.length; i++) {
      const a = rerouted.points[i - 1];
      const b = rerouted.points[i];
      assert.ok(Math.abs(a.x - b.x) < 1e-6 || Math.abs(a.y - b.y) < 1e-6);
    }

    // Filters non-finite coords and updates scope frame/bounds when nodes move far out
    const sanitized = buildLayoutOverridesPayload({
      root: {
        ext: { x: 12.345, y: Number.NaN },
        sys: { x: 48, y: 96 },
      },
    });
    assert.deepEqual(sanitized.scopes.root.nodes, { sys: { x: 48, y: 96 } });

    const framedScope = applyLayoutDraftToScope(
      {
        ...baseScope,
        frame: { x: 0, y: 0, width: 500, height: 200 },
      },
      { sys: { x: 960, y: 520 } },
      routeScopeEdges,
    );
    assert.ok(framedScope.bounds.width >= 960 + 240);
    assert.ok((framedScope.frame?.width ?? 0) >= 960);
  });

  it("supports Store pub/sub, verify/kind filters, broadening, and edge/flow spec targeting", () => {
    const graph = sampleGraph();
    const store = new Store(createInitialState("blueprint"));
    let notifications = 0;
    const unsub = store.subscribe(() => {
      notifications++;
    });
    store.setState({ theme: "dark" });
    assert.equal(notifications, 1);
    store.setState((prev) => prev);
    assert.equal(notifications, 1);
    unsub();
    store.setState({ theme: "light" });
    assert.equal(notifications, 1);

    // Filter count and verify filters (passed vs failing vs untraced)
    const baseFilters = createInitialState("dark").filters;
    assert.equal(countActiveFilters(baseFilters), 0);

    const passedSlice = computeVisibleSubgraph(graph, "sys", {
      ...baseFilters,
      verify: "passed",
    });
    assert.equal(passedSlice.nodeIds.has("sys.api"), true);
    assert.equal(passedSlice.nodeIds.has("sys.db"), false);

    // Scope broadening when local scope has 0 matches for kind: "actor"
    const broadened = computeVisibleSubgraph(graph, "sys", {
      ...baseFilters,
      kinds: ["actor"],
    });
    assert.deepEqual(Array.from(broadened.nodeIds), ["ext"]);

    // 2-hop blast radius from ext reaches sys.db as well
    const hop2 = computeVisibleSubgraph(graph, "root", {
      ...baseFilters,
      focusNodeId: "ext",
      focusHops: 2,
    });
    assert.equal(hop2.nodeIds.has("sys.db"), true);

    // Edge and flow spec target scope resolution
    graph.specs["EDGE-1"] = {
      id: "EDGE-1",
      title: "SQL query contract",
      kind: "contract",
      status: "accepted",
      level: "contract",
      target: { type: "edge", id: "e2" },
      docIds: [],
      traces: [],
      verifyState: "linked",
    };
    graph.specs["FLOW-1"] = {
      id: "FLOW-1",
      title: "Request end to end",
      kind: "functional",
      status: "accepted",
      level: "flow",
      target: { type: "flow", id: "req-flow" },
      docIds: [],
      traces: [],
      verifyState: "linked",
    };
    const edgeTarget = findSpecTargetScope(graph, graph.specs["EDGE-1"]);
    assert.equal(edgeTarget.scopeId, "sys");
    assert.equal(edgeTarget.selection?.type, "edge");

    const flowTarget = findSpecTargetScope(graph, graph.specs["FLOW-1"]);
    assert.equal(flowTarget.scopeId, "root");
    assert.equal(flowTarget.selection?.type, "flow");

    const flowHits = searchGraph(graph, "Request Flow");
    assert.equal(flowHits[0]?.kind, "flow");

    assert.equal(store.getState().edgeLabelMode, "auto");
    store.setState({ edgeLabelMode: "hover" });
    assert.equal(store.getState().edgeLabelMode, "hover");
  });
});
