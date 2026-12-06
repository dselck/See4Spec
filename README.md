# See4Spec (`see4spec`)

> **"See 4-level C4 architecture + executable specs for yourself."**

**See4Spec** is an opinionated, architecture-first Visual Spec-Driven Development (SDD) platform. It compiles explicit multi-file YAML models, executable specifications, external Markdown docs/contracts, Tree-sitter code traces, and CI test reports into a zero-framework, statically compiled `index.html` and `embed.js` explorer—so architects author structure once and humans and AI agents inspect one unified source of truth.

---

## Core Philosophy

- **Centralized, explicit YAML (`arch/index.yaml`)** — Architecture lives in its own directory. The entrypoint pulls in sub-files strictly via `imports:` (zero blind globbing), while referential integrity, C4 nesting, and cycles are enforced at compile time (`see4spec check` / `see4spec lsp`).
- **Filtering over manual views** — Define the graph *once*; never maintain redundant view YAML. `<arch-viewer>` handles hierarchical C4 drill-down (`L1 Context → L2 Container → L3 Component → L4 Code`) plus live visualization filters (tags, C4 kind, verification health, 1/2-hop blast radius, PR diff `Changes only`, and step-by-step `flows`).
- **Specifications anchored in architecture & verified in code** — Attach verifiable `specs` (`scenarios`, `criteria`, `text`, or `spec_ref` Markdown imports) to C4 nodes, relationships, and flows, then annotate tests with `@spec <ID>` across Rust, TypeScript/TSX, Python, and Go without brittle hash lockfiles.
- **True static compilation** — The Rust compiler fuses `CompiledGraph`, orthogonal Sugiyama layouts, sanitized Markdown/OpenAPI/AsyncAPI previews, and a zero-dependency TypeScript Shadow DOM Web Component (`viewer/dist/viewer.min.{js,css}`) directly into `dist/index.html` and `dist/embed.js` (no runtime Node.js needed).

---

## Quickstart

### Install via npm

Prebuilt native binaries are distributed for Linux (`x64`, `arm64`), macOS (`arm64`, `x64`), and Windows (`x64`) with zero postinstall scripts:

```bash
npm install -g see4spec

# Or run directly without global install
npx see4spec check --strict --check-traces
```

### Download Prebuilt Binaries (macOS, Linux, Windows)

Every `v*` release attaches standalone single-file archives, `SHA256SUMS.txt`, and the VS Code extension `.vsix` to [GitHub Releases](https://github.com/dselck/See4Spec/releases) (and uploads the same bundles plus npm `.tgz` tarballs as GitHub Actions workflow artifacts on both tags and manual `workflow_dispatch` runs):

| Platform | Architecture | GitHub Release Asset | Notes |
|---|---|---|---|
| Linux | `x86_64` | `see4spec-<tag>-x86_64-unknown-linux-musl.tar.gz` | Fully static musl binary (`crt-static`) |
| Linux | `arm64` | `see4spec-<tag>-aarch64-unknown-linux-musl.tar.gz` | Fully static musl binary (`crt-static`) |
| macOS | Apple Silicon (`arm64`) | `see4spec-<tag>-aarch64-apple-darwin.tar.gz` | Native macOS binary |
| macOS | Intel (`x64`) | `see4spec-<tag>-x86_64-apple-darwin.tar.gz` | Intel macOS binary |
| Windows | `x64` | `see4spec-<tag>-x86_64-pc-windows-msvc.zip` | Contains `see4spec.exe` |
| VS Code | Universal | `see4spec-vscode-<tag>.vsix` | IDE LSP extension bundle |

```bash
# macOS (Apple Silicon) / Linux example
curl -fsSL -O https://github.com/dselck/See4Spec/releases/latest/download/see4spec-v0.1.0-aarch64-apple-darwin.tar.gz
tar -xzf see4spec-v0.1.0-aarch64-apple-darwin.tar.gz
sudo mv see4spec /usr/local/bin/
```

```powershell
# Windows (PowerShell)
Invoke-WebRequest -Uri "https://github.com/dselck/See4Spec/releases/latest/download/see4spec-v0.1.0-x86_64-pc-windows-msvc.zip" -OutFile see4spec.zip
Expand-Archive see4spec.zip -DestinationPath "$HOME\bin"
```

### Docker via GHCR (`ghcr.io/dselck/see4spec`)

Multi-arch (`linux/amd64`, `linux/arm64`) containers are published to GitHub Container Registry in two variants:

- **Default (`latest`, `<version>`, `<major>.<minor>`, `v<version>`)** — Zero-dependency `FROM scratch` static musl binary (no libc, shell, or Node.js).
- **Git-enabled (`git`, `<version>-git`, `<major>.<minor>-git`, `v<version>-git`)** — Alpine runtime with `git` and `tar` installed so `see4spec diff <base> [head]` can compare git commits.

```bash
# Pull & run the zero-dependency scratch image from GHCR
docker run --rm -v "$PWD:/workspace" ghcr.io/dselck/see4spec:latest check --strict --check-traces
docker run --rm -v "$PWD:/workspace" ghcr.io/dselck/see4spec:latest build --out dist

# Use the -git variant for visual git PR architecture diffs
docker run --rm -v "$PWD:/workspace" ghcr.io/dselck/see4spec:git diff main HEAD --format html
```

Or build the container locally from source:

```bash
docker build -t see4spec .
docker build --target runtime-git -t see4spec:git .
```

### Build from Source

Requires Rust toolchain (`cargo`) and `pnpm` (only to build the static viewer assets once before `cargo build`):

```bash
pnpm --dir viewer install
pnpm --dir viewer run build
cargo install --path crates/cli --locked
```

### Scaffold, Validate & Explore

```bash
# Scaffold arch/index.yaml, sample system + flow YAML, and arch/arch.schema.json
see4spec init --dir arch

# Strict validation + @spec code trace check
see4spec check --strict --check-traces

# Compile static offline bundle into dist/index.html and dist/embed.js
see4spec build --out dist --emit-json

# Start live dev server with hot-reload + Drag-to-Adjust Layout Mode
see4spec serve --port 4040
```

---

## CLI Reference

| Command | Purpose |
|---|---|
| `see4spec init [--dir arch]` | Scaffold starter `arch/index.yaml`, sample system/flow YAML, and JSON Schema |
| `see4spec check [--strict] [--check-traces]` | Validate YAML syntax, DAG imports (`E002`), IDs (`E003`), targets (`E004`), C4 nesting (`E005`), and dangling `@spec` tags (`T001`) |
| `see4spec build [--out dist] [--results <xml\|json>...] [--layout <file>] [--emit-json] [--strict]` | Compile graph, code traces, L4 symbols, docs/contracts, and layouts into `dist/index.html` & `dist/embed.js` |
| `see4spec serve [--port 4040] [--results <...>] [--layout <file>]` | Serve live explorer with hot reload and `.arch-layout.json` save/reset endpoints (`POST`/`DELETE /__layout`) |
| `see4spec trace [--results <...>] [--format text\|json]` | Output spec-to-test traceability matrix and CI verification rollups |
| `see4spec context <NODE_OR_SPEC_ID> [--hops 1] [--format md\|json]` | Extract minimal N-hop architectural slice, specs, contracts, and test locations for AI agents |
| `see4spec diff <base> [head] [--format html\|md\|json]` | Compare two git refs or YAML directories and render a visual PR architecture diff (`+added ~modified -removed`) |
| `see4spec schema [--out arch/arch.schema.json]` | Export JSON Schema for generic YAML editor validation |
| `see4spec mcp [--entry arch/index.yaml] [--results <...>]` | Run JSON-RPC 2.0 stdio Model Context Protocol server (`list_nodes`, `get_context`, `search_specs`, `get_trace_coverage`, `validate_arch`) |
| `see4spec lsp [--entry arch/index.yaml] [--results <...>]` | Run stdio Language Server Protocol server for architecture YAML authoring |

---

## YAML Authoring Overview (`arch/index.yaml`)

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

- **Nodes:** `kind` must follow strict C4 nesting (`actor` (leaf), `system → container → component → code`). Attach `docs:`, `tech:`, `tags:`, `source:`, `uses:`, and `specs:`.
- **Edge Contracts:** Attach `contract: { path: ../contracts/api.yaml, format: openapi, summary: ... }` to compile sanitized OpenAPI/AsyncAPI endpoint tables directly into the Inspector.
- **OpenSpec / Markdown Spec Imports:** Reference existing spec sections with `spec_ref: { path: ../specs/checkout.md#refunds }` to hydrate `scenarios` (`GIVEN` / `WHEN` / `THEN`) and `criteria`.
- **Optional Layout Sidecar (`.arch-layout.json`):** Keep YAML diffs pure of layout noise. Toggle **Layout** in `<arch-viewer>`, drag cards on an 8px grid, and save/copy `.arch-layout.json` (used automatically by `build` / `serve` when present next to `arch/index.yaml`).

---

## Code Traceability & Level 4 Extraction

See4Spec uses Tree-sitter AST comment queries across **Rust, TypeScript/TSX, Python, and Go** (plus comment fallback for other languages), ensuring `@spec` strings inside test fixtures/literals never create false links:

```rust
// @spec API-HEALTH-01
#[test]
fn healthcheck_returns_200() {
    // assertions...
}
```

- Annotate specs directly inside code with `/// @spec-def SPEC-ID: Title` blocks when specifications belong next to implementation code.
- Pass CI test reports (`--results target/junit.xml --results ctrf.json`) to roll up `passed` / `failed` / `skipped` status onto specs, components, and systems.

---

## Editor LSP & AI Agent Tooling

### VS Code & Open VSX Extension
Install **`see4spec.see4spec-vscode`** directly from the [Visual Studio Marketplace](https://marketplace.visualstudio.com/items?itemName=see4spec.see4spec-vscode) or [Open VSX Registry](https://open-vsx.org/extension/see4spec/see4spec-vscode) (for Cursor, Windsurf, VSCodium, and Antigravity):

```bash
code --install-extension see4spec.see4spec-vscode
```

Or download `see4spec-vscode-<tag>.vsix` from [GitHub Releases](https://github.com/dselck/See4Spec/releases) (`code --install-extension see4spec-vscode-v0.1.0.vsix`), or see [`editors/vscode/README.md`](editors/vscode/README.md) to bundle from source.

### Neovim / Helix / Generic Stdio LSP
Point your editor's YAML filetype to `see4spec lsp --entry arch/index.yaml`:

```toml
# Helix (.helix/languages.toml)
[language-server.see4spec]
command = "see4spec"
args = ["lsp", "--entry", "arch/index.yaml"]

[[language]]
name = "yaml"
language-servers = ["see4spec"]
```

LSP features: live unsaved-buffer diagnostics, go-to-definition (nodes & external `imports:`/`docs:`/`contract:`/`spec_ref:` files), find-references, Markdown hover with live `@spec` trace links, field completion (`to:`, `from:`, `kind:`, `shape:`, `l4:`), and cross-file rename (updates both YAML definitions/references and `@spec <ID>` source comments).

### AI Coding Agents (MCP & Agent Skills via `skills.sh`)
Register `see4spec mcp --entry arch/index.yaml` as a stdio MCP server.

Install all 6 SDD workflow skills cleanly across Claude Code, Cursor, Codex, Antigravity, Gemini CLI, and OpenCode via [`skills.sh`](https://skills.sh/dselck/See4Spec) (`skills.sh.json` + `skills/*/SKILL.md`):

```bash
# Preview available skills
npx skills add dselck/See4Spec --list

# Install all 6 See4Spec workflow skills
npx skills add dselck/See4Spec

# Or install a single skill
npx skills add dselck/See4Spec --skill see4spec-explore
```

| Skill | Lifecycle Role | Purpose |
|---|---|---|
| [`skills/see4spec-explore/SKILL.md`](skills/see4spec-explore/SKILL.md) | Explore (`/opsx:explore`) | Read-only 1–2 hop blast-radius, boundary, and placement trade-off analysis |
| [`skills/see4spec-author/SKILL.md`](skills/see4spec-author/SKILL.md) | Author / Propose | Write validated C4 YAML, OpenAPI/AsyncAPI contracts, OpenSpec `spec_ref`, and `@spec-def` blocks |
| [`skills/see4spec-implement/SKILL.md`](skills/see4spec-implement/SKILL.md) | Apply / Implement | Implement specs within C4 boundaries, add `@spec <ID>` tests, promote `draft -> accepted` |
| [`skills/see4spec-drift-audit/SKILL.md`](skills/see4spec-drift-audit/SKILL.md) | Verify & Anti-Drift | Detect bidirectional `Spec Ahead of Test`, `Test Ahead of Spec`, `Boundary Drift`, and dangling tags |
| [`skills/see4spec-review-pr/SKILL.md`](skills/see4spec-review-pr/SKILL.md) | PR Review / Finalize | Visual git diff (`see4spec diff`), merge readiness checks, and structured PR architecture summary |
| [`skills/see4spec-onboard/SKILL.md`](skills/see4spec-onboard/SKILL.md) | Brownfield Init | Reverse-engineer an existing repo into `arch/` YAML, `source:` roots, L4 auto-extraction, and starter `@spec` tests |

---

## Embedding Anywhere

Drop the self-contained ES module bundle (`dist/embed.js`) into any Confluence page, handbook, or docs site:

```html
<script type="module" src="./embed.js"></script>
<arch-viewer theme="blueprint" style="height: 640px;"></arch-viewer>
```

---

## Static Site & GitHub Pages

The promotional site lives in [`docs/`](docs/index.html) and embeds the live dogfooded `<arch-viewer>` alongside the full standalone compiled bundle in [`docs/demo/`](docs/demo/index.html) (`index.html`, `embed.js`, and `graph.json`).

### Local Preview & Rebuild

```bash
# Recompile the dogfooded demo into docs/demo/
./scripts/build-site.sh

# Preview locally over HTTP (required for ES module embed.js)
python3 -m http.server -d docs 8080
```

### Deploy on GitHub Pages

Both GitHub Pages hosting modes are supported out of the box:

1. **GitHub Actions (recommended):** In repository **Settings → Pages**, set **Source** to **GitHub Actions**. [`.github/workflows/pages.yml`](.github/workflows/pages.yml) runs on every push to `main`, executes the Rust + viewer tests to populate live pass/fail verification status, compiles the dogfooded demo into `_site/demo/`, and deploys automatically.
2. **Deploy from a branch:** In repository **Settings → Pages**, set **Source** to **Deploy from a branch** (`main` → `/docs`). All static assets, `.nojekyll`, and compiled `docs/demo/` files are committed directly in `docs/`.

---

## Releasing (GitHub Releases, Workflow Artifacts, npm, GHCR, VS Code & `skills.sh`)

[`.github/workflows/release.yml`](.github/workflows/release.yml) builds all distribution artifacts from a single tag or manual `workflow_dispatch` dry-run:

| Channel | Produced Artifacts | Trigger |
|---|---|---|
| **GitHub Actions Artifacts** | `release-artifacts` (5 OS archives + `.vsix` + `SHA256SUMS.txt`) and `npm-tarballs` (6 `.tgz` packages) | `workflow_dispatch` **and** `v*` tags |
| **GitHub Releases** | `see4spec-<tag>-{x86_64,aarch64}-unknown-linux-musl.tar.gz`, `see4spec-<tag>-{aarch64,x86_64}-apple-darwin.tar.gz`, `see4spec-<tag>-x86_64-pc-windows-msvc.zip`, `see4spec-vscode-<tag>.vsix`, `SHA256SUMS.txt` | `v*` tags |
| **npm Registry** | Stages `see4spec-{linux-x64,linux-arm64,darwin-arm64,darwin-x64,win32-x64}` + `see4spec` via `npm stage publish --provenance` | `v*` tags |
| **GHCR (`ghcr.io/dselck/see4spec`)** | Multi-arch (`linux/amd64`, `linux/arm64`) `runtime` (`FROM scratch` -> `latest`, `X.Y.Z`, `X.Y`, `vX.Y.Z`) and `runtime-git` (`git`, `X.Y.Z-git`, `X.Y-git`, `vX.Y.Z-git`) with SBOM + SLSA provenance | `v*` tags |
| **VS Code Marketplace & Open VSX** | Publishes `see4spec-vscode-<tag>.vsix` (`see4spec.see4spec-vscode`) via Marketplace OIDC (`vsce publish --oidc` / `VSCE_PAT`) & Open VSX (`OVSX_PAT` / `OVSX_TRUSTED_PUBLISHING`) | `v*` tags |
| **`skills.sh` (`dselck/See4Spec`)** | GitHub-native indexing of `skills.sh.json` + all 6 `skills/*/SKILL.md` specs (zero secrets or workflow jobs required) | Push to `main` + `npx skills add` |

### Pre-Release Checklist (Before Tagging)

1. **Ensure version parity:** Confirm `[workspace.package].version` in [`Cargo.toml`](Cargo.toml) matches the tag you plan to push (for example `0.1.0` for `v0.1.0`); the `prepare` job rejects mismatched tags.
2. **Configure publishing credentials & Trusted Publishing:**
   - `NPM_TOKEN` *(required secret)*: Granular npm access token with **Read and write (stage only)** permission in GitHub **Settings → Secrets and variables → Actions**.
   - **Visual Studio Marketplace (OIDC Trusted Publishing — zero secret needed):** On [Visual Studio Marketplace Management](https://marketplace.visualstudio.com/manage), configure Trusted Publishing for publisher `see4spec` with repository owner `dselck`, repository `See4Spec`, workflow filename `release.yml`, and empty environment (runs `vsce publish --oidc`, with optional `VSCE_PAT` fallback if set).
   - **Open VSX (`OVSX_PAT` / Trusted Publishing):** Claim namespace `see4spec` on [open-vsx.org](https://open-vsx.org/). Set secret `OVSX_PAT` for the initial publish, or set repository variable `OVSX_TRUSTED_PUBLISHING=true` after adding a Trusted Publisher for `release.yml` (skips gracefully if neither is configured).
3. **Optional dry-run without publishing:** Run **Actions → Release → Run workflow** (`workflow_dispatch`) to compile, smoke-test, and download `release-artifacts` and `npm-tarballs` before cutting a tag.
4. **Tag and push:**
   ```bash
   git tag -a v0.1.0 -m "v0.1.0"
   git push origin v0.1.0
   ```
   Prerelease tags (e.g. `v0.2.0-rc.1`) automatically mark the GitHub Release + Visual Studio Marketplace upload (`--pre-release`) as prerelease, stage npm packages under `next` instead of `latest`, and omit `:latest` / `:git` Docker tags.
5. **Post-publish steps (first release only / 2FA & indexing):**
   - **npm 2FA approval:** Approve the 5 platform packages *before* `see4spec` via **npmjs.com → Staged Packages** (or `npm stage list` / `npm stage approve <stage-id>`). Once all 6 packages exist on npm, you can enable **Trusted Publishing (OIDC)** per package.
   - **Make GHCR package public:** The first push to `ghcr.io/dselck/see4spec` uses `GITHUB_TOKEN` automatically and defaults to **private** visibility. Flip it to **Public** once under GitHub **Profile/Packages → `see4spec` → Package settings → Change visibility → Public** (or via CLI):
     ```bash
     gh api --method PATCH /users/dselck/packages/container/see4spec/visibility -f visibility=public
     ```
   - **Seed `skills.sh` indexing:** Run `npx skills add dselck/See4Spec` once with default telemetry enabled so `skills.sh` indexes `https://skills.sh/dselck/See4Spec` immediately.
