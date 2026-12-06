import type { CompiledGraph } from "../model/types.ts";
import { searchGraph, type SearchHit, type ViewerState } from "../state/store.ts";

export interface PaletteCallbacks {
  onClose: () => void;
  onPick: (hit: SearchHit) => void;
}

export function createCommandPalette(cb: PaletteCallbacks) {
  const backdrop = document.createElement("div");
  backdrop.className = "palette-backdrop hidden";

  const modal = document.createElement("div");
  modal.className = "palette-modal";
  modal.addEventListener("click", (e) => e.stopPropagation());

  const input = document.createElement("input");
  input.className = "palette-input";
  input.type = "text";
  input.placeholder = "Jump to node, spec ID (e.g. CORE-VAL-01), or flow…";

  const results = document.createElement("div");
  results.className = "palette-results";

  modal.append(input, results);
  backdrop.appendChild(modal);

  let currentGraph: CompiledGraph | null = null;
  let hits: SearchHit[] = [];
  let activeIdx = 0;

  backdrop.addEventListener("click", cb.onClose);

  input.addEventListener("input", () => {
    renderHits();
  });

  input.addEventListener("keydown", (ev) => {
    if (ev.key === "Escape") {
      ev.preventDefault();
      cb.onClose();
    } else if (ev.key === "ArrowDown") {
      ev.preventDefault();
      if (hits.length > 0) {
        activeIdx = (activeIdx + 1) % hits.length;
        paintActive();
      }
    } else if (ev.key === "ArrowUp") {
      ev.preventDefault();
      if (hits.length > 0) {
        activeIdx = (activeIdx - 1 + hits.length) % hits.length;
        paintActive();
      }
    } else if (ev.key === "Enter") {
      ev.preventDefault();
      const hit = hits[activeIdx];
      if (hit) cb.onPick(hit);
    }
  });

  function renderHits(): void {
    if (!currentGraph) return;
    hits = searchGraph(currentGraph, input.value);
    activeIdx = 0;
    results.replaceChildren();
    if (hits.length === 0) {
      const empty = document.createElement("div");
      empty.className = "palette-item-sub";
      empty.style.padding = "12px";
      empty.textContent = "No matching nodes, specs, or flows.";
      results.appendChild(empty);
      return;
    }

    hits.forEach((hit, idx) => {
      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = `palette-item ${idx === activeIdx ? "active" : ""}`;

      const left = document.createElement("div");
      const t = document.createElement("div");
      t.textContent = hit.title;
      const sub = document.createElement("div");
      sub.className = "palette-item-sub";
      sub.textContent = hit.subtitle;
      left.append(t, sub);

      const badge = document.createElement("span");
      badge.className = "pill";
      badge.textContent = hit.badge;

      btn.append(left, badge);
      btn.addEventListener("click", () => cb.onPick(hit));
      results.appendChild(btn);
    });
  }

  function paintActive(): void {
    Array.from(results.children).forEach((child, idx) => {
      child.classList.toggle("active", idx === activeIdx);
    });
  }

  function update(graph: CompiledGraph, state: ViewerState): void {
    currentGraph = graph;
    if (!state.paletteOpen) {
      backdrop.classList.add("hidden");
      return;
    }
    const wasHidden = backdrop.classList.contains("hidden");
    backdrop.classList.remove("hidden");
    if (wasHidden) {
      input.value = "";
      renderHits();
      queueMicrotask(() => input.focus());
    }
  }

  return { el: backdrop, update };
}
