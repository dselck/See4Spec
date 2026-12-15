import { computeFilteredLayout, routeScopeEdges } from "./canvas/filter_layout.ts";
import { computeFlowMapLayout, type FlowMapLayout } from "./canvas/flow_layout.ts";
import { renderScopeCanvas } from "./canvas/renderer.ts";
import { ViewportController, type ViewportInsets } from "./canvas/viewport.ts";
import type {
  CompiledGraph,
  NodeKind,
  ScopeLayout,
  ThemeName,
} from "./model/types.ts";
import {
  applyLayoutDraftToScope,
  buildLayoutOverridesPayload,
  computeVisibleSubgraph,
  createInitialState,
  type EdgeLabelMode,
  findSpecTargetScope,
  type FlowSpeed,
  type FlowViewMode,
  getScopeDisplayName,
  hasActiveFilters,
  isAncestorOrSelf,
  resolveStepScope,
  Store,
  type VerifyFilter,
} from "./state/store.ts";
import { createCommandPalette } from "./ui/command_palette.ts";
import { createFilterOverlay } from "./ui/filter_bar.ts";
import { createFlowPlayer } from "./ui/flow_player.ts";
import { createInspector } from "./ui/inspector.ts";
import { createTopbar } from "./ui/topbar.ts";

declare global {
  interface Window {
    __SEE4SPEC_DATA__?: CompiledGraph;
    __SEE4SPEC_CSS__?: string;
    __SEE4SPEC_SERVE__?: boolean;
    __SEE4SPEC_SET_VERSION__?: (v: string | number) => void;
  }
}

const THEMES: ThemeName[] = ["dark", "light", "blueprint"];
const EDGE_LABEL_MODES: EdgeLabelMode[] = ["auto", "always", "hover"];
const FLOW_SPEEDS: FlowSpeed[] = [0.75, 1, 1.5, 2];

export class ArchViewerElement extends HTMLElement {
  private readonly shadow: ShadowRoot;
  private graph: CompiledGraph | null = null;
  private store: Store;
  private viewport: ViewportController | null = null;
  private svgStage: SVGGElement | null = null;
  private emptyState: HTMLDivElement | null = null;
  private toastEl: HTMLDivElement | null = null;
  private playTimer: number | null = null;
  private toastTimer: number | null = null;
  private lastScopeKey = "";
  private cachedFlowMap: { flowId: string; layout: FlowMapLayout } | null = null;
  private pendingStageAnim: "in" | "out" | null = null;
  private pendingFocusStep = false;
  private mounted = false;

  constructor() {
    super();
    this.shadow = this.attachShadow({ mode: "open" });
    this.store = new Store(createInitialState("dark"));
  }

  set data(graph: CompiledGraph | null) {
    this.graph = graph;
    this.cachedFlowMap = null;
    this.stopPlayTimer();
    if (graph) {
      const attrTheme = this.getAttribute("theme") as ThemeName | null;
      const defaultTheme = attrTheme || graph.meta.theme.default || "dark";
      this.store.setState({
        ...createInitialState(defaultTheme),
      });
      this.applyThemeTokens(graph, defaultTheme);
    }
    this.renderAll();
  }

  get data(): CompiledGraph | null {
    return this.graph;
  }

  connectedCallback(): void {
    if (!this.mounted) {
      this.buildShell();
      this.mounted = true;
    }
    if (!this.graph && window.__SEE4SPEC_DATA__) {
      this.data = window.__SEE4SPEC_DATA__;
    } else {
      this.renderAll();
    }
  }

  disconnectedCallback(): void {
    this.stopPlayTimer();
    if (this.toastTimer !== null) {
      window.clearTimeout(this.toastTimer);
      this.toastTimer = null;
    }
  }

  private stopPlayTimer(): void {
    if (this.playTimer !== null) {
      window.clearInterval(this.playTimer);
      this.playTimer = null;
    }
  }

  private applyThemeTokens(graph: CompiledGraph, theme: ThemeName): void {
    this.setAttribute("theme", theme);
    if (graph.meta.theme.tokens) {
      for (const [k, v] of Object.entries(graph.meta.theme.tokens)) {
        const key = k.startsWith("--") ? k : `--${k}`;
        this.style.setProperty(key, v);
      }
    }
  }

  private buildShell(): void {
    const styleEl = document.createElement("style");
    styleEl.textContent = window.__SEE4SPEC_CSS__ || "";

    const shell = document.createElement("div");
    shell.className = "app-shell";

    const topbar = createTopbar({
      onSelectScope: (scopeId) => {
        this.store.setState((s) => ({
          ...s,
          scopeId,
          selection: scopeId === "root" ? null : { type: "node", id: scopeId },
          flow: s.flow.activeFlowId
            ? { ...s.flow, mode: "walkthrough", autoFollow: false }
            : s.flow,
          filterPopoverOpen: false,
        }));
      },
      onGoBack: () => this.goUpOneLevel(),
      onOpenPalette: () => {
        this.store.setState({ paletteOpen: true, filterPopoverOpen: false });
      },
      onToggleFilterPopover: () => {
        this.store.setState((s) => ({
          ...s,
          filterPopoverOpen: !s.filterPopoverOpen,
        }));
      },
      onToggleChangesOnly: () => {
        this.store.setState((s) => ({
          ...s,
          filters: { ...s.filters, changesOnly: !s.filters.changesOnly },
          filterPopoverOpen: false,
        }));
      },
      onSelectFlow: (flowId) => {
        if (flowId) {
          this.enterFlow(flowId);
        } else {
          this.exitFlow();
        }
      },
      onCycleEdgeLabels: () => {
        const curr = this.store.getState().edgeLabelMode;
        const next =
          EDGE_LABEL_MODES[(EDGE_LABEL_MODES.indexOf(curr) + 1) % EDGE_LABEL_MODES.length];
        this.store.setState({ edgeLabelMode: next });
      },
      onCycleTheme: () => {
        const curr = this.store.getState().theme;
        const next = THEMES[(THEMES.indexOf(curr) + 1) % THEMES.length];
        this.setAttribute("theme", next);
        this.store.setState({ theme: next });
      },
    });

    const filterOverlay = createFilterOverlay({
      onToggleKind: (kind: NodeKind) => {
        this.store.setState((s) => {
          const exists = s.filters.kinds.includes(kind);
          const kinds = exists
            ? s.filters.kinds.filter((k) => k !== kind)
            : [...s.filters.kinds, kind];
          return { ...s, filters: { ...s.filters, kinds } };
        });
      },
      onToggleTag: (tag: string) => {
        this.store.setState((s) => {
          const exists = s.filters.tags.includes(tag);
          const tags = exists
            ? s.filters.tags.filter((t) => t !== tag)
            : [...s.filters.tags, tag];
          return { ...s, filters: { ...s.filters, tags } };
        });
      },
      onSetVerify: (verify: VerifyFilter) => {
        this.store.setState((s) => ({
          ...s,
          filters: { ...s.filters, verify },
        }));
      },
      onFocusSelected: (hops: 1 | 2) => {
        this.store.setState((s) => {
          const targetId =
            s.filters.focusNodeId ??
            (s.selection?.type === "node" ? s.selection.id : null);
          if (!targetId) return s;
          return {
            ...s,
            filters: { ...s.filters, focusNodeId: targetId, focusHops: hops },
          };
        });
      },
      onClearFocus: () => {
        this.store.setState((s) => ({
          ...s,
          filters: { ...s.filters, focusNodeId: null },
        }));
      },
      onClearAll: () => {
        this.store.setState((s) => ({
          ...s,
          filters: {
            tags: [],
            kinds: [],
            verify: "all",
            focusNodeId: null,
            focusHops: 1,
            changesOnly: false,
          },
        }));
      },
    });

    const workspace = document.createElement("div");
    workspace.className = "workspace";

    const canvasHost = document.createElement("div");
    canvasHost.className = "canvas-host";

    const SVG_NS = "http://www.w3.org/2000/svg";
    const svg = document.createElementNS(SVG_NS, "svg");
    svg.setAttribute("class", "canvas-svg");

    const wireArrows = [0, 1, 2, 3, 4, 5]
      .map(
        (i) => `
      <marker id="arrow-wire-${i}" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="6.5" markerHeight="6.5" orient="auto-start-reverse">
        <path d="M 0 1.2 L 10 5 L 0 8.8 z" fill="var(--wire-${i})" />
      </marker>`,
      )
      .join("");

    const defs = document.createElementNS(SVG_NS, "defs");
    defs.innerHTML = `
      <pattern id="dot-grid" width="24" height="24" patternUnits="userSpaceOnUse">
        <circle cx="1" cy="1" r="1" fill="var(--bg-grid)" />
      </pattern>
      ${wireArrows}
      <marker id="arrow-selected" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="7" markerHeight="7" orient="auto-start-reverse">
        <path d="M 0 1.2 L 10 5 L 0 8.8 z" fill="var(--accent)" />
      </marker>
      <marker id="arrow-flow" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="7" markerHeight="7" orient="auto-start-reverse">
        <path d="M 0 1.2 L 10 5 L 0 8.8 z" fill="var(--edge-flow)" />
      </marker>
      <marker id="arrow-flow-done" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="6.5" markerHeight="6.5" orient="auto-start-reverse">
        <path d="M 0 1.2 L 10 5 L 0 8.8 z" fill="var(--edge-flow-done)" />
      </marker>
      <marker id="arrow-flow-upcoming" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="6.5" markerHeight="6.5" orient="auto-start-reverse">
        <path d="M 0 1.2 L 10 5 L 0 8.8 z" fill="var(--edge-flow)" fill-opacity="0.45" />
      </marker>
    `;

    const bgRect = document.createElementNS(SVG_NS, "rect");
    bgRect.setAttribute("width", "100%");
    bgRect.setAttribute("height", "100%");
    bgRect.setAttribute("fill", "url(#dot-grid)");

    const stage = document.createElementNS(SVG_NS, "g");
    svg.append(defs, bgRect, stage);
    canvasHost.appendChild(svg);
    this.svgStage = stage;

    canvasHost.addEventListener("click", () => {
      this.store.setState({ selection: null, filterPopoverOpen: false });
    });

    this.viewport = new ViewportController(canvasHost, stage);

    // Floating bottom-left zoom pill
    const zoomControls = document.createElement("div");
    zoomControls.className = "zoom-controls";
    const zOut = document.createElement("button");
    zOut.type = "button";
    zOut.className = "zoom-btn";
    zOut.title = "Zoom out";
    zOut.textContent = "−";
    zOut.addEventListener("click", () => this.viewport?.zoomBy(1 / 1.2));

    const zFit = document.createElement("button");
    zFit.type = "button";
    zFit.className = "zoom-btn";
    zFit.title = "Fit to view (F)";
    zFit.textContent = "Fit";
    zFit.addEventListener("click", () => this.fitCurrentLayout(true));

    const zIn = document.createElement("button");
    zIn.type = "button";
    zIn.className = "zoom-btn";
    zIn.title = "Zoom in";
    zIn.textContent = "+";
    zIn.addEventListener("click", () => this.viewport?.zoomBy(1.2));

    const zDiv = document.createElement("span");
    zDiv.className = "zoom-divider";

    const layoutBtn = document.createElement("button");
    layoutBtn.type = "button";
    layoutBtn.className = "zoom-btn layout-edit-toggle";
    layoutBtn.setAttribute("data-action", "toggle-layout-edit");
    layoutBtn.title = "Drag cards to adjust scope layout";
    layoutBtn.textContent = "Layout";
    layoutBtn.addEventListener("click", () => {
      const st = this.store.getState();
      if (hasActiveFilters(st.filters) || st.flow.activeFlowId !== null) return;
      this.store.setState({
        layoutEditMode: !st.layoutEditMode,
        selection: null,
        filterPopoverOpen: false,
        layoutStatus: null,
      });
    });

    zoomControls.append(zOut, zFit, zIn, zDiv, layoutBtn);

    // Floating bottom-center bar for Drag-to-Adjust Layout Mode
    const layoutBar = document.createElement("div");
    layoutBar.className = "layout-edit-bar hidden";

    const layoutStatusEl = document.createElement("span");
    layoutStatusEl.className = "layout-edit-status";
    layoutStatusEl.textContent = "Layout Edit · Drag cards (8px grid)";

    const layoutActions = document.createElement("div");
    layoutActions.className = "layout-edit-actions";

    const saveBtn = document.createElement("button");
    saveBtn.type = "button";
    saveBtn.className = "btn primary";
    saveBtn.setAttribute("data-action", "save-layout");
    saveBtn.textContent = "Save Layout";
    saveBtn.addEventListener("click", () => {
      void this.saveLayoutDraft();
    });

    const copyBtn = document.createElement("button");
    copyBtn.type = "button";
    copyBtn.className = "btn";
    copyBtn.setAttribute("data-action", "copy-layout");
    copyBtn.textContent = "Copy JSON";
    copyBtn.addEventListener("click", () => {
      void this.copyLayoutJson();
    });

    const resetBtn = document.createElement("button");
    resetBtn.type = "button";
    resetBtn.className = "btn";
    resetBtn.setAttribute("data-action", "reset-layout");
    resetBtn.textContent = "Reset Scope";
    resetBtn.addEventListener("click", () => {
      void this.resetCurrentScopeLayout();
    });

    const doneBtn = document.createElement("button");
    doneBtn.type = "button";
    doneBtn.className = "btn";
    doneBtn.setAttribute("data-action", "exit-layout-edit");
    doneBtn.textContent = "Done";
    doneBtn.addEventListener("click", () => {
      this.store.setState({ layoutEditMode: false, layoutStatus: null });
    });

    layoutActions.append(saveBtn, copyBtn, resetBtn, doneBtn);
    layoutBar.append(layoutStatusEl, layoutActions);

    const emptyState = document.createElement("div");
    emptyState.className = "empty-state hidden";
    emptyState.textContent = "No matching nodes in current filter.";
    this.emptyState = emptyState;

    const toastEl = document.createElement("div");
    toastEl.className = "scope-transition-toast hidden";
    this.toastEl = toastEl;

    const inspector = createInspector({
      onClose: () => this.store.setState({ selection: null }),
      onSetTab: (inspectorTab) => this.store.setState({ inspectorTab }),
      onDrillNode: (nodeId) => this.drillInto(nodeId),
      onFocusNode: (nodeId, hops) => {
        this.store.setState((s) => ({
          ...s,
          filters: { ...s.filters, focusNodeId: nodeId, focusHops: hops },
        }));
      },
      onSelectFlowStep: (idx) => {
        this.stopPlayback();
        this.goToFlowStep(idx);
      },
    });

    const flowPlayer = createFlowPlayer({
      onPrev: () => this.stepFlow(-1),
      onNext: () => this.stepFlow(1),
      onJumpStep: (idx) => {
        this.stopPlayback();
        this.goToFlowStep(idx);
      },
      onTogglePlay: () => this.togglePlay(),
      onCycleSpeed: () => this.cycleFlowSpeed(),
      onSetMode: (mode) => this.setFlowMode(mode),
      onToggleAutoFollow: () => this.toggleAutoFollow(),
      onToggleStepsDrawer: () => {
        const st = this.store.getState();
        const flowId = st.flow.activeFlowId;
        if (!flowId) return;
        const alreadyOpen =
          st.selection?.type === "flow" &&
          st.selection.id === flowId &&
          st.inspectorTab === "overview";
        this.store.setState({
          selection: alreadyOpen ? null : { type: "flow", id: flowId },
          inspectorTab: "overview",
          filterPopoverOpen: false,
        });
      },
      onInspectSpecs: (flowId) => {
        const st = this.store.getState();
        const alreadyOpen =
          st.selection?.type === "flow" &&
          st.selection.id === flowId &&
          st.inspectorTab === "specs";
        this.store.setState({
          selection: alreadyOpen ? null : { type: "flow", id: flowId },
          inspectorTab: "specs",
          filterPopoverOpen: false,
        });
      },
      onExit: () => this.exitFlow(),
    });

    const palette = createCommandPalette({
      onClose: () => this.store.setState({ paletteOpen: false }),
      onPick: (hit) => {
        if (!this.graph) return;
        if (hit.kind === "node") {
          const node = this.graph.nodes[hit.id];
          this.store.setState((s) => ({
            ...s,
            paletteOpen: false,
            filterPopoverOpen: false,
            scopeId: node?.parent ?? "root",
            selection: { type: "node", id: hit.id },
            inspectorTab: "overview",
            flow: s.flow.activeFlowId
              ? { ...s.flow, mode: "walkthrough", autoFollow: false }
              : s.flow,
          }));
        } else if (hit.kind === "spec") {
          const spec = this.graph.specs[hit.id];
          if (spec) {
            const target = findSpecTargetScope(this.graph, spec);
            this.store.setState((s) => ({
              ...s,
              paletteOpen: false,
              filterPopoverOpen: false,
              scopeId: target.scopeId,
              selection: target.selection,
              inspectorTab: "specs",
              flow: s.flow.activeFlowId
                ? { ...s.flow, mode: "walkthrough", autoFollow: false }
                : s.flow,
            }));
          }
        } else if (hit.kind === "flow") {
          this.store.setState({ paletteOpen: false, filterPopoverOpen: false });
          this.enterFlow(hit.id);
        }
      },
    });

    const bottomHud = document.createElement("div");
    bottomHud.className = "bottom-hud";
    const bottomHudCenter = document.createElement("div");
    bottomHudCenter.className = "bottom-hud-center";
    bottomHudCenter.append(layoutBar, flowPlayer.el);
    bottomHud.append(zoomControls, bottomHudCenter);

    workspace.append(
      canvasHost,
      filterOverlay.activeStrip,
      filterOverlay.popover,
      toastEl,
      bottomHud,
      emptyState,
      inspector.el,
      palette.el,
    );
    shell.append(topbar.el, workspace);
    this.shadow.append(styleEl, shell);

    window.addEventListener("keydown", (ev: KeyboardEvent) => {
      const target = (ev.composedPath?.()[0] ?? ev.target) as HTMLElement | null;
      const isEditing =
        target !== null &&
        (target.tagName === "INPUT" ||
          target.tagName === "TEXTAREA" ||
          target.tagName === "SELECT" ||
          target.isContentEditable);

      if ((ev.metaKey || ev.ctrlKey) && ev.key.toLowerCase() === "k") {
        ev.preventDefault();
        this.store.setState((s) => ({
          ...s,
          paletteOpen: !s.paletteOpen,
          filterPopoverOpen: false,
        }));
      } else if (ev.key === "Escape") {
        const st = this.store.getState();
        if (st.paletteOpen) {
          this.store.setState({ paletteOpen: false });
        } else if (st.filterPopoverOpen) {
          this.store.setState({ filterPopoverOpen: false });
        } else if (st.selection) {
          this.store.setState({ selection: null });
        } else if (st.layoutEditMode) {
          this.store.setState({ layoutEditMode: false, layoutStatus: null });
        } else if (st.flow.activeFlowId !== null) {
          this.exitFlow();
        } else if (st.scopeId !== "root") {
          this.goUpOneLevel();
        }
      } else if (isEditing) {
        return;
      } else if (
        ev.key.toLowerCase() === "f" &&
        !this.store.getState().paletteOpen
      ) {
        this.fitCurrentLayout(true);
      } else if (
        this.store.getState().flow.activeFlowId !== null &&
        !this.store.getState().paletteOpen
      ) {
        if (ev.key === " ") {
          ev.preventDefault();
          this.togglePlay();
        } else if (ev.key === "ArrowRight") {
          ev.preventDefault();
          this.stepFlow(1);
        } else if (ev.key === "ArrowLeft") {
          ev.preventDefault();
          this.stepFlow(-1);
        } else if (ev.key.toLowerCase() === "m") {
          ev.preventDefault();
          this.toggleFlowMode();
        }
      }
    });

    this.store.subscribe((state) => {
      if (!this.graph) return;
      workspace.classList.toggle("inspector-open", state.selection !== null);
      layoutBtn.classList.toggle("active", state.layoutEditMode);
      layoutBtn.disabled =
        hasActiveFilters(state.filters) || state.flow.activeFlowId !== null;
      layoutBar.classList.toggle("hidden", !state.layoutEditMode);
      layoutStatusEl.textContent =
        state.layoutStatus ||
        (state.layoutDirty
          ? "Layout Edit · Unsaved changes"
          : "Layout Edit · Drag cards (8px grid)");
      topbar.update(this.graph, state);
      filterOverlay.update(this.graph, state);
      inspector.update(this.graph, state);
      flowPlayer.update(this.graph, state);
      palette.update(this.graph, state);
      this.renderCanvas();
    });
  }

  private goUpOneLevel(): void {
    if (!this.graph) return;
    const st = this.store.getState();
    if (st.flow.activeFlowId !== null && st.flow.mode === "map") {
      this.setFlowMode("walkthrough");
      return;
    }
    if (st.scopeId === "root") return;
    const parent = this.graph.nodes[st.scopeId]?.parent ?? "root";
    this.store.setState({
      scopeId: parent,
      selection: null,
      filterPopoverOpen: false,
      flow: st.flow.activeFlowId
        ? { ...st.flow, mode: "walkthrough", autoFollow: false }
        : st.flow,
    });
  }

  private getCurrentLayout(): ScopeLayout | null {
    if (!this.graph) return null;
    const state = this.store.getState();
    if (state.flow.activeFlowId && state.flow.mode === "map") {
      const flow = this.graph.flows[state.flow.activeFlowId];
      if (flow) {
        if (this.cachedFlowMap?.flowId !== flow.id) {
          this.cachedFlowMap = {
            flowId: flow.id,
            layout: computeFlowMapLayout(this.graph, flow),
          };
        }
        return this.cachedFlowMap.layout;
      }
    }
    if (!hasActiveFilters(state.filters)) {
      const base =
        this.graph.scopes[state.scopeId] ?? this.graph.scopes["root"] ?? null;
      if (!base) return null;
      const scopeDraft = state.layoutDraft[state.scopeId];
      return scopeDraft && Object.keys(scopeDraft).length > 0
        ? applyLayoutDraftToScope(base, scopeDraft, routeScopeEdges)
        : base;
    }
    const sub = computeVisibleSubgraph(this.graph, state.scopeId, state.filters);
    return computeFilteredLayout(this.graph, sub.nodeIds, sub.edges);
  }

  private getViewportInsets(): ViewportInsets {
    const st = this.store.getState();
    return {
      top: hasActiveFilters(st.filters) ? 44 : 0,
      right: st.selection !== null ? 432 : 0,
      bottom: st.flow.activeFlowId !== null ? 108 : st.layoutEditMode ? 58 : 0,
      left: 0,
    };
  }

  private renderAll(): void {
    if (!this.graph || !this.mounted) return;
    this.store.setState((s) => ({ ...s }));
  }

  private renderCanvas(): void {
    if (!this.graph || !this.svgStage || !this.viewport) return;
    const state = this.store.getState();
    const layout = this.getCurrentLayout();
    if (!layout) return;

    this.emptyState?.classList.toggle("hidden", layout.nodes.length > 0);

    renderScopeCanvas(this.svgStage, this.graph, layout, state, {
      onSelectNode: (nodeId) => {
        if (state.flow.playing) this.stopPlayback();
        this.store.setState({
          selection: { type: "node", id: nodeId },
          filterPopoverOpen: false,
        });
      },
      onDrillNode: (nodeId) => this.drillInto(nodeId),
      onJumpGhost: (nodeId) => {
        const node = this.graph?.nodes[nodeId];
        this.store.setState((s) => ({
          ...s,
          scopeId: node?.parent ?? "root",
          selection: { type: "node", id: nodeId },
          flow: s.flow.activeFlowId
            ? { ...s.flow, mode: "walkthrough", autoFollow: false }
            : s.flow,
          filterPopoverOpen: false,
        }));
      },
      onSelectEdge: (edge) => {
        if (state.flow.playing) this.stopPlayback();
        const hasDiff = edge.underlyingEdgeIds.some(
          (id) => this.graph?.diff?.edges[id] !== undefined,
        );
        const hasSpecs = edge.underlyingEdgeIds.some(
          (id) => (this.graph?.edges[id]?.specIds.length ?? 0) > 0,
        );
        this.store.setState({
          selection: {
            type: "edge",
            id: edge.id,
            underlyingEdgeIds: edge.underlyingEdgeIds,
          },
          inspectorTab: hasDiff || !hasSpecs ? "overview" : "specs",
          filterPopoverOpen: false,
        });
      },
      onClearSelection: () =>
        this.store.setState({ selection: null, filterPopoverOpen: false }),
      getViewportScale: () => this.viewport?.getTransform().scale ?? 1,
      onMoveNode: (nodeId, x, y) => {
        const st = this.store.getState();
        const prevScope = st.layoutDraft[st.scopeId] ?? {};
        this.store.setState({
          layoutDraft: {
            ...st.layoutDraft,
            [st.scopeId]: {
              ...prevScope,
              [nodeId]: { x, y },
            },
          },
          layoutDirty: true,
          layoutStatus: `Moved ${nodeId} (${x}, ${y})`,
        });
      },
      onDiveFlowStep: () => {
        const st = this.store.getState();
        if (!st.flow.activeFlowId) return;
        this.store.setState({
          flow: { ...st.flow, mode: "walkthrough", autoFollow: true },
        });
        this.goToFlowStep(st.flow.stepIndex);
      },
      onOpenNodeScope: (nodeId) => {
        if (!this.graph) return;
        const targetScope = this.graph.nodes[nodeId]?.parent ?? "root";
        this.store.setState((s) => ({
          ...s,
          scopeId: targetScope,
          selection: { type: "node", id: nodeId },
          flow: s.flow.activeFlowId
            ? { ...s.flow, mode: "walkthrough", autoFollow: false }
            : s.flow,
          filterPopoverOpen: false,
        }));
      },
    });

    const scopeKey =
      state.flow.activeFlowId && state.flow.mode === "map"
        ? `__flow__:${state.flow.activeFlowId}`
        : `${state.scopeId}:${layout.scopeId}:${layout.nodes.length}`;
    if (scopeKey !== this.lastScopeKey) {
      this.lastScopeKey = scopeKey;
      const anim = this.pendingStageAnim;
      this.pendingStageAnim = null;
      if (anim && this.svgStage) {
        this.svgStage.classList.remove("stage-enter-in", "stage-enter-out");
        void this.svgStage.getBoundingClientRect();
        this.svgStage.classList.add(
          anim === "in" ? "stage-enter-in" : "stage-enter-out",
        );
      }
      queueMicrotask(() => {
        this.fitCurrentLayout(true);
        if (this.pendingFocusStep) {
          this.pendingFocusStep = false;
          this.focusActiveStepIfNeeded(layout, false);
        }
      });
    } else if (this.pendingFocusStep) {
      this.pendingFocusStep = false;
      queueMicrotask(() => this.focusActiveStepIfNeeded(layout, false));
    }
  }

  private fitCurrentLayout(animate: boolean): void {
    const layout = this.getCurrentLayout();
    if (layout && this.viewport) {
      this.viewport.fitBounds(
        layout.bounds,
        52,
        animate,
        this.getViewportInsets(),
      );
    }
  }

  private focusActiveStepIfNeeded(layout: ScopeLayout, force: boolean): void {
    if (!this.graph || !this.viewport) return;
    const st = this.store.getState();
    const flow = st.flow.activeFlowId
      ? this.graph.flows[st.flow.activeFlowId]
      : undefined;
    const step = flow?.steps[st.flow.stepIndex];
    if (!step) return;

    const fromNode = layout.nodes.find((n) =>
      isAncestorOrSelf(this.graph!, n.nodeId, step.from),
    );
    const toNode = layout.nodes.find((n) =>
      isAncestorOrSelf(this.graph!, n.nodeId, step.to),
    );
    const targets = [fromNode, toNode].filter(
      (n): n is NonNullable<typeof n> => n !== undefined,
    );
    if (targets.length === 0) return;

    let minX = Infinity;
    let minY = Infinity;
    let maxX = -Infinity;
    let maxY = -Infinity;
    for (const n of targets) {
      if (n.x < minX) minX = n.x;
      if (n.y < minY) minY = n.y;
      if (n.x + n.width > maxX) maxX = n.x + n.width;
      if (n.y + n.height > maxY) maxY = n.y + n.height;
    }
    const rect = {
      x: minX,
      y: minY,
      width: Math.max(1, maxX - minX),
      height: Math.max(1, maxY - minY),
    };
    const insets = this.getViewportInsets();
    if (force || !this.viewport.isRectComfortablyVisible(rect, insets, 32)) {
      this.viewport.focusRect(rect, 72, true, insets, 1.08, 240);
    }
  }

  private drillInto(nodeId: string): void {
    if (!this.graph) return;
    const node = this.graph.nodes[nodeId];
    if (!node || node.children.length === 0) return;
    this.store.setState((s) => ({
      ...s,
      scopeId: nodeId,
      selection: null,
      filterPopoverOpen: false,
      filters: { ...s.filters, focusNodeId: null },
      flow: s.flow.activeFlowId
        ? { ...s.flow, mode: "walkthrough", autoFollow: false }
        : s.flow,
    }));
  }

  private showTransitionToast(text: string): void {
    if (!this.toastEl) return;
    if (this.toastTimer !== null) {
      window.clearTimeout(this.toastTimer);
      this.toastTimer = null;
    }
    this.toastEl.textContent = text;
    this.toastEl.classList.remove("hidden");
    this.toastTimer = window.setTimeout(() => {
      this.toastEl?.classList.add("hidden");
      this.toastTimer = null;
    }, 1800);
  }

  private enterFlow(flowId: string): void {
    if (!this.graph) return;
    const flow = this.graph.flows[flowId];
    if (!flow) return;
    this.stopPlayTimer();
    const st = this.store.getState();
    const returnScopeId = st.flow.activeFlowId
      ? (st.flow.returnScopeId ?? st.scopeId)
      : st.scopeId;
    const firstStep = flow.steps[0];
    const targetScope = firstStep
      ? resolveStepScope(this.graph, firstStep, st.scopeId)
      : st.scopeId;
    const scopeChanged = targetScope !== st.scopeId;
    if (scopeChanged) {
      this.pendingStageAnim = isAncestorOrSelf(
        this.graph,
        st.scopeId === "root" ? targetScope : st.scopeId,
        targetScope,
      )
        ? "in"
        : "out";
    }
    this.pendingFocusStep = true;
    this.store.setState({
      scopeId: targetScope,
      selection: null,
      layoutEditMode: false,
      filterPopoverOpen: false,
      filters: { ...st.filters, focusNodeId: null },
      flow: {
        activeFlowId: flowId,
        stepIndex: 0,
        playing: false,
        mode: "walkthrough",
        autoFollow: true,
        speed: st.flow.speed,
        returnScopeId,
      },
    });
    if (scopeChanged) {
      this.showTransitionToast(
        `↘ Entered ${getScopeDisplayName(this.graph, targetScope)}`,
      );
    }
  }

  private exitFlow(): void {
    this.stopPlayTimer();
    if (this.toastTimer !== null) {
      window.clearTimeout(this.toastTimer);
      this.toastTimer = null;
    }
    this.toastEl?.classList.add("hidden");
    const st = this.store.getState();
    const restoreScope =
      st.flow.returnScopeId &&
      (st.flow.returnScopeId === "root" ||
        Boolean(this.graph?.scopes[st.flow.returnScopeId]))
        ? st.flow.returnScopeId
        : st.scopeId;
    this.store.setState({
      scopeId: restoreScope,
      selection: st.selection?.type === "flow" ? null : st.selection,
      flow: {
        ...st.flow,
        activeFlowId: null,
        stepIndex: 0,
        playing: false,
        returnScopeId: null,
      },
    });
  }

  private goToFlowStep(nextIdx: number): void {
    if (!this.graph) return;
    const st = this.store.getState();
    const flow = st.flow.activeFlowId
      ? this.graph.flows[st.flow.activeFlowId]
      : undefined;
    if (!flow || flow.steps.length === 0) return;

    const clamped =
      ((nextIdx % flow.steps.length) + flow.steps.length) % flow.steps.length;
    const step = flow.steps[clamped];

    let nextScope = st.scopeId;
    if (st.flow.mode === "walkthrough" && st.flow.autoFollow && step) {
      nextScope = resolveStepScope(this.graph, step, st.scopeId);
    }

    const scopeChanged = nextScope !== st.scopeId;
    if (scopeChanged) {
      const goingDeeper =
        st.scopeId === "root" ||
        isAncestorOrSelf(this.graph, st.scopeId, nextScope);
      const goingUp =
        nextScope === "root" ||
        isAncestorOrSelf(this.graph, nextScope, st.scopeId);
      this.pendingStageAnim = goingDeeper ? "in" : "out";
      const prefix = goingDeeper ? "↘ Entered" : goingUp ? "↖ Returned to" : "⇢ Switched to";
      this.showTransitionToast(
        `${prefix} ${getScopeDisplayName(this.graph, nextScope)}`,
      );
    } else {
      this.pendingFocusStep = true;
    }

    this.store.setState({
      scopeId: nextScope,
      flow: { ...st.flow, stepIndex: clamped },
    });
  }

  private setFlowMode(mode: FlowViewMode): void {
    if (!this.graph) return;
    const st = this.store.getState();
    if (!st.flow.activeFlowId || st.flow.mode === mode) return;
    if (mode === "walkthrough") {
      const flow = this.graph.flows[st.flow.activeFlowId];
      const step = flow?.steps[st.flow.stepIndex];
      const nextScope =
        st.flow.autoFollow && step
          ? resolveStepScope(this.graph, step, st.scopeId)
          : st.scopeId;
      this.pendingFocusStep = true;
      this.store.setState({
        scopeId: nextScope,
        flow: { ...st.flow, mode },
      });
    } else {
      this.pendingFocusStep = true;
      this.store.setState({
        flow: { ...st.flow, mode },
      });
    }
  }

  private toggleFlowMode(): void {
    const st = this.store.getState();
    if (!st.flow.activeFlowId) return;
    this.setFlowMode(st.flow.mode === "walkthrough" ? "map" : "walkthrough");
  }

  private toggleAutoFollow(): void {
    const st = this.store.getState();
    if (!st.flow.activeFlowId) return;
    const nextAuto = !st.flow.autoFollow;
    this.store.setState({
      flow: { ...st.flow, autoFollow: nextAuto },
    });
    if (nextAuto) {
      this.goToFlowStep(st.flow.stepIndex);
    }
  }

  private cycleFlowSpeed(): void {
    const st = this.store.getState();
    const idx = FLOW_SPEEDS.indexOf(st.flow.speed);
    const nextSpeed = FLOW_SPEEDS[(idx + 1) % FLOW_SPEEDS.length];
    this.store.setState({
      flow: { ...st.flow, speed: nextSpeed },
    });
    if (st.flow.playing) {
      this.startPlayTimer(nextSpeed);
    }
  }

  private stepFlow(delta: number): void {
    const st = this.store.getState();
    this.goToFlowStep(st.flow.stepIndex + delta);
  }

  private startPlayTimer(speed: FlowSpeed): void {
    this.stopPlayTimer();
    const intervalMs = Math.round(2000 / speed);
    this.playTimer = window.setInterval(() => this.stepFlow(1), intervalMs);
  }

  private togglePlay(): void {
    const st = this.store.getState();
    const playing = !st.flow.playing;
    if (playing) {
      this.store.setState((s) => ({
        ...s,
        flow: { ...s.flow, playing: true },
      }));
      this.startPlayTimer(st.flow.speed);
    } else {
      this.stopPlayback();
    }
  }

  private stopPlayback(): void {
    this.stopPlayTimer();
    const st = this.store.getState();
    if (!st.flow.playing) return;
    this.store.setState((s) => ({
      ...s,
      flow: { ...s.flow, playing: false },
    }));
  }

  private async saveLayoutDraft(): Promise<void> {
    if (!this.graph) return;
    const st = this.store.getState();
    const payload = buildLayoutOverridesPayload(st.layoutDraft);
    if (Object.keys(payload.scopes).length === 0) {
      this.store.setState({ layoutStatus: "Drag a card first to pin positions" });
      return;
    }

    if (window.__SEE4SPEC_SERVE__) {
      try {
        const res = await fetch("/__layout", {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify(payload),
        });
        if (!res.ok) {
          this.store.setState({ layoutStatus: `Save failed (${res.status})` });
          return;
        }
        const data = (await res.json()) as { ok?: boolean; version?: number };
        if (data.version !== undefined) {
          window.__SEE4SPEC_SET_VERSION__?.(data.version);
        }
        for (const [sid, scopeDraft] of Object.entries(st.layoutDraft)) {
          const base = this.graph.scopes[sid];
          if (base) {
            this.graph.scopes[sid] = applyLayoutDraftToScope(
              base,
              scopeDraft,
              routeScopeEdges,
            );
          }
        }
        this.store.setState({
          layoutDraft: {},
          layoutDirty: false,
          layoutStatus: "Saved to .arch-layout.json",
        });
      } catch {
        this.store.setState({ layoutStatus: "Save failed (network error)" });
      }
      return;
    }

    const blob = new Blob([JSON.stringify(payload, null, 2) + "\n"], {
      type: "application/json",
    });
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = ".arch-layout.json";
    a.click();
    URL.revokeObjectURL(url);
    this.store.setState({
      layoutDirty: false,
      layoutStatus: "Downloaded .arch-layout.json",
    });
  }

  private async copyLayoutJson(): Promise<void> {
    if (!this.graph) return;
    const st = this.store.getState();
    let payload = buildLayoutOverridesPayload(st.layoutDraft);
    if (Object.keys(payload.scopes).length === 0) {
      const current = this.graph.scopes[st.scopeId];
      if (current) {
        const nodes: Record<string, { x: number; y: number }> = {};
        for (const sn of current.nodes) {
          nodes[sn.nodeId] = { x: sn.x, y: sn.y };
        }
        payload = { v: 1, scopes: { [st.scopeId]: { nodes } } };
      }
    }
    try {
      await navigator.clipboard.writeText(JSON.stringify(payload, null, 2));
      this.store.setState({ layoutStatus: "Copied .arch-layout.json to clipboard" });
    } catch {
      this.store.setState({ layoutStatus: "Clipboard write blocked" });
    }
  }

  private async resetCurrentScopeLayout(): Promise<void> {
    if (!this.graph) return;
    const st = this.store.getState();
    const nextDraft = { ...st.layoutDraft };
    delete nextDraft[st.scopeId];

    if (window.__SEE4SPEC_SERVE__) {
      try {
        const res = await fetch(
          `/__layout?scope=${encodeURIComponent(st.scopeId)}`,
          { method: "DELETE" },
        );
        if (res.ok) {
          const data = (await res.json()) as {
            version?: number;
            scope?: ScopeLayout | null;
          };
          if (data.version !== undefined) {
            window.__SEE4SPEC_SET_VERSION__?.(data.version);
          }
          if (data.scope) {
            this.graph.scopes[st.scopeId] = data.scope;
          }
          this.store.setState({
            layoutDraft: nextDraft,
            layoutDirty: Object.keys(nextDraft).length > 0,
            layoutStatus: "Scope reset to auto-layout",
          });
          return;
        }
      } catch {
        this.store.setState({ layoutStatus: "Reset failed (network error)" });
        return;
      }
    }

    this.store.setState({
      layoutDraft: nextDraft,
      layoutDirty: Object.keys(nextDraft).length > 0,
      layoutStatus: "Cleared unsaved scope edits",
    });
  }
}

if (!customElements.get("arch-viewer")) {
  customElements.define("arch-viewer", ArchViewerElement);
}
