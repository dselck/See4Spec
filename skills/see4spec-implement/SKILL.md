---
name: see4spec-implement
description: Implement See4Spec specifications step-by-step in application code, wire verifiable `@spec <ID>` unit/integration tests, enforce C4 `uses:` and contract boundaries, and promote completed `draft` specs to `accepted`. Make sure to use this skill whenever the user asks to implement a spec ID, build a documented component, satisfy untraced specs, add `@spec` test annotations, or turn `draft` architecture specs into working tested code—even if they just say "build `CALC-DIV-01`" or "apply the spec for X". Do not use for writing new YAML specs from scratch (use `see4spec-author`) or pure PR review without editing code (use `see4spec-review-pr`).
license: MIT
compatibility: "Requires the see4spec CLI (npm install -g see4spec) or see4spec mcp."
metadata:
  author: dselck
  homepage: https://dselck.github.io/See4Spec/
---

# See4Spec Specification Implementation

When implementing a spec, **the YAML model, edge contracts, and linked tests are one closed loop**. If you code first and glance at the spec afterward, subtle `then` clauses, error cases, or boundary rules slip through the cracks.

Read [references/trace-conventions.md](references/trace-conventions.md) for language-specific `@spec <ID>` comment syntax so Tree-sitter links every test reliably.

## Implementation Procedure

### 1. Slice Spec & Boundary Context
Before writing code, pull the exact contract:
```bash
see4spec context <SPEC_ID_OR_NODE_ID> --hops 1 --format md
```
(Or call MCP `get_context`.) Check:
- Target node's `source:` paths and existing code/tests.
- Every `scenarios` (`given`, `when`, `then`), `criteria`, `text`, and attached `spec_ref:` / `docs`.
- Declared `uses:` edges and `contract:` schemas—do not introduce an unmodeled external dependency without updating YAML via `see4spec-author`.

### 2. Plan & Implement Within Boundaries
Break the spec's scenarios and criteria into crisp code changes under the node's `source:` files. Keep modules scoped cleanly inside the owning component boundary.

### 3. Write Complete `@spec <ID>` Tests
Write automated tests asserting **every** `then` clause and `criteria` item—do not skip negative or boundary assertions. Tag each verifying test function with the exact spec ID in a comment directly above or inside the function:
- Rust: `// @spec SPEC-ID` above `#[test] fn ...`
- TypeScript/JS: `// @spec SPEC-ID` above `it(...)` / `test(...)`
- Python: `# @spec SPEC-ID` above or inside `def test_...():`
- Go: `// @spec SPEC-ID` above `func Test...(t *testing.T)`

**Important Tree-sitter pitfalls:**
- Tag **test functions only** with `@spec <ID>` — do **not** put `@spec <ID>` on production functions (use `@spec-def <ID>: <Title>` when defining a spec alongside production code) so `see4spec trace --results` matches executed CI test symbols cleanly.
- Tree-sitter scans comments across all files in `source.roots`. Never write a casual `@spec` followed by a placeholder word (like `// see @spec foo`) inside ordinary prose comments—`see4spec check --check-traces` will reject it as a dangling `T001` annotation.

### 4. Promote Spec Status & Verify End-to-End
1. If the spec in `arch/**/*.yaml` is `status: draft` and all scenarios/criteria now pass, promote it to `status: accepted`.
2. Run the project's real test runner (e.g. `cargo test`, `pnpm test`, `pytest`, `go test`)—every test must pass without skipped assertions.
3. Verify strict architectural + trace integrity (and pass `--results <junit.xml|ctrf.json>` to `see4spec trace` when a test report is produced):
   ```bash
   see4spec check --strict --check-traces
   see4spec trace --format json
   ```
4. Summarize implemented files, test results, `@spec` links verified, and any status promotion cleanly.
