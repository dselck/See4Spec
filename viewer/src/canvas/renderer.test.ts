import assert from "node:assert/strict";
import { describe, it } from "node:test";
import type { CompiledGraph, NodeShape, VerificationRollup } from "../model/types.ts";
import {
  findNodeDiffStatus,
  formatEdgePillText,
  healthLabel,
  healthStatusClass,
  isEdgeSelected,
  pointsToRoundedOrthogonalPath,
  shapeIconPath,
  wrapText,
} from "./renderer.ts";

describe("canvas renderer helpers", () => {
  // @spec VWR-UI-01
  it("wraps text, formats rounded orthogonal paths, and maps shapes, health, and diff status", () => {
    const wrapped = wrapText("See4Spec Visual Architecture Platform Explorer", 16, 2);
    assert.equal(wrapped.length, 2);
    assert.ok(wrapped[1].endsWith("…"));

    const peerWrapped = wrapText("Authorized laptops, desktops, and mobile devices", 32, 2);
    assert.deepEqual(peerWrapped, ["Authorized laptops, desktops,", "and mobile devices"]);

    const pillText = formatEdgePillText("Stores hardware-bound keys in OS enclave (+3)", 4);
    assert.ok(pillText.endsWith("(+3)"));
    assert.ok(pillText.length <= 24);

    const straight = pointsToRoundedOrthogonalPath(
      [
        { x: 0, y: 10 },
        { x: 100, y: 10 },
      ],
      10,
    );
    assert.equal(straight, "M 0 10 L 100 10");

    const curved = pointsToRoundedOrthogonalPath(
      [
        { x: 0, y: 0 },
        { x: 50, y: 0 },
        { x: 50, y: 50 },
      ],
      10,
    );
    assert.ok(curved.includes(" Q 50.00 0.00 "));

    const shapes: NodeShape[] = ["box", "person", "database", "queue", "browser", "cli", "hex"];
    const paths = new Set(shapes.map((s) => shapeIconPath(s)));
    assert.equal(paths.size, 7);

    const hNone: VerificationRollup = { total: 0, passed: 0, failed: 0, skipped: 0, linked: 0, untraced: 0 };
    const hPass: VerificationRollup = { total: 3, passed: 3, failed: 0, skipped: 0, linked: 0, untraced: 0 };
    const hFail: VerificationRollup = { total: 3, passed: 2, failed: 1, skipped: 0, linked: 0, untraced: 0 };
    const hLink: VerificationRollup = { total: 2, passed: 0, failed: 0, skipped: 0, linked: 2, untraced: 0 };
    const hPart: VerificationRollup = { total: 2, passed: 0, failed: 0, skipped: 0, linked: 1, untraced: 1 };

    assert.equal(healthStatusClass(hNone), "none");
    assert.equal(healthStatusClass(hPass), "passed");
    assert.equal(healthStatusClass(hFail), "failed");
    assert.equal(healthStatusClass(hLink), "linked");
    assert.equal(healthStatusClass(hPart), "partial");
    assert.equal(healthLabel(hPass), "3/3 pass");
    assert.equal(healthLabel(hFail), "1 fail · 3");
    assert.equal(healthLabel(hLink), "2/2 traced");

    const graph: CompiledGraph = {
      v: 1,
      meta: { id: "g", name: "G", generatedAt: "", theme: { default: "dark" } },
      nodes: {
        parent: {
          id: "parent",
          parent: null,
          children: ["parent.child"],
          kind: "system",
          shape: "box",
          name: "Parent",
          tech: [],
          tags: [],
          docIds: [],
          specIds: [],
          health: hNone,
        },
        "parent.child": {
          id: "parent.child",
          parent: "parent",
          children: [],
          kind: "container",
          shape: "box",
          name: "Child",
          tech: [],
          tags: [],
          docIds: [],
          specIds: ["SP-1"],
          health: hNone,
        },
      },
      edges: {},
      specs: {},
      flows: {},
      docs: {},
      scopes: {},
      facets: { tags: [], kinds: [], tech: [] },
      diff: {
        baseLabel: "main",
        headLabel: "HEAD",
        counts: { added: 0, modified: 1, removed: 0 },
        nodes: {},
        edges: {},
        specs: { "SP-1": { status: "modified", changes: ["text changed"] } },
        flows: {},
      },
    };
    assert.deepEqual(findNodeDiffStatus(graph, graph.nodes.parent), {
      status: "modified",
      direct: false,
    });

    assert.equal(
      isEdgeSelected(
        { type: "edge", id: "e1", underlyingEdgeIds: ["u1"] },
        {
          id: "scope:e0",
          from: "a",
          to: "b",
          underlyingEdgeIds: ["u1"],
          label: "Calls",
          points: [],
          labelPos: { x: 0, y: 0 },
        },
      ),
      true,
    );
  });
});
