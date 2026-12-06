# ADR-003: Compile-Time 3-Zone Sugiyama Layout & `.arch-layout.json` Sidecar

## Context

Shipping heavy graph layout libraries into the browser slows page loads and makes visual previews non-deterministic, while storing `x`/`y` coordinates inside architecture YAML pollutes semantic diffs.

## Decision

1. **Pure-Rust 3-Zone Sugiyama Engine (`crates/layout/src/sugiyama.rs`)**:
   Every C4 scope (`root` and each parent node with children) is laid out at compile time into three zones: inbound boundary ghosts (`GhostIn`), internal Sugiyama DAG columns (or compact grids for edgeless scopes), and outbound boundary ghosts (`GhostOut`).
2. **Cross-Scope Edge Lifting (`crates/layout/src/lifting.rs`)**:
   Edges between deep containers or components lift automatically to ancestor scopes with `underlyingEdgeIds` preserved, so architects define relationships once.
3. **Optional `.arch-layout.json` Sidecar (`crates/layout/src/overrides.rs`)**:
   In `see4spec serve`, toggling Layout Edit mode lets authors drag cards on an 8px grid and save overrides via `POST /__layout` (or reset via `DELETE /__layout`). Wires re-route orthogonally without touching `arch/*.yaml`.

## Consequences

- Deterministic, zero-overlap layouts out of the box with opt-in human pinning kept cleanly separated from architecture source YAML.
