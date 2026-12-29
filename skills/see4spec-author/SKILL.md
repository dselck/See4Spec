---
name: see4spec-author
description: Design and author See4Spec C4 architecture YAML files (`arch/index.yaml`, systems, containers, components, flows), edge contracts (OpenAPI/AsyncAPI/Markdown), OpenSpec `spec_ref` links, `@spec-def` code blocks, and executable specifications. Make sure to use this skill whenever the user wants to write a spec, document a new service/component/feature in `arch/`, add relationships or flows, import OpenSpec Markdown specs, or fix `E000`-`E006` / `W001`-`W002` validation errors—even if they just say "let's spec out X" or "update the architecture diagram for Y". Do not use for reverse-engineering an unmodeled repo from scratch (use `see4spec-onboard`), read-only design exploration (use `see4spec-explore`), or writing feature implementation code (use `see4spec-implement` or `see4spec-plan`).
license: MIT
compatibility: "Requires the see4spec CLI (npm install -g see4spec) or see4spec mcp."
metadata:
  author: dselck
  homepage: https://dselck.github.io/See4Spec/
---

# See4Spec Architecture & Spec Authoring

**See4Spec compiles one canonical graph** for humans, IDEs (`see4spec lsp`), and AI agents (`see4spec mcp`). Every boundary you write in `arch/**/*.yaml` directly determines whether downstream coding agents can work in fast, isolated slices via `see4spec-plan` and `see4spec-implement` instead of loading the entire repo.

Load [references/yaml-schema.md](references/yaml-schema.md) whenever editing YAML structure (every object uses strict `deny_unknown_fields`). Read [references/spec-patterns.md](references/spec-patterns.md) when choosing between Gherkin `scenarios`, `criteria`, OpenSpec `spec_ref:`, `@spec-def`, or edge `contract:`.

## Non-Negotiable Invariants (and Why)

1. **Explicit `imports:` only — never assume directory globbing.** Every sub-file must be imported cleanly in a DAG (`E002` rejects cycles) so compilation is deterministic and fast.
2. **Never write manual view definitions or coordinates in YAML.** C4 drill-down and dynamic filters handle views; visual pins belong strictly in `.arch-layout.json` so PR diffs stay clean.
3. **Enforce strict C4 containment (`E005`):** `actor` (leaf, no children) and `system → container → component → code`. Leave L4 `code` nodes omitted unless manually overriding when `source.l4_default: auto` can auto-extract them from `source:` roots.
4. **Match flows to topology (`W001`):** Every `step` (`from → to`) in `flows:` should correspond to a declared `uses:` or `relations:` edge (`--strict` promotes topology mismatches to errors).

## Designing Sliceable, Implementation-Ready Boundaries

Authoring determines how cleanly `see4spec-plan` and `see4spec-implement` can fence context later:
- **Contain blast radius with narrow boundary contracts:** Put explicit `contract:` files (OpenAPI, AsyncAPI, or Markdown) or `kind: contract` edge specs on cross-container and high-fan-in edges so internal changes stay behind stable interfaces instead of rippling into callers. Avoid wide fan-in/fan-out "god" components, and keep component dependencies **acyclic** where practical so `see4spec-plan` can fan out independent slices in parallel waves.
- **Isolate cross-cutting concerns in `flows:` with flow-level `specs:`:** Model concerns spanning multiple components (auth/authz, audit/telemetry, idempotency, retries/backpressure, multi-step transactions, end-to-end invariants) as `flows:` aligned to declared edges (`W001`) with flow-level `specs:`. Because `see4spec context` automatically hydrates traversing flow specs onto every participating component slice, cross-cutting rules stay centrally governed without duplicating YAML or hiding implicit coupling.
- **Declare disjoint `source:` paths on every L3 `component`** — even on greenfield projects before code exists (e.g. `source: [src/checkout/idempotency.py]`). Overlapping paths trigger `W005` and blur Edit Fences.
- **Keep entrypoint wiring complete:** Every entrypoint (`cli`, `router`, `api`, `worker`) needs an explicit wiring path—either a `uses:` edge to its dependency or a documented factory/injection contract on its downstream service—so implementers never hit wiring dead-ends.
- **Attach each `spec` to the narrowest owning node, edge, or flow.** Avoid piling component requirements onto a top-level `system` node; narrow placement lets `see4spec context` return tight blast radii.

## Authoring Workflow

### 1. Inspect Only the Target Boundary (Do Not Read All YAML)
When modifying an existing architecture:
- Run `see4spec context <TARGET> --hops 1 --format md` (accepts any canonical node, spec, flow, or edge ID—or call MCP `get_context` / `list_nodes` / `grep` for the owning ID in `arch/`) to find the exact YAML file declaring the target boundary and any impacted upstream callers or traversing flows.
- Leave unrelated domain YAML files (`arch/systems/*.yaml`), unrelated `src/` files, and unrelated `arch/docs/*.md` unread. Only read `arch/index.yaml` alone when starting a brand-new model or adding a new `imports:` entry.

### 2. Choose Canonical IDs & Structure
- Child node `id:` defaults to `<parent_id>.<child_id>` unless the raw ID already contains `.`. Prefer concise local IDs (`idempotency`, `ledger`) inside `children:`, and reference them externally by full canonical ID (`shop.checkout.idempotency`).
- Keep `arch/index.yaml` lightweight (project metadata, `source.roots`, top-level `imports:`) and group domains under `arch/systems/*.yaml`, `arch/flows/*.yaml`, `arch/contracts/*`, `arch/docs/*`, and `arch/specs/*`.

### 3. Author Verifiable Specs (Not Vague Prose)
Every functional, contract, invariant, NFR, or security spec needs **testable expectations** (`W002` warns on empty specs):
- **Behavioral workflows / state transitions:** Use `scenarios:` with concrete `given`, `when`, and observable `then` outcomes (every `then` should become an assertion in a `@spec <ID>` test).
- **Rules / invariants:** Use `criteria:` bullets or `text:`.
- **OpenSpec Markdown specs:** Point `spec_ref: { path: ../specs/feature.md#section-slug }` and leave YAML `scenarios`/`criteria`/`text` blank so `see4spec` hydrates them automatically.
- **Boundary agreements:** Attach `contract: { path: ../contracts/api.yaml, format: openapi, summary: ... }` (or `format: markdown`) on `uses:` or `relations:` so `see4spec build` renders inline contract tables and `see4spec context` surfaces the resolved path automatically.
- **New vs finalized specs:** Mark unimplemented specs `status: draft`; promote to `accepted` once `@spec <ID>` tests pass.

### 4. Validate Strictly & Hand Off Cleanly
Always verify your YAML and references before concluding:
```bash
see4spec check --strict
see4spec build --out dist --emit-json
```
*(Pass `--check-traces` too when editing an existing codebase with `@spec` tests.)* Fix any `E000`–`E006`, `W001`–`W002`, or `W005` diagnostics before finishing.
If you authored new `draft` specs across multiple components, optionally preview wave slicing with `see4spec-plan`'s `scripts/plan_slices.py` and recommend the exact next skill:
- **`see4spec-plan`** for multiple new components / greenfield draft work, or
- **`see4spec-implement`** for a single component slice.
