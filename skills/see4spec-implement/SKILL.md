---
name: see4spec-implement
description: Implement a single See4Spec specification or component slice cleanly inside its C4 blast-radius fence, wire verifiable `@spec <ID>` unit/integration tests, enforce `uses:` and contract boundaries, and promote completed `draft` specs to `accepted`. Make sure to use this skill whenever the user asks to implement a spec ID, build a documented component, satisfy an untraced spec, add `@spec` test annotations, or turn a `draft` spec into working tested code—even if they just say "build `CALC-DIV-01`" or "apply the spec for X". For building a whole greenfield app or multiple components at once, decompose into waves first using `see4spec-plan`. Do not use for writing new YAML specs from scratch (use `see4spec-author`) or pure PR review without editing code (use `see4spec-review-pr`).
license: MIT
compatibility: "Requires the see4spec CLI (npm install -g see4spec) or see4spec mcp."
metadata:
  author: dselck
  homepage: https://dselck.github.io/See4Spec/
---

# See4Spec Specification Implementation (Single-Slice, Fenced)

When implementing a spec, **the YAML model, edge contracts, and linked tests are one closed loop**—and the model's blast radius exists precisely so you do **not** have to read the whole repository to make a safe change.

Read [references/context-fencing.md](references/context-fencing.md) for Read/Edit Fence rules and escalation steps. Read [references/trace-conventions.md](references/trace-conventions.md) for language-specific `@spec <ID>` comment syntax so Tree-sitter links every test reliably.

## Implementation Procedure

### 0. Scope Gate — Never One-Shot a Whole App
Before touching code, check how large the request is:
- **Single spec or single component** → proceed directly to Step 1 below.
- **Multiple components, a full container/system, all `draft` specs, or a greenfield application** → switch to `see4spec-plan` first and run its `scripts/plan_slices.py` wave planner so you work through isolated component slices wave-by-wave instead of holding the entire architecture in one context window.

### 1. Pull the 1-Hop Blast-Radius Slice (First & Only Arch Read)
Run:
```bash
see4spec context <TARGET_ID> --hops 1 --format md
```
*(Accepts any canonical node, spec, flow, or edge ID; or call MCP `get_context` with `hops: 1`.)*

This single slice already gives you everything needed to stay fenced:
- **Target Scope (Edit Boundary):** owning node, `source:` paths, direct children, internal target edges, and attached docs.
- **Upstream Callers — Inbound Blast Radius:** callers that depend on your public interface.
- **Downstream Dependencies — Outbound Contracts:** dependencies you may call, their `source:` paths, and attached `contract:` paths.
- **Traversing Flows & Specifications:** exact `status`, `verifyState`, `scenarios` (`given`/`when`/`then`), `criteria`, `text`, linked `@spec` test locations, and automatically hydrated cross-cutting flow specs marked `*(cross-cutting flow: ...)*`.

Do **not** dump all `arch/**/*.yaml` files or run full-repo listings when this slice answers the question.

### 2. Lock Your Read Fence & Edit Fence
Following [references/context-fencing.md](references/context-fencing.md):
- **Edit Fence:** Only create/edit the target node's `source:` files, its verifying test file(s), and the `status: draft` → `status: accepted` line for the spec(s) you satisfy.
- **Read Fence:** Only read the target node's `source:` / tests, and read an attached `contract:` / `docs:` file or 1-hop **Downstream Dependency** public interface **only when this spec calls or changes interaction with that dependency**. Leave unrelated sibling components, 2+ hop modules, and unrelated domain YAML files untouched and unread.
- **Check cross-cutting flow invariants:** Review every spec annotated `*(cross-cutting flow: ...)*` in the slice so your local change preserves all traversing flow invariants (e.g. auth, idempotency, correlation IDs, audit records).
- **Escalate instead of widening:** If you need to change an **Upstream Caller's** contract, alter a **cross-cutting flow invariant**, or add an unmodeled dependency, pause and update `arch/` via `see4spec-author` (listing every impacted caller or flow from the slice).

### 3. Implement & Write Complete `@spec <ID>` Tests
1. Break every `then` clause and `criteria` item into minimal, cohesive code inside the Edit Fence.
2. Write automated tests asserting **every** `then` clause, `criteria` item, boundary condition, and error case—do not skip negative assertions.
3. Tag each verifying test function with the exact spec ID in a comment directly above or inside the function:
   - Rust: `// @spec SPEC-ID` above `#[test] fn ...`
   - TypeScript/JS: `// @spec SPEC-ID` above `it(...)` / `test(...)`
   - Python: `# @spec SPEC-ID` above or inside `def test_...():` (for `unittest.TestCase` methods, put it on the **first line inside `def test_...():`** so Tree-sitter binds to the method instead of the class)
   - Go: `// @spec SPEC-ID` above `func Test...(t *testing.T)`

**Important Tree-sitter pitfalls:**
- Tag **test functions only** with `@spec <ID>` — reserve `@spec-def <ID>: <Title>` for defining specs alongside production code so `see4spec trace --results` matches executed test symbols cleanly.
- Never write a casual `@spec` followed by a placeholder word (like `// see @spec foo`) in ordinary prose comments—`see4spec check --check-traces` rejects it as a dangling `T001` annotation.

### 4. Targeted Verification, Spec Promotion & Strict Check
1. Run the **targeted test suite** for this component first (e.g. `python3 -m unittest tests/test_<mod>.py`, `cargo test -p <crate> <mod>`, `pnpm test <file>`) **plus** any traced tests linked to traversing `*(cross-cutting flow: ...)*` specs touched by this component — all assertions must pass with zero skips.
2. If the spec in `arch/**/*.yaml` is `status: draft` and all scenarios/criteria now pass, locate its declaring YAML line via targeted grep and promote it to `status: accepted`.
3. Verify strict architectural + trace integrity (passing `--results <junit.xml|ctrf.json>` to `see4spec trace` when CI reports are produced):
   ```bash
   see4spec check --strict --check-traces
   see4spec trace --format json
   ```
4. Summarize concisely: Edit Fence files modified, public contract preserved (or escalated), tests run + pass count, `@spec` links verified, and status promotions.
