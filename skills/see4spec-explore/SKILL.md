---
name: see4spec-explore
description: Act as a read-only architectural thinking partner using See4Spec before writing code or YAML. Make sure to use this skill whenever the user wants to explore design options, understand how components connect, check 1-hop or 2-hop blast radius, locate existing specs or test coverage for a subsystem, or evaluate where a new feature or cache/queue/service fits cleanly without breaking C4 boundaries. Do not edit files in this mode—if the user already decided what to build and asks to write YAML/specs, use `see4spec-author`; if they ask to implement a single component, use `see4spec-implement`; if they ask to implement multiple components or a whole app, use `see4spec-plan`.
license: MIT
compatibility: "Requires the see4spec CLI (npm install -g see4spec) or see4spec mcp."
metadata:
  author: dselck
  homepage: https://dselck.github.io/See4Spec/
---

# See4Spec Architecture Exploration

Before modifying YAML specs or writing code, **understand the exact blast radius and define a tight context fence**. Jumping straight into edits hides upstream callers and edge contracts—while sweeping the whole repository wastes context on unrelated domains.

**Strict boundary:** This skill is read-only. Never edit, create, or delete repository files while exploring—deliver an actionable decision brief so the user can pick an approach cleanly.

## Exploration Procedure

### 1. Targeted Discovery (Do Not Dump the Whole Repo)
Avoid dumping the entire `see4spec trace --format json` output or reading every `arch/**/*.yaml` file upfront. Instead:
- If MCP is connected, call `list_nodes` and `search_specs` with targeted filters (`query`, `parent`, `kind`, `tag`, `status`).
- Otherwise, use a targeted search (e.g. `grep -rn "<domain_or_keyword>" arch/`) or inspect `arch/index.yaml` alone to identify the candidate node, spec, or flow IDs.

### 2. Slice 2-Hop Blast Radius & Contracts
For each primary candidate node, spec, flow, or edge ID:
```bash
see4spec context <NODE_SPEC_FLOW_OR_EDGE_ID> --hops 2 --format md
```
(Or invoke MCP `get_context` with `hops: 2`.)

Inspect the slice carefully:
- **Upstream callers (direct & transitive 2-hop inbound blast radius):** Which callers break if this boundary's contract changes?
- **Downstream dependencies (direct & transitive 2-hop outbound contracts):** Which dependencies, protocols, and `contract:` files sit below it?
- **Traversing flows & hydrated flow specs:** Which cross-cutting flows cross this node, and which flow-level invariants/specs are hydrated directly into the slice?
- **Blast-radius containment:** Are high-fan-in and cross-container edges protected behind narrow `contract:` files / `kind: contract` specs, or is coupling leaking across components?
- **Cross-cutting concern check:** If the requirement spans multiple components (auth, audit/telemetry, idempotency, retries, end-to-end invariants), should it be modeled as a first-class `flow:` with flow-level `specs:` instead of duplicated across components or stuffed into one node?
- **Existing specs & verification health:** Which invariants (`kind: invariant`, `security`, `contract`), statuses (`draft` / `accepted`), and `@spec` tests already guard this boundary?
- **Path resolution:** Relative paths in `imports:`, `docs:`, `contract.path`, and `spec_ref.path` resolve **relative to the declaring YAML file's directory** (`see4spec context` already resolves contract and doc paths relative to the workspace root).

Read source code **only** for the primary candidate node's `source:` paths, attached `contract:` / `docs:` files, and public interfaces of 1-hop callers/dependencies. Leave unrelated domains and distant sibling modules unread.

### 3. Output Structured Architectural Exploration Brief
ALWAYS organize findings using this exact structure:

```markdown
# Architectural Exploration — <Topic>

## 1. Current Topology & Boundaries
Concise summary of owning systems/containers/components, `uses:` directionality, flows, and attached contracts.

## 2. Blast Radius & Context Fence (1–2 Hops)
- **Upstream callers impacted (inbound):** ...
- **Downstream dependencies & contracts (outbound):** ...
- **Specs & tests affected:** List `<SPEC_ID>` (`status`, `verifyState`, `file:line`) + coverage gaps.
- **In-scope files (Read/Edit Fence):** Exact `source:`, contract, doc, and YAML paths for implementation.
- **Out-of-scope modules (do NOT read/touch):** Unrelated domains/siblings safely excluded from implementation context.

## 3. Placement & Design Options
Compare 2–3 concrete architectural placements (e.g., inside `comp_a`, new sibling component `comp_b`, edge-level `contract:` change, or cross-cutting `flow:` + flow spec):
- **Option A:** Pros, trade-offs, blast-radius containment (contracts / fan-in), cross-cutting flow fit, upstream impact, specs/contracts to add or update.
- **Option B:** Pros, trade-offs, blast-radius containment (contracts / fan-in), cross-cutting flow fit, upstream impact, specs/contracts to add or update.

## 4. Open Questions & Recommended Next Step
Clear recommendation naming the exact next See4Spec skill:
- `see4spec-author` to capture the chosen design in YAML/contracts,
- `see4spec-plan` if implementation spans multiple components or a greenfield wave, or
- `see4spec-implement` if specs already exist on a single component slice.
```
