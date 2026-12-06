export interface Transform {
  x: number;
  y: number;
  scale: number;
}

// @spec-def VWR-VIEW-01: Clamp zoom bounds and preserve cursor focal point during pan/zoom
// KIND: functional
// GIVEN A canvas viewport with bounds and an initial transform
// WHEN `zoomAt`, `setTransform`, or `fitBounds` updates the SVG transform
// THEN Clamps scale to `[0.2, 3.2]` and keeps the cursor focal point stationary in world coordinates
export class ViewportController {
  private transform: Transform = { x: 40, y: 40, scale: 1 };
  private dragging = false;
  private dragStart = { x: 0, y: 0, tx: 0, ty: 0 };
  private rafAnim: number | null = null;

  constructor(
    private readonly container: HTMLElement,
    private readonly stage: SVGGElement,
    private readonly onTransform?: (t: Transform) => void,
  ) {
    this.bindEvents();
  }

  getTransform(): Transform {
    return { ...this.transform };
  }

  setTransform(next: Transform): void {
    this.transform = {
      x: next.x,
      y: next.y,
      scale: Math.min(3.2, Math.max(0.2, next.scale)),
    };
    this.stage.setAttribute(
      "transform",
      `translate(${this.transform.x.toFixed(2)}, ${this.transform.y.toFixed(2)}) scale(${this.transform.scale.toFixed(4)})`,
    );
    this.onTransform?.(this.transform);
  }

  fitBounds(bounds: { width: number; height: number }, padding = 56, animate = true): void {
    const rect = this.container.getBoundingClientRect();
    const w = Math.max(rect.width, 320);
    const h = Math.max(rect.height, 240);
    const bw = Math.max(bounds.width, 1);
    const bh = Math.max(bounds.height, 1);
    const scale = Math.min(1.25, Math.max(0.25, Math.min((w - padding * 2) / bw, (h - padding * 2) / bh)));
    const x = (w - bw * scale) / 2;
    const y = (h - bh * scale) / 2;
    if (animate) {
      this.animateTo({ x, y, scale });
    } else {
      this.setTransform({ x, y, scale });
    }
  }

  zoomBy(factor: number): void {
    const rect = this.container.getBoundingClientRect();
    const cx = rect.width / 2;
    const cy = rect.height / 2;
    this.zoomAt(cx, cy, factor);
  }

  zoomAt(clientOffsetX: number, clientOffsetY: number, factor: number): void {
    const oldScale = this.transform.scale;
    const nextScale = Math.min(3.2, Math.max(0.2, oldScale * factor));
    const ratio = nextScale / oldScale;
    const x = clientOffsetX - (clientOffsetX - this.transform.x) * ratio;
    const y = clientOffsetY - (clientOffsetY - this.transform.y) * ratio;
    this.setTransform({ x, y, scale: nextScale });
  }

  private animateTo(target: Transform, durationMs = 220): void {
    if (this.rafAnim !== null) {
      cancelAnimationFrame(this.rafAnim);
      this.rafAnim = null;
    }
    const start = { ...this.transform };
    const t0 = performance.now();
    const step = (now: number) => {
      const p = Math.min(1, (now - t0) / durationMs);
      const ease = 1 - Math.pow(1 - p, 3);
      this.setTransform({
        x: start.x + (target.x - start.x) * ease,
        y: start.y + (target.y - start.y) * ease,
        scale: start.scale + (target.scale - start.scale) * ease,
      });
      if (p < 1) {
        this.rafAnim = requestAnimationFrame(step);
      } else {
        this.rafAnim = null;
      }
    };
    this.rafAnim = requestAnimationFrame(step);
  }

  private bindEvents(): void {
    this.container.addEventListener(
      "wheel",
      (ev: WheelEvent) => {
        ev.preventDefault();
        const rect = this.container.getBoundingClientRect();
        const ox = ev.clientX - rect.left;
        const oy = ev.clientY - rect.top;
        const factor = ev.deltaY < 0 ? 1.12 : 1 / 1.12;
        this.zoomAt(ox, oy, factor);
      },
      { passive: false },
    );

    this.container.addEventListener("pointerdown", (ev: PointerEvent) => {
      if (ev.button !== 0) return;
      const target = ev.target as Element | null;
      if (target && target.closest("[data-interactive='true']")) return;
      this.dragging = true;
      this.dragStart = {
        x: ev.clientX,
        y: ev.clientY,
        tx: this.transform.x,
        ty: this.transform.y,
      };
      this.container.classList.add("panning");
      this.container.setPointerCapture(ev.pointerId);
    });

    this.container.addEventListener("pointermove", (ev: PointerEvent) => {
      if (!this.dragging) return;
      const dx = ev.clientX - this.dragStart.x;
      const dy = ev.clientY - this.dragStart.y;
      this.setTransform({
        ...this.transform,
        x: this.dragStart.tx + dx,
        y: this.dragStart.ty + dy,
      });
    });

    const endDrag = (ev: PointerEvent) => {
      if (!this.dragging) return;
      this.dragging = false;
      this.container.classList.remove("panning");
      try {
        this.container.releasePointerCapture(ev.pointerId);
      } catch {
        // ignore if not captured
      }
    };

    this.container.addEventListener("pointerup", endDrag);
    this.container.addEventListener("pointercancel", endDrag);
  }
}
