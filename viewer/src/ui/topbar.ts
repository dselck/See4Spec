import type { CompiledGraph, ThemeName } from "../model/types.ts";
import {
  countActiveFilters,
  type EdgeLabelMode,
  getBreadcrumbs,
  type ViewerState,
} from "../state/store.ts";

export interface TopbarCallbacks {
  onSelectScope: (scopeId: string) => void;
  onGoBack: () => void;
  onOpenPalette: () => void;
  onToggleFilterPopover: () => void;
  onToggleChangesOnly: () => void;
  onSelectFlow: (flowId: string | null) => void;
  onCycleEdgeLabels: () => void;
  onCycleTheme: () => void;
}

const THEME_LABELS: Record<ThemeName, string> = {
  dark: "Dark",
  light: "Light",
  blueprint: "Blueprint",
};

const EDGE_LABEL_TEXT: Record<EdgeLabelMode, string> = {
  auto: "Labels: Auto",
  always: "Labels: On",
  hover: "Labels: Hover",
};

export function createTopbar(cb: TopbarCallbacks) {
  const el = document.createElement("header");
  el.className = "topbar";

  const left = document.createElement("div");
  left.className = "topbar-left";

  const backBtn = document.createElement("button");
  backBtn.className = "btn back-btn hidden";
  backBtn.type = "button";
  backBtn.title = "Go up one level (Esc)";
  backBtn.textContent = "←";
  backBtn.addEventListener("click", cb.onGoBack);

  const breadcrumbs = document.createElement("nav");
  breadcrumbs.className = "breadcrumbs";
  breadcrumbs.setAttribute("aria-label", "Architecture breadcrumbs");

  left.append(backBtn, breadcrumbs);

  const actions = document.createElement("div");
  actions.className = "topbar-actions";

  const diffBtn = document.createElement("button");
  diffBtn.className = "btn diff-summary-btn hidden";
  diffBtn.type = "button";
  diffBtn.title = "Toggle showing only changed nodes & edges";
  diffBtn.addEventListener("click", cb.onToggleChangesOnly);

  const searchBtn = document.createElement("button");
  searchBtn.className = "btn";
  searchBtn.type = "button";
  searchBtn.innerHTML = `Search <span class="kbd">⌘K</span>`;
  searchBtn.addEventListener("click", cb.onOpenPalette);

  const flowSelect = document.createElement("select");
  flowSelect.className = "select compact-select hidden";
  flowSelect.title = "Play architecture flow";
  flowSelect.addEventListener("change", () => {
    cb.onSelectFlow(flowSelect.value ? flowSelect.value : null);
  });

  const filterBtn = document.createElement("button");
  filterBtn.className = "btn";
  filterBtn.type = "button";
  filterBtn.title = "Toggle visualization filters";
  filterBtn.addEventListener("click", (ev) => {
    ev.stopPropagation();
    cb.onToggleFilterPopover();
  });

  const labelsBtn = document.createElement("button");
  labelsBtn.className = "btn";
  labelsBtn.type = "button";
  labelsBtn.setAttribute("data-action", "cycle-edge-labels");
  labelsBtn.title = "Cycle edge label visibility (Auto / Always / Hover)";
  labelsBtn.addEventListener("click", cb.onCycleEdgeLabels);

  const themeBtn = document.createElement("button");
  themeBtn.className = "btn";
  themeBtn.type = "button";
  themeBtn.title = "Cycle theme";
  themeBtn.addEventListener("click", cb.onCycleTheme);

  actions.append(diffBtn, searchBtn, flowSelect, filterBtn, labelsBtn, themeBtn);
  el.append(left, actions);

  function update(graph: CompiledGraph, state: ViewerState): void {
    backBtn.classList.toggle("hidden", state.scopeId === "root");

    const crumbs = getBreadcrumbs(graph, state.scopeId);
    breadcrumbs.replaceChildren();
    crumbs.forEach((c, idx) => {
      if (idx > 0) {
        const sep = document.createElement("span");
        sep.className = "crumb-sep";
        sep.textContent = "/";
        breadcrumbs.appendChild(sep);
      }
      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = `crumb-btn ${idx === crumbs.length - 1 ? "active" : ""}`;
      btn.textContent = c.name;
      btn.addEventListener("click", () => cb.onSelectScope(c.id));
      breadcrumbs.appendChild(btn);
    });

    const flows = Object.values(graph.flows);
    if (flows.length === 0) {
      flowSelect.classList.add("hidden");
    } else {
      flowSelect.classList.remove("hidden");
      flowSelect.replaceChildren();
      const noneOpt = document.createElement("option");
      noneOpt.value = "";
      noneOpt.textContent = "Flows";
      flowSelect.appendChild(noneOpt);
      for (const f of flows) {
        const opt = document.createElement("option");
        opt.value = f.id;
        opt.textContent = `${f.name} (${f.steps.length})`;
        if (state.flow.activeFlowId === f.id) opt.selected = true;
        flowSelect.appendChild(opt);
      }
    }

    if (graph.diff) {
      diffBtn.classList.remove("hidden");
      const { added, modified, removed } = graph.diff.counts;
      diffBtn.textContent = `+${added} ~${modified} −${removed}`;
      diffBtn.classList.toggle("active", state.filters.changesOnly);
    } else {
      diffBtn.classList.add("hidden");
    }

    const activeCount = countActiveFilters(state.filters);
    filterBtn.textContent = activeCount > 0 ? `Filter · ${activeCount}` : "Filter";
    filterBtn.classList.toggle(
      "active",
      state.filterPopoverOpen || activeCount > 0,
    );

    labelsBtn.textContent = EDGE_LABEL_TEXT[state.edgeLabelMode];
    themeBtn.textContent = THEME_LABELS[state.theme];
  }

  return { el, update };
}
