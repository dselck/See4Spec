---
name: see4spec-review-pr
description: Perform a read-only architecture-first PR and branch diff review using See4Spec instead of manual Markdown change archiving. Make sure to use this skill whenever the user asks to review an architecture diff, compare two branches/directories with `see4spec diff`, finalize or prepare a feature branch for PR/merge, verify new components have accepted specs and `@spec` tests before merging, or generate a visual PR architecture & spec summary—even if they ask "can we merge this?" or "summarize what changed in the architecture between A and B". Do not use for deep line-by-line test assertion drift auditing (use `see4spec-drift-audit`) or implementing fixes (use `see4spec-implement`).
license: MIT
compatibility: "Requires the see4spec CLI (npm install -g see4spec) or see4spec mcp."
metadata:
  author: dselck
  homepage: https://dselck.github.io/See4Spec/
---

# See4Spec PR & Architecture Diff Review

OpenSpec uses manual change folders (`archive` / `sync`) to record what changed; **See4Spec replaces that ceremony with git-native graph diffing**. By comparing two snapshots (`see4spec diff`) and slicing only the touched nodes' blast radii, you verify merge readiness, breaking caller impact, and spec status without loading untouched domains into context.

**Strict boundary:** PR reviews are read-only. Never modify repository files or leave generated diff artifacts inside the working tree.

## Review Procedure

### 1. Compute Graph Diff & Check Touched Blast Radii (Do Not Dump Full Trace)
Compare the base and head targets (git refs like `main HEAD` or directory/YAML snapshots):
```bash
see4spec diff <base> <head> --format md
see4spec diff <base> <head> --format json
see4spec check --strict --check-traces
```
If validating an interactive/CI artifact, dry-run `--format html --out /tmp/see4spec-diff-check` and delete the temp directory immediately afterward so the working tree stays clean.

Do **NOT** dump the entire repo's `see4spec trace --format json` into context. Instead, for every **added or modified node, edge (`edge:a->b`), flow, or spec ID** returned by `see4spec diff`:
```bash
see4spec context <TOUCHED_ID> --hops 1 --format md
```
This gives you that exact entity's `status`, `verifyState`, linked test `file:line`, attached `contract:` path, hydrated traversing flow specs, and **`Upstream Callers — Inbound Blast Radius`** without reading untouched domain YAML files, unrelated `src/` modules, or unrelated docs. Note that `see4spec diff` already reports added/removed/modified edge `contract:` files (including file content changes) and node `source:` boundary shifts.

### 2. Evaluate Readiness Blockers, Caller Blast Radius & Advisory Flags
- **Hard Merge Blockers (`BLOCKED` if >= 1 present):**
  - Failing `see4spec check --strict --check-traces` or any `T001` dangling `@spec` error.
  - Any spec added or modified in the PR still marked `status: draft` (must promote to `accepted` or explicitly call out intentional WIP).
  - Any `verifyState: "untraced"` spec touched or added in the PR.
- **Upstream Caller Blast Radius:**
  - From each touched entity's `see4spec context --hops 1` output, list every **Upstream Caller** impacted by modified protocols, contracts, or interfaces (noting whether callers were updated or remain at risk).
- **Advisory Review Flags (separate from hard blockers):**
  - Breaking edge protocol changes (e.g. `Python API -> gRPC`, `HTTP -> gRPC`), contract content/format shifts or node `source:` boundary shifts, new external dependencies, or high-fan-in/cross-container edges missing or dropping a `contract:` file or edge spec.
  - Cross-cutting concerns (auth, audit, idempotency, retries, multi-step invariants) scattered across components instead of modeled as `flows:` with flow-level `specs:`.
  - Removed nodes/edges — verify no stale YAML references, orphaned `@spec` tests, or unused docs/contracts remain.

### 3. Emit Structured PR Review Summary
ALWAYS structure the review using this exact template:

```markdown
# PR Architecture & Spec Review (`<base>` → `<head>`)

**Merge Readiness:** `READY` | `BLOCKED (<N> hard blockers)`
**Topology Delta:** `+<added> added · ~<modified> modified · -<removed> removed`

## Readiness Blockers (Hard)
- List every failing strict/trace check, `draft` spec, `untraced` spec, or `T001` dangling `@spec` blocking merge (or state `None`).

## Blast Radius (Impacted Upstream Callers)
- For each modified node/edge, list inbound callers from `see4spec context --hops 1` and whether their interface/protocol is affected (or state `None`).

## Advisory Review Flags (Boundaries & Contracts)
- Call out breaking protocol shifts, removed/missing `contract:` files or edge specs, and cleanup around removed entities (or state `None`).

## Architecture & Boundary Changes
- Summarize added, modified, and removed nodes, protocol/edge deltas, contracts, and flows from `see4spec diff`.

## Specification & Traceability Status
| Spec ID | Target | YAML Status | Verify State | Notes |
|---|---|---|---|---|
| `SPEC-ID` | `node.or.edge` | `accepted` \| `draft` | `passed` \| `linked` \| `untraced` | PR change note |

## Recommended Pre-Merge Actions
1. Concrete next step naming the exact follow-up skill (e.g. `see4spec-implement` for a single draft spec, `see4spec-plan` for multi-component work, `see4spec-drift-audit` for assertion checks, or `see4spec-author` to restore/update contracts).
```
