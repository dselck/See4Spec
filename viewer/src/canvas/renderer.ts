import type {
  CompiledGraph,
  GraphNode,
  NodeShape,
  Point,
  ScopeEdgeLayout,
  ScopeLayout,
  ScopeNodeLayout,
  VerificationRollup,
} from "../model/types.ts";
import {
  analyzeScopeFlow,
  isAncestorOrSelf,
  type Selection,
  type ViewerState,
} from "../state/store.ts";
import { isFlowMapLayout } from "./flow_layout.ts";

const SVG_NS = "http://www.w3.org/2000/svg";
const WIRE_PALETTE_SIZE = 6;

function svgEl<K extends keyof SVGElementTagNameMap>(
  tag: K,
  attrs: Record<string, string | number> = {},
  text?: string,
): SVGElementTagNameMap[K] {
  const el = document.createElementNS(SVG_NS, tag);
  for (const [k, v] of Object.entries(attrs)) {
    el.setAttribute(k, String(v));
  }
  if (text !== undefined) el.textContent = text;
  return el;
}

export function wrapText(text: string, maxChars: number, maxLines: number): string[] {
  const words = text.trim().split(/\s+/).filter(Boolean);
  if (words.length === 0 || maxLines <= 0) return [];
  const lines: string[] = [];
  let line = "";
  let truncated = false;
  for (const word of words) {
    if (!line) {
      line = word;
    } else if (line.length + 1 + word.length <= maxChars) {
      line += " " + word;
    } else if (lines.length + 1 < maxLines) {
      lines.push(line);
      line = word;
    } else {
      truncated = true;
      break;
    }
  }
  if (line && lines.length < maxLines) {
    lines.push(line);
  }
  if (truncated && lines.length === maxLines) {
    const last = lines[maxLines - 1];
    const trimmed =
      last.length >= maxChars
        ? last.slice(0, Math.max(1, maxChars - 1)).trimEnd()
        : last.replace(/[.,;:!?-]+$/, "");
    lines[maxLines - 1] = trimmed + "…";
  } else if (lines.length === maxLines && lines[maxLines - 1].length > maxChars) {
    const last = lines[maxLines - 1];
    lines[maxLines - 1] = last.slice(0, Math.max(1, maxChars - 1)).trimEnd() + "…";
  }
  return lines;
}

function stripTrailingCountSuffix(label: string): string {
  const match = label.match(/^(.*?)\s+\(\+\d+\)$/);
  return match ? match[1].trimEnd() : label;
}

export function formatEdgePillText(label: string, underlyingCount: number): string {
  if (underlyingCount > 1) {
    const suffix = ` (+${underlyingCount - 1})`;
    const base = stripTrailingCountSuffix(label);
    const maxBase = Math.max(10, 24 - suffix.length);
    if (base.length > maxBase) {
      return base.slice(0, Math.max(1, maxBase - 1)).trimEnd() + "…" + suffix;
    }
    return base + suffix;
  }
  if (label.length > 24) {
    return label.slice(0, 22).trimEnd() + "…";
  }
  return label;
}

export function healthStatusClass(h: VerificationRollup): string {
  if (h.total === 0) return "none";
  if (h.failed > 0) return "failed";
  if (h.passed === h.total) return "passed";
  if (h.linked + h.passed > 0 && h.untraced === 0) return "linked";
  return "partial";
}

export function healthLabel(h: VerificationRollup): string {
  if (h.total === 0) return "";
  if (h.failed > 0) return `${h.failed} fail · ${h.total}`;
  if (h.passed > 0) return `${h.passed}/${h.total} pass`;
  const traced = h.total - h.untraced;
  return `${traced}/${h.total} traced`;
}

export function shapeIconPath(shape: NodeShape): string {
  switch (shape) {
    case "person":
      return "M12 12a4 4 0 1 0-4-4 4 4 0 0 0 4 4zm0 2c-4 0-7 2-7 4.5V20h14v-1.5c0-2.5-3-4.5-7-4.5z";
    case "database":
      return "M12 3C7 3 4 4.6 4 6.5v11C4 19.4 7 21 12 21s8-1.6 8-3.5v-11C20 4.6 17 3 12 3zm0 2c3.8 0 6 .9 6 1.5S15.8 8 12 8 6 7.1 6 6.5 8.2 5 12 5zm0 14c-3.8 0-6-.9-6-1.5v-2.2c1.5.8 3.6 1.2 6 1.2s4.5-.4 6-1.2v2.2c0 .6-2.2 1.5-6 1.5z";
    case "queue":
      return "M4 7h12v10H4V7zm14 1h2v8h-2V8zM7 10v4m3-4v4m3-4v4";
    case "browser":
      return "M3 5h18v14H3V5zm0 4h18M6 7h1m3 0h1";
    case "cli":
      return "M4 5h16v14H4V5zm3 4l4 3-4 3m5 0h5";
    case "hex":
      return "M12 2l8.5 5v10L12 22l-8.5-5V7L12 2z";
    default:
      return "M4 5h16v14H4V5zm0 4h16";
  }
}

export interface RenderCallbacks {
  onSelectNode: (nodeId: string) => void;
  onDrillNode: (nodeId: string) => void;
  onJumpGhost: (nodeId: string) => void;
  onSelectEdge: (edge: ScopeEdgeLayout) => void;
  onClearSelection: () => void;
  getViewportScale?: () => number;
  onMoveNode?: (nodeId: string, x: number, y: number) => void;
  onDiveFlowStep?: () => void;
  onOpenNodeScope?: (nodeId: string) => void;
}

export function renderScopeCanvas(
  stage: SVGGElement,
  graph: CompiledGraph,
  layout: ScopeLayout,
  state: ViewerState,
  cb: RenderCallbacks,
): void {
  stage.replaceChildren();
  stage.classList.remove("has-hover");
  stage.classList.toggle("layout-edit-mode", state.layoutEditMode);
  const hideLabelsAtRest =
    state.edgeLabelMode === "hover" ||
    (state.edgeLabelMode === "auto" && layout.edges.length > 24);
  stage.classList.toggle("labels-on-hover", hideLabelsAtRest);

  if (layout.frame) {
    const scopeNode = graph.nodes[layout.scopeId];
    const frameGroup = svgEl("g", { class: "scope-frame-group" });
    frameGroup.appendChild(
      svgEl("rect", {
        x: layout.frame.x,
        y: layout.frame.y,
        width: layout.frame.width,
        height: layout.frame.height,
        rx: 16,
        class: "scope-frame",
      }),
    );
    if (scopeNode) {
      frameGroup.appendChild(
        svgEl(
          "text",
          {
            x: layout.frame.x + 18,
            y: layout.frame.y + 24,
            class: "scope-frame-title",
          },
          `${scopeNode.name}  ·  ${scopeNode.kind.toUpperCase()} BOUNDARY`,
        ),
      );
    }
    stage.appendChild(frameGroup);
  }

  const isFlowMap = isFlowMapLayout(layout);
  if (isFlowMap && layout.groups.length > 0) {
    const groupsLayer = svgEl("g", { class: "flow-groups-layer" });
    for (const grp of layout.groups) {
      const grpG = svgEl("g", { class: "flow-group-item" });
      grpG.appendChild(
        svgEl("rect", {
          x: grp.x,
          y: grp.y,
          width: grp.width,
          height: grp.height,
          rx: 14,
          class: "flow-group-frame",
        }),
      );
      grpG.appendChild(
        svgEl(
          "text",
          {
            x: grp.x + 14,
            y: grp.y + 22,
            class: "flow-group-title",
          },
          `${grp.title}  ·  ${grp.subtitle}`,
        ),
      );
      groupsLayer.appendChild(grpG);
    }
    stage.appendChild(groupsLayer);
  }

  const activeFlow = state.flow.activeFlowId
    ? graph.flows[state.flow.activeFlowId]
    : undefined;
  const activeStep = activeFlow?.steps[state.flow.stepIndex];
  const flowAnalysis = activeFlow
    ? analyzeScopeFlow(graph, layout, activeFlow, state.flow.stepIndex)
    : null;

  const edgesGroup = svgEl("g", { class: "edges-layer" });
  const nodesGroup = svgEl("g", { class: "nodes-layer" });
  const edgeLabelsGroup = svgEl("g", { class: "edge-labels-layer" });

  const nodeCardMap = new Map<string, SVGGElement>();
  const edgeEntryList: Array<{
    edge: ScopeEdgeLayout;
    pathG: SVGGElement;
    labelG: SVGGElement;
  }> = [];

  const clearHover = () => {
    stage.classList.remove("has-hover");
    for (const card of nodeCardMap.values()) card.classList.remove("hovered");
    for (const entry of edgeEntryList) {
      entry.pathG.classList.remove("hovered");
      entry.labelG.classList.remove("hovered");
    }
  };

  const hoverEdge = (targetId: string) => {
    if (state.layoutEditMode) return;
    clearHover();
    const match = edgeEntryList.find((item) => item.edge.id === targetId);
    if (!match) return;
    stage.classList.add("has-hover");
    match.pathG.classList.add("hovered");
    match.labelG.classList.add("hovered");
    nodeCardMap.get(match.edge.from)?.classList.add("hovered");
    nodeCardMap.get(match.edge.to)?.classList.add("hovered");
  };

  const hoverNode = (nodeId: string) => {
    if (state.layoutEditMode) return;
    clearHover();
    const card = nodeCardMap.get(nodeId);
    if (!card) return;
    stage.classList.add("has-hover");
    card.classList.add("hovered");
    for (const entry of edgeEntryList) {
      if (entry.edge.from === nodeId || entry.edge.to === nodeId) {
        entry.pathG.classList.add("hovered");
        entry.labelG.classList.add("hovered");
        const other =
          entry.edge.from === nodeId ? entry.edge.to : entry.edge.from;
        nodeCardMap.get(other)?.classList.add("hovered");
      }
    }
  };

  layout.edges.forEach((edge, edgeIndex) => {
    const colorIdx = edgeIndex % WIRE_PALETTE_SIZE;
    const selected = isEdgeSelected(state.selection, edge);
    const flowMeta = flowAnalysis?.edgeFlowMeta.get(edge.id);
    const isCurrentStep = flowMeta?.state === "current";
    const isDoneStep = flowMeta?.state === "done";
    const isUpcomingStep = flowMeta?.state === "upcoming";
    const isFlowMember = flowMeta !== undefined;

    const edgeDiff = graph.diff
      ? edge.underlyingEdgeIds
          .map((id) => graph.diff?.edges[id]?.status)
          .find(Boolean)
      : undefined;

    const edgeStateClasses = [
      "edge-group",
      `wire-c-${colorIdx}`,
      selected ? "selected" : "",
      edgeDiff ? `diff-${edgeDiff}` : "",
      isCurrentStep ? "flow-current" : "",
      isDoneStep ? "flow-done" : "",
      isUpcomingStep ? "flow-upcoming" : "",
      isFlowMember ? "flow-member" : activeFlow ? "dimmed" : "",
      edge.async ? "async" : "",
    ]
      .filter(Boolean)
      .join(" ");

    const edgeG = svgEl("g", {
      class: edgeStateClasses,
      "data-interactive": "true",
      "data-edge-id": edge.id,
    });

    const d = pointsToRoundedOrthogonalPath(edge.points, 10);
    edgeG.appendChild(
      svgEl("path", {
        d,
        class: "edge-hit",
        fill: "none",
      }),
    );

    const marker = isCurrentStep
      ? "url(#arrow-flow)"
      : isDoneStep
        ? "url(#arrow-flow-done)"
        : isUpcomingStep
          ? "url(#arrow-flow-upcoming)"
          : selected
            ? "url(#arrow-selected)"
            : `url(#arrow-wire-${colorIdx})`;

    edgeG.appendChild(
      svgEl("path", {
        d,
        class: "edge-path",
        fill: "none",
        "marker-end": marker,
      }),
    );

    if (isCurrentStep) {
      edgeG.appendChild(
        svgEl("path", {
          d,
          class: "edge-flow-pulse",
          fill: "none",
        }),
      );
    }

    const displayLabel =
      isCurrentStep && flowMeta?.activeStepLabel
        ? flowMeta.activeStepLabel
        : edge.label;
    const underlyingCount =
      isCurrentStep && flowMeta?.activeStepLabel
        ? 1
        : edge.underlyingEdgeIds.length;
    const stepPrefix = flowMeta ? `[Step ${flowMeta.stepNumbers.join(", ")}] ` : "";
    const tooltip = `${stepPrefix}${edge.from} → ${edge.to}: ${displayLabel}${edge.protocol ? ` (${edge.protocol})` : ""}`;
    edgeG.appendChild(svgEl("title", {}, tooltip));

    edgeG.addEventListener("click", (ev) => {
      ev.stopPropagation();
      cb.onSelectEdge(edge);
    });
    edgeG.addEventListener("pointerenter", () => hoverEdge(edge.id));
    edgeG.addEventListener("pointerleave", clearHover);
    edgesGroup.appendChild(edgeG);

    // Wire-mounted label pill with step number badge (in flow mode) or colored dot
    const labelG = svgEl("g", {
      class: `${edgeStateClasses} edge-label-pill`,
      "data-interactive": "true",
      "data-edge-id": edge.id,
    });
    labelG.appendChild(svgEl("title", {}, tooltip));

    const trimmed = formatEdgePillText(displayLabel, underlyingCount);
    const pillH = 22;

    if (flowMeta) {
      const badgeTxt =
        flowMeta.activeStepNumber !== undefined && flowMeta.stepNumbers.length > 1
          ? `${flowMeta.activeStepNumber}`
          : flowMeta.stepNumbers.length > 2
            ? `${flowMeta.stepNumbers[0]}…`
            : flowMeta.stepNumbers.join(",");
      const badgeW = Math.max(16, badgeTxt.length * 6.4 + 8);
      const pillW = Math.max(58, trimmed.length * 6.3 + badgeW + 20);
      const px = edge.labelPos.x - pillW / 2;
      const py = edge.labelPos.y - pillH / 2;

      labelG.appendChild(
        svgEl("rect", {
          x: px,
          y: py,
          width: pillW,
          height: pillH,
          rx: 11,
          class: "edge-label-bg",
        }),
      );

      labelG.appendChild(
        svgEl("rect", {
          x: px + 3,
          y: py + 3,
          width: badgeW,
          height: 16,
          rx: 8,
          class: "edge-step-badge-bg",
        }),
      );

      labelG.appendChild(
        svgEl(
          "text",
          {
            x: px + 3 + badgeW / 2,
            y: edge.labelPos.y + 3.5,
            "text-anchor": "middle",
            class: "edge-step-badge-text",
          },
          badgeTxt,
        ),
      );

      labelG.appendChild(
        svgEl(
          "text",
          {
            x: px + 3 + badgeW + 6,
            y: edge.labelPos.y + 3.5,
            "text-anchor": "start",
            class: "edge-label-text",
          },
          trimmed,
        ),
      );
    } else {
      const pillW = Math.max(58, trimmed.length * 6.3 + 26);
      const px = edge.labelPos.x - pillW / 2;
      const py = edge.labelPos.y - pillH / 2;

      labelG.appendChild(
        svgEl("rect", {
          x: px,
          y: py,
          width: pillW,
          height: pillH,
          rx: 11,
          class: "edge-label-bg",
        }),
      );

      labelG.appendChild(
        svgEl("circle", {
          cx: px + 10,
          cy: edge.labelPos.y,
          r: 3.5,
          class: "edge-label-dot",
        }),
      );

      labelG.appendChild(
        svgEl(
          "text",
          {
            x: px + 18,
            y: edge.labelPos.y + 3.5,
            "text-anchor": "start",
            class: "edge-label-text",
          },
          trimmed,
        ),
      );
    }

    labelG.addEventListener("click", (ev) => {
      ev.stopPropagation();
      cb.onSelectEdge(edge);
    });
    labelG.addEventListener("pointerenter", () => hoverEdge(edge.id));
    labelG.addEventListener("pointerleave", clearHover);
    edgeLabelsGroup.appendChild(labelG);

    edgeEntryList.push({ edge, pathG: edgeG, labelG });
  });

  // Virtual flow wire fallback when active step connects two visible nodes without a matching topology edge
  if (
    activeFlow &&
    activeStep &&
    flowAnalysis &&
    !flowAnalysis.activeStepMatchedEdgeId &&
    !flowAnalysis.collapsedActiveNodeId
  ) {
    const fromSn = layout.nodes.find((n) =>
      isAncestorOrSelf(graph, n.nodeId, activeStep.from),
    );
    const toSn = layout.nodes.find((n) =>
      isAncestorOrSelf(graph, n.nodeId, activeStep.to),
    );
    if (fromSn && toSn && fromSn.nodeId !== toSn.nodeId) {
      let pts: Point[];
      let labelPos: Point;
      if (fromSn.x + fromSn.width <= toSn.x) {
        const x1 = fromSn.x + fromSn.width;
        const y1 = fromSn.y + fromSn.height / 2;
        const x2 = toSn.x;
        const y2 = toSn.y + toSn.height / 2;
        const midX = (x1 + x2) / 2;
        pts = [
          { x: x1, y: y1 },
          { x: midX, y: y1 },
          { x: midX, y: y2 },
          { x: x2, y: y2 },
        ];
        labelPos = { x: midX, y: (y1 + y2) / 2 };
      } else if (toSn.x + toSn.width <= fromSn.x) {
        const x1 = fromSn.x;
        const y1 = fromSn.y + fromSn.height / 2;
        const x2 = toSn.x + toSn.width;
        const y2 = toSn.y + toSn.height / 2;
        const midX = (x1 + x2) / 2;
        pts = [
          { x: x1, y: y1 },
          { x: midX, y: y1 },
          { x: midX, y: y2 },
          { x: x2, y: y2 },
        ];
        labelPos = { x: midX, y: (y1 + y2) / 2 };
      } else {
        const x1 = fromSn.x + fromSn.width;
        const y1 = fromSn.y + fromSn.height / 2;
        const x2 = toSn.x + toSn.width;
        const y2 = toSn.y + toSn.height / 2;
        const detourX = Math.max(x1, x2) + 42;
        pts = [
          { x: x1, y: y1 },
          { x: detourX, y: y1 },
          { x: detourX, y: y2 },
          { x: x2, y: y2 },
        ];
        labelPos = { x: detourX, y: (y1 + y2) / 2 };
      }

      const d = pointsToRoundedOrthogonalPath(pts, 10);
      const virtG = svgEl("g", {
        class: `edge-group flow-current flow-member flow-virtual${activeStep.async ? " async" : ""}`,
      });
      virtG.appendChild(
        svgEl("path", {
          d,
          class: "edge-path",
          fill: "none",
          "marker-end": "url(#arrow-flow)",
        }),
      );
      virtG.appendChild(
        svgEl("path", {
          d,
          class: "edge-flow-pulse",
          fill: "none",
        }),
      );
      edgesGroup.appendChild(virtG);

      const trimmed = formatEdgePillText(activeStep.label, 1);
      const badgeTxt = `${state.flow.stepIndex + 1}`;
      const badgeW = Math.max(16, badgeTxt.length * 6.4 + 8);
      const pillW = Math.max(58, trimmed.length * 6.3 + badgeW + 20);
      const pillH = 22;
      const px = labelPos.x - pillW / 2;
      const py = labelPos.y - pillH / 2;
      const virtLabel = svgEl("g", {
        class: "edge-group flow-current flow-member flow-virtual edge-label-pill",
      });
      virtLabel.appendChild(
        svgEl("rect", {
          x: px,
          y: py,
          width: pillW,
          height: pillH,
          rx: 11,
          class: "edge-label-bg",
        }),
      );
      virtLabel.appendChild(
        svgEl("rect", {
          x: px + 3,
          y: py + 3,
          width: badgeW,
          height: 16,
          rx: 8,
          class: "edge-step-badge-bg",
        }),
      );
      virtLabel.appendChild(
        svgEl(
          "text",
          {
            x: px + 3 + badgeW / 2,
            y: labelPos.y + 3.5,
            "text-anchor": "middle",
            class: "edge-step-badge-text",
          },
          badgeTxt,
        ),
      );
      virtLabel.appendChild(
        svgEl(
          "text",
          {
            x: px + 3 + badgeW + 6,
            y: labelPos.y + 3.5,
            "text-anchor": "start",
            class: "edge-label-text",
          },
          trimmed,
        ),
      );
      edgeLabelsGroup.appendChild(virtLabel);
    }
  }

  // Nodes layer
  for (const sn of layout.nodes) {
    const node = graph.nodes[sn.nodeId];
    if (!node) continue;

    const isSelected =
      state.selection?.type === "node" && state.selection.id === node.id;
    const isGhost = sn.role !== "internal";
    const isFlowEndpoint =
      flowAnalysis?.currentEndpointNodeIds.has(node.id) ?? false;
    const isFlowDone =
      !isFlowEndpoint && (flowAnalysis?.completedEndpointNodeIds.has(node.id) ?? false);
    const inActiveFlow = flowAnalysis
      ? flowAnalysis.participantNodeIds.has(node.id)
      : true;
    const isCollapsedActive =
      flowAnalysis?.collapsedActiveNodeId === node.id;
    const isFocusRoot = state.filters.focusNodeId === node.id;
    const hierarchyCrumb = isFlowMap ? layout.nodeBreadcrumbs[node.id] : undefined;

    const cardG = renderNodeCard(
      graph,
      node,
      sn,
      isSelected,
      isGhost,
      isFlowEndpoint,
      isFlowDone,
      inActiveFlow,
      isCollapsedActive,
      isCollapsedActive ? state.flow.stepIndex + 1 : null,
      isFlowMap,
      hierarchyCrumb,
      isFocusRoot,
      state.layoutEditMode,
      cb.onDrillNode,
      cb.onDiveFlowStep,
      cb.onOpenNodeScope,
    );

    if (state.layoutEditMode) {
      let dragState: {
        pointerId: number;
        startX: number;
        startY: number;
        origX: number;
        origY: number;
        curX: number;
        curY: number;
        moved: boolean;
      } | null = null;

      cardG.addEventListener("pointerdown", (ev: PointerEvent) => {
        if (ev.button !== 0) return;
        ev.stopPropagation();
        dragState = {
          pointerId: ev.pointerId,
          startX: ev.clientX,
          startY: ev.clientY,
          origX: sn.x,
          origY: sn.y,
          curX: sn.x,
          curY: sn.y,
          moved: false,
        };
        cardG.classList.add("dragging");
        try {
          cardG.setPointerCapture(ev.pointerId);
        } catch {
          // ignore capture errors in synthetic test environments
        }
      });

      cardG.addEventListener("pointermove", (ev: PointerEvent) => {
        if (!dragState || ev.pointerId !== dragState.pointerId) return;
        const scale = Math.max(0.15, cb.getViewportScale?.() ?? 1);
        const dx = (ev.clientX - dragState.startX) / scale;
        const dy = (ev.clientY - dragState.startY) / scale;
        if (Math.hypot(ev.clientX - dragState.startX, ev.clientY - dragState.startY) > 3) {
          dragState.moved = true;
        }
        const nx = Math.max(16, Math.round((dragState.origX + dx) / 8) * 8);
        const ny = Math.max(16, Math.round((dragState.origY + dy) / 8) * 8);
        dragState.curX = nx;
        dragState.curY = ny;
        cardG.setAttribute("transform", `translate(${nx}, ${ny})`);
      });

      const finishDrag = (ev: PointerEvent) => {
        if (!dragState || ev.pointerId !== dragState.pointerId) return;
        cardG.classList.remove("dragging");
        try {
          cardG.releasePointerCapture(ev.pointerId);
        } catch {
          // ignore
        }
        const moved = dragState.moved;
        const fx = dragState.curX;
        const fy = dragState.curY;
        dragState = null;
        if (moved) {
          cb.onMoveNode?.(node.id, fx, fy);
        }
      };

      cardG.addEventListener("pointerup", finishDrag);
      cardG.addEventListener("pointercancel", finishDrag);
      cardG.addEventListener("click", (ev) => ev.stopPropagation());
    } else {
      let clickTimer: number | null = null;
      cardG.addEventListener("click", (ev) => {
        ev.stopPropagation();
        if (isGhost) {
          cb.onJumpGhost(node.id);
          return;
        }
        if (node.children.length > 0) {
          if (clickTimer !== null) window.clearTimeout(clickTimer);
          clickTimer = window.setTimeout(() => {
            clickTimer = null;
            cb.onSelectNode(node.id);
          }, 180);
        } else {
          cb.onSelectNode(node.id);
        }
      });

      cardG.addEventListener("dblclick", (ev) => {
        ev.stopPropagation();
        if (clickTimer !== null) {
          window.clearTimeout(clickTimer);
          clickTimer = null;
        }
        if (isFlowMap && cb.onOpenNodeScope) {
          cb.onOpenNodeScope(node.id);
        } else if (node.children.length > 0) {
          cb.onDrillNode(node.id);
        } else if (isGhost) {
          cb.onJumpGhost(node.id);
        }
      });

      cardG.addEventListener("pointerenter", () => hoverNode(node.id));
      cardG.addEventListener("pointerleave", clearHover);
    }

    nodeCardMap.set(node.id, cardG);
    nodesGroup.appendChild(cardG);
  }

  stage.append(edgesGroup, nodesGroup, edgeLabelsGroup);
}

export function findNodeDiffStatus(
  graph: CompiledGraph,
  node: GraphNode,
): { status: "added" | "modified" | "removed"; direct: boolean } | null {
  if (!graph.diff) return null;
  const direct = graph.diff.nodes[node.id];
  if (direct) return { status: direct.status, direct: true };
  // Check if any descendant or attached spec changed
  const hasDescendantDiff = node.children.some(
    (cid) => graph.nodes[cid] && findNodeDiffStatus(graph, graph.nodes[cid]) !== null,
  );
  const hasSpecDiff = node.specIds.some((sid) => graph.diff?.specs[sid] !== undefined);
  if (hasDescendantDiff || hasSpecDiff) {
    return { status: "modified", direct: false };
  }
  return null;
}

function renderNodeCard(
  graph: CompiledGraph,
  node: GraphNode,
  sn: ScopeNodeLayout,
  selected: boolean,
  isGhost: boolean,
  isFlowEndpoint: boolean,
  isFlowDone: boolean,
  inActiveFlow: boolean,
  isCollapsedActive: boolean,
  collapsedStepNum: number | null,
  isFlowMap: boolean,
  hierarchyCrumb: string | undefined,
  isFocusRoot: boolean,
  isDraggable: boolean,
  onDrillNode: (nodeId: string) => void,
  onDiveFlowStep?: () => void,
  onOpenNodeScope?: (nodeId: string) => void,
): SVGGElement {
  const diffInfo = findNodeDiffStatus(graph, node);
  const g = svgEl("g", {
    class: [
      "node-card",
      `kind-${node.kind}`,
      node.external ? "external" : "",
      node.autoExtracted ? "auto-code" : "",
      isGhost ? "ghost" : "",
      selected ? "selected" : "",
      diffInfo ? `diff-${diffInfo.status}` : "",
      isFlowEndpoint ? "flow-endpoint" : "",
      isFlowDone ? "flow-done-node" : "",
      isCollapsedActive ? "flow-collapsed-active" : "",
      !inActiveFlow ? "dimmed" : "",
      isFocusRoot ? "focus-root" : "",
      isDraggable ? "draggable" : "",
    ]
      .filter(Boolean)
      .join(" "),
    transform: `translate(${sn.x}, ${sn.y})`,
    "data-interactive": "true",
    "data-node-id": node.id,
  });

  g.appendChild(
    svgEl("rect", {
      x: 0,
      y: 0,
      width: sn.width,
      height: sn.height,
      rx: 10,
      class: "card-bg",
    }),
  );

  if (!isGhost) {
    g.appendChild(
      svgEl("rect", {
        x: 0,
        y: 8,
        width: 4,
        height: Math.max(16, sn.height - 16),
        rx: 2,
        class: "card-accent",
      }),
    );
  }

  const iconG = svgEl("g", {
    transform: "translate(14, 13)",
    class: "card-icon",
  });
  iconG.appendChild(
    svgEl("path", {
      d: shapeIconPath(node.shape),
      transform: "scale(0.7)",
      fill: "none",
      stroke: "currentColor",
      "stroke-width": 1.8,
      "stroke-linecap": "round",
      "stroke-linejoin": "round",
    }),
  );
  g.appendChild(iconG);

  const kindLabel = isGhost
    ? sn.role === "ghost_in"
      ? `INBOUND · ${node.kind.toUpperCase()}`
      : `OUTBOUND · ${node.kind.toUpperCase()}`
    : node.autoExtracted
      ? "AUTO · CODE"
      : node.external
        ? `EXTERNAL ${node.kind.toUpperCase()}`
        : node.kind.toUpperCase();

  g.appendChild(
    svgEl("text", { x: 35, y: 24, class: "card-kind" }, kindLabel),
  );

  const hasRightActionBadge =
    (isFlowMap && Boolean(onOpenNodeScope)) || (!isFlowMap && node.children.length > 0);
  const rightBadgeOffset = isFlowMap ? 68 : 60;

  // Diff status pill on top right when diff mode is active (shifted left if action pill exists)
  if (diffInfo) {
    const labelTxt =
      diffInfo.status === "added"
        ? "+ ADDED"
        : diffInfo.status === "removed"
          ? "− REMOVED"
          : diffInfo.direct
            ? "~ MODIFIED"
            : "~ CHANGES";
    const dw = labelTxt.length * 5.8 + 14;
    const dx = hasRightActionBadge
      ? sn.width - dw - rightBadgeOffset
      : sn.width - dw - 10;
    g.appendChild(
      svgEl("rect", {
        x: dx,
        y: 11,
        width: dw,
        height: 18,
        rx: 9,
        class: `diff-pill diff-${diffInfo.status}`,
      }),
    );
    g.appendChild(
      svgEl(
        "text",
        {
          x: dx + dw / 2,
          y: 23,
          "text-anchor": "middle",
          class: `diff-pill-text diff-${diffInfo.status}`,
        },
        labelTxt,
      ),
    );
  }

  // Top-right action pill: "↗ Scope" in Flow Map mode, or "↘ N" drill pill in scope mode
  if (isFlowMap && onOpenNodeScope) {
    const badgeW = 54;
    const bx = sn.width - badgeW - 10;
    const scopeG = svgEl("g", {
      class: "drill-trigger",
      "data-interactive": "true",
    });
    scopeG.appendChild(
      svgEl("title", {}, `Open ${node.name} in its C4 scope`),
    );
    scopeG.appendChild(
      svgEl("rect", {
        x: bx,
        y: 10,
        width: badgeW,
        height: 20,
        rx: 10,
        class: "drill-pill",
      }),
    );
    scopeG.appendChild(
      svgEl(
        "text",
        {
          x: bx + badgeW / 2,
          y: 23.5,
          "text-anchor": "middle",
          class: "drill-pill-text",
        },
        "↗ Scope",
      ),
    );
    scopeG.addEventListener("click", (ev) => {
      ev.stopPropagation();
      onOpenNodeScope(node.id);
    });
    g.appendChild(scopeG);
  } else if (!isFlowMap && node.children.length > 0) {
    const badgeW = 44;
    const bx = sn.width - badgeW - 10;
    const drillG = svgEl("g", {
      class: "drill-trigger",
      "data-interactive": "true",
    });
    drillG.appendChild(
      svgEl("title", {}, `Drill into ${node.name} (${node.children.length} children)`),
    );
    drillG.appendChild(
      svgEl("rect", {
        x: bx,
        y: 10,
        width: badgeW,
        height: 20,
        rx: 10,
        class: "drill-pill",
      }),
    );
    drillG.appendChild(
      svgEl(
        "text",
        {
          x: bx + badgeW / 2,
          y: 23.5,
          "text-anchor": "middle",
          class: "drill-pill-text",
        },
        `↘ ${node.children.length}`,
      ),
    );
    drillG.addEventListener("click", (ev) => {
      ev.stopPropagation();
      onDrillNode(node.id);
    });
    g.appendChild(drillG);
  }

  let yCursor = 46;
  if (isFlowMap && hierarchyCrumb) {
    const trimCrumb =
      hierarchyCrumb.length > 34
        ? "…" + hierarchyCrumb.slice(hierarchyCrumb.length - 33).trimStart()
        : hierarchyCrumb;
    g.appendChild(
      svgEl("text", { x: 14, y: 38, class: "card-hierarchy-crumb" }, trimCrumb),
    );
    yCursor += 14;
  }

  const titleLines = wrapText(node.name, isGhost ? 22 : 24, 2);
  for (const line of titleLines) {
    g.appendChild(
      svgEl("text", { x: 14, y: yCursor, class: "card-title" }, line),
    );
    yCursor += 18;
  }

  if (!isGhost && node.summary) {
    const sumLines = wrapText(node.summary, 32, 2);
    yCursor += 2;
    for (const line of sumLines) {
      g.appendChild(
        svgEl("text", { x: 14, y: yCursor, class: "card-summary" }, line),
      );
      yCursor += 14;
    }
  }

  if (!isGhost) {
    const footerY = sn.height - 26;
    if (isCollapsedActive && collapsedStepNum !== null) {
      const insideTxt = `Step ${collapsedStepNum} inside ↘`;
      const iw = Math.max(88, insideTxt.length * 6.1 + 16);
      const insideG = svgEl("g", {
        class: "flow-inside-trigger",
        "data-interactive": "true",
      });
      insideG.appendChild(
        svgEl("title", {}, "Zoom into this scope to view active flow step"),
      );
      insideG.appendChild(
        svgEl("rect", {
          x: 12,
          y: footerY,
          width: iw,
          height: 18,
          rx: 9,
          class: "flow-inside-pill",
        }),
      );
      insideG.appendChild(
        svgEl(
          "text",
          {
            x: 12 + iw / 2,
            y: footerY + 12,
            "text-anchor": "middle",
            class: "flow-inside-pill-text",
          },
          insideTxt,
        ),
      );
      insideG.addEventListener("click", (ev) => {
        ev.stopPropagation();
        onDiveFlowStep?.();
      });
      g.appendChild(insideG);
    } else if (node.tech.length > 0) {
      const techStr = node.tech.slice(0, 2).join(" · ");
      const trimTech = techStr.length > 18 ? techStr.slice(0, 17) + "…" : techStr;
      g.appendChild(
        svgEl("text", { x: 14, y: footerY + 13, class: "card-tech" }, trimTech),
      );
    }

    // Hide noisy "no specs" pill when node has 0 specs
    if (node.health.total > 0) {
      const hCls = healthStatusClass(node.health);
      const hText = healthLabel(node.health);
      const hW = Math.max(66, hText.length * 6.2 + 16);
      const hx = sn.width - hW - 10;
      g.appendChild(
        svgEl("rect", {
          x: hx,
          y: footerY,
          width: hW,
          height: 18,
          rx: 9,
          class: `health-pill status-${hCls}`,
        }),
      );
      g.appendChild(
        svgEl(
          "text",
          {
            x: hx + hW / 2,
            y: footerY + 12,
            "text-anchor": "middle",
            class: `health-pill-text status-${hCls}`,
          },
          hText,
        ),
      );
    }
  } else {
    g.appendChild(
      svgEl(
        "text",
        { x: 14, y: sn.height - 12, class: "card-ghost-hint" },
        "Click to jump →",
      ),
    );
  }

  return g;
}

/**
 * Renders an orthogonal polyline with smooth rounded corners using quadratic Bezier `Q`.
 */
export function pointsToRoundedOrthogonalPath(points: Point[], radius: number): string {
  if (points.length === 0) return "";
  if (points.length === 1) return `M ${points[0].x} ${points[0].y}`;
  if (points.length === 2) {
    return `M ${points[0].x} ${points[0].y} L ${points[1].x} ${points[1].y}`;
  }

  const parts: string[] = [`M ${points[0].x.toFixed(2)} ${points[0].y.toFixed(2)}`];
  for (let i = 1; i < points.length - 1; i++) {
    const prev = points[i - 1];
    const curr = points[i];
    const next = points[i + 1];

    const v1x = curr.x - prev.x;
    const v1y = curr.y - prev.y;
    const len1 = Math.hypot(v1x, v1y);

    const v2x = next.x - curr.x;
    const v2y = next.y - curr.y;
    const len2 = Math.hypot(v2x, v2y);

    if (len1 < 0.5 || len2 < 0.5) {
      parts.push(`L ${curr.x.toFixed(2)} ${curr.y.toFixed(2)}`);
      continue;
    }

    const r = Math.min(radius, len1 * 0.45, len2 * 0.45);
    const pStartX = curr.x - (v1x / len1) * r;
    const pStartY = curr.y - (v1y / len1) * r;
    const pEndX = curr.x + (v2x / len2) * r;
    const pEndY = curr.y + (v2y / len2) * r;

    parts.push(`L ${pStartX.toFixed(2)} ${pStartY.toFixed(2)}`);
    parts.push(
      `Q ${curr.x.toFixed(2)} ${curr.y.toFixed(2)} ${pEndX.toFixed(2)} ${pEndY.toFixed(2)}`,
    );
  }

  const last = points[points.length - 1];
  parts.push(`L ${last.x.toFixed(2)} ${last.y.toFixed(2)}`);
  return parts.join(" ");
}

export function isEdgeSelected(selection: Selection, edge: ScopeEdgeLayout): boolean {
  if (!selection || selection.type !== "edge") return false;
  if (selection.id === edge.id) return true;
  if (selection.underlyingEdgeIds) {
    return edge.underlyingEdgeIds.some((id) =>
      selection.underlyingEdgeIds!.includes(id),
    );
  }
  return false;
}
