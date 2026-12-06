# See4Spec VS Code Extension

Full-featured Visual Spec-Driven Development & C4 Architecture Language Server (`see4spec lsp`) integration for VS Code.

## Features

- **Context-Aware YAML IntelliSense (`arch/`):** Schema-key completions with required/duplicate filtering, C4 hierarchy-aware `kind:` values, valid `to:`/`from:` node IDs, relative file & Markdown `#section-slug` heading completions, and flow-step target suggestions.
- **Precision Diagnostics & Quick Fixes:** Live diagnostics on unsaved buffers (`E000`–`E006`, `W001`–`W005`, `T001`, `I001`) with one-click code actions for key typos, invalid C4/enum values, unimported files, missing files/Markdown anchors, flow edges, spec scaffolds, and creating specs directly from dangling `@spec` tags.
- **IDE Navigation & Hierarchy:** Hierarchical Document Symbols (Outline & breadcrumbs), Workspace Symbol search, Document Links (`#L<line>` heading fragments), Document Highlights, Folding Ranges, and recursive C4 Call Hierarchy (`incomingCalls` / `outgoingCalls`).
- **Verification Lenses, Inlay Hints & Semantic Tokens:** Node edge/spec CodeLens, clickable spec test/definition lenses, canonical ID & target node inlay hints, schema/spec Markdown hover cards, and cross-file YAML + code rename.
- **Bidirectional `@spec` & `@spec-def` in Source Files:** Tree-sitter AST comment support across Rust, TypeScript/TSX, JavaScript/JSX, Python, and Go (ignoring string literals).
- **Live Status Bar & Commands:** Live spec traceability and diagnostic counters in the status bar, snippets (`c4-*`, `@spec`, `@spec-def`), quick menu, strict check terminal runner, and preview server command.

## Prerequisites

Install the `see4spec` CLI binary so it is available on `PATH` (or configure `see4spec.binaryPath` in VS Code settings).

## Commands

| Command | Title |
|---|---|
| `see4spec.showQuickMenu` | See4Spec: Show Architecture Menu |
| `see4spec.openEntry` | See4Spec: Open Architecture Entrypoint |
| `see4spec.runCheck` | See4Spec: Run Strict Architecture Check |
| `see4spec.openPreview` | See4Spec: Start Live Architecture Preview |
| `see4spec.restartServer` | See4Spec: Restart Language Server |

## Configuration

| Setting | Default | Description |
|---|---|---|
| `see4spec.binaryPath` | `"see4spec"` | Path to the `see4spec` executable |
| `see4spec.entry` | `"arch/index.yaml"` | Root architecture YAML entrypoint |
| `see4spec.results` | `[]` | JUnit XML / CTRF JSON test result paths (`--results`) |
| `see4spec.strict` | `false` | Escalate flow-topology mismatches (`W001`) to errors |
| `see4spec.checkTraces` | `true` | Report dangling `@spec <ID>` references (`T001`) |
| `see4spec.warnUnimportedFiles` | `true` | Warn on unimported YAML files inside `arch/` (`W004`) |
| `see4spec.warnUntracedAccepted` | `true` | Emit info hints on untraced `accepted` specs (`I001`) |
| `see4spec.codeLens` | `true` | Show CodeLens edge counts and spec test verification links |
| `see4spec.inlayHints` | `true` | Show canonical ID, node target, and spec title inlay hints |
| `see4spec.codeAnnotations` | `true` | Enable bidirectional `@spec` / `@spec-def` LSP features in code |
| `see4spec.statusBar` | `true` | Show live See4Spec traceability & diagnostic counts in the status bar |

## Install

### Visual Studio Marketplace & Open VSX (Recommended)

Install **`see4spec.see4spec-vscode`** in VS Code or Open VSX-compatible editors (Cursor, Windsurf, VSCodium, Antigravity):

```bash
code --install-extension see4spec.see4spec-vscode
```

### GitHub Releases (`.vsix`)

Download `see4spec-vscode-<tag>.vsix` from [GitHub Releases](https://github.com/dselck/See4Spec/releases) (or from the `release-artifacts` workflow artifact) and install it offline:

```bash
code --install-extension see4spec-vscode-v0.1.0.vsix
```

Ensure the `see4spec` CLI binary is installed on `PATH` (via `npm install -g see4spec`, Cargo, or a prebuilt release binary) or set `see4spec.binaryPath`.

## Local Build & VSIX Packaging

`npm run compile` typechecks the extension and bundles `src/extension.ts` + `vscode-languageclient` cleanly into `out/extension.js` using `esbuild`:

```bash
cd editors/vscode
npm install
npm run compile
npm run package
```
