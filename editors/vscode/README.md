# See4Spec VS Code Extension

Thin LSP wrapper that launches `see4spec lsp` over stdio for live YAML diagnostics, go-to-definition, references, Markdown hovers (showing traced `@spec` tests), completions, and cross-file renames.

## Prerequisites

Install the `see4spec` CLI binary so it is available on `PATH` (or set `see4spec.binaryPath` in VS Code settings).

## Local Build & Package

```bash
cd editors/vscode
npm install
npm run compile
```

To package a `.vsix` archive:

```bash
npx @vscode/vsce package
```

## Configuration

| Setting | Default | Description |
|---|---|---|
| `see4spec.binaryPath` | `see4spec` | Path to the `see4spec` executable |
| `see4spec.entry` | `arch/index.yaml` | Root architecture YAML entrypoint |
| `see4spec.results` | `[]` | JUnit XML / CTRF JSON files passed via `--results` |
