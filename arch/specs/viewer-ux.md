# Static Viewer UX Specifications

## Inspector and Navigation

Renders deterministic C4 scope diagrams, interactive edge/node/flow inspectors, and sanitized Markdown/contract previews inside a zero-dependency Shadow DOM Web Component.

- Surfaces node descriptions, connections, specs, source refs, and compiled ADRs in the Inspector
- Wraps card titles, routes rounded orthogonal wires, and displays verification health pills cleanly
- Highlights added, modified, and removed diff entities across nodes, edges, and specs

#### Scenario: Card text wrapping and orthogonal path rendering
- **GIVEN** long node names, multi-segment orthogonal wire coordinates, and verification rollups
- **WHEN** the canvas renderer formats cards, paths, and health badges
- **THEN** wraps labels cleanly within card bounds, emits smooth rounded SVG paths, and maps verification states accurately
