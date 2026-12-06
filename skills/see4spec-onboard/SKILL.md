---
name: see4spec-onboard
description: Reverse-engineer an existing brownfield codebase into a clean, validated See4Spec C4 architecture model (`arch/index.yaml`, systems, containers, components, flows, `source:` roots, and initial `@spec` test traces). Make sure to use this skill whenever the user wants to adopt See4Spec in an existing repository, run initial `see4spec init` modeling on existing code, generate initial C4 diagrams from source directories, or wire existing tests into See4Spec specifications—even if they just say "add See4Spec to this project" or "document this repo's architecture". Do not use for incrementally editing an already-modeled `arch/` repository (use `see4spec-author`).
license: MIT
compatibility: "Requires the see4spec CLI (npm install -g see4spec) or see4spec mcp."
metadata:
  author: dselck
  homepage: https://dselck.github.io/See4Spec/
---

# See4Spec Brownfield Onboarding

When adopting See4Spec in an existing codebase, **aim for clear L1–L3 ownership and working `@spec` traceability rather than hand-transcribing every function in YAML**. See4Spec's Tree-sitter L4 extractor automatically pulls exported/public types and functions into Level 4 code nodes whenever `l4_default: auto` and L3 component `source:` roots are wired properly.

Read [references/yaml-schema.md](references/yaml-schema.md) for exact allowed YAML keys (`deny_unknown_fields`).

## Onboarding Workflow

### 1. Survey the Existing Repository
Inspect the project layout before creating `arch/`:
- Build manifests (`Cargo.toml`, `package.json`, `pyproject.toml`, `go.mod`) and top-level source/test directories (`src/`, `crates/`, `services/`, `tests/`).
- Primary actors, external systems (databases, queues, third-party APIs), deployable/runtime containers, internal components, and core end-to-end request/data flows.
- Existing high-value tests (unit, integration, API) and where they live.

### 2. Scaffold `arch/` & Configure `source:`
Run `see4spec init --dir arch` (or scaffold `arch/index.yaml`, `arch/systems/`, `arch/flows/` cleanly):
- Set `source.roots` to cover **both** production source directories and test directories so Tree-sitter finds both `@spec-def` / L4 symbols AND `@spec` tests.
- Keep `source.l4_default: auto` so L4 `code` nodes are auto-extracted cleanly—do **not** manually duplicate L4 symbols in YAML.
- Use explicit `imports:` in `arch/index.yaml` linking your modular domain/system and flow YAML files.

### 3. Model L1 → L3 Topology & Seed Starter Specs
- Model L1 **Actors** (`kind: actor`, `shape: person`) and **External Systems** (`external: true`, e.g., databases/brokers), L2 **Containers**, and L3 **Components** with accurate `source:` file/directory paths on each component (note: avoid overlapping identical `source:` entries across sibling components so L4 extraction stays unambiguous).
- Declare real module dependencies via `uses:` / `relations:` (matching actual imports/calls) and add at least one core `flows:` entry matching those edges.
- Define starter behavioral/contract `specs:` (`scenarios` or `criteria`) for the key capabilities covered by existing tests, and annotate those tests with `// @spec <SPEC_ID>` (or `# @spec <SPEC_ID>` in Python) above the test function without adding casual `@spec` mentions in unrelated comments.

### 4. Verify Strictly & Build Explorer
Run the full verification loop until everything passes with zero errors, zero dangling annotations, and 100% traced starter specs:
```bash
see4spec schema --out arch/arch.schema.json
see4spec check --strict --check-traces
see4spec build --out dist --emit-json
see4spec trace --format text
```
When inspecting `dist/graph.json`, note that `nodes`, `edges`, `specs`, and `flows` are JSON objects keyed by canonical ID (not arrays); auto-extracted L4 nodes have `"kind": "code"` and `"autoExtracted": true`.
Report the modeled node/edge/flow/spec counts, confirmed L4 extraction count from `see4spec build`, linked test locations, and how to open `dist/index.html` or run `see4spec serve`.
