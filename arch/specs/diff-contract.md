# Visual PR Diff Specification

## Visual PR Diff

Compares a base and head `CompiledGraph` snapshot by canonical ID, preserving removed nodes/edges as ghosted diff entries and recording field-level deltas for PR review.

#### Scenario: Added, modified, and removed architecture elements
- **GIVEN** a base snapshot with nodes and deterministic edges and a head snapshot that adds, modifies, and removes elements
- **WHEN** `compute_graph_diff` compares the two snapshots
- **THEN** marks added, modified, and removed entities with exact field-level change descriptions
- **AND** reports edge `contract:` deltas (added, removed, path/format/summary, and file content) and node `source:` boundary shifts without false positives across different snapshot directories
- **AND** keeps existing edge IDs stable even when unrelated edges are inserted before them
