import type { CompiledGraph } from "../model/types.ts";
import type { ViewerState } from "../state/store.ts";

export interface FlowPlayerCallbacks {
  onPrev: () => void;
  onNext: () => void;
  onTogglePlay: () => void;
  onInspectFlow: (flowId: string) => void;
  onExit: () => void;
}

export function createFlowPlayer(cb: FlowPlayerCallbacks) {
  const el = document.createElement("div");
  el.className = "flow-player hidden";

  const prevBtn = document.createElement("button");
  prevBtn.type = "button";
  prevBtn.className = "btn";
  prevBtn.textContent = "◀";
  prevBtn.addEventListener("click", cb.onPrev);

  const playBtn = document.createElement("button");
  playBtn.type = "button";
  playBtn.className = "btn";
  playBtn.addEventListener("click", cb.onTogglePlay);

  const nextBtn = document.createElement("button");
  nextBtn.type = "button";
  nextBtn.className = "btn";
  nextBtn.textContent = "▶";
  nextBtn.addEventListener("click", cb.onNext);

  const info = document.createElement("div");
  info.className = "flow-step-info";
  const title = document.createElement("div");
  title.className = "flow-step-title";
  const sub = document.createElement("div");
  sub.className = "flow-step-sub";
  info.append(title, sub);

  const specsBtn = document.createElement("button");
  specsBtn.type = "button";
  specsBtn.className = "btn";

  const exitBtn = document.createElement("button");
  exitBtn.type = "button";
  exitBtn.className = "btn";
  exitBtn.textContent = "✕";
  exitBtn.addEventListener("click", cb.onExit);

  let currentFlowId: string | null = null;
  specsBtn.addEventListener("click", () => {
    if (currentFlowId) cb.onInspectFlow(currentFlowId);
  });

  el.append(prevBtn, playBtn, nextBtn, info, specsBtn, exitBtn);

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

    const step = flow.steps[state.flow.stepIndex];
    playBtn.textContent = state.flow.playing ? "Pause" : "Play";
    specsBtn.textContent = `Specs (${flow.specIds.length})`;

    if (step) {
      const asyncTag = step.async ? " [async]" : "";
      title.textContent = `Step ${state.flow.stepIndex + 1}/${flow.steps.length}: ${step.from} → ${step.to} — ${step.label}${asyncTag}`;
      sub.textContent = step.note || flow.name;
    } else {
      title.textContent = flow.name;
      sub.textContent = `${flow.steps.length} steps`;
    }
  }

  return { el, update };
}
