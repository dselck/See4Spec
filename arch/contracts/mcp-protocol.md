# See4Spec Model Context Protocol (MCP) Contract

`see4spec mcp` serves JSON-RPC 2.0 over stdio and recompiles the architecture graph fresh on every tool invocation so coding agents always inspect current YAML and `@spec` traces.

## Tools

- `list_nodes` — Filter C4 nodes by `kind`, `tag`, `tech`, or `parent`.
- `get_context` — Slice minimal N-hop directional context, hydrated traversing flow specs, edge contracts, specs, and test locations for a node, spec, flow, or edge ID.
- `search_specs` — Search specs by substring query, `kind`, `status`, `level`, or `verifyState`.
- `get_trace_coverage` — Return project-wide verification rollup, untraced specs, and dangling `@spec` references.
- `validate_arch` — Run strict compiler validation and optional trace checks, returning span-annotated errors and warnings.

## Resources

- `see4spec://graph/summary` — JSON summary of project metadata, verification counts, and facets.
- `see4spec://docs/<doc_id>` — Raw Markdown documentation referenced by nodes, edges, or specs.
