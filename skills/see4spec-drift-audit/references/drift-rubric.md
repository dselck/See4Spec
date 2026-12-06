# Drift Audit Classification Rubric

## Classification Categories

| Status | Meaning | Typical Cause |
|---|---|---|
| **Aligned** | Every `then` / `criteria` item is meaningfully asserted in code, tests don't invent unstated contracts, and calls match `uses:` / `contract:`. | Spec and implementation evolved together. |
| **Spec Ahead of Test** | YAML spec requires a behavior, header, status code, invariant, or error mode that the linked test skips, hardcodes/mocks away, or only partially checks. | Spec updated without tightening test assertions. |
| **Test Ahead of Spec** | Tests enforce concrete business rules, edge cases, bounds, or fallback behaviors missing from the YAML `scenarios`, `criteria`, or `text`. | Developer added edge-case fixes in code without updating `arch/`. |
| **Boundary Drift** | Source code introduces a dependency/network call/persistence target not declared in `uses:` or `relations:`, calls a removed node, or diverges from an attached `contract:` (OpenAPI/AsyncAPI). | Architecture topology went stale as modules grew. |
| **Untraced** | Spec exists with `verifyState: "untraced"` (no `@spec <ID>` annotation linked). | New spec drafted before tests or `@spec` tag forgotten. |
| **Dangling** | Source/test comment contains `@spec <ID>` referencing an ID missing from compiled specs (`T001` in `see4spec check --strict --check-traces`). | Spec was renamed/deleted in YAML or a prose comment casually wrote `@spec something`. |

---

## Harmless Differences vs. Real Drift

### Harmless (Classify as `Aligned`)
- Refactored internal helper/symbol names, as long as assertions still cover every spec clause.
- Extra setup/cleanup test assertions that don't define external contract behavior.
- Formatting differences in YAML vs `spec_ref` Markdown hydration.

### Real Drift (Must Flag)
- **Partial clause coverage:** Spec says `Returns 429 and sets Retry-After >= 1s`, test only asserts `status == 429`. -> **`Spec Ahead of Test`**.
- **Unstated behavioral invariant:** Test asserts `token_age_sec <= 30s clock skew allowed`, spec just says `Reject expired tokens`. -> **`Test Ahead of Spec`**.
- **Boundary / Shadow dependency:** `source:` imports and invokes a Redis client or external webhook not modeled in `uses:` / `relations:`. -> **`Boundary Drift`**.
- **Stray prose `@spec`:** A comment like `// parsed from @spec tag` makes Tree-sitter flag `T001: Dangling @spec tag`. -> **`Dangling`** (recommend rephrasing prose to `spec tag`).

---

## Valid See4Spec YAML Patch Syntax

When recommending a remediation patch to `arch/**/*.yaml`, keep every suggested snippet schema-valid (`see4spec check --strict`):
- **Valid node `kind:` (`E006`):** `actor | system | container | component | code` only (never `datastore` or `service`). Model databases, caches, or external brokers as `kind: container` (internal) or `kind: system` with `external: true` (external), using `shape: database` or `shape: queue`.
- **`uses:` object format (`E000`):** Always write `{ to: <node_id>, label: <string>, protocol?: <string> }` — never scalar `uses: [redis]` or invented keys like `target:` / `via:`.
- **List fields:** `source:`, `criteria:`, `given:`, and `then:` must always be YAML lists (e.g. `criteria: [...]`), never bare scalars.
