---
name: see4spec-author
description: Design and author See4Spec C4 architecture YAML files (`arch/index.yaml`, systems, containers, components, flows), edge contracts (OpenAPI/AsyncAPI), OpenSpec `spec_ref` links, `@spec-def` code blocks, and executable specifications. Make sure to use this skill whenever the user wants to write a spec, document a new service/component/feature in `arch/`, add relationships or flows, import OpenSpec Markdown specs, or fix `E000`-`E006` / `W001`-`W002` validation errors—even if they just say "let's spec out X" or "update the architecture diagram for Y". Do not use for reverse-engineering an unmodeled repo from scratch (use `see4spec-onboard`) or writing feature implementation code (use `see4spec-implement`).
license: MIT
compatibility: "Requires the see4spec CLI (npm install -g see4spec) or see4spec mcp."
metadata:
  author: dselck
  homepage: https://dselck.github.io/See4Spec/
---

# See4Spec Architecture & Spec Authoring

**See4Spec compiles one canonical graph** for humans, IDEs (`see4spec lsp`), and AI agents (`see4spec mcp`). Every field you write in `arch/**/*.yaml` is schema-validated, laid out dynamically, and cross-checked against code traces.

Load [references/yaml-schema.md](references/yaml-schema.md) whenever editing YAML structure (every object uses strict `deny_unknown_fields`). Read [references/spec-patterns.md](references/spec-patterns.md) when choosing between Gherkin `scenarios`, `criteria`, OpenSpec `spec_ref:`, `@spec-def`, or edge `contract:`.

## Non-Negotiable Invariants (and Why)

1. **Explicit `imports:` only — never assume directory globbing.** Every sub-file must be imported cleanly in a DAG (`E002` rejects cycles) so compilation is deterministic and fast.
2. **Never write manual view definitions or coordinates in YAML.** C4 drill-down and dynamic filters handle views; visual pins belong strictly in `.arch-layout.json` so PR diffs stay clean.
3. **Enforce strict C4 containment (`E005`):** `actor` (leaf, no children) and `system → container → component → code`. Leave L4 `code` nodes omitted unless manually overriding when `source.l4_default: auto` can auto-extract them from `source:` roots.
4. **Match flows to topology (`W001`):** Every `step` (`from → to`) in `flows:` should correspond to a declared `uses:` or `relations:` edge (`--strict` promotes topology mismatches to errors).

## Authoring Workflow

### 1. Inspect Current Model First
Before adding new IDs or files, inspect existing canonical IDs (`sys.api`, etc.) and boundaries via `see4spec context <TARGET> --format md` or read `arch/index.yaml` and its `imports:`.

### 2. Choose Canonical IDs & Structure
- Child node `id:` defaults to `<parent_id>.<child_id>` unless the raw ID already contains `.`. Prefer concise local IDs (`gateway`, `ledger`) inside `children:`, and reference them externally by full canonical ID (`payments.gateway`).
- Keep `arch/index.yaml` lightweight (project metadata, `source.roots`, top-level `imports:`) and group domains under `arch/systems/*.yaml`, `arch/flows/*.yaml`, `arch/contracts/*`, `arch/docs/*`, and `arch/specs/*`.

### 3. Author Verifiable Specs (Not Vague Prose)
Every functional, contract, invariant, NFR, or security spec needs **testable expectations** (`W002` warns on empty specs):
- **Behavioral workflows / state transitions:** Use `scenarios:` with concrete `given`, `when`, and observable `then` outcomes (every `then` should become an assertion in a `@spec <ID>` test).
- **Rules / invariants:** Use `criteria:` bullets or `text:`.
- **OpenSpec Markdown specs:** Point `spec_ref: { path: ../specs/feature.md#section-slug }` and leave YAML `scenarios`/`criteria`/`text` blank so `see4spec` hydrates them automatically.
- **Boundary agreements:** Attach `contract: { path: ../contracts/api.yaml, format: openapi, summary: ... }` on `uses:` or `relations:` so `see4spec build` renders inline OpenAPI/AsyncAPI endpoint tables.
- **New vs finalized specs:** Mark unimplemented specs `status: draft`; promote to `accepted` once `@spec <ID>` tests pass.

### 4. Validate Strictly & Build
Always verify your YAML and references before concluding:
```bash
see4spec check --strict
see4spec build --out dist --emit-json
```
Note: If you have not written test code yet for a new spec, run `see4spec check --strict` (without failing if other existing files have traces, or pass `--check-traces` when traces already exist). Fix any `E000`–`E006` or `W001`/`W002` diagnostics cleanly before handing back.
