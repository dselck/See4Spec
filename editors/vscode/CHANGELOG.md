# Changelog

All notable changes to the **See4Spec Architecture & Specs** VS Code extension will be documented in this file.

## [0.2.1] - Clippy Fixes, Single-Runner macOS Builds & Open VSX Namespace

- Fixed all workspace Rust `clippy -D warnings` lints across `see4spec-layout` and `see4spec-cli`.
- Consolidated `darwin-arm64` and `darwin-x64` release builds into a single `macos-latest` runner job to avoid macOS runner queue stalls.
- Repackaged Open VSX releases under the verified `See4Spec` namespace (`See4Spec.see4spec-vscode`) without calling `create-namespace`, keeping Visual Studio Marketplace on `dselck.see4spec-vscode`.

## [0.2.0] - Configurable Serve Host, Directional Blast-Radius Context & Wave Skills

- Updated companion `see4spec` release to `v0.2.0` with `see4spec serve --host` binding (IPv4/IPv6/`0.0.0.0`), directional direct + transitive blast-radius slicing for node/spec/flow/edge IDs with hydrated traversing flow specs, edge contract & node source diffing, MCP `list_nodes` `tech` filtering, non-destructive `see4spec init`, and the overhauled 7-skill SDD suite (`see4spec-plan`, fenced `see4spec-implement`, contract/flow-aware authoring/review, and source-of-truth `see4spec-drift-audit`).

## [0.1.4] - Guided Flow Walkthrough, Flow Map & Viewer HUD

- Updated companion `see4spec` release to `v0.1.4` with dual-mode Flow Walkthrough (auto-zoom across C4 scopes) and unfolded Flow Map view, unified non-overlapping bottom Flow Dock HUD, synced clickable Flow Storyboard, and inset-aware camera focusing.

## [0.1.3] - Dark & Blueprint Theme Contrast

- Updated companion `see4spec` release to `v0.1.3` with WCAG AA contrast upgrades across Dark, Blueprint, and Light viewer themes, styled doc/inspector links, and crisp surface separation.

## [0.1.2] - Autolayout, Edge Bundling & Viewer Readability

- Updated companion `see4spec` release to `v0.1.2` with bundled lifted edges, balanced ghost-aware Sugiyama autolayout, global channel autowiring, and viewer label/text-wrap fixes.

## [0.1.1] - Marketplace & Open VSX Release

- Bundled `vscode-languageclient` cleanly into `out/extension.js` via `esbuild` (zero runtime `node_modules` bloat inside `.vsix`).
- Added 256×256 PNG extension icon (`icon.png`) and Marketplace/Open VSX metadata under `dselck.see4spec-vscode`.

## [0.1.0] - Initial Release

- Full `see4spec lsp` Language Server integration for `arch/**/*.yaml` and source files (`Rust`, `TypeScript/TSX`, `JavaScript/JSX`, `Python`, `Go`).
- Live unsaved-buffer diagnostics (`E000`–`E006`, `W001`–`W005`, `T001`, `I001`) and one-click Quick Fixes.
- Context-aware YAML IntelliSense, relative file + `#section-slug` heading links, Document Outline, Folding Ranges, and recursive C4 Call Hierarchy.
- Bidirectional `@spec` and `@spec-def` navigation, Markdown hover cards, CodeLens verification counts, inlay hints, and cross-file rename.
- Live status bar summary, `c4-*` / `@spec` / `@spec-def` snippets, quick menu, and preview server launch commands.
