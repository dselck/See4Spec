# ADR-002: Tree-sitter AST Traceability & Co-Located Specs

## Context

Traditional spec-to-test traceability tools either rely on fragile regex scanning (which matches `@spec` inside fixture string literals) or external hash lockfiles that conflict on every rebase.

## Decision

1. **AST-Only Comment Extraction (`crates/trace/src/scanner.rs`)**:
   See4Spec parses Rust, TypeScript/TSX/JS/JSX, Python, and Go files with Tree-sitter and inspects only AST comment nodes (plus Python docstrings). Fixture strings containing `@spec` never link or trigger `T001`.
2. **Code-Co-Located `@spec-def` Blocks (`crates/trace/src/spec_import.rs`)**:
   Developers can define specifications directly in source comments via `@spec-def <ID>: <Title>` with optional `KIND:`, `GIVEN`, `WHEN`, and `THEN` lines; ownership automatically binds to the most specific component whose `source:` contains that file.
3. **CI Result Rollups (`crates/trace/src/results.rs`)**:
   JUnit XML and CTRF JSON test reports match executed test case names back to statically linked `@spec` symbols, computing `passed`, `failed`, `skipped`, `linked`, and `untraced` states bottom-up across the C4 hierarchy.

## Consequences

- Zero lockfile churn across git branches.
- Language server (`see4spec lsp`) reuses the exact same Tree-sitter extractor with live unsaved editor overlays.
