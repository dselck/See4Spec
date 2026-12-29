---
name: see4spec-onboard
description: Reverse-engineer an existing brownfield codebase into a clean, validated See4Spec C4 architecture model (`arch/index.yaml`, systems, containers, components, flows, `source:` roots, and initial `@spec` test traces). Make sure to use this skill whenever the user wants to adopt See4Spec in an existing repository, run initial `see4spec init` modeling on existing code, generate initial C4 diagrams from source directories, or wire existing tests into See4Spec specifications—even if they just say "add See4Spec to this project" or "document this repo's architecture". Do not use for incrementally editing an already-modeled `arch/` repository (use `see4spec-author`) or implementing new features (use `see4spec-implement` or `see4spec-plan`).
license: MIT
compatibility: "Requires the see4spec CLI (npm install -g see4spec) or see4spec mcp."
metadata:
  author: dselck
  homepage: https://dselck.github.io/See4Spec/
---

# See4Spec Brownfield Onboarding

When adopting See4Spec in an existing codebase, **aim for clear L1–L3 ownership, sliceable disjoint `source:` boundaries, and working `@spec` traceability** rather than hand-transcribing every function in YAML—or dumping every source file in the repo into context. See4Spec's Tree-sitter L4 extractor automatically pulls exported/public types and functions into Level 4 code nodes whenever `l4_default: auto` and L3 component `source:` roots are wired properly.

Read [references/yaml-schema.md](references/yaml-schema.md) for exact allowed YAML keys (`deny_unknown_fields`).

## Onboarding Workflow

### 1. Survey Structure First (Minimal-Context Discovery)
Avoid reading every source file body or verbose historical docs upfront. Map the repo top-down with lightweight commands:
1. Read only top-level build manifests (`Cargo.toml`, `package.json`, `pyproject.toml`, `go.mod`, `README.md`).
2. List a shallow directory tree (`find . -maxdepth 3 -not -path '*/.*' -not -path '*/node_modules*' -not -path '*/target*'`).
3. Extract real module-to-module dependencies via targeted import grep (e.g. `grep -rnE "^(import |from |use |require\()" src/`).
4. List test files and test function names (e.g. `grep -rnE "def test_|fn test_|it\(|func Test" tests/`). Read **only** the specific high-value tests you plan to link to starter specs—skip unrelated verbose/legacy modules and historical `docs/*.md` files.

### 2. Scaffold `arch/` & Configure `source:`
Run `see4spec init --dir arch` (or scaffold `arch/index.yaml`, `arch/systems/`, `arch/flows/` cleanly):
- Set `source.roots` to cover **both** production source directories and test directories so Tree-sitter finds both `@spec-def` / L4 symbols AND `@spec` tests.
- Keep `source.l4_default: auto` so L4 `code` nodes are auto-extracted cleanly—do **not** manually duplicate L4 symbols in YAML.
- Use explicit `imports:` in `arch/index.yaml` linking your modular domain/system and flow YAML files.

### 3. Model Sliceable L1 → L3 Topology & Seed Starter Specs
- Model L1 **Actors** (`kind: actor`, `shape: person`) and **External Systems** (`external: true`, e.g., databases/brokers), L2 **Containers**, and L3 **Components** with **strictly disjoint `source:` paths** on every component (zero duplicate/overlapping paths across siblings so `W005` stays clean and `see4spec context` / `see4spec-plan` get crisp Edit Fences).
- Declare real module dependencies via `uses:` / `relations:` matching the import grep from Step 1; attach `contract:` files (or `kind: contract` edge specs) on key cross-container or high-fan-in boundaries to contain blast radius, and add `flows:` with flow-level `specs:` matching those edges (`W001`-clean) for core end-to-end workflows and cross-cutting concerns (auth, audit, idempotency, retries).
- Define starter behavioral/contract `specs:` (`scenarios` or `criteria`, marked `status: accepted` only for behaviors actually verified by existing tests) attached to the narrowest owning component or flow.
- Tag the verifying test functions with exact spec IDs (test functions **only**; never leave casual prose `@spec <WORD>` comments that trigger `T001`):
  - Rust / TS / JS / Go: `// @spec <SPEC_ID>` above `#[test]`, `it(...)`, or `func Test...`.
  - Python `pytest`: `# @spec <SPEC_ID>` above or inside `def test_...():`.
  - **Python `unittest.TestCase`:** place `# @spec <SPEC_ID>` on the **first line inside `def test_...():`** (putting it above the first method inside a class body attributes the trace to the `Test...` class symbol instead of the test method).

### 4. Verify Strictly Without Dumping `dist/graph.json`
Run the full verification loop until everything passes with zero errors, zero warnings, zero dangling annotations, and 100% traced starter specs:
```bash
see4spec schema --out arch/arch.schema.json
see4spec check --strict --check-traces
see4spec build --out dist --emit-json
see4spec trace --format text
```
Do **not** read the entire `dist/graph.json` into context—it can be hundreds of KB. Summarize counts (nodes, edges, flows, specs, and auto-extracted L4 `code` nodes where `autoExtracted == true`) with a short one-liner:
```bash
python3 -c 'import json; g=json.load(open("dist/graph.json")); print({k:len(g[k]) for k in ("nodes","edges","flows","specs")}, "L4:", sum(1 for n in g["nodes"].values() if n.get("autoExtracted")))'
```
Report modeled node/edge/flow/spec counts, confirmed L4 extraction count, linked test locations, and how to open `dist/index.html` or run `see4spec serve`.
