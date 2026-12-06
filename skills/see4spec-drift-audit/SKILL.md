---
name: see4spec-drift-audit
description: Audit bidirectional semantic drift between See4Spec architectural YAML specifications and linked code tests or implementations without lockfile hashes. Make sure to use this skill whenever the user asks whether specs and tests have drifted out of sync, checks spec coverage or untraced specs, asks if code matches the architecture diagram, edits `arch/**/*.yaml` specs and wants test alignment verified, investigates weakened test assertions or dangling `@spec` annotations, or audits a feature branch before merge. Do not use for authoring brand-new C4 architecture specs from scratch (use `see4spec-author`) or pure PR diff summaries without inspecting test code (use `see4spec-review-pr`).
license: MIT
compatibility: "Requires the see4spec CLI (npm install -g see4spec) or see4spec mcp."
metadata:
  author: dselck
  homepage: https://dselck.github.io/See4Spec/
---

# See4Spec Drift Audit

Semantic drift happens quietly: YAML specs get tightened while old tests keep passing weak assertions, tests gain edge-case checks nobody added back to the spec, or code calls an external dependency absent from `arch/**/*.yaml`. Because See4Spec rejects brittle content hashes, this audit compares **meaning** directly across the compiled Graph IR and actual test implementations.

Read [references/drift-rubric.md](references/drift-rubric.md) for concrete classification examples and language-specific scanning nuances before classifying edge cases.

## Procedure

### 1. Choose Scope & Gather Live Traceability
- **Scoped / Branch Audit** (user names a node/spec/component or asks about recent changes):
  - For PR/branch changes, run `see4spec diff <base> HEAD --format json` (typically `main HEAD`) to identify added or modified node, edge, and spec IDs.
  - Otherwise slice cleanly with `see4spec context <TARGET_ID> --hops 1 --format md`.
- **Full-Repo Audit** (or after branch discovery):
  - Run both commands (or invoke MCP tools `validate_arch` and `get_trace_coverage` if connected):
    ```bash
    see4spec check --strict --check-traces
    see4spec trace --format json
    ```
  - Pass `--results <junit.xml|ctrf.json>` to `see4spec trace` if CI test reports are available so `passed` / `failed` / `skipped` states surface immediately.
- Record every **dangling `@spec <ID>`** (`T001`) and every **untraced spec** (`verifyState == "untraced"`).

### 2. Inspect Linked Implementations & Tests
For each audited spec (and every dangling annotation):
1. Retrieve full spec details via `see4spec context <SPEC_ID> --format md`: exact `scenarios` (`given`, `when`, `then`), `criteria`, `text`, target `uses:` edges, `contract:`, and every linked `trace` (`file:line` and enclosing `symbol`).
2. Read the actual test function at `file:line` **and** the relevant production implementation under the component's `source:` paths. Do not trust test names alone—read every assertion.

### 3. Classify Bidirectional & Boundary Drift
Evaluate three directions explicitly:
- **Spec → Test (`Spec Ahead of Test`):** Verify every `then` clause and `criteria` bullet is genuinely asserted (not mocked away, skipped, or asserting a weaker subset—e.g. checking HTTP 429 when the spec also requires a `Retry-After` header).
- **Test → Spec (`Test Ahead of Spec`):** Look for behavioral invariants or error handling tested in code (e.g. clock-skew tolerance, idempotency limits) that aren't reflected in the YAML spec.
- **Boundary / Contract Drift (`Boundary Drift`):** Check whether production code calls external services, queues, databases, or endpoints omitted from `uses:`/`relations:`, or violates an edge `contract:` spec (e.g., OpenAPI routes). Also flag **prose `@spec <WORD>` comments** that accidentally trigger `T001` dangling errors.

### 4. Emit Structured Drift Report
Ensure any recommended YAML patch follows See4Spec's strict schema (`references/drift-rubric.md`) so suggestions pass `see4spec check --strict` without edits. ALWAYS present findings in this exact structure:

```markdown
# Spec Drift Audit — <Scope>

**Summary:** <X> aligned · <Y> drifted · <Z> untraced · <W> dangling

| Spec ID | Target | Status | Summary & File:Line |
|---|---|---|---|
| `SPEC-ID` | `node.or.edge` | `Aligned` \| `Spec Ahead of Test` \| `Test Ahead of Spec` \| `Boundary Drift` \| `Untraced` \| `Dangling` | Brief reason (`file:line`) |

## Findings & Concrete Remediation
### [Status] `<SPEC_ID>` — `<Title>`
- **Evidence:** Quote exact YAML clause/boundary vs actual test/source lines (`path:line`).
- **Why it matters:** What bug or blind spot slips through.
- **Recommended Patch:** Exact YAML or test assertion change needed to realign.
```
