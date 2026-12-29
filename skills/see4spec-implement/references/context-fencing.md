# Context Fencing Guide for `see4spec-implement`

See4Spec exists so coding agents can reason locally using exact architectural boundaries instead of loading an entire codebase into context. Keep every implementation slice disciplined with two fences:

## 1. Edit Fence (What You May Change)
Only modify:
- Files explicitly listed in the target node's `source:` array (and matching new files inside a declared `source:` directory).
- The corresponding test file(s) verifying this node's specs.
- The `status: draft` → `status: accepted` line for the spec(s) you just satisfied inside their declaring `arch/**/*.yaml` file.

## 2. Read Fence (What You May Read)
Only read:
- Output of `see4spec context <TARGET> --hops 1 --format md` (or MCP `get_context`).
- The target node's `source:` files and existing unit/integration tests for this node.
- Contract and doc files explicitly listed under `Contract:` / `Attached Docs` in that context slice — read them **only when** the spec actually calls, implements, or changes interaction with that contract/dependency.
- **Public interfaces only** (exported function signatures, types, module docstrings, `__all__`) of 1-hop **Downstream Dependencies** — again, skip opening a dependency file if the spec does not touch or call it.

Avoid reading:
- Unrelated sibling components or 2+ hop modules.
- Unrelated `arch/**/*.yaml` domain files (only touch the single YAML file declaring the spec when flipping `draft` → `accepted`, using a targeted search for the spec ID if you don't know its path).
- Private helper internals of downstream dependencies when their contract/public signature suffices.

## 3. Contract Escalation Protocol
Stop and escalate (or switch to `see4spec-author`) instead of silently editing outside your Edit Fence when:
- A requirement cannot be satisfied without changing a public interface used by an **Upstream Caller** listed in your context slice.
- Production code needs to call a service, module, or datastore **not** declared under **Downstream Dependencies**.
- A spec contradicts an attached `contract:` file, a traversing `*(cross-cutting flow: ...)*` invariant, or another spec.

When escalating, cite: the target node/spec ID, the exact upstream caller(s) from your context slice that are impacted, and the proposed minimal contract change.

## 4. Greenfield Empty `source:` Paths
If a target node declares `source: [src/core/validator.py]` and that file does not exist yet:
- Create parent directories and `__init__.py` (or language-equivalent module entry) minimally.
- Implement strictly what the slice's specs and attached contracts require—do not speculatively scaffold unrelated components.

## 5. Inner-Loop vs End-of-Wave Testing
- **During a single slice:** Run the targeted test file/module for that component first (e.g. `python3 -m unittest tests/test_discounts.py`, `cargo test -p <crate> <mod>`, `pnpm test <file>`) plus traced tests for any traversing cross-cutting flow specs touched by the change for fast feedback.
- **After completing the slice:** Run `see4spec check --strict --check-traces` (plus the full test suite only at the end of a wave or final verification, unless a shared contract changed).
