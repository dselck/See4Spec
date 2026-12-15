import type {
  CompiledDoc,
  CompiledGraph,
  EntityDiffDetail,
  GraphEdge,
  GraphFlow,
  GraphNode,
  GraphSpec,
} from "../model/types.ts";
import {
  getNodeDisplayName,
  getScopeDisplayName,
  resolveStepScope,
  type ViewerState,
} from "../state/store.ts";

export interface InspectorCallbacks {
  onClose: () => void;
  onSetTab: (tab: "overview" | "specs" | "docs") => void;
  onDrillNode: (nodeId: string) => void;
  onFocusNode: (nodeId: string, hops: 1 | 2) => void;
  onSelectFlowStep?: (stepIndex: number) => void;
}

function el<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  className?: string,
  text?: string,
): HTMLElementTagNameMap[K] {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}

export function createInspector(cb: InspectorCallbacks) {
  const root = el("aside", "inspector hidden");
  const header = el("div", "inspector-header");
  const headerInfo = el("div");
  const subEl = el("div", "inspector-sub");
  const titleEl = el("h2", "inspector-title");
  headerInfo.append(subEl, titleEl);

  const closeBtn = el("button", "btn", "✕");
  closeBtn.type = "button";
  closeBtn.title = "Close inspector";
  closeBtn.addEventListener("click", cb.onClose);
  header.append(headerInfo, closeBtn);

  const tabs = el("div", "tabs");
  const body = el("div", "inspector-body");
  root.append(header, tabs, body);

  function update(graph: CompiledGraph, state: ViewerState): void {
    const sel = state.selection;
    if (!sel) {
      root.classList.add("hidden");
      return;
    }
    root.classList.remove("hidden");

    let specs: GraphSpec[] = [];
    let docs: CompiledDoc[] = [];

    if (sel.type === "node") {
      const node = graph.nodes[sel.id];
      if (!node) {
        root.classList.add("hidden");
        return;
      }
      subEl.textContent = `${node.kind.toUpperCase()} · ${node.id}`;
      titleEl.textContent = node.name;
      specs = collectNodeSpecs(graph, node);
      const mergedDocIds = Array.from(
        new Set([...node.docIds, ...specs.flatMap((s) => s.docIds)]),
      );
      docs = mergedDocIds.map((id) => graph.docs[id]).filter(Boolean);
      renderTabs(state.inspectorTab, specs.length, docs.length);
      renderNodeBody(graph, node, specs, docs, state, sel.highlightSpecId);
    } else if (sel.type === "edge") {
      const edgeIds = sel.underlyingEdgeIds?.length
        ? sel.underlyingEdgeIds
        : [sel.id];
      const edges = edgeIds.map((id) => graph.edges[id]).filter(Boolean);
      if (edges.length === 0) {
        root.classList.add("hidden");
        return;
      }
      const primary = edges[0];
      subEl.textContent =
        edges.length > 1
          ? `LIFTED EDGE (${edges.length} contracts)`
          : `RELATION · ${primary.from} → ${primary.to}`;
      titleEl.textContent =
        edges.length > 1
          ? `${edges.length} relationships`
          : primary.label;
      specs = edges.flatMap((e) => e.specIds.map((id) => graph.specs[id]).filter(Boolean));
      docs = edges.flatMap((e) => e.docIds.map((id) => graph.docs[id]).filter(Boolean));
      renderTabs(state.inspectorTab, specs.length, docs.length);
      renderEdgeBody(graph, edges, specs, docs, state, sel.highlightSpecId);
    } else if (sel.type === "flow") {
      const flow = graph.flows[sel.id];
      if (!flow) {
        root.classList.add("hidden");
        return;
      }
      subEl.textContent = `FLOW · ${flow.id}`;
      titleEl.textContent = flow.name;
      specs = flow.specIds.map((id) => graph.specs[id]).filter(Boolean);
      renderTabs(state.inspectorTab, specs.length, docs.length);
      renderFlowBody(graph, flow, specs, state, sel.highlightSpecId);
    }
  }

  function renderTabs(
    active: "overview" | "specs" | "docs",
    specCount: number,
    docCount: number,
  ): void {
    tabs.replaceChildren();
    const defs: { id: "overview" | "specs" | "docs"; label: string }[] = [
      { id: "overview", label: "Overview" },
      { id: "specs", label: `Specs (${specCount})` },
      { id: "docs", label: `Docs (${docCount})` },
    ];
    for (const d of defs) {
      const btn = el("button", `tab-btn ${active === d.id ? "active" : ""}`, d.label);
      btn.type = "button";
      btn.addEventListener("click", () => cb.onSetTab(d.id));
      tabs.appendChild(btn);
    }
  }

  function renderNodeBody(
    graph: CompiledGraph,
    node: GraphNode,
    specs: GraphSpec[],
    docs: CompiledDoc[],
    state: ViewerState,
    highlightSpecId?: string,
  ): void {
    body.replaceChildren();
    if (state.inspectorTab === "specs") {
      renderSpecsList(graph, specs, highlightSpecId);
      return;
    }
    if (state.inspectorTab === "docs") {
      renderDocsList(docs);
      return;
    }

    // Overview
    if (graph.diff?.nodes[node.id]) {
      renderDiffCallout(body, graph.diff.nodes[node.id]);
    }

    const actionRow = el("div", "meta-row");
    if (node.children.length > 0) {
      const drillBtn = el("button", "btn", `Drill into (${node.children.length} children) ↘`);
      drillBtn.type = "button";
      drillBtn.addEventListener("click", () => cb.onDrillNode(node.id));
      actionRow.appendChild(drillBtn);
    }
    const focusBtn = el("button", "btn", "1-hop Blast Radius");
    focusBtn.type = "button";
    focusBtn.addEventListener("click", () => cb.onFocusNode(node.id, 1));
    actionRow.appendChild(focusBtn);
    body.appendChild(actionRow);

    if (node.summary) {
      body.appendChild(el("p", undefined, node.summary));
    }
    if (node.descriptionHtml) {
      const desc = el("div", "doc-prose");
      desc.innerHTML = node.descriptionHtml;
      body.appendChild(desc);
    }

    const pills = el("div", "meta-row");
    for (const t of node.tech) pills.appendChild(el("span", "pill", t));
    for (const tag of node.tags) pills.appendChild(el("span", "pill", `#${tag}`));
    if (pills.childElementCount > 0) body.appendChild(pills);

    if (node.source && node.source.length > 0) {
      body.appendChild(el("div", "filter-label", "Source Roots"));
      const pre = el("div", "scenario-block");
      pre.textContent = node.source.join("\n");
      body.appendChild(pre);
    }

    const inbound = Object.values(graph.edges).filter((e) => e.to === node.id);
    const outbound = Object.values(graph.edges).filter((e) => e.from === node.id);
    if (outbound.length > 0 || inbound.length > 0) {
      const relHeading = el("h3", undefined, `Connections (${inbound.length} in · ${outbound.length} out)`);
      body.appendChild(relHeading);
      for (const e of outbound) {
        body.appendChild(
          el("div", "scenario-block", `→ ${e.to}: ${e.label}${e.protocol ? ` (${e.protocol})` : ""}`),
        );
      }
      for (const e of inbound) {
        body.appendChild(
          el("div", "scenario-block", `← ${e.from}: ${e.label}${e.protocol ? ` (${e.protocol})` : ""}`),
        );
      }
    }

    if (specs.length > 0) {
      const h = el("h3", undefined, `Specifications (${specs.length})`);
      body.appendChild(h);
      renderSpecsList(graph, specs.slice(0, 4), highlightSpecId, true);
    }
  }

  function renderEdgeBody(
    graph: CompiledGraph,
    edges: GraphEdge[],
    specs: GraphSpec[],
    docs: CompiledDoc[],
    state: ViewerState,
    highlightSpecId?: string,
  ): void {
    body.replaceChildren();
    if (state.inspectorTab === "specs") {
      renderSpecsList(graph, specs, highlightSpecId);
      return;
    }
    if (state.inspectorTab === "docs") {
      renderDocsList(docs);
      return;
    }

    for (const e of edges) {
      if (graph.diff?.edges[e.id]) {
        renderDiffCallout(body, graph.diff.edges[e.id]);
      }
      const block = el("div", "spec-card");
      block.appendChild(el("div", "spec-id", `${e.from} → ${e.to}`));
      block.appendChild(el("div", undefined, e.label));
      const meta = el("div", "meta-row");
      if (e.protocol) meta.appendChild(el("span", "pill", e.protocol));
      if (e.async) meta.appendChild(el("span", "pill", "async"));
      for (const tag of e.tags) meta.appendChild(el("span", "pill", `#${tag}`));
      if (e.contract) meta.appendChild(el("span", "pill", `contract: ${e.contract.path}`));
      if (meta.childElementCount > 0) block.appendChild(meta);
      if (e.contract) {
        const cCard = el("div", "contract-card");
        const cHead = el("div", "contract-head");
        cHead.appendChild(el("span", "spec-id", e.contract.path));
        if (e.contract.format) {
          cHead.appendChild(el("span", "pill", e.contract.format));
        }
        cCard.appendChild(cHead);
        if (e.contract.summary) {
          cCard.appendChild(el("div", "contract-summary", e.contract.summary));
        }
        if (e.contract.previewHtml) {
          const preview = el("div", "contract-preview doc-prose");
          preview.innerHTML = e.contract.previewHtml;
          cCard.appendChild(preview);
        }
        block.appendChild(cCard);
      }
      body.appendChild(block);
    }
  }

  function renderFlowBody(
    graph: CompiledGraph,
    flow: GraphFlow,
    specs: GraphSpec[],
    state: ViewerState,
    highlightSpecId?: string,
  ): void {
    body.replaceChildren();
    if (state.inspectorTab === "specs") {
      renderSpecsList(graph, specs, highlightSpecId);
      return;
    }
    if (state.inspectorTab === "docs") {
      renderDocsList([]);
      return;
    }
    if (graph.diff?.flows[flow.id]) {
      renderDiffCallout(body, graph.diff.flows[flow.id]);
    }
    if (flow.summary) {
      body.appendChild(el("p", undefined, flow.summary));
    }
    const isPlayingThisFlow = state.flow.activeFlowId === flow.id;
    let activeRowEl: HTMLElement | null = null;

    flow.steps.forEach((s, i) => {
      const stepStateClass = isPlayingThisFlow
        ? i === state.flow.stepIndex
          ? "active"
          : i < state.flow.stepIndex
            ? "done"
            : ""
        : "";
      const row = el("button", `flow-storyboard-step ${stepStateClass}`.trim());
      row.type = "button";
      row.addEventListener("click", () => cb.onSelectFlowStep?.(i));

      const topLine = el("div", "flow-storyboard-head");
      topLine.appendChild(el("span", "flow-step-num", `${i + 1}`));
      topLine.appendChild(
        el(
          "span",
          "flow-storyboard-route",
          `${getNodeDisplayName(graph, s.from)} → ${getNodeDisplayName(graph, s.to)}`,
        ),
      );
      if (s.async) {
        topLine.appendChild(el("span", "pill", "async"));
      }
      row.appendChild(topLine);

      row.appendChild(el("div", "flow-storyboard-label", s.label));
      if (s.note) {
        row.appendChild(el("div", "flow-storyboard-note", s.note));
      }

      const stepScope = resolveStepScope(graph, s);
      const scopeTag = el(
        "div",
        "flow-storyboard-scope",
        `in ${getScopeDisplayName(graph, stepScope)}`,
      );
      row.appendChild(scopeTag);

      if (isPlayingThisFlow && i === state.flow.stepIndex) {
        activeRowEl = row;
      }
      body.appendChild(row);
    });

    if (activeRowEl && typeof (activeRowEl as HTMLElement).scrollIntoView === "function") {
      queueMicrotask(() => {
        (activeRowEl as HTMLElement).scrollIntoView({ block: "nearest" });
      });
    }
  }

  function renderSpecsList(
    graph: CompiledGraph,
    specs: GraphSpec[],
    highlightSpecId?: string,
    append = false,
  ): void {
    if (!append) body.replaceChildren();
    if (specs.length === 0) {
      body.appendChild(el("p", "inspector-sub", "No specifications attached."));
      return;
    }

    for (const spec of specs) {
      const card = el(
        "div",
        `spec-card ${spec.id === highlightSpecId ? "highlighted" : ""}`,
      );
      const head = el("div", "spec-head");
      head.appendChild(el("span", "spec-id", spec.id));
      head.appendChild(el("span", `pill ${spec.verifyState}`, spec.verifyState));
      card.appendChild(head);

      card.appendChild(el("div", undefined, spec.title));
      const meta = el("div", "meta-row");
      meta.appendChild(el("span", "pill", spec.kind));
      meta.appendChild(el("span", "pill", spec.level));
      meta.appendChild(el("span", "pill", spec.status));
      for (const did of spec.docIds) {
        const doc = graph.docs[did];
        if (doc) {
          meta.appendChild(el("span", "pill", `doc: ${doc.title}`));
        }
      }
      card.appendChild(meta);

      if (spec.sourceRef) {
        let srcLabel = `source: ${spec.sourceRef.path}`;
        if (spec.sourceRef.section) {
          srcLabel += `#${spec.sourceRef.section}`;
        } else if (spec.sourceRef.line !== undefined) {
          srcLabel += `:${spec.sourceRef.line}`;
        }
        card.appendChild(el("div", "inspector-sub", srcLabel));
      }

      if (spec.text) {
        card.appendChild(el("div", "scenario-block", spec.text));
      }
      if (spec.criteria && spec.criteria.length > 0) {
        const block = el("div", "scenario-block");
        for (const c of spec.criteria) {
          block.appendChild(el("div", undefined, `• ${c}`));
        }
        card.appendChild(block);
      }
      if (spec.scenarios) {
        for (const sc of spec.scenarios) {
          const block = el("div", "scenario-block");
          block.appendChild(el("strong", undefined, sc.name));
          if (sc.given?.length) {
            for (const g of sc.given) {
              const row = el("div");
              row.append(el("span", "scenario-kw", "GIVEN"), document.createTextNode(g));
              block.appendChild(row);
            }
          }
          if (sc.when) {
            const row = el("div");
            row.append(el("span", "scenario-kw", "WHEN"), document.createTextNode(sc.when));
            block.appendChild(row);
          }
          for (const t of sc.then) {
            const row = el("div");
            row.append(el("span", "scenario-kw", "THEN"), document.createTextNode(t));
            block.appendChild(row);
          }
          card.appendChild(block);
        }
      }

      if (spec.traces.length > 0) {
        const traces = el("div", "trace-list");
        for (const tr of spec.traces) {
          const item = el("div", "trace-item");
          item.appendChild(
            el("span", undefined, `${tr.symbol} (${tr.file}:${tr.line})`),
          );
          if (tr.result) {
            item.appendChild(el("span", `pill ${tr.result.status}`, tr.result.status));
          }
          traces.appendChild(item);
        }
        card.appendChild(traces);
      }

      body.appendChild(card);
    }
  }

  function renderDocsList(docs: CompiledDoc[]): void {
    body.replaceChildren();
    if (docs.length === 0) {
      body.appendChild(el("p", "inspector-sub", "No linked documents."));
      return;
    }
    for (const d of docs) {
      const wrap = el("div", "spec-card");
      wrap.appendChild(el("div", "spec-id", `${d.title} · ${d.path}`));
      const prose = el("div", "doc-prose");
      prose.innerHTML = d.html;
      wrap.appendChild(prose);
      body.appendChild(wrap);
    }
  }

  return { el: root, update };
}

function renderDiffCallout(container: HTMLElement, detail: EntityDiffDetail): void {
  const box = el("div", `diff-callout diff-${detail.status}`);
  box.appendChild(
    el(
      "div",
      "diff-callout-title",
      `DIFF · ${detail.status.toUpperCase()}`,
    ),
  );
  for (const ch of detail.changes) {
    box.appendChild(el("div", undefined, `• ${ch}`));
  }
  container.appendChild(box);
}

function collectNodeSpecs(graph: CompiledGraph, node: GraphNode): GraphSpec[] {
  const seen = new Set<string>();
  const out: GraphSpec[] = [];
  for (const sid of node.specIds) {
    const s = graph.specs[sid];
    if (s && !seen.has(s.id)) {
      seen.add(s.id);
      out.push(s);
    }
  }
  return out;
}
