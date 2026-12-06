# See4Spec YAML Schema Quick Reference

All YAML objects enforce `deny_unknown_fields` (`E000` on unknown keys). Paths in `imports`, `docs`, `contract.path`, and `spec_ref.path` resolve **relative to the YAML file declaring them**. `source.roots` and `node.source` resolve relative to the workspace root. `source:`, `given:`, `then:`, `criteria:`, `docs:`, `tech:`, and `tags:` MUST be YAML lists (e.g., `source: [src/api.ts]`); scalar strings fail `E000`.

## Entrypoint (`arch/index.yaml`)
```yaml
# yaml-language-server: $schema=./arch.schema.json
version: "1"
project:
  id: app-id
  name: Application Name
  theme:
    default: dark        # dark | light | blueprint
source:
  roots: [src, tests]
  l4_default: auto       # auto | manual | off
imports:
  - ./systems/app.yaml
  - ./flows/main.yaml
```

## Nodes (`nodes:` / nested `children:`)
Required: `id`, `kind`, `name`.
Optional: `shape` (`box` | `person` | `database` | `queue` | `browser` | `cli` | `hex`), `external` (`bool`), `l4` (`auto` | `manual` | `off`), `summary`, `description`, `tech` (`[str]`), `tags` (`[str]`), `source` (`[str]`), `docs` (`[path]`), `uses`, `specs`, `children`.

Hierarchy (`E005`): `actor` (no children) and `system` -> `container` -> `component` -> `code`.

## Edges & Specs & Flows
- **`uses:`** (`to`, `label`, optional `protocol`, `tags` (`[str]`), `async`, `contract`, `docs` (`[path]`), `specs`).
- **`relations:`** (`from`, `to`, `label`, optional `id`, `protocol`, `tags` (`[str]`), `async`, `contract`, `docs` (`[path]`), `specs`).
- **`specs:`** (`id`, `title`, optional `kind` [`functional|contract|invariant|nfr|security`], `status` [`draft|accepted|deprecated`], `text`, `criteria` (`[str]`), `scenarios` [{`name`, `given` (`[str]`), `when`, `then` (`[str]`)}], `docs` (`[path]`), `spec_ref`).
- **`flows:`** (`id`, `name`, optional `summary`, `tags` (`[str]`), `steps` [{`from`, `to`, `label`, `async`, `note`}], `specs`).
