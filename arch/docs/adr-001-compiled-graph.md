# ADR-001: CompiledGraph IR & Static Zero-Framework Viewer

## Context

Most architecture diagramming tools either force authors to maintain brittle manual views or ship raw YAML/Markdown parsers and heavy layout engines into the browser.

## Decision

1. **Single Canonical Data Structure (`CompiledGraph`)**:
   The Rust compiler (`see4spec-core`, `see4spec-layout`, `see4spec-trace`, `see4spec-bundle`) resolves all explicit YAML imports, validates C4 semantics, scans `@spec` annotations via Tree-sitter, ingests CI test reports, pre-renders Markdown docs to sanitized HTML, and pre-computes Sugiyama layouts per C4 scope.
2. **Static Zero-Framework Viewer (`<arch-viewer>`)**:
   The browser runtime is a framework-free TypeScript Shadow DOM Custom Element + SVG canvas. It consumes `CompiledGraph` directly, supporting O(1) C4 drill-down and dynamic visualization-layer filtering without shipping YAML parsers or heavy layout engines.

## Consequences

- Zero Node.js runtime requirement for end-users running the compiled Rust CLI.
- Compiled `dist/index.html` works offline via `file://` and `dist/embed.js` embeds safely inside any documentation site without CSS conflicts.
