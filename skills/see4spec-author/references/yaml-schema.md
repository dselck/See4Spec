# See4Spec YAML Schema Reference

All YAML objects enforce `deny_unknown_fields` (`E000` on unknown keys). Paths in `imports`, `docs`, `contract.path`, and `spec_ref.path` resolve **relative to the YAML file declaring them** (`E001` if missing). `source.roots` and `node.source` resolve relative to the workspace root (or parent of `arch/`). `source:`, `given:`, `then:`, `criteria:`, `docs:`, `tech:`, and `tags:` MUST be YAML lists (e.g., `source: [src/api.ts]`); scalar strings fail `E000`.

## Root File (`ArchFileAst`)
Allowed keys: `version`, `project`, `source`, `imports`, `nodes`, `relations`, `flows`.

```yaml
# yaml-language-server: $schema=./arch.schema.json
version: "1"
project:
  id: my-system          # required in index.yaml
  name: My System        # required in index.yaml
  description: Optional description
  theme:
    default: dark        # dark | light | blueprint
    tokens:
      accent: "#38bdf8"  # optional CSS custom property overrides
source:
  roots: [src, tests]    # source/test scan roots
  l4_default: auto       # auto | manual | off (default: auto)
imports:
  - ./systems/core.yaml
  - ./flows/checkout.yaml
```

## Nodes (`nodes:` / `children:`)
Required: `id`, `kind`, `name`.
Optional: `shape`, `external` (`bool`), `l4`, `summary`, `description` (Markdown), `tech` (`[str]`), `tags` (`[str]`), `source` (`[str]`), `docs` (`[path]`), `uses`, `specs`, `children`.

- **`kind` (`E005`):** `actor` (leaf, no children) | `system` (children: `container`) | `container` (children: `component`) | `component` (children: `code`) | `code` (leaf).
- **`shape` (`E006`):** `box` | `person` | `database` | `queue` | `browser` | `cli` | `hex`.
- **`l4` (`E006`):** `auto` | `manual` | `off`.

## Relationships (`uses:` & top-level `relations:`)
- **`uses:`** item required: `to`, `label`. Optional: `protocol`, `tags`, `async` (`bool`), `contract`, `docs`, `specs`.
- **`relations:`** item required: `from`, `to`, `label`. Optional: `id`, `protocol`, `tags`, `async` (`bool`), `contract`, `docs`, `specs`.
- **`contract:`** required: `path`. Optional: `format` (`openapi` | `asyncapi` | `markdown` | `proto` | `graphql`), `summary`.

## Specifications (`specs:` on node, edge, or flow)
Required: `id`, `title`.
Optional: `kind`, `status`, `text`, `criteria` (`[str]`), `scenarios`, `docs` (`[path]`), `spec_ref`.
- **`kind`:** `functional` | `contract` | `invariant` | `nfr` | `security` (defaults to `contract` on edges, `functional` otherwise).
- **`status`:** `draft` | `accepted` | `deprecated` (defaults to `accepted`).
- **`scenarios:`** item: required `name`, `then` (`[str]`); optional `given` (`[str]`), `when` (`str`).
- **`spec_ref:`** required `path` (supports `#section-slug`); optional `line` (`int`), `section` (`str`), `symbol` (`str`).

## Flows (`flows:`)
Required: `id`, `name`.
Optional: `summary`, `tags` (`[str]`), `steps`, `specs`.
- **`steps:`** item: required `from`, `to`, `label`; optional `async` (`bool`), `note` (`str`).

## Compiler & Trace Diagnostic Codes
- `E000`: YAML syntax error or unknown field
- `E001`: Missing imported/doc/contract/`spec_ref` file
- `E002`: Circular `imports:` cycle
- `E003`: Duplicate canonical node, edge, flow, or spec ID
- `E004`: Unresolved target in `uses:`, `relations:`, or `flows:`
- `E005`: Invalid C4 nesting (`kind` hierarchy violation)
- `E006`: Invalid enum value (`kind`, `shape`, `l4`, `theme`, spec `kind`/`status`)
- `W001`: Flow step has no matching `uses:` / `relations:` edge (error in `--strict`)
- `W002`: Spec lacks `text`, `criteria`, `scenarios`, and `spec_ref`
- `T001`: Dangling `@spec <ID>` annotation in scanned code (`--check-traces`)
