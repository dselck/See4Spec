import assert from "node:assert/strict";
import { describe, it } from "node:test";
import type { CompiledGraph } from "../model/types.ts";
import { routeScopeEdges } from "../canvas/filter_layout.ts";
import {
  analyzeScopeFlow,
  applyLayoutDraftToScope,
  buildLayoutOverridesPayload,
  computeVisibleSubgraph,
  countActiveFilters,
  createInitialState,
  findSpecTargetScope,
  getBreadcrumbs,
  getNodeHierarchyPath,
  isAncestorOrSelf,
  resolveStepScope,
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

  // @spec VWR-FILT-01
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

  it("resolves per-step flow scopes, ancestor participation, and collapsed internal step hints", () => {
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
      meta: { id: "g", name: "Platform", generatedAt: "", theme: { default: "dark" } },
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
        plat: {
          id: "plat",
          parent: null,
          children: ["plat.cli", "plat.core"],
          kind: "system",
          shape: "box",
          name: "See4Spec",
          tech: [],
          tags: [],
          docIds: [],
          specIds: [],
          health: emptyHealth,
        },
        "plat.cli": {
          id: "plat.cli",
          parent: "plat",
          children: ["plat.cli.srv"],
          kind: "container",
          shape: "cli",
          name: "CLI",
          tech: [],
          tags: [],
          docIds: [],
          specIds: [],
          health: emptyHealth,
        },
        "plat.cli.srv": {
          id: "plat.cli.srv",
          parent: "plat.cli",
          children: [],
          kind: "component",
          shape: "box",
          name: "Dev Server",
          tech: [],
          tags: [],
          docIds: [],
          specIds: [],
          health: emptyHealth,
        },
        "plat.core": {
          id: "plat.core",
          parent: "plat",
          children: ["plat.core.diff"],
          kind: "container",
          shape: "box",
          name: "Core",
          tech: [],
          tags: [],
          docIds: [],
          specIds: [],
          health: emptyHealth,
        },
        "plat.core.diff": {
          id: "plat.core.diff",
          parent: "plat.core",
          children: [],
          kind: "component",
          shape: "box",
          name: "Diff Engine",
          tech: [],
          tags: [],
          docIds: [],
          specIds: [],
          health: emptyHealth,
        },
      },
      edges: {
        e1: {
          id: "e1",
          from: "user",
          to: "plat.cli",
          label: "Run CLI",
          tags: [],
          docIds: [],
          specIds: [],
          health: emptyHealth,
        },
        e2: {
          id: "e2",
          from: "plat.cli",
          to: "plat.core",
          label: "Validate",
          tags: [],
          docIds: [],
          specIds: [],
          health: emptyHealth,
        },
        e3: {
          id: "e3",
          from: "user",
          to: "plat.cli.srv",
          label: "Drag layout",
          tags: [],
          docIds: [],
          specIds: [],
          health: emptyHealth,
        },
        e4: {
          id: "e4",
          from: "plat.cli",
          to: "plat.core.diff",
          label: "Compute diff",
          tags: [],
          docIds: [],
          specIds: [],
          health: emptyHealth,
        },
      },
      specs: {},
      flows: {
        f1: {
          id: "f1",
          name: "Multi-level flow",
          tags: [],
          steps: [
            { index: 0, from: "user", to: "plat.cli", edgeId: "e1", label: "Invoke" },
            { index: 1, from: "plat.cli", to: "plat.core", edgeId: "e2", label: "Parse" },
            { index: 2, from: "user", to: "plat.cli.srv", edgeId: "e3", label: "Save pins" },
            { index: 3, from: "plat.cli", to: "plat.core.diff", edgeId: "e4", label: "Diff" },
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
            { nodeId: "user", role: "internal", x: 0, y: 0, width: 240, height: 96 },
            { nodeId: "plat", role: "internal", x: 300, y: 0, width: 240, height: 96 },
          ],
          edges: [
            {
              id: "root:e0",
              from: "user",
              to: "plat",
              underlyingEdgeIds: ["e1", "e3"],
              label: "Run CLI (+1)",
              points: [],
              labelPos: { x: 0, y: 0 },
            },
          ],
        },
        plat: {
          scopeId: "plat",
          bounds: { width: 800, height: 400 },
          nodes: [
            { nodeId: "user", role: "ghost_in", x: 0, y: 0, width: 200, height: 80 },
            { nodeId: "plat.cli", role: "internal", x: 260, y: 0, width: 240, height: 96 },
            { nodeId: "plat.core", role: "internal", x: 560, y: 0, width: 240, height: 96 },
          ],
          edges: [
            {
              id: "plat:e0",
              from: "user",
              to: "plat.cli",
              underlyingEdgeIds: ["e1", "e3"],
              label: "Run CLI (+1)",
              points: [],
              labelPos: { x: 0, y: 0 },
            },
            {
              id: "plat:e1",
              from: "plat.cli",
              to: "plat.core",
              underlyingEdgeIds: ["e2", "e4"],
              label: "Validate (+1)",
              points: [],
              labelPos: { x: 0, y: 0 },
            },
          ],
        },
        "plat.cli": {
          scopeId: "plat.cli",
          bounds: { width: 600, height: 300 },
          nodes: [
            { nodeId: "user", role: "ghost_in", x: 0, y: 0, width: 200, height: 80 },
            { nodeId: "plat.cli.srv", role: "internal", x: 260, y: 0, width: 240, height: 96 },
          ],
          edges: [
            {
              id: "cli:e0",
              from: "user",
              to: "plat.cli.srv",
              underlyingEdgeIds: ["e3"],
              label: "Drag layout",
              points: [],
              labelPos: { x: 0, y: 0 },
            },
          ],
        },
        "plat.core": {
          scopeId: "plat.core",
          bounds: { width: 600, height: 300 },
          nodes: [
            { nodeId: "plat.cli", role: "ghost_in", x: 0, y: 0, width: 200, height: 80 },
            { nodeId: "plat.core.diff", role: "internal", x: 260, y: 0, width: 240, height: 96 },
          ],
          edges: [
            {
              id: "core:e0",
              from: "plat.cli",
              to: "plat.core.diff",
              underlyingEdgeIds: ["e4"],
              label: "Compute diff",
              points: [],
              labelPos: { x: 0, y: 0 },
            },
          ],
        },
      },
      facets: { tags: [], kinds: [], tech: [] },
    };

    assert.equal(isAncestorOrSelf(graph, "plat", "plat.cli.srv"), true);
    assert.equal(isAncestorOrSelf(graph, "plat.core", "plat.cli.srv"), false);
    assert.deepEqual(getNodeHierarchyPath(graph, "plat.cli.srv"), ["See4Spec", "CLI"]);
    assert.deepEqual(getNodeHierarchyPath(graph, "user"), []);

    const flow = graph.flows.f1;
    // Step 0 (user -> plat.cli) resolves into "plat" rather than staying at "root"
    assert.equal(resolveStepScope(graph, flow.steps[0], "root"), "plat");
    // Step 1 (plat.cli -> plat.core) keeps "plat" via hysteresis
    assert.equal(resolveStepScope(graph, flow.steps[1], "plat"), "plat");
    // Step 2 (user -> plat.cli.srv) dives into "plat.cli"
    assert.equal(resolveStepScope(graph, flow.steps[2], "plat"), "plat.cli");
    // Step 3 (plat.cli -> plat.core.diff) switches to "plat.core"
    assert.equal(resolveStepScope(graph, flow.steps[3], "plat.cli"), "plat.core");

    // At root during step 1 (plat.cli -> plat.core), "plat" is a collapsed participant & collapsedActiveNodeId
    const rootAnalysis = analyzeScopeFlow(graph, graph.scopes.root, flow, 1);
    assert.equal(rootAnalysis.participantNodeIds.has("plat"), true);
    assert.equal(rootAnalysis.collapsedActiveNodeId, "plat");
    assert.equal(rootAnalysis.edgeFlowMeta.get("root:e0")?.state, "done");
    assert.deepEqual(rootAnalysis.edgeFlowMeta.get("root:e0")?.stepNumbers, [1, 3]);

    // Inside plat during step 1, plat:e1 is current and exposes activeStepLabel
    const platAnalysis = analyzeScopeFlow(graph, graph.scopes.plat, flow, 1);
    assert.equal(platAnalysis.edgeFlowMeta.get("plat:e1")?.state, "current");
    assert.equal(platAnalysis.edgeFlowMeta.get("plat:e1")?.activeStepNumber, 2);
    assert.equal(platAnalysis.edgeFlowMeta.get("plat:e1")?.activeStepLabel, "Parse");
    assert.equal(platAnalysis.collapsedActiveNodeId, null);
  });
});
