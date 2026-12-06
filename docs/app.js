const THEMES = ["blueprint", "dark", "light"];
const THEME_STORAGE_KEY = "see4spec-site-theme";

function readStoredTheme() {
  try {
    const val = window.localStorage.getItem(THEME_STORAGE_KEY);
    return THEMES.includes(val) ? val : "blueprint";
  } catch {
    return "blueprint";
  }
}

function saveStoredTheme(theme) {
  try {
    window.localStorage.setItem(THEME_STORAGE_KEY, theme);
  } catch {
    // ignore storage errors in restricted contexts
  }
}

function applyTheme(theme, viewerEl) {
  const safeTheme = THEMES.includes(theme) ? theme : "blueprint";
  document.documentElement.dataset.theme = safeTheme;

  document.querySelectorAll("[data-theme-btn]").forEach((btn) => {
    const active = btn.getAttribute("data-theme-btn") === safeTheme;
    btn.classList.toggle("active", active);
    btn.setAttribute("aria-pressed", String(active));
  });

  if (viewerEl) {
    viewerEl.setAttribute("theme", safeTheme);
    const innerThemeBtn = viewerEl.shadowRoot?.querySelector(
      'button[title="Cycle theme"]',
    );
    if (innerThemeBtn) {
      innerThemeBtn.textContent =
        safeTheme.charAt(0).toUpperCase() + safeTheme.slice(1);
    }
  }

  const embedSnippet = document.getElementById("embed-snippet-code");
  if (embedSnippet) {
    embedSnippet.textContent = `<script type="module" src="./demo/embed.js"></script>\n<arch-viewer theme="${safeTheme}" style="height: 640px;"></arch-viewer>`;
  }

  saveStoredTheme(safeTheme);
}

function hydrateStats(graph) {
  if (!graph || typeof graph !== "object") return;

  const nodes = Object.keys(graph.nodes || {}).length;
  const specsList = Object.values(graph.specs || {});
  const totalSpecs = specsList.length;
  const scopes = Object.keys(graph.scopes || {}).length;

  const passedSpecs = specsList.filter((s) => s.verifyState === "passed").length;
  const tracedSpecs = specsList.filter((s) => s.verifyState !== "untraced").length;
  const allPassed = totalSpecs > 0 && passedSpecs === totalSpecs;

  const nodesEl = document.querySelector('[data-stat="nodes"]');
  if (nodesEl) nodesEl.textContent = String(nodes);

  const scopesEl = document.querySelector('[data-stat="scopes"]');
  if (scopesEl) scopesEl.textContent = String(scopes);

  const specsEl = document.querySelector('[data-stat="specs"]');
  const specsLabelEl = document.querySelector('[data-stat-label="specs"]');
  if (specsEl) {
    specsEl.textContent = allPassed
      ? `${passedSpecs} / ${totalSpecs}`
      : `${tracedSpecs} / ${totalSpecs}`;
  }
  if (specsLabelEl) {
    const pct =
      totalSpecs > 0
        ? Math.round(((allPassed ? passedSpecs : tracedSpecs) / totalSpecs) * 100)
        : 100;
    specsLabelEl.textContent = allPassed
      ? `CI specs passed (${pct}%)`
      : `Traced specs (${pct}%)`;
  }

  const verifyPill = document.querySelector("[data-verify-pill]");
  const statusText = allPassed
    ? `${passedSpecs}/${totalSpecs} specs passed`
    : `${tracedSpecs}/${totalSpecs} specs traced`;

  if (verifyPill) {
    verifyPill.textContent = statusText;
    verifyPill.classList.toggle("passed", allPassed);
  }
}

async function hydrateCliSummaryFromReference() {
  const tbody = document.getElementById("cli-summary-body");
  if (!tbody) return;
  try {
    const res = await fetch("./reference.json");
    if (!res.ok) return;
    const ref = await res.json();
    const commands = ref?.cli?.commands;
    if (!Array.isArray(commands) || commands.length === 0) return;

    tbody.replaceChildren();
    for (const cmd of commands) {
      const tr = document.createElement("tr");
      const cmdTd = document.createElement("td");
      const link = document.createElement("a");
      link.className = "cli-link";
      link.href = `./guide.html#cli-${encodeURIComponent(cmd.name)}`;
      link.textContent = cmd.usage || `see4spec ${cmd.name}`;
      cmdTd.appendChild(link);

      const descTd = document.createElement("td");
      const rawAbout = cmd.about || cmd.longAbout || "";
      const parts = String(rawAbout).split(/`([^`]+)`/);
      for (let i = 0; i < parts.length; i++) {
        if (!parts[i]) continue;
        if (i % 2 === 1) {
          const code = document.createElement("code");
          code.className = "inline-code";
          code.textContent = parts[i];
          descTd.appendChild(code);
        } else {
          descTd.appendChild(document.createTextNode(parts[i]));
        }
      }

      tr.append(cmdTd, descTd);
      tbody.appendChild(tr);
    }
  } catch {
    // Keep static fallback rows if reference.json cannot be fetched (e.g. file://)
  }
}

async function initDemoViewer(viewerEl) {
  const fallback = document.getElementById("demo-fallback");
  try {
    const mod = await import("./demo/embed.js");
    const graph = mod.GRAPH_DATA || mod.default || window.__SEE4SPEC_DATA__;
    if (viewerEl && graph && !viewerEl.data) {
      viewerEl.data = graph;
    }
    if (viewerEl) {
      applyTheme(document.documentElement.dataset.theme || "blueprint", viewerEl);
    }
    if (graph) {
      hydrateStats(graph);
    }
    if (fallback) fallback.hidden = true;
  } catch {
    if (fallback) fallback.hidden = false;
  }
}

function setupDemoScrollGuard(viewerEl) {
  const stage = document.getElementById("demo-stage");
  const toggleBtn = document.getElementById("zoom-toggle-btn");
  if (!stage) return;

  let zoomUnlocked = false;

  const updateUi = () => {
    if (!toggleBtn) return;
    toggleBtn.classList.toggle("unlocked", zoomUnlocked);
    toggleBtn.textContent = zoomUnlocked ? "Wheel zoom: on" : "Wheel zoom: off";
    toggleBtn.setAttribute("aria-pressed", String(zoomUnlocked));
  };

  // Capture-phase wheel guard prevents ViewportController from hijacking page scroll
  // until the user interacts with the canvas (or holds Ctrl/Cmd for trackpad pinch).
  stage.addEventListener(
    "wheel",
    (ev) => {
      if (!zoomUnlocked && !ev.ctrlKey && !ev.metaKey) {
        ev.stopPropagation();
      }
    },
    { capture: true, passive: true },
  );

  // Unlock on first pointerdown inside the stage without blocking Shadow DOM card clicks.
  stage.addEventListener(
    "pointerdown",
    () => {
      if (!zoomUnlocked) {
        zoomUnlocked = true;
        updateUi();
      }
    },
    { capture: true },
  );

  document.addEventListener("pointerdown", (ev) => {
    if (zoomUnlocked && !stage.contains(ev.target) && ev.target !== toggleBtn) {
      zoomUnlocked = false;
      updateUi();
    }
  });

  if (toggleBtn) {
    toggleBtn.addEventListener("click", () => {
      zoomUnlocked = !zoomUnlocked;
      updateUi();
      if (zoomUnlocked && viewerEl) {
        viewerEl.focus?.();
      }
    });
  }

  updateUi();
}

function setupTabs() {
  document.querySelectorAll(".tab-group").forEach((group) => {
    const buttons = Array.from(group.querySelectorAll('[role="tab"]'));
    const panels = Array.from(group.querySelectorAll('[role="tabpanel"]'));

    buttons.forEach((btn) => {
      btn.addEventListener("click", () => {
        const targetId = btn.getAttribute("data-tab-target");
        buttons.forEach((b) => {
          b.setAttribute("aria-selected", String(b === btn));
        });
        panels.forEach((panel) => {
          panel.hidden = panel.id !== targetId;
        });
      });
    });
  });
}

function setupCopyButtons() {
  const flashCopied = (btn) => {
    const prev = btn.textContent;
    btn.textContent = "Copied";
    window.setTimeout(() => {
      btn.textContent = prev;
    }, 1500);
  };

  document.querySelectorAll("[data-copy-target]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const target = document.getElementById(btn.getAttribute("data-copy-target") || "");
      const text = target ? target.textContent || "" : "";
      if (!text) return;
      try {
        await navigator.clipboard.writeText(text.trim());
        flashCopied(btn);
      } catch {
        // ignore clipboard denial
      }
    });
  });

  document.querySelectorAll("[data-copy-panel]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const shell = btn.closest(".tab-group");
      const activePanel = shell?.querySelector('[role="tabpanel"]:not([hidden])');
      const text = activePanel?.textContent || "";
      if (!text) return;
      try {
        await navigator.clipboard.writeText(text.trim());
        flashCopied(btn);
      } catch {
        // ignore clipboard denial
      }
    });
  });
}

function setupMobileNav() {
  const toggle = document.getElementById("nav-toggle");
  const links = document.getElementById("site-nav-links");
  if (!toggle || !links) return;

  toggle.addEventListener("click", () => {
    const open = links.classList.toggle("open");
    toggle.setAttribute("aria-expanded", String(open));
  });

  links.querySelectorAll("a").forEach((a) => {
    a.addEventListener("click", () => {
      links.classList.remove("open");
      toggle.setAttribute("aria-expanded", "false");
    });
  });
}

function main() {
  const viewerEl = document.getElementById("live-demo-viewer");
  const initialTheme = readStoredTheme();
  applyTheme(initialTheme, viewerEl);

  document.querySelectorAll("[data-theme-btn]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const next = btn.getAttribute("data-theme-btn");
      if (next) applyTheme(next, viewerEl);
    });
  });

  setupDemoScrollGuard(viewerEl);
  setupTabs();
  setupCopyButtons();
  setupMobileNav();
  void initDemoViewer(viewerEl);
  void hydrateCliSummaryFromReference();
}

main();
