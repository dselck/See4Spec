# Slice Subagent Brief Template

Use this template when delegating one component slice in a wave to a fresh isolated subagent. Keeping every worker strictly fenced prevents context thrashing, keeps parallel waves race-free, and stops prior modules' implementations from accumulating in one window.

```markdown
## Slice Assignment: `<NODE_ID>` (<Node Name>)

**Pending Specs:** `<SPEC_ID_1>`, `<SPEC_ID_2>` *(do NOT edit `arch/**/*.yaml` — the coordinator batch-promotes specs after the wave passes)*

### 1. Context Command (Read This First — Skip Raw `arch/` YAML Scans)
Run inside `<workdir>`:
`<see4spec-bin> context <NODE_ID> --hops 1 --format md`

Follow `<path-to-see4spec-implement/SKILL.md>` (and `references/trace-conventions.md` for language `@spec` rules).

### 2. Upstream Dependency Signatures (From Completed Earlier Waves)
- `<dep_node_id>` (`<source path>`): `<public function/class signatures only — 1–3 lines>`
*(Omit for Wave 1 leaf slices.)*

### 3. Hard Edit Fence
Only create or edit:
- `<source path(s) from plan_slices.py>`
- `<matching unit test file(s)>`

Do **NOT** edit `arch/**/*.yaml` or any file owned by another slice. (Batch promotion of `status: draft` → `status: accepted` happens once in the coordinator after all parallel workers in this wave finish, preventing concurrent YAML edit conflicts.)

### 4. Hard Read Fence
Only read:
- Output of `see4spec context <NODE_ID> --hops 1 --format md`
- Target `<source path(s)>` and its existing test file(s)
- Attached contract file(s) **only if** this slice calls or implements that contract: `<resolved contract paths>`

Do **NOT** read private implementations of other slices or raw `arch/**/*.yaml` files.

### 5. Verification Checklist
- [ ] All scenarios (`given`/`when`/`then`) and `criteria` implemented cleanly inside the Edit Fence
- [ ] Automated tests tagged with `# @spec <ID>` / `// @spec <ID>` on test functions only (in Python `unittest.TestCase`, put `# @spec <ID>` on the **first line inside `def test_...():`** so Tree-sitter binds to the test method rather than the class)
- [ ] Targeted unit tests for this slice pass (e.g. `python3 -m unittest -v tests/test_<mod>.py`)

### 6. Escalation Rule
If implementing this slice requires changing an upstream caller contract, adding an unmodeled dependency, or editing files outside the Edit Fence, **stop and report back** instead of silently editing other components.

### 7. Return Summary (Keep Concise — 10 Lines Max)
Return only:
- Files created/edited
- Public interface exposed (exact signatures, 2–5 lines)
- Targeted test command + pass count
- Any contract/escalation notes
```
