---
name: spec-drift-audit
description: Audit semantic drift between architectural YAML specifications and linked code tests without brittle content-hash lockfiles.
---

# Spec Drift Audit Skill

Use this skill whenever the user asks to check whether specifications and tests have drifted out of sync, after modifying `arch/**/*.yaml` specs, or before merging a feature PR.

## Procedure

1. **Gather live traceability data**:
   Run:
   ```bash
   see4spec check --strict --check-traces
   see4spec trace --format json
   ```
   - Flag any **untraced specs** (`verifyState == "untraced"`) that should have automated coverage.
   - Flag any **dangling `@spec <ID>` annotations** reported by the scanner.

2. **Inspect each traced spec alongside its linked tests**:
   For each spec (or the subset modified in the current branch/diff):
   - Run `see4spec context <SPEC_ID> --format md` to read the spec's exact `scenarios` (`given`/`when`/`then`), `criteria`, `text`, and linked `traces` (`file:line` and `symbol`).
   - Read the actual test implementation at the reported `file:line`.

3. **Evaluate semantic alignment in both directions**:
   - **Spec → Test drift:** Does the test actually assert every `then` clause / `criteria` item in the YAML spec? Watch out for tests that were weakened, mocked away, or left testing old thresholds after the YAML spec changed.
   - **Test → Spec drift:** Did the test evolve to assert new edge cases, error codes, or behavioral contracts not yet captured in the YAML spec?
   - **Boundary drift:** Does the component's `source:` implementation match its declared `uses:` relationships and edge contracts?

4. **Report actionable findings**:
   Present a concise table of audited specs (`Aligned`, `Spec Ahead of Test`, `Test Ahead of Spec`, `Untraced`) with exact file/line links and concrete patches to either update the test assertions or update the YAML specification.
