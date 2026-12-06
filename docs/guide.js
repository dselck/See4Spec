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
    // ignore storage errors
  }
}

function applyTheme(theme) {
  const safeTheme = THEMES.includes(theme) ? theme : "blueprint";
  document.documentElement.dataset.theme = safeTheme;

  document.querySelectorAll("[data-theme-btn]").forEach((btn) => {
    const active = btn.getAttribute("data-theme-btn") === safeTheme;
    btn.classList.toggle("active", active);
    btn.setAttribute("aria-pressed", String(active));
  });

  saveStoredTheme(safeTheme);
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

function el(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}

function appendInlineCode(parent, text) {
  if (!text) return;
  const parts = String(text).split(/`([^`]+)`/);
  for (let i = 0; i < parts.length; i++) {
    if (!parts[i]) continue;
    if (i % 2 === 1) {
      parent.appendChild(el("code", "inline-code", parts[i]));
    } else {
      parent.appendChild(document.createTextNode(parts[i]));
    }
  }
}

function richEl(tag, className, text) {
  const node = el(tag, className);
  appendInlineCode(node, text);
  return node;
}

function formatArgSignature(arg) {
  if (arg.positional) {
    const label = arg.valueName || arg.id.toUpperCase();
    return arg.required ? `<${label}>` : `[${label}]`;
  }
  const parts = [];
  if (arg.short) parts.push(arg.short);
  if (arg.long) {
    parts.push(
      arg.takesValue
        ? `${arg.long} <${arg.valueName || "VALUE"}>`
        : arg.long,
    );
  }
  return parts.join(", ");
}

function makeCodeBlock(text, copyLabel = "Copy") {
  const wrap = el("div");
  const bar = el("div", "ref-examples-label");
  bar.style.display = "flex";
  bar.style.alignItems = "center";
  bar.style.justifyContent = "space-between";
  bar.appendChild(el("span", undefined, "Examples"));

  const btn = el("button", "btn btn-sm", copyLabel);
  btn.type = "button";
  btn.addEventListener("click", async () => {
    try {
      await navigator.clipboard.writeText(text.trim());
      btn.textContent = "Copied";
      window.setTimeout(() => {
        btn.textContent = copyLabel;
      }, 1500);
    } catch {
      // ignore clipboard denial
    }
  });
  bar.appendChild(btn);

  const pre = el("pre", "code-block");
  const code = el("code", undefined, text);
  pre.appendChild(code);

  wrap.append(bar, pre);
  return wrap;
}

function renderCliReference(commands) {
  const container = document.getElementById("cli-ref-container");
  const navList = document.getElementById("nav-cli-list");
  if (!container) return;

  container.replaceChildren();
  if (navList) navList.replaceChildren();

  for (const cmd of commands) {
    const id = `cli-${cmd.name}`;
    if (navList) {
      const li = el("li");
      const a = el("a", "mono-link", `see4spec ${cmd.name}`);
      a.href = `#${id}`;
      li.appendChild(a);
      navList.appendChild(li);
    }

    const card = el("article", "ref-card");
    card.id = id;
    const searchPieces = [
      cmd.name,
      cmd.usage,
      cmd.about || "",
      cmd.longAbout || "",
      ...(cmd.args || []).map((a) => `${a.id} ${a.long || ""} ${a.help || ""} ${a.longHelp || ""}`),
    ];
    card.dataset.search = searchPieces.join(" ").toLowerCase();

    const head = el("div", "ref-card-head");
    head.appendChild(el("h3", undefined, `see4spec ${cmd.name}`));
    if (cmd.about) {
      head.appendChild(el("span", "ref-sub", cmd.about));
    }
    card.appendChild(head);

    const body = el("div", "ref-card-body");
    body.appendChild(el("pre", "ref-usage", cmd.usage));

    const longDesc = cmd.longAbout || "";
    const paragraphs = longDesc
      .split(/\n\s*\n/)
      .map((p) => p.trim())
      .filter(Boolean);
    for (const para of paragraphs) {
      if (para === cmd.about && paragraphs.length > 1) continue;
      body.appendChild(richEl("p", undefined, para.replace(/\n/g, " ")));
    }

    if (Array.isArray(cmd.args) && cmd.args.length > 0) {
      const table = el("table", "ref-table");
      const thead = el("thead");
      const hrow = el("tr");
      hrow.append(
        el("th", undefined, "Flag or argument"),
        el("th", undefined, "Default / values"),
        el("th", undefined, "Description"),
      );
      thead.appendChild(hrow);
      table.appendChild(thead);

      const tbody = el("tbody");
      for (const arg of cmd.args) {
        const tr = el("tr");
        const sigTd = el("td", undefined, formatArgSignature(arg));

        const metaParts = [];
        if (arg.required) metaParts.push("required");
        if (arg.multiple) metaParts.push("repeatable");
        if (arg.defaultValues && arg.defaultValues.length > 0 && arg.takesValue) {
          metaParts.push(`default: ${arg.defaultValues.join(", ")}`);
        }
        if (arg.takesValue && arg.possibleValues && arg.possibleValues.length > 0) {
          metaParts.push(`values: ${arg.possibleValues.join(" | ")}`);
        }
        const fallbackLabel = arg.takesValue ? "optional" : "flag";
        const metaTd = el("td", undefined, metaParts.join("; ") || fallbackLabel);

        const descTd = richEl(
          "td",
          undefined,
          (arg.longHelp || arg.help || "").replace(/\n/g, " "),
        );
        tr.append(sigTd, metaTd, descTd);
        tbody.appendChild(tr);
      }
      table.appendChild(tbody);
      body.appendChild(table);
    }

    if (cmd.examples) {
      body.appendChild(makeCodeBlock(cmd.examples));
    }

    card.appendChild(body);
    container.appendChild(card);
  }
}

function renderYamlReference(sections, enums) {
  const secContainer = document.getElementById("yaml-ref-container");
  const enumContainer = document.getElementById("yaml-enum-container");
  if (secContainer) {
    secContainer.replaceChildren();
    for (const sec of sections) {
      const card = el("article", "ref-card");
      card.id = `schema-${sec.id}`;
      card.dataset.search = [
        sec.id,
        sec.title,
        sec.description,
        ...sec.keys.map((k) => `${k.name} ${k.valueType} ${k.detail} ${k.doc}`),
      ]
        .join(" ")
        .toLowerCase();

      const head = el("div", "ref-card-head");
      head.appendChild(el("h3", undefined, sec.title));
      head.appendChild(richEl("span", "ref-sub", sec.description));
      card.appendChild(head);

      const body = el("div", "ref-card-body");
      const table = el("table", "ref-table");
      const thead = el("thead");
      const hrow = el("tr");
      hrow.append(
        el("th", undefined, "Key"),
        el("th", undefined, "Type"),
        el("th", undefined, "Required"),
        el("th", undefined, "Description"),
      );
      thead.appendChild(hrow);
      table.appendChild(thead);

      const tbody = el("tbody");
      for (const k of sec.keys) {
        const tr = el("tr");
        tr.append(
          el("td", undefined, k.name),
          el("td", undefined, k.valueType),
          el("td", undefined, k.required ? "yes" : "no"),
          richEl("td", undefined, k.doc),
        );
        tbody.appendChild(tr);
      }
      table.appendChild(tbody);
      body.appendChild(table);
      card.appendChild(body);
      secContainer.appendChild(card);
    }
  }

  if (enumContainer) {
    enumContainer.replaceChildren();
    for (const en of enums) {
      const card = el("article", "ref-card");
      card.id = `enum-${en.id}`;
      card.dataset.search = [
        en.id,
        en.title,
        ...en.values.map((v) => `${v.value} ${v.detail} ${v.doc}`),
      ]
        .join(" ")
        .toLowerCase();

      const head = el("div", "ref-card-head");
      head.appendChild(el("h3", undefined, en.title));
      card.appendChild(head);

      const body = el("div", "ref-card-body");
      const table = el("table", "ref-table");
      const thead = el("thead");
      const hrow = el("tr");
      hrow.append(
        el("th", undefined, "Value"),
        el("th", undefined, "Summary"),
        el("th", undefined, "Behavior"),
      );
      thead.appendChild(hrow);
      table.appendChild(thead);

      const tbody = el("tbody");
      for (const v of en.values) {
        const tr = el("tr");
        tr.append(
          el("td", undefined, v.value),
          richEl("td", undefined, v.detail),
          richEl("td", undefined, v.doc),
        );
        tbody.appendChild(tr);
      }
      table.appendChild(tbody);
      body.appendChild(table);
      card.appendChild(body);
      enumContainer.appendChild(card);
    }
  }
}

function renderDiagnosticsReference(diagnostics) {
  const container = document.getElementById("diag-ref-container");
  if (!container) return;
  container.replaceChildren();

  for (const d of diagnostics) {
    const card = el("article", "ref-card");
    card.id = `diag-${d.code.toLowerCase()}`;
    card.dataset.search = `${d.code} ${d.severity} ${d.title} ${d.summary} ${d.remediation}`.toLowerCase();

    const head = el("div", "ref-card-head");
    head.appendChild(el("h3", undefined, `${d.code}: ${d.title}`));
    const sevClass = d.severity.includes("warning") ? "badge-sev is-warn" : "badge-sev is-error";
    head.appendChild(el("span", sevClass, d.severity));
    card.appendChild(head);

    const body = el("div", "ref-card-body");
    body.appendChild(richEl("p", undefined, d.summary));
    const fix = el("p");
    const strong = el("strong", undefined, "Fix: ");
    fix.append(strong);
    appendInlineCode(fix, d.remediation);
    body.appendChild(fix);
    card.appendChild(body);
    container.appendChild(card);
  }
}

function renderMcpReference(mcp) {
  const container = document.getElementById("mcp-ref-container");
  if (!container) return;
  container.replaceChildren();

  const tools = Array.isArray(mcp?.tools) ? mcp.tools : [];
  for (const tool of tools) {
    const card = el("article", "ref-card");
    card.id = `mcp-${tool.name}`;
    const props = tool.inputSchema?.properties || {};
    const requiredSet = new Set(tool.inputSchema?.required || []);

    card.dataset.search = [
      tool.name,
      tool.description || "",
      ...Object.keys(props),
    ]
      .join(" ")
      .toLowerCase();

    const head = el("div", "ref-card-head");
    head.appendChild(el("h3", undefined, tool.name));
    head.appendChild(el("span", "ref-sub", "MCP tool"));
    card.appendChild(head);

    const body = el("div", "ref-card-body");
    if (tool.description) {
      body.appendChild(el("p", undefined, tool.description));
    }

    const entries = Object.entries(props);
    if (entries.length > 0) {
      const table = el("table", "ref-table");
      const thead = el("thead");
      const hrow = el("tr");
      hrow.append(
        el("th", undefined, "Parameter"),
        el("th", undefined, "Schema"),
        el("th", undefined, "Required"),
      );
      thead.appendChild(hrow);
      table.appendChild(thead);

      const tbody = el("tbody");
      for (const [pname, pdef] of entries) {
        const parts = [pdef.type || "any"];
        if (Array.isArray(pdef.enum)) parts.push(`enum: ${pdef.enum.join(" | ")}`);
        if (pdef.default !== undefined) parts.push(`default: ${String(pdef.default)}`);
        if (pdef.description) parts.push(pdef.description);
        const tr = el("tr");
        tr.append(
          el("td", undefined, pname),
          el("td", undefined, parts.join("; ")),
          el("td", undefined, requiredSet.has(pname) ? "yes" : "no"),
        );
        tbody.appendChild(tr);
      }
      table.appendChild(tbody);
      body.appendChild(table);
    }

    card.appendChild(body);
    container.appendChild(card);
  }

  const resources = Array.isArray(mcp?.resources) ? mcp.resources : [];
  if (resources.length > 0) {
    const card = el("article", "ref-card");
    card.id = "mcp-resources";
    card.dataset.search = resources
      .map((r) => `${r.uri} ${r.name} ${r.description}`)
      .join(" ")
      .toLowerCase();

    const head = el("div", "ref-card-head");
    head.appendChild(el("h3", undefined, "MCP resources"));
    card.appendChild(head);

    const body = el("div", "ref-card-body");
    const table = el("table", "ref-table");
    const thead = el("thead");
    const hrow = el("tr");
    hrow.append(
      el("th", undefined, "URI"),
      el("th", undefined, "MIME type"),
      el("th", undefined, "Description"),
    );
    thead.appendChild(hrow);
    table.appendChild(thead);

    const tbody = el("tbody");
    for (const res of resources) {
      const tr = el("tr");
      tr.append(
        el("td", undefined, res.uri),
        el("td", undefined, res.mimeType || ""),
        el("td", undefined, res.description || ""),
      );
      tbody.appendChild(tr);
    }
    table.appendChild(tbody);
    body.appendChild(table);
    card.appendChild(body);
    container.appendChild(card);
  }
}

function setupFilter() {
  const input = document.getElementById("ref-filter");
  if (!input) return;

  const groups = [
    { containerId: "cli-ref-container", emptyId: "cli-empty" },
    { containerId: "yaml-ref-container", emptyId: "yaml-empty" },
    { containerId: "yaml-enum-container", emptyId: null },
    { containerId: "diag-ref-container", emptyId: "diag-empty" },
    { containerId: "mcp-ref-container", emptyId: "mcp-empty" },
  ];

  input.addEventListener("input", () => {
    const q = input.value.trim().toLowerCase();
    for (const g of groups) {
      const container = document.getElementById(g.containerId);
      if (!container) continue;
      let visible = 0;
      for (const card of container.querySelectorAll(".ref-card")) {
        const hay = card.dataset.search || "";
        const match = !q || hay.includes(q);
        card.hidden = !match;
        if (match) visible++;
      }
      if (g.emptyId) {
        const emptyEl = document.getElementById(g.emptyId);
        if (emptyEl) emptyEl.hidden = visible > 0;
      }
    }
  });
}

async function loadReference() {
  try {
    const res = await fetch("./reference.json");
    if (!res.ok) throw new Error(`HTTP ${res.status}`);
    const ref = await res.json();

    renderCliReference(ref.cli?.commands || []);
    renderYamlReference(ref.yamlSchema || [], ref.yamlEnums || []);
    renderDiagnosticsReference(ref.diagnostics || []);
    renderMcpReference(ref.mcp || {});

    if (window.location.hash) {
      const targetId = decodeURIComponent(window.location.hash.slice(1));
      const target = document.getElementById(targetId);
      if (target) {
        window.requestAnimationFrame(() => {
          target.scrollIntoView({ behavior: "auto", block: "start" });
        });
      }
    }
  } catch (err) {
    const container = document.getElementById("cli-ref-container");
    if (container) {
      const box = el(
        "div",
        "callout-note",
        `Could not load ./reference.json (${err.message}). Serve docs/ over HTTP or run ./scripts/build-site.sh.`,
      );
      container.replaceChildren(box);
    }
  }
}

function main() {
  applyTheme(readStoredTheme());
  document.querySelectorAll("[data-theme-btn]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const next = btn.getAttribute("data-theme-btn");
      if (next) applyTheme(next);
    });
  });
  setupMobileNav();
  setupFilter();
  void loadReference();
}

main();
