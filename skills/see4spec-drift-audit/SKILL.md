---
name: see4spec-drift-audit
description: Audit bidirectional semantic drift between See4Spec architectural YAML specifications and linked code tests or implementations without lockfile hashes. Make sure to use this skill whenever the user asks whether specs and tests have drifted out of sync, checks spec coverage or untraced specs, asks if code matches the architecture diagram, edits `arch/**/*.yaml` specs and wants test alignment verified, investigates weakened test assertions or dangling `@spec` annotations, or audits a feature branch before merge. Do not use for authoring brand-new C4 architecture specs from scratch (use `see4spec-author`), implementing fixes (use `see4spec-implement`), or pure PR diff merge-readiness summaries without inspecting test assertions (use `see4spec-review-pr`).
license: MIT
compatibility: "Requires the see4spec CLI (npm install -g see4spec) or see4spec mcp."
metadata:
  author: dselck
  homepage: https://dselck.github.io/See4Spec/
---

# See4Spec Drift Audit

Semantic drift happens quietly: YAML specs get tightened while old tests keep passing weak assertions, tests gain edge-case checks nobody added back to the spec, or code calls an external dependency absent from `arch/**/*.yaml`. Because See4Spec rejects brittle content hashes, this audit compares **meaning** directly across the compiled Graph IR and actual implementations—while staying strictly scoped to the audited blast radius and explicitly adjudicating **which side is more correct** before suggesting any patch.

**Strict boundary:** Audits are read-only unless the user explicitly asks you to apply remediation patches.

Read [references/drift-rubric.md](references/drift-rubric.md) for drift categories, source-of-truth adjudication rules, and schema-valid YAML patch syntax before emitting recommendations.

## Procedure

### 1. Apply the Scope Gate & Gather Minimal Traceability
- **Scoped / Component / Spec Audit** (user names a node, spec, flow, edge, container, or component):
  - Run `see4spec context <TARGET_ID> --hops 1 --format md` ONLY (accepts node, spec, flow, or edge IDs; or MCP `get_context`). This already returns the target's `source:`, `Upstream Callers`, `Downstream Dependencies`, `contract:` paths, hydrated traversing flow specs, specs (`status`, `verifyState`, `scenarios`/`criteria`), and exact linked test `file:line` locations.
  - Run `see4spec check --strict --check-traces` (compact pass/fail + any `T001` dangling lines).
  - Do **NOT** dump full-repo `see4spec trace --format json` or read unrelated domain source files, unrelated `arch/**/*.yaml` files, or unrelated docs.
- **Branch / PR Audit** (user asks about recent changes on a branch):
  - Run `see4spec diff <base> HEAD --format json` (typically `main HEAD`) to find ONLY added/modified node, edge, and spec IDs, then slice each touched ID with `see4spec context <ID> --hops 1 --format md` plus `see4spec check --strict --check-traces`.
- **Full-Repo Audit** (only when user explicitly asks to audit the whole repo):
  - Run `see4spec check --strict --check-traces` and `see4spec trace --format json` (passing `--results <junit.xml|ctrf.json>` if available), grouping specs by component. If subagents are available, fan out container/component audits in parallel so no single agent reads the entire codebase.

### 2. Inspect Only Audited Implementations & Linked Tests
For each audited spec (and any dangling annotation in scope):
1. Read the actual test function(s) at the `file:line` reported by `see4spec context` — do not trust test names alone; read every assertion.
2. Read the audited component's `source:` file(s) and attached `contract:` (if present). Skip reading unrelated sibling components or distant modules unless an import or call in `source:` leads directly to a dependency you must trace to confirm runtime behavior or a shadow edge.

### 3. Classify Bidirectional & Boundary Drift
Evaluate three directions explicitly:
- **Spec → Test (`Spec Ahead of Test`):** Verify every `then` clause and `criteria` bullet is genuinely asserted (not mocked away, skipped, vacuously escaped before the code under test runs, or asserting a weaker subset—e.g. checking HTTP 429 when the spec also requires a `Retry-After` header, or omitting an error scenario).
- **Test → Spec (`Test Ahead of Spec`):** Look for behavioral invariants, extra promo codes/branches, or error handling implemented and tested in code that aren't reflected in the YAML spec.
- **Boundary / Contract Drift (`Boundary Drift`):** Compare actual `import` / `use` / HTTP / DB calls in `source:` directly against **`Downstream Dependencies`** from `see4spec context`. Flag any shadow dependency, **inverted** edge direction, or divergence from an attached `contract:` or hydrated `*(cross-cutting flow: ...)*` spec.
- Also flag **prose `@spec <WORD>` comments** (`T001` dangling errors) and **Python `unittest.TestCase` class-attributed traces** (where `# @spec` above the first method binds to `Test*` instead of `test_*`).

### 3b. Adjudicate Source of Truth (Before Recommending Any Patch)
Without adjudication, teams risk weakening a security/safety spec to match a bug, breaking working code to match stale docs, or misdiagnosing a misleading field name or comment. Before writing any `Recommended Patch`:
1. **Trace runtime data flow end-to-end.** Never declare drift solely from a struct field name, docstring, stale comment, or test title — check what value actually flows from producer to consumer at runtime. If producer and consumer already agree with the contract, it is **not** drift (at most a stale comment/docstring).
2. **Assign one explicit `Authority` verdict** to every finding:
   - **`Spec Right`** — Production code has a bug/regression or violates a safety, security, idempotency, or cross-cutting flow invariant. Recommend fixing **code (and tests)**, never weakening the spec.
   - **`Code Right`** — Code reflects ground-truth compiler imports/topology, external protocol standards (MCP/LSP/HTTP), or intentional evolved invariants while YAML/contract prose fell behind. Recommend updating **YAML, specs, or contracts**.
   - **`Test Gap Only`** — Both spec and production code are already aligned; only test assertions, vacuous inputs, or missing `@spec` tags lag behind. Recommend strengthening or tagging **tests**.
   - **`Decision Needed`** — Genuine product, business-policy, or architectural trade-off where either side could be intentionally right (e.g., `7 days` vs `30 days`, or an unimplemented contract parameter). Present **Option A (keep spec)** vs **Option B (keep code)** clearly and do **not** pick silently.

### 4. Emit Structured Drift Report
Ensure every recommended YAML patch follows See4Spec's strict schema (`references/drift-rubric.md`) so suggestions pass `see4spec check --strict` verbatim. ALWAYS present findings in this exact structure:

```markdown
# Spec Drift Audit — <Scope>

**Summary:** <X> aligned · <Y> drifted · <Z> untraced · <W> dangling
**Authority Breakdown:** <A> Spec Right · <B> Code Right · <C> Test Gap Only · <D> Decision Needed

| Spec ID | Target | Status | Authority | Summary & File:Line |
|---|---|---|---|---|
| `SPEC-ID` | `node.or.edge` | `Aligned` \| `Spec Ahead of Test` \| `Test Ahead of Spec` \| `Boundary Drift` \| `Untraced` \| `Dangling` | `Aligned` \| `Spec Right` \| `Code Right` \| `Test Gap Only` \| `Decision Needed` | Brief reason (`file:line`) |

## Findings & Concrete Remediation
### [Status] `<SPEC_ID>` — `<Title>`
- **Evidence:** Quote exact YAML clause/boundary vs actual runtime code/test lines (`path:line`).
- **Authority Verdict:** `<Spec Right | Code Right | Test Gap Only | Decision Needed>` — Concise rationale explaining which side is more correct (and why).
- **Why it matters:** What bug, false alarm, or blind spot slips through.
- **Recommended Patch:** Exact schema-valid YAML, code, or test patch — or Option A / Option B if `Decision Needed`.
```
