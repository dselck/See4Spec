import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { ViewportController, type Transform } from "./viewport.ts";

function mockViewportEnv() {
  const listeners = new Map<string, Array<(ev: unknown) => void>>();
  let stageTransform = "";
  const container = {
    classList: {
      add() {},
      remove() {},
    },
    getBoundingClientRect() {
      return { left: 0, top: 0, width: 800, height: 600 };
    },
    addEventListener(type: string, fn: (ev: unknown) => void) {
      if (!listeners.has(type)) listeners.set(type, []);
      listeners.get(type)!.push(fn);
    },
    setPointerCapture() {},
    releasePointerCapture() {},
  } as unknown as HTMLElement;

  const stage = {
    setAttribute(name: string, val: string) {
      if (name === "transform") stageTransform = val;
    },
  } as unknown as SVGGElement;

  const seen: Transform[] = [];
  const vp = new ViewportController(container, stage, (t) => seen.push(t));
  return { vp, seen, getStageTransform: () => stageTransform };
}

describe("viewport pan and zoom controller", () => {
  // @spec VWR-VIEW-01
  it("clamps zoom bounds and preserves cursor focal point during zoomAt and fitBounds", () => {
    const { vp, seen, getStageTransform } = mockViewportEnv();

    vp.setTransform({ x: 10, y: 20, scale: 99 });
    assert.equal(vp.getTransform().scale, 3.2);
    vp.setTransform({ x: 10, y: 20, scale: 0.01 });
    assert.equal(vp.getTransform().scale, 0.2);
    assert.ok(getStageTransform().includes("scale(0.2000)"));

    // Verify cursor focal point stays stationary in world space across zoomAt
    vp.setTransform({ x: 50, y: 80, scale: 1 });
    const clientX = 350;
    const clientY = 230;
    const before = vp.getTransform();
    const worldXBefore = (clientX - before.x) / before.scale;
    const worldYBefore = (clientY - before.y) / before.scale;

    vp.zoomAt(clientX, clientY, 1.5);
    const after = vp.getTransform();
    const worldXAfter = (clientX - after.x) / after.scale;
    const worldYAfter = (clientY - after.y) / after.scale;

    assert.ok(Math.abs(worldXBefore - worldXAfter) < 1e-6);
    assert.ok(Math.abs(worldYBefore - worldYAfter) < 1e-6);

    vp.fitBounds({ width: 400, height: 300 }, 50, false);
    const fit = vp.getTransform();
    assert.ok(fit.scale >= 0.2 && fit.scale <= 1.25);

    vp.fitBounds({ width: 4000, height: 400 }, 50, false);
    assert.equal(vp.getTransform().scale, 0.2);

    // Inset-aware fitBounds shifts center away from right inspector / bottom HUD
    vp.fitBounds({ width: 400, height: 300 }, 40, false, { right: 400, bottom: 100 });
    const insetFit = vp.getTransform();
    const worldCenterX = 200 * insetFit.scale + insetFit.x;
    const worldCenterY = 150 * insetFit.scale + insetFit.y;
    assert.ok(Math.abs(worldCenterX - 200) < 1e-6);
    assert.ok(Math.abs(worldCenterY - 250) < 1e-6);

    // focusRect frames a sub-region inside insets and isRectComfortablyVisible verifies bounds
    vp.focusRect({ x: 100, y: 100, width: 200, height: 120 }, 40, false, { bottom: 100 }, 1.15);
    assert.equal(vp.isRectComfortablyVisible({ x: 100, y: 100, width: 200, height: 120 }, { bottom: 100 }), true);
    assert.equal(vp.isRectComfortablyVisible({ x: 5000, y: 5000, width: 200, height: 120 }, { bottom: 100 }), false);
    assert.ok(seen.length >= 7);
  });
});
