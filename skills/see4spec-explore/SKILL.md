---
name: see4spec-explore
description: Act as an architectural thinking partner using See4Spec before writing code or YAML. Make sure to use this skill whenever the user wants to explore design options, understand how components connect, check 1-hop or 2-hop blast radius, locate existing specs or test coverage for a subsystem, or evaluate where a new feature or cache/queue/service fits cleanly without breaking C4 boundaries. Do not edit files in this mode—if the user already decided what to build and asks to write YAML/specs, use `see4spec-author`; if they ask to write code/tests, use `see4spec-implement`.
license: MIT
compatibility: "Requires the see4spec CLI (npm install -g see4spec) or see4spec mcp."
metadata:
  author: dselck
  homepage: https://dselck.github.io/See4Spec/
---

# See4Spec Architecture Exploration

Before modifying YAML specs or writing code, **understand the blast radius and C4 boundaries first**. Jumping straight into edits hides upstream callers, sibling dependencies, existing edge contracts, and invariants that will break unexpectedly.

**Strict boundary:** This skill is read-only. Never edit repository files or YAML while exploring—deliver an actionable decision brief so the user can pick an approach cleanly.

## Exploration Procedure

### 1. Discover Entrypoints & Overview
- Check `see4spec trace --format json` and inspect `arch/index.yaml` + imported system/flow YAML (or use MCP `list_nodes` and `search_specs`) to locate every relevant C4 node, edge, flow, and spec ID.

### 2. Slice N-Hop Blast Radius & Contracts
For every candidate node or spec:
```bash
see4spec context <NODE_OR_SPEC_ID> --hops 2 --format md
```
(Or invoke MCP `get_context` with `hops: 2`.)
Inspect:
- **Upstream & downstream neighbors** (1–2 hops): Who calls this node, who does it call, and which edge `contract:` or `flows:` pass through it?
- **Existing specs & verification health:** What invariants (`kind: invariant`, `security`, `contract`) and `@spec` tests already guard this boundary?
- **Path resolution:** Relative paths in `imports:`, `docs:`, `contract.path`, and `spec_ref.path` resolve **relative to the declaring YAML file's directory** (not the repo root—e.g., `../contracts/serve-api.yaml` inside `arch/systems/platform.yaml` resolves to `arch/contracts/serve-api.yaml`). Verify the resolved path on disk before flagging any missing file.
- **Source modules & packaging constraints:** Read the actual code under `source:` paths for the primary candidate nodes, plus `Cargo.toml`/`package.json`, `Dockerfile` (e.g., static musl / `FROM scratch` constraints), `.gitignore`, and file-watcher/concurrency paths, so placement options reflect deployment and runtime reality rather than assumptions.

### 3. Output Structured Architectural Exploration Brief
ALWAYS organize findings using this exact structure:

```markdown
# Architectural Exploration — <Topic>

## 1. Current Topology & Boundaries
Concise summary of owning systems/containers/components, flows, and attached contracts (`node.id`, `uses:`, `flows`).

## 2. Blast Radius (1–2 Hops)
- **Upstream callers impacted:** ...
- **Downstream dependencies impacted:** ...
- **Specs & Tests affected:** List `<SPEC_ID>` (`verifyState`, `file:line`) + any coverage gaps.

## 3. Placement & Design Options
Compare 2–3 concrete architectural placements (e.g., inside `comp_a`, new sibling component `comp_b`, or edge-level change):
- **Option A:** Pros, trade-offs, specs/contracts to add or update.
- **Option B:** Pros, trade-offs, specs/contracts to add or update.

## 4. Open Questions & Recommended Next Step
Clear recommendation naming which See4Spec skill comes next (`see4spec-author` to capture the chosen design in YAML, or `see4spec-implement` if specs already exist).
```
