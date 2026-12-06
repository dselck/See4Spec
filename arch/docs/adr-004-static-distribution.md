# ADR-004: Zero-Dependency Distribution & Self-Documenting Reference

## Context

Architecture validation and CI gating must run identically across developer laptops, CI runners, and minimal containers without requiring a Node.js runtime or letting documentation drift from CLI flags.

## Decision

1. **Static `FROM scratch` & `runtime-git` Containers on GHCR (`Dockerfile`, `docker/Dockerfile.release`)**:
   The viewer TypeScript bundle compiles into `viewer/dist/viewer.min.{js,css}` and embeds into the Rust binary via `include_str!`. Release builds link statically against musl and publish multi-arch (`linux/amd64`, `linux/arm64`) images to `ghcr.io/dselck/see4spec` (`latest` for `FROM scratch`, `git` for `alpine` + `git`/`tar`) with SBOM and SLSA provenance.
2. **Multi-Platform npm Packages & Standalone Release Artifacts (`npm/see4spec`, `scripts/stage_npm_packages.py`, `release.yml`)**:
   Every release builds native archives for Linux (`x64`, `arm64` static musl), macOS (`arm64`, `x64`), and Windows (`x64`), packages `see4spec-vscode-<tag>.vsix`, attaches `SHA256SUMS.txt` and `release-artifacts` / `npm-tarballs` workflow artifacts, and stages npm packages with zero postinstall scripts and `SEE4SPEC_BINARY_PATH` override support.
3. **Bundled VS Code & Open VSX Extension (`editors/vscode`, `publish-vscode`)**:
   The LSP client extension bundles `vscode-languageclient` into `out/extension.js` via `esbuild` (zero runtime `node_modules` inside `.vsix`) and publishes to Visual Studio Marketplace (`VSCE_PAT`) and Open VSX (`OVSX_PAT`).
4. **GitHub-Native AI Agent Skills (`skills.sh.json`, `skills/*/SKILL.md`)**:
   Six SDD workflow skills conform to the Agent Skills specification with grouping metadata in `skills.sh.json` for `npx skills add dselck/See4Spec`.
5. **Generated Reference Metadata (`see4spec docs`)**:
   CLI `clap` docstrings, LSP `schema_meta` tables, compiler `DIAGNOSTIC_DOCS`, and MCP tool schemas export directly to `docs/reference.json` for the static documentation site.

## Consequences

- Single-binary execution anywhere (`npx see4spec`, GitHub Release archive, `ghcr.io/dselck/see4spec`, or `cargo`).
- Zero-bloat IDE extension (`see4spec.see4spec-vscode`) and `skills.sh` workflow pack stay synchronized with releases.
- CLI flags, YAML schema keys, diagnostic codes, and MCP tools stay synchronized with the static docs site.
