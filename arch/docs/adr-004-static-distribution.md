# ADR-004: Zero-Dependency Distribution & Self-Documenting Reference

## Context

Architecture validation and CI gating must run identically across developer laptops, CI runners, and minimal containers without requiring a Node.js runtime or letting documentation drift from CLI flags.

## Decision

1. **Static `FROM scratch` Musl Binary (`Dockerfile`)**:
   The viewer TypeScript bundle is compiled once into `viewer/dist/viewer.min.{js,css}` and embedded into the Rust binary via `include_str!`. Release builds link statically against musl and run in `FROM scratch`.
2. **Multi-Platform npm Wrapper (`npm/see4spec` + `scripts/stage_npm_packages.py`)**:
   The `see4spec` npm package resolves platform-specific `optionalDependencies` binaries with zero postinstall scripts and honors `SEE4SPEC_BINARY_PATH` overrides.
3. **Generated Reference Metadata (`see4spec docs`)**:
   CLI `clap` docstrings, LSP `schema_meta` tables, compiler `DIAGNOSTIC_DOCS`, and MCP tool schemas export directly to `docs/reference.json` for the static documentation site.

## Consequences

- Single-binary execution anywhere (`cargo`, `npx see4spec`, or `docker run`).
- CLI flags, YAML schema keys, diagnostic codes, and MCP tools stay synchronized with the static docs site.
