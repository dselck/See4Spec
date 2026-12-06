import type { CompiledGraph, NodeKind } from "../model/types.ts";
import {
  hasActiveFilters,
  type VerifyFilter,
  type ViewerState,
} from "../state/store.ts";

export interface FilterBarCallbacks {
  onToggleKind: (kind: NodeKind) => void;
  onToggleTag: (tag: string) => void;
  onSetVerify: (verify: VerifyFilter) => void;
  onFocusSelected: (hops: 1 | 2) => void;
  onClearFocus: () => void;
  onClearAll: () => void;
}

export function createFilterOverlay(cb: FilterBarCallbacks) {
  const popover = document.createElement("div");
  popover.className = "filter-popover hidden";
  popover.addEventListener("click", (ev) => ev.stopPropagation());

  const activeStrip = document.createElement("div");
  activeStrip.className = "active-filters-strip hidden";
  activeStrip.addEventListener("click", (ev) => ev.stopPropagation());

  function update(graph: CompiledGraph, state: ViewerState): void {
    // 1. Floating popover (only rendered visible when user opens Filter)
    popover.classList.toggle("hidden", !state.filterPopoverOpen);
    if (state.filterPopoverOpen) {
      popover.replaceChildren();

      if (graph.facets.kinds.length > 0) {
        const sec = section("C4 Level");
        for (const kind of graph.facets.kinds) {
          const chip = mkChip(
            kind,
            state.filters.kinds.includes(kind),
            () => cb.onToggleKind(kind),
          );
          sec.chips.appendChild(chip);
        }
        popover.appendChild(sec.wrap);
      }

      if (graph.facets.tags.length > 0) {
        const sec = section("Tags");
        for (const tag of graph.facets.tags.slice(0, 12)) {
          const chip = mkChip(
            `#${tag}`,
            state.filters.tags.includes(tag),
            () => cb.onToggleTag(tag),
          );
          sec.chips.appendChild(chip);
        }
        popover.appendChild(sec.wrap);
      }

      const verifySec = section("Verification");
      const verifyOpts: { value: VerifyFilter; label: string }[] = [
        { value: "all", label: "All" },
        { value: "passed", label: "Passing" },
        { value: "failing", label: "Failing" },
        { value: "untraced", label: "Untraced" },
      ];
      for (const opt of verifyOpts) {
        verifySec.chips.appendChild(
          mkChip(opt.label, state.filters.verify === opt.value, () =>
            cb.onSetVerify(opt.value),
          ),
        );
      }
      popover.appendChild(verifySec.wrap);

      if (state.selection?.type === "node" || state.filters.focusNodeId) {
        const focusSec = section("Blast Radius");
        const activeFocus = state.filters.focusNodeId !== null;
        for (const hops of [1, 2] as const) {
          focusSec.chips.appendChild(
            mkChip(`${hops}-hop`, activeFocus && state.filters.focusHops === hops, () =>
              cb.onFocusSelected(hops),
            ),
          );
        }
        if (activeFocus) {
          focusSec.chips.appendChild(mkChip("Exit focus", false, cb.onClearFocus));
        }
        popover.appendChild(focusSec.wrap);
      }

      if (hasActiveFilters(state.filters)) {
        const footer = document.createElement("div");
        footer.className = "popover-footer";
        const reset = document.createElement("button");
        reset.type = "button";
        reset.className = "btn";
        reset.textContent = "Reset all filters";
        reset.addEventListener("click", cb.onClearAll);
        footer.appendChild(reset);
        popover.appendChild(footer);
      }
    }

    // 2. Compact active-filters strip (only shown when at least 1 filter is active)
    const active = hasActiveFilters(state.filters);
    activeStrip.classList.toggle("hidden", !active);
    if (active) {
      activeStrip.replaceChildren();
      for (const kind of state.filters.kinds) {
        activeStrip.appendChild(
          mkChip(`${kind} ×`, true, () => cb.onToggleKind(kind)),
        );
      }
      for (const tag of state.filters.tags) {
        activeStrip.appendChild(
          mkChip(`#${tag} ×`, true, () => cb.onToggleTag(tag)),
        );
      }
      if (state.filters.verify !== "all") {
        activeStrip.appendChild(
          mkChip(`verify:${state.filters.verify} ×`, true, () =>
            cb.onSetVerify("all"),
          ),
        );
      }
      if (state.filters.changesOnly) {
        activeStrip.appendChild(
          mkChip("changes only ×", true, () => {
            cb.onClearAll();
          }),
        );
      }
      if (state.filters.focusNodeId) {
        activeStrip.appendChild(
          mkChip(
            `${state.filters.focusHops}-hop focus ×`,
            true,
            cb.onClearFocus,
          ),
        );
      }
      const reset = document.createElement("button");
      reset.type = "button";
      reset.className = "chip";
      reset.textContent = "Reset";
      reset.addEventListener("click", cb.onClearAll);
      activeStrip.appendChild(reset);
    }
  }

  return { popover, activeStrip, update };
}

function section(title: string) {
  const wrap = document.createElement("div");
  wrap.className = "popover-section";
  const lbl = document.createElement("div");
  lbl.className = "filter-label";
  lbl.textContent = title;
  const chips = document.createElement("div");
  chips.className = "popover-chips";
  wrap.append(lbl, chips);
  return { wrap, chips };
}

function mkChip(label: string, active: boolean, onClick: () => void) {
  const btn = document.createElement("button");
  btn.type = "button";
  btn.className = `chip ${active ? "active" : ""}`;
  btn.textContent = label;
  btn.addEventListener("click", onClick);
  return btn;
}
