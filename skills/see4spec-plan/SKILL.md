---
name: see4spec-plan
description: Decompose a greenfield See4Spec application or multi-component feature into parallelizable topological implementation waves using the C4 dependency graph, shared contracts, and strict per-slice context fences. Make sure to use this skill whenever the user wants to implement an entire app from `arch/` specs, "one-shot" a new project, build multiple components or a whole system/container, satisfy all `draft` specs across a repo, or plan a multi-slice implementation wave with subagents—even if they just say "implement the app from the specs" or "build everything in `arch/`". Do not use for implementing a single spec or single component (use `see4spec-implement`) or read-only design exploration (use `see4spec-explore`).
license: MIT
compatibility: "Requires the see4spec CLI (npm install -g see4spec) and Python 3 (stdlib only), or see4spec mcp."
metadata:
  author: dselck
  homepage: https://dselck.github.io/See4Spec/
---

# See4Spec Wave-Based Implementation Planning

## Why Wave Decomposition + Isolated Workers Beat One-Shotting

Holding every `arch/**/*.yaml` file, every spec, and every source module in one context window defeats the core purpose of See4Spec. Even when you process waves in order, writing every wave inline inside the **same** agent session accumulates prior modules' source, tests, and diffs in context.

Your C4 `uses:` graph **already encodes the dependency DAG and blast-radius fences**. Running `plan_slices.py` computes exact waves, resolved contract paths, and `declaredAt` `file:line` coordinates so each wave executes via fresh isolated slice workers—in parallel whenever a wave has 2+ independent slices.

## Procedure

### 1. Compute Topological Waves (Do NOT Read Raw `arch/` YAML Upfront)
Run the bundled wave planner FIRST (stdlib Python 3 only; compiles via `see4spec build --emit-json`):
```bash
python3 <skill-dir>/scripts/plan_slices.py --entry arch/index.yaml
```
Useful flags:
- `--target <NODE_SPEC_OR_FLOW_ID>` — restrict the plan to one container/system/flow subtree.
- `--see4spec-bin <PATH>` — specify a non-`PATH` binary (e.g. `./target/debug/see4spec`).
- `--all` — include already accepted/traced slices.
- `--format json` — emit structured JSON (`parallelEligible`, `declaredAt`, `contracts`, `contextCommand`).

*(If Python or the script is unavailable, query MCP `list_nodes` + `search_specs` with `status: "draft"` and derive waves from `dependsOn` / `dependedOnBy`.)*

Do **not** open `arch/index.yaml` or `arch/systems/*.yaml` upfront—`plan_slices.py` already gives every slice, Edit Fence, resolved contract path, and `declaredAt` `file:line` needed for promotion. If it reports **dependency cycles**, co-implement the cycle group together or break it with a Wave 0 interface contract.

### 2. Wave 0 — Scaffold & Shared Contracts (Greenfield Only)
When `plan_slices.py` reports `greenfieldDetected: true` (no declared `source:` files exist yet):
1. Create only the minimal project layout, manifest/config (e.g., `pyproject.toml`, `Cargo.toml`, `package.json`), and empty package directories (`__init__.py`, etc.) needed so slices import cleanly.
2. Read only the shared contract files listed under Wave 0 (resolved relative to workspace root) and create shared interface stubs only if multiple Wave 1 slices share them.
3. Do **not** start writing component business logic in Wave 0.

### 3. Execute Wave-by-Wave With Fresh Isolated Slice Workers
Process Wave 1 completely before Wave 2, Wave 2 before Wave 3, etc.

- **When your harness provides subagent delegation** (e.g. `invoke_subagent` with `self`, Task, or Agent tool):
  - **Dispatch each slice in the wave to its own fresh isolated subagent** using [references/slice-brief-template.md](references/slice-brief-template.md).
  - For every wave labeled **`FAN OUT IN PARALLEL`** (2+ independent slices), spawn **all** slices of that wave in the **same turn**.
  - Pass each worker ONLY its slice brief and the short 2–5 line **public-signature summaries** returned by its 1-hop earlier-wave dependencies—never paste or re-read full source implementations in the coordinator.
  - **Race-free YAML promotion:** Tell workers **not** to edit `arch/**/*.yaml`. After all workers in the current wave report passing targeted tests, the coordinator batch-promotes that wave's specs from `status: draft` to `status: accepted` in one clean pass using the exact `declaredAt` `file:line` locations from `plan_slices.py` (no concurrent edit conflicts, no repeated YAML reads).
- **Fallback (if no subagent tool is available):**
  - Process strictly one slice at a time via `see4spec-implement`, running targeted tests per slice and batch-promoting YAML specs once per wave using the exact `declaredAt` `file:line` locations.

If any worker escalates a contract mismatch or missing dependency, update `arch/` via `see4spec-author` before starting the next wave.

### 4. Final Wave — End-to-End Flows & Full Verification
Once all component waves complete and are promoted:
1. For each pending flow in `Final Wave`, run `see4spec context <FLOW_SPEC_ID> --hops 1 --format md` (or delegate to a fresh worker).
2. Write end-to-end flow tests covering every flow step and `then` clause, tagged with `@spec <FLOW_SPEC_ID>` (for Python `unittest.TestCase`, put `# @spec <ID>` on the first line inside `def test_...():`).
3. Promote passing flow specs from `status: draft` to `status: accepted` using their `declaredAt` `file:line`.
4. Run the full project test suite, then verify architectural and trace integrity across the whole repo:
   ```bash
   see4spec check --strict --check-traces
   see4spec trace --format text
   ```
5. Summarize waves executed (noting which waves fanned out in parallel), slices completed, spec promotions (`draft -> accepted`), test results, and any escalated design changes.
