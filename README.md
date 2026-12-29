# See4Spec (`see4spec`)

> **"See 4-level C4 architecture + executable specs for yourself."**

**See4Spec** compiles explicit multi-file C4 YAML models, executable specifications, Markdown docs and API contracts, Tree-sitter `@spec` code traces, and CI test reports into a zero-framework, self-contained HTML/JS explorer (`index.html` and `embed.js`), alongside built-in LSP and MCP servers.

[Live Demo & Docs](https://dselck.github.io/See4Spec/) · [Guide](https://dselck.github.io/See4Spec/guide.html) · [Releases](https://github.com/dselck/See4Spec/releases) · [VS Code Marketplace](https://marketplace.visualstudio.com/items?itemName=dselck.see4spec-vscode)

---

## Features

- **Explicit multi-file C4 YAML (`arch/index.yaml`)** — Architecture lives in `arch/` and composes files strictly via `imports:` (no blind globbing). Referential integrity, C4 nesting (`actor`, `system → container → component → code`), and import cycles are checked at compile time.
- **Interactive `<arch-viewer>` explorer** — Drill across C4 levels (`L1 → L4`), filter by tags, kind, or verification health, slice 1–2 hop blast radii, inspect visual PR architecture diffs (`Changes only`), pin positions via `.arch-layout.json`, and step through flows with **In Context** auto-zoom walkthroughs or an unfolded cross-hierarchy **Flow Map**.
- **Executable specs & code traceability** — Attach verifiable `specs` (`scenarios`, `criteria`, `text`, or `spec_ref` Markdown imports) to nodes, edges, and flows, link tests with `@spec <ID>` or `@spec-def` across Rust, TypeScript/TSX, Python, and Go via Tree-sitter, and ingest JUnit XML / CTRF JSON test results.
- **Editor & AI agent tooling** — Ships a stdio Language Server (`see4spec lsp`), a VS Code / Open VSX extension, a stdio MCP server (`see4spec mcp`), and installable agent workflow skills.
- **Self-contained offline output** — Generates standalone `dist/index.html` and embeddable `dist/embed.js` with zero external runtime or CDN dependencies.

---

## Installation

### npm

Prebuilt native binaries are distributed for Linux (`x64`, `arm64`), macOS (`arm64`, `x64`), and Windows (`x64`):

```bash
npm install -g see4spec

# Or run directly without global install
npx see4spec check --strict --check-traces
```

### Prebuilt Binaries

Standalone archives for Linux (`x86_64`, `aarch64`), macOS (`arm64`, `x64`), Windows (`x64`), and the VS Code `.vsix` bundle are attached to [GitHub Releases](https://github.com/dselck/See4Spec/releases).

### Docker

Multi-arch (`linux/amd64`, `linux/arm64`) images are published on GitHub Container Registry:

```bash
# Validate and build offline explorer artifacts
docker run --rm -v "$PWD:/workspace" ghcr.io/dselck/see4spec:latest check --strict --check-traces
docker run --rm -v "$PWD:/workspace" ghcr.io/dselck/see4spec:latest build --out dist

# Use the :git tag when comparing git commits with `see4spec diff`
docker run --rm -v "$PWD:/workspace" ghcr.io/dselck/see4spec:git diff main HEAD --format html
```

### From Source

Requires Rust (`cargo`) and `pnpm` (to compile the static viewer bundle embedded into the CLI):

```bash
pnpm --dir viewer install
pnpm --dir viewer run build
cargo install --path crates/cli --locked
```

---

## Quickstart

```bash
# Scaffold arch/index.yaml, sample system + flow YAML, and arch/arch.schema.json
see4spec init --dir arch

# Validate architecture rules and @spec code traces
see4spec check --strict --check-traces

# Compile static offline bundle into dist/index.html and dist/embed.js
see4spec build --out dist --emit-json

# Start live dev server with hot reload and Layout Edit persistence
see4spec serve --port 4040
```

---

## CLI Reference

| Command | Purpose |
|---|---|
| `see4spec init [--dir arch]` | Scaffold starter `arch/index.yaml`, sample system/flow YAML, and JSON Schema |
| `see4spec check [--strict] [--check-traces]` | Validate YAML syntax, import DAG (`E002`), IDs (`E003`), targets (`E004`), C4 nesting (`E005`), and dangling `@spec` tags (`T001`) |
| `see4spec build [--out dist] [--results <xml\|json>...] [--layout <file>] [--emit-json] [--strict]` | Compile graph, code traces, L4 symbols, docs/contracts, and layouts into `dist/index.html` & `dist/embed.js` |
| `see4spec serve [--host 127.0.0.1] [--port 4040] [--results <...>] [--layout <file>]` | Serve live explorer with hot reload and `.arch-layout.json` save/reset endpoints |
| `see4spec trace [--results <...>] [--format text\|json]` | Output spec-to-test traceability matrix and CI verification rollups |
| `see4spec context <TARGET_ID> [--hops 1] [--format md\|json]` | Extract minimal N-hop directional slice (node, spec, flow, or edge ID), hydrated flow specs, contracts, and test locations |
| `see4spec diff <base> [head] [--format html\|md\|json]` | Compare two git refs or YAML directories and render a visual PR architecture diff |
| `see4spec schema [--out arch/arch.schema.json]` | Export JSON Schema for generic YAML editor validation |
| `see4spec mcp [--entry arch/index.yaml] [--results <...>]` | Run JSON-RPC 2.0 stdio Model Context Protocol server (`list_nodes`, `get_context`, `search_specs`, `get_trace_coverage`, `validate_arch`) |
| `see4spec lsp [--entry arch/index.yaml] [--results <...>]` | Run stdio Language Server Protocol server for architecture YAML and `@spec` comments |

---

## Architecture YAML (`arch/index.yaml`)

```yaml
# yaml-language-server: $schema=./arch.schema.json
version: "1"
project:
  id: orders-platform
  name: Orders Platform
  theme:
    default: dark # dark | light | blueprint
source:
  roots:
    - crates
    - services
  l4_default: auto # auto | manual | off
imports:
  - ./systems/checkout.yaml
  - ./flows/place_order.yaml
```

- **Nodes:** `kind` follows C4 nesting (`actor` leaf, `system → container → component → code`). Attach `docs:`, `tech:`, `tags:`, `source:`, `uses:`, and `specs:`.
- **Edge Contracts:** Attach `contract: { path: ../contracts/api.yaml, format: openapi, summary: ... }` to render sanitized OpenAPI/AsyncAPI endpoint tables directly in the Inspector.
- **Markdown Spec Hydration:** Reference spec sections with `spec_ref: { path: ../specs/checkout.md#refunds }` to hydrate `scenarios` (`GIVEN` / `WHEN` / `THEN`) and `criteria`.
- **Layout Sidecar (`.arch-layout.json`):** Toggle **Layout** in `<arch-viewer>`, drag cards on an 8px grid, and save or copy `.arch-layout.json` without cluttering architecture YAML diffs.

---

## Code Traceability & CI Results

See4Spec parses AST comment nodes with Tree-sitter across **Rust, TypeScript/TSX, Python, and Go** (with comment fallback for other languages), so `@spec` text inside string literals is ignored:

```rust
// @spec API-HEALTH-01
#[test]
fn healthcheck_returns_200() {
    // assertions...
}
```

- Author inline specs next to code with `/// @spec-def SPEC-ID: Title`.
- Pass test reports (`--results target/junit.xml --results ctrf.json`) to `build`, `serve`, or `trace` to roll up `passed` / `failed` / `skipped` status onto specs, components, and systems.

---

## Editor & AI Agent Tooling

### VS Code & Open VSX

Install **`dselck.see4spec-vscode`** from the [Visual Studio Marketplace](https://marketplace.visualstudio.com/items?itemName=dselck.see4spec-vscode) or [Open VSX Registry](https://open-vsx.org/extension/dselck/see4spec-vscode), or see [`editors/vscode/README.md`](editors/vscode/README.md) to build from source:

```bash
code --install-extension dselck.see4spec-vscode
```

### Neovim / Helix / Stdio LSP

Point your editor's YAML or source filetypes to `see4spec lsp --entry arch/index.yaml`:

```toml
# Helix (.helix/languages.toml)
[language-server.see4spec]
command = "see4spec"
args = ["lsp", "--entry", "arch/index.yaml"]

[[language]]
name = "yaml"
language-servers = ["see4spec"]
```

Provides live unsaved-buffer diagnostics, go-to-definition, find-references, Markdown hover with `@spec` trace links, field/ID completions, and cross-file YAML + `@spec` rename.

### MCP Server & Agent Skills

Register `see4spec mcp --entry arch/index.yaml` as a stdio MCP server, and optionally install the 7 workflow skills via [`skills.sh`](https://skills.sh/dselck/See4Spec):

```bash
npx skills add dselck/See4Spec
```

| Skill | Role | Purpose |
|---|---|---|
| [`skills/see4spec-explore/SKILL.md`](skills/see4spec-explore/SKILL.md) | Explore | Read-only 1–2 hop blast-radius, boundary, and placement analysis |
| [`skills/see4spec-author/SKILL.md`](skills/see4spec-author/SKILL.md) | Author | Write validated C4 YAML, API contracts, `spec_ref`, and `@spec-def` blocks |
| [`skills/see4spec-plan/SKILL.md`](skills/see4spec-plan/SKILL.md) | Plan | Decompose greenfield apps and multi-component features into topological waves |
| [`skills/see4spec-implement/SKILL.md`](skills/see4spec-implement/SKILL.md) | Implement | Implement a single spec/component slice inside its C4 fence with `@spec <ID>` tests |
| [`skills/see4spec-drift-audit/SKILL.md`](skills/see4spec-drift-audit/SKILL.md) | Audit | Detect spec/test drift, boundary drift, and dangling `@spec` tags |
| [`skills/see4spec-review-pr/SKILL.md`](skills/see4spec-review-pr/SKILL.md) | PR Review | Visual git diff (`see4spec diff`) and merge readiness checks |
| [`skills/see4spec-onboard/SKILL.md`](skills/see4spec-onboard/SKILL.md) | Onboard | Bootstrap `arch/` YAML, `source:` roots, and starter `@spec` tests on an existing repo |

---

## Embedding the Explorer

Drop the self-contained ES module bundle (`dist/embed.js`) into any docs site or HTML page:

```html
<script type="module" src="./embed.js"></script>
<arch-viewer theme="blueprint" style="height: 640px;"></arch-viewer>
```

---

## Development

```bash
# Viewer typecheck, unit tests, and bundle build
pnpm --dir viewer run typecheck
pnpm --dir viewer run test
pnpm --dir viewer run build

# Rust workspace tests
cargo test --workspace
```

---

## License

MIT — see [LICENSE](LICENSE).
