---
name: see4spec-review-pr
description: Perform an architecture-first PR and branch diff review using See4Spec instead of manual Markdown change archiving. Make sure to use this skill whenever the user asks to review an architecture diff, compare two branches/directories with `see4spec diff`, finalize or prepare a feature branch for PR/merge, verify new components have accepted specs and `@spec` tests before merging, or generate a visual PR architecture & spec summary—even if they ask "can we merge this?" or "summarize what changed in the architecture between A and B".
license: MIT
compatibility: "Requires the see4spec CLI (npm install -g see4spec) or see4spec mcp."
metadata:
  author: dselck
  homepage: https://dselck.github.io/See4Spec/
---

# See4Spec PR & Architecture Diff Review

OpenSpec uses manual change folders (`archive` / `sync`) to record what changed; **See4Spec replaces that ceremony with git-native graph diffing**. By comparing two snapshots (`see4spec diff`), you verify both topology changes (`+added ~modified -removed`) and spec readiness (`draft → accepted`, 100% test traces) directly from truth in the branch.

## Review Procedure

### 1. Compute Graph Diff & Readiness Check
Compare the base and head targets (git refs like `main HEAD` or directory/YAML snapshots):
```bash
see4spec diff <base> <head> --format md
see4spec diff <base> <head> --format json
```
If reviewing an interactive/CI artifact, dry-run `--format html --out /tmp/see4spec-diff-check` (and remove the temp directory afterward) so generated files do not dirty the working tree.

Run strict traceability checks on the head snapshot (`--entry <head_entry>`):
```bash
see4spec check --strict --check-traces
see4spec trace --format json
```

### 2. Evaluate Readiness Blockers & Advisory Flags
Inspect every added or modified node, edge, flow, and spec from the diff:
- **Hard Merge Blockers (`BLOCKED` if >=1 present):**
  - Failing `see4spec check --strict --check-traces` or any `T001` dangling `@spec` error.
  - Any spec added or modified in the PR still marked `status: draft` (must promote to `accepted` or explicitly call out intentional WIP).
  - Any `verifyState: "untraced"` spec touched or added in the PR.
- **Advisory Review Flags (review carefully, highlight risks separately from hard blockers):**
  - Breaking edge protocol changes (e.g. `HTTP -> gRPC`), new external dependencies, or added/modified edges missing a `contract:` file or edge spec.
  - Removed nodes/edges (`legacy_worker`) — verify no stale YAML references, orphaned `@spec` tests, or unused docs/contracts remain.

### 3. Emit Structured PR Review Summary
ALWAYS structure the review using this exact template:

```markdown
# PR Architecture & Spec Review (`<base>` → `<head>`)

**Merge Readiness:** `READY` | `BLOCKED (<N> hard blockers)`
**Topology Delta:** `+<added> added · ~<modified> modified · -<removed> removed`

## Readiness Blockers (Hard)
- List every failing strict/trace check, `draft` spec, `untraced` spec, or `T001` dangling `@spec` blocking merge (or state `None`).

## Advisory Review Flags (Boundaries & Contracts)
- Call out breaking protocol shifts, added/modified edges lacking `contract:` or edge specs, and cleanup around removed entities (or state `None`).

## Architecture & Boundary Changes
- Summarize added, modified, and removed nodes, protocol/edge deltas, contracts, and flows from `see4spec diff`.

## Specification & Traceability Status
| Spec ID | Target | YAML Status | Verify State | Notes |
|---|---|---|---|---|
| `SPEC-ID` | `node.or.edge` | `accepted` \| `draft` | `passed` \| `linked` \| `untraced` | PR change note |

## Recommended Pre-Merge Actions
1. Concrete next step (e.g. promote `NOTIF-01` via `see4spec-implement`, add `@spec` test, or resolve protocol contract).
```
