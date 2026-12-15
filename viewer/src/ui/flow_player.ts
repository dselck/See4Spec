import type { CompiledGraph } from "../model/types.ts";
import {
  type FlowViewMode,
  getNodeDisplayName,
  getScopeDisplayName,
  resolveStepScope,
  type ViewerState,
} from "../state/store.ts";

export interface FlowPlayerCallbacks {
  onPrev: () => void;
  onNext: () => void;
  onJumpStep: (index: number) => void;
  onTogglePlay: () => void;
  onCycleSpeed: () => void;
  onSetMode: (mode: FlowViewMode) => void;
  onToggleAutoFollow: () => void;
  onToggleStepsDrawer: () => void;
  onInspectSpecs: (flowId: string) => void;
  onExit: () => void;
}

const SVG_NS = "http://www.w3.org/2000/svg";

function iconSvg(pathD: string, size = 14): SVGSVGElement {
  const svg = document.createElementNS(SVG_NS, "svg");
  svg.setAttribute("width", String(size));
  svg.setAttribute("height", String(size));
  svg.setAttribute("viewBox", "0 0 16 16");
  svg.setAttribute("fill", "currentColor");
  svg.setAttribute("aria-hidden", "true");
  const p = document.createElementNS(SVG_NS, "path");
  p.setAttribute("d", pathD);
  svg.appendChild(p);
  return svg;
}

const ICON_PREV = "M3 3h1.8v10H3V3zm2.6 5L13 3.2v9.6L5.6 8z";
const ICON_NEXT = "M11.2 3H13v10h-1.8V3zM3 3.2L10.4 8 3 12.8V3.2z";
const ICON_PLAY = "M4.5 2.8l8.8 5.2-8.8 5.2V2.8z";
const ICON_PAUSE = "M4 3h3v10H4V3zm5 0h3v10H9V3z";

export function createFlowPlayer(cb: FlowPlayerCallbacks) {
  const el = document.createElement("div");
  el.className = "flow-player hidden";
  el.addEventListener("click", (ev) => ev.stopPropagation());

  // Row 1: narrative + exit
  const topRow = document.createElement("div");
  topRow.className = "flow-dock-top";

  const info = document.createElement("div");
  info.className = "flow-step-info";

  const headline = document.createElement("div");
  headline.className = "flow-step-headline";
  const stepBadge = document.createElement("span");
  stepBadge.className = "flow-step-badge";
  const endpointsEl = document.createElement("span");
  endpointsEl.className = "flow-step-endpoints";
  const asyncBadge = document.createElement("span");
  asyncBadge.className = "pill hidden";
  asyncBadge.textContent = "async";
  const scopePill = document.createElement("span");
  scopePill.className = "flow-scope-pill";
  headline.append(stepBadge, endpointsEl, asyncBadge, scopePill);

  const sub = document.createElement("div");
  sub.className = "flow-step-sub";
  info.append(headline, sub);

  const exitBtn = document.createElement("button");
  exitBtn.type = "button";
  exitBtn.className = "btn flow-exit-btn";
  exitBtn.textContent = "✕";
  exitBtn.title = "Exit flow (Esc)";
  exitBtn.addEventListener("click", cb.onExit);

  topRow.append(info, exitBtn);

  // Scrubber bar
  const scrubber = document.createElement("div");
  scrubber.className = "flow-scrubber";
  scrubber.setAttribute("role", "tablist");
  scrubber.setAttribute("aria-label", "Flow steps");

  // Row 2: mode/camera left, transport center, inspector triggers right
  const controlsRow = document.createElement("div");
  controlsRow.className = "flow-dock-controls";

  const leftGroup = document.createElement("div");
  leftGroup.className = "flow-dock-group";

  const segmented = document.createElement("div");
  segmented.className = "segmented";
  const contextBtn = document.createElement("button");
  contextBtn.type = "button";
  contextBtn.className = "seg-btn";
  contextBtn.textContent = "In Context";
  contextBtn.title = "Walk through steps inside real C4 scopes (M)";
  contextBtn.addEventListener("click", () => cb.onSetMode("walkthrough"));

  const mapBtn = document.createElement("button");
  mapBtn.type = "button";
  mapBtn.className = "seg-btn";
  mapBtn.textContent = "Flow Map";
  mapBtn.title = "Unfold the entire cross-hierarchy flow on one canvas (M)";
  mapBtn.addEventListener("click", () => cb.onSetMode("map"));
  segmented.append(contextBtn, mapBtn);

  const autoFollowBtn = document.createElement("button");
  autoFollowBtn.type = "button";
  autoFollowBtn.className = "btn flow-compact-btn";
  autoFollowBtn.textContent = "Auto-zoom";
  autoFollowBtn.title = "Automatically zoom into each step's scope";
  autoFollowBtn.addEventListener("click", cb.onToggleAutoFollow);

  leftGroup.append(segmented, autoFollowBtn);

  const transportGroup = document.createElement("div");
  transportGroup.className = "flow-transport";

  const prevBtn = document.createElement("button");
  prevBtn.type = "button";
  prevBtn.className = "btn flow-icon-btn";
  prevBtn.title = "Previous step (←)";
  prevBtn.appendChild(iconSvg(ICON_PREV));
  prevBtn.addEventListener("click", cb.onPrev);

  const playBtn = document.createElement("button");
  playBtn.type = "button";
  playBtn.className = "btn primary flow-play-btn";
  playBtn.title = "Play / Pause (Space)";
  playBtn.addEventListener("click", cb.onTogglePlay);

  const nextBtn = document.createElement("button");
  nextBtn.type = "button";
  nextBtn.className = "btn flow-icon-btn";
  nextBtn.title = "Next step (→)";
  nextBtn.appendChild(iconSvg(ICON_NEXT));
  nextBtn.addEventListener("click", cb.onNext);

  const speedBtn = document.createElement("button");
  speedBtn.type = "button";
  speedBtn.className = "btn flow-speed-btn";
  speedBtn.title = "Cycle playback speed";
  speedBtn.addEventListener("click", cb.onCycleSpeed);

  transportGroup.append(prevBtn, playBtn, nextBtn, speedBtn);

  const rightGroup = document.createElement("div");
  rightGroup.className = "flow-dock-group flow-dock-right";

  const stepsBtn = document.createElement("button");
  stepsBtn.type = "button";
  stepsBtn.className = "btn flow-compact-btn";
  stepsBtn.textContent = "Steps";
  stepsBtn.title = "Toggle clickable flow storyboard";
  stepsBtn.addEventListener("click", cb.onToggleStepsDrawer);

  const specsBtn = document.createElement("button");
  specsBtn.type = "button";
  specsBtn.className = "btn flow-compact-btn";
  specsBtn.title = "Inspect flow specifications";

  let currentFlowId: string | null = null;
  specsBtn.addEventListener("click", () => {
    if (currentFlowId) cb.onInspectSpecs(currentFlowId);
  });

  rightGroup.append(stepsBtn, specsBtn);
  controlsRow.append(leftGroup, transportGroup, rightGroup);
  el.append(topRow, scrubber, controlsRow);

  function update(graph: CompiledGraph, state: ViewerState): void {
    const flow = state.flow.activeFlowId
      ? graph.flows[state.flow.activeFlowId]
      : undefined;
    if (!flow) {
      currentFlowId = null;
      el.classList.add("hidden");
      return;
    }
    currentFlowId = flow.id;
    el.classList.remove("hidden");

    const total = flow.steps.length;
    const step = flow.steps[state.flow.stepIndex];

    // Row 1 narrative
    if (step) {
      const fromName = getNodeDisplayName(graph, step.from);
      const toName = getNodeDisplayName(graph, step.to);
      const stepScope = resolveStepScope(graph, step, state.scopeId);
      const scopeName = getScopeDisplayName(graph, stepScope);

      stepBadge.textContent = `Step ${state.flow.stepIndex + 1}/${total}`;
      endpointsEl.textContent = `${fromName} → ${toName}`;
      asyncBadge.classList.toggle("hidden", !step.async);
      scopePill.textContent =
        state.flow.mode === "map"
          ? `Flow Map · ${scopeName}`
          : `in ${scopeName}`;

      const notePart = step.note ? ` — ${step.note}` : "";
      const subText = `${step.label}${notePart}`;
      sub.textContent = subText;
      sub.title = subText;
    } else {
      stepBadge.textContent = flow.name;
      endpointsEl.textContent = `${total} steps`;
      asyncBadge.classList.add("hidden");
      scopePill.textContent = flow.id;
      sub.textContent = flow.summary || "";
      sub.title = flow.summary || "";
    }

    // Scrubber segments
    scrubber.replaceChildren();
    let prevStepScope: string | null = null;
    flow.steps.forEach((s, idx) => {
      const sScope = resolveStepScope(graph, s);
      const seg = document.createElement("button");
      seg.type = "button";
      const cls =
        idx === state.flow.stepIndex
          ? "current"
          : idx < state.flow.stepIndex
            ? "done"
            : "upcoming";
      const scopeHop = prevStepScope !== null && prevStepScope !== sScope;
      prevStepScope = sScope;
      seg.className = `flow-seg ${cls}${scopeHop ? " scope-hop" : ""}`;
      const fromName = getNodeDisplayName(graph, s.from);
      const toName = getNodeDisplayName(graph, s.to);
      const scopeLabel = getScopeDisplayName(graph, sScope);
      seg.title = `Step ${idx + 1}: ${fromName} → ${toName} — ${s.label} (${scopeLabel})`;
      seg.setAttribute("aria-label", `Jump to step ${idx + 1}`);
      seg.addEventListener("click", () => cb.onJumpStep(idx));
      scrubber.appendChild(seg);
    });

    // Mode & camera
    contextBtn.classList.toggle("active", state.flow.mode === "walkthrough");
    mapBtn.classList.toggle("active", state.flow.mode === "map");
    autoFollowBtn.classList.toggle("hidden", state.flow.mode !== "walkthrough");
    autoFollowBtn.classList.toggle("active", state.flow.autoFollow);

    // Transport
    playBtn.replaceChildren(iconSvg(state.flow.playing ? ICON_PAUSE : ICON_PLAY));
    playBtn.setAttribute(
      "aria-label",
      state.flow.playing ? "Pause flow" : "Play flow",
    );
    speedBtn.textContent = `${state.flow.speed}×`;
    prevBtn.disabled = total <= 1;
    nextBtn.disabled = total <= 1;
    playBtn.disabled = total === 0;

    // Inspector buttons
    const flowSelected =
      state.selection?.type === "flow" && state.selection.id === flow.id;
    stepsBtn.classList.toggle(
      "active",
      flowSelected && state.inspectorTab === "overview",
    );
    specsBtn.textContent = `Specs (${flow.specIds.length})`;
    specsBtn.classList.toggle(
      "active",
      flowSelected && state.inspectorTab === "specs",
    );
  }

  return { el, update };
}
