#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ObjectScope {
    Root,
    Project,
    ProjectTheme,
    ProjectThemeTokens,
    Source,
    Node { parent_kind: Option<String> },
    InlineUse,
    Relation,
    Contract,
    Spec,
    Scenario,
    SpecRef,
    Flow,
    FlowStep,
}

#[derive(Debug, Clone, Copy)]
pub struct KeySpec {
    pub name: &'static str,
    pub required: bool,
    pub value_type: &'static str,
    pub detail: &'static str,
    pub doc: &'static str,
    pub snippet: Option<&'static str>,
}

#[derive(Debug, Clone, Copy)]
pub struct EnumSpec {
    pub value: &'static str,
    pub detail: &'static str,
    pub doc: &'static str,
}

pub const ROOT_KEYS: &[KeySpec] = &[
    KeySpec {
        name: "version",
        required: false,
        value_type: "string",
        detail: "Schema version (currently \"1\")",
        doc: "Architecture YAML format version. Recommended value: `\"1\"`.",
        snippet: Some("version: \"${1:1}\""),
    },
    KeySpec {
        name: "project",
        required: false,
        value_type: "object",
        detail: "Project metadata (required in arch/index.yaml)",
        doc: "Defines `id`, `name`, optional `description`, and viewer `theme`.",
        snippet: Some("project:\n  id: ${1:my-system}\n  name: ${2:My System}"),
    },
    KeySpec {
        name: "source",
        required: false,
        value_type: "object",
        detail: "Source roots & L4 extraction defaults",
        doc: "Configures workspace-relative `roots` for Tree-sitter scanning and `l4_default` (`auto | manual | off`).",
        snippet: Some("source:\n  roots: [${1:src}]\n  l4_default: ${2:auto}"),
    },
    KeySpec {
        name: "imports",
        required: false,
        value_type: "[path]",
        detail: "Explicit relative YAML files imported in a DAG",
        doc: "List of relative YAML paths resolved from this file's directory (`E002` rejects cycles).",
        snippet: Some("imports:\n  - ./${1:systems/core.yaml}"),
    },
    KeySpec {
        name: "nodes",
        required: false,
        value_type: "[Node]",
        detail: "Top-level C4 nodes (actors, systems, containers)",
        doc: "C4 model entities declared in this file.",
        snippet: Some("nodes:\n  - id: ${1:service}\n    kind: ${2:container}\n    name: ${3:Service Name}"),
    },
    KeySpec {
        name: "relations",
        required: false,
        value_type: "[Relation]",
        detail: "Top-level relationships between C4 nodes",
        doc: "Explicit cross-cutting `from -> to` relationships.",
        snippet: Some("relations:\n  - from: ${1:source}\n    to: ${2:target}\n    label: ${3:Calls}"),
    },
    KeySpec {
        name: "flows",
        required: false,
        value_type: "[Flow]",
        detail: "End-to-end or cross-cutting animated flows",
        doc: "Ordered request/data journeys checked against topology edges (`W001` in `--strict`).",
        snippet: Some("flows:\n  - id: ${1:main-flow}\n    name: ${2:Main Flow}\n    steps:\n      - from: ${3:source}\n        to: ${4:target}\n        label: ${5:Step}"),
    },
];

pub const PROJECT_KEYS: &[KeySpec] = &[
    KeySpec {
        name: "id",
        required: true,
        value_type: "string",
        detail: "Unique project identifier",
        doc: "Slug identifier for the project (emitted into `CompiledGraph.meta.id`).",
        snippet: Some("id: ${1:my-project}"),
    },
    KeySpec {
        name: "name",
        required: true,
        value_type: "string",
        detail: "Human-readable project name",
        doc: "Displayed as the top-level title in `<arch-viewer>`.",
        snippet: Some("name: ${1:My Project}"),
    },
    KeySpec {
        name: "description",
        required: false,
        value_type: "string",
        detail: "Short project description",
        doc: "Optional summary shown in project metadata.",
        snippet: Some("description: ${1:Description}"),
    },
    KeySpec {
        name: "theme",
        required: false,
        value_type: "object",
        detail: "Default theme & CSS custom tokens",
        doc: "Configures `default` (`dark | light | blueprint`) and optional `tokens`.",
        snippet: Some("theme:\n  default: ${1:dark}"),
    },
];

pub const THEME_KEYS: &[KeySpec] = &[
    KeySpec {
        name: "default",
        required: false,
        value_type: "dark | light | blueprint",
        detail: "Default viewer theme",
        doc: "Initial color theme loaded by `<arch-viewer>`.",
        snippet: Some("default: ${1:dark}"),
    },
    KeySpec {
        name: "tokens",
        required: false,
        value_type: "map<string, string>",
        detail: "CSS custom property overrides",
        doc: "Key/value CSS theme token overrides (e.g. `accent: \"#38bdf8\"`).",
        snippet: Some("tokens:\n  accent: \"${1:#38bdf8}\""),
    },
];

pub const SOURCE_KEYS: &[KeySpec] = &[
    KeySpec {
        name: "roots",
        required: false,
        value_type: "[path]",
        detail: "Workspace-relative code & test directories",
        doc: "Directories scanned by Tree-sitter for `@spec` test traces and `@spec-def` blocks.",
        snippet: Some("roots:\n  - ${1:src}"),
    },
    KeySpec {
        name: "l4_default",
        required: false,
        value_type: "auto | manual | off",
        detail: "Default Level-4 code extraction mode",
        doc: "Controls automatic extraction of exported symbols from component `source:` files.",
        snippet: Some("l4_default: ${1:auto}"),
    },
];

pub const NODE_KEYS: &[KeySpec] = &[
    KeySpec {
        name: "id",
        required: true,
        value_type: "string",
        detail: "Local or dot-qualified node ID",
        doc: "Nested children without `.` automatically inherit `<parent_id>.<child_id>`.",
        snippet: Some("id: ${1:node_id}"),
    },
    KeySpec {
        name: "kind",
        required: true,
        value_type: "actor | system | container | component | code",
        detail: "C4 hierarchy level",
        doc: "Enforces strict C4 containment (`system -> container -> component -> code`, `actor` has no children).",
        snippet: Some("kind: ${1:container}"),
    },
    KeySpec {
        name: "name",
        required: true,
        value_type: "string",
        detail: "Display label on diagram card",
        doc: "Human-readable name shown on C4 cards and breadcrumbs.",
        snippet: Some("name: ${1:Display Name}"),
    },
    KeySpec {
        name: "shape",
        required: false,
        value_type: "box | person | database | queue | browser | cli | hex",
        detail: "Visual shape rendered in canvas",
        doc: "Defaults to `person` for `actor` nodes and `box` otherwise.",
        snippet: Some("shape: ${1:box}"),
    },
    KeySpec {
        name: "external",
        required: false,
        value_type: "bool",
        detail: "Marks node as external dependency",
        doc: "Renders external boundary styling on systems/services outside the codebase.",
        snippet: Some("external: ${1:true}"),
    },
    KeySpec {
        name: "l4",
        required: false,
        value_type: "auto | manual | off",
        detail: "Per-node L4 code extraction mode",
        doc: "Overrides `source.l4_default` for this node.",
        snippet: Some("l4: ${1:auto}"),
    },
    KeySpec {
        name: "summary",
        required: false,
        value_type: "string",
        detail: "Concise card subtitle",
        doc: "One-line summary rendered directly on the node card.",
        snippet: Some("summary: ${1:Short responsibility summary}"),
    },
    KeySpec {
        name: "description",
        required: false,
        value_type: "markdown",
        detail: "Long-form Markdown description",
        doc: "Compiled and sanitized for the node inspector drawer.",
        snippet: Some("description: |\n  ${1:Detailed Markdown description.}"),
    },
    KeySpec {
        name: "tech",
        required: false,
        value_type: "[str]",
        detail: "Technology badges (YAML list)",
        doc: "Must be a YAML list (e.g. `[Rust, HTTP]`). Used in facets and cards.",
        snippet: Some("tech: [${1:Rust}]"),
    },
    KeySpec {
        name: "tags",
        required: false,
        value_type: "[str]",
        detail: "Filterable tags (YAML list)",
        doc: "Must be a YAML list for visualization-layer tag filters.",
        snippet: Some("tags: [${1:core}]"),
    },
    KeySpec {
        name: "source",
        required: false,
        value_type: "[path]",
        detail: "Workspace-relative source paths (YAML list)",
        doc: "Binds this node to files/dirs for `@spec-def` ownership and L4 code extraction.",
        snippet: Some("source:\n  - ${1:src/mod.rs}"),
    },
    KeySpec {
        name: "docs",
        required: false,
        value_type: "[path]",
        detail: "Markdown doc paths relative to this YAML file",
        doc: "Compiled at build time and attached to the node inspector.",
        snippet: Some("docs:\n  - ../${1:docs/adr.md}"),
    },
    KeySpec {
        name: "uses",
        required: false,
        value_type: "[UseEdge]",
        detail: "Outbound relationships from this node",
        doc: "Declares edges to target canonical node IDs, optional protocols, contracts, and specs.",
        snippet: Some("uses:\n  - to: ${1:target}\n    label: ${2:Calls}\n    protocol: ${3:HTTP/JSON}"),
    },
    KeySpec {
        name: "specs",
        required: false,
        value_type: "[Spec]",
        detail: "Executable specs attached to this node",
        doc: "List of functional, contract, invariant, NFR, or security specs.",
        snippet: Some("specs:\n  - id: ${1:SPEC-01}\n    title: ${2:Requirement title}\n    kind: ${3:functional}"),
    },
    KeySpec {
        name: "children",
        required: false,
        value_type: "[Node]",
        detail: "Nested C4 child nodes",
        doc: "Must obey C4 containment (`system -> container -> component -> code`).",
        snippet: Some("children:\n  - id: ${1:child}\n    kind: ${2:component}\n    name: ${3:Child Name}"),
    },
];

pub const INLINE_USE_KEYS: &[KeySpec] = &[
    KeySpec {
        name: "to",
        required: true,
        value_type: "nodeId",
        detail: "Canonical target node ID",
        doc: "Must reference a defined node (`E004` if missing).",
        snippet: Some("to: ${1:target}"),
    },
    KeySpec {
        name: "label",
        required: true,
        value_type: "string",
        detail: "Edge action description",
        doc: "Short verb phrase rendered along the wire.",
        snippet: Some("label: ${1:Sends requests}"),
    },
    KeySpec {
        name: "protocol",
        required: false,
        value_type: "string",
        detail: "Transport or API protocol",
        doc: "For example: `HTTPS`, `HTTP/JSON`, `gRPC`, `SQL`, `Rust API`.",
        snippet: Some("protocol: ${1:HTTP/JSON}"),
    },
    KeySpec {
        name: "tags",
        required: false,
        value_type: "[str]",
        detail: "Edge filter tags (YAML list)",
        doc: "Optional list of tags for visualization filtering.",
        snippet: Some("tags: [${1:sync}]"),
    },
    KeySpec {
        name: "async",
        required: false,
        value_type: "bool",
        detail: "Marks relationship as asynchronous",
        doc: "Renders dashed async wire styling when `true`.",
        snippet: Some("async: ${1:true}"),
    },
    KeySpec {
        name: "contract",
        required: false,
        value_type: "object",
        detail: "Attached API/message schema contract",
        doc: "Links an OpenAPI, AsyncAPI, Proto, GraphQL, or Markdown contract file relative to this YAML.",
        snippet: Some("contract:\n  path: ../${1:contracts/api.yaml}\n  format: ${2:openapi}"),
    },
    KeySpec {
        name: "docs",
        required: false,
        value_type: "[path]",
        detail: "Markdown docs relative to this YAML file",
        doc: "Attached to the edge inspector.",
        snippet: Some("docs:\n  - ../${1:docs/edge.md}"),
    },
    KeySpec {
        name: "specs",
        required: false,
        value_type: "[Spec]",
        detail: "Edge/contract specifications",
        doc: "Defaults spec `kind` to `contract` on edges.",
        snippet: Some("specs:\n  - id: ${1:EDGE-01}\n    title: ${2:Contract requirement}"),
    },
];

pub const RELATION_KEYS: &[KeySpec] = &[
    KeySpec {
        name: "from",
        required: true,
        value_type: "nodeId",
        detail: "Canonical source node ID",
        doc: "Must reference a defined node (`E004` if missing).",
        snippet: Some("from: ${1:source}"),
    },
    KeySpec {
        name: "to",
        required: true,
        value_type: "nodeId",
        detail: "Canonical target node ID",
        doc: "Must reference a defined node (`E004` if missing).",
        snippet: Some("to: ${1:target}"),
    },
    KeySpec {
        name: "label",
        required: true,
        value_type: "string",
        detail: "Edge action description",
        doc: "Short verb phrase rendered along the wire.",
        snippet: Some("label: ${1:Communicates with}"),
    },
    KeySpec {
        name: "id",
        required: false,
        value_type: "string",
        detail: "Explicit canonical edge ID",
        doc: "Optional custom edge identifier.",
        snippet: Some("id: ${1:edge-id}"),
    },
    KeySpec {
        name: "protocol",
        required: false,
        value_type: "string",
        detail: "Transport or API protocol",
        doc: "For example: `HTTPS`, `gRPC`, `Kafka`, `SQL`.",
        snippet: Some("protocol: ${1:HTTP/JSON}"),
    },
    KeySpec {
        name: "tags",
        required: false,
        value_type: "[str]",
        detail: "Edge filter tags (YAML list)",
        doc: "Optional list of tags.",
        snippet: Some("tags: [${1:integration}]"),
    },
    KeySpec {
        name: "async",
        required: false,
        value_type: "bool",
        detail: "Marks relationship as asynchronous",
        doc: "Renders dashed async wire styling when `true`.",
        snippet: Some("async: ${1:true}"),
    },
    KeySpec {
        name: "contract",
        required: false,
        value_type: "object",
        detail: "Attached API/message schema contract",
        doc: "Links an OpenAPI, AsyncAPI, Proto, GraphQL, or Markdown contract file relative to this YAML.",
        snippet: Some("contract:\n  path: ../${1:contracts/api.yaml}\n  format: ${2:openapi}"),
    },
    KeySpec {
        name: "docs",
        required: false,
        value_type: "[path]",
        detail: "Markdown docs relative to this YAML file",
        doc: "Attached to the edge inspector.",
        snippet: Some("docs:\n  - ../${1:docs/edge.md}"),
    },
    KeySpec {
        name: "specs",
        required: false,
        value_type: "[Spec]",
        detail: "Edge/contract specifications",
        doc: "Defaults spec `kind` to `contract`.",
        snippet: Some("specs:\n  - id: ${1:REL-01}\n    title: ${2:Contract requirement}"),
    },
];

pub const CONTRACT_KEYS: &[KeySpec] = &[
    KeySpec {
        name: "path",
        required: true,
        value_type: "path",
        detail: "Contract file path relative to this YAML",
        doc: "Resolved relative to the YAML file declaring this contract (`E001` if missing).",
        snippet: Some("path: ../${1:contracts/api.yaml}"),
    },
    KeySpec {
        name: "format",
        required: false,
        value_type: "openapi | asyncapi | markdown | proto | graphql",
        detail: "Contract parser format",
        doc: "Controls inline endpoint/channel table rendering in `<arch-viewer>`.",
        snippet: Some("format: ${1:openapi}"),
    },
    KeySpec {
        name: "summary",
        required: false,
        value_type: "string",
        detail: "Short contract summary",
        doc: "Displayed in the edge inspector alongside the rendered table.",
        snippet: Some("summary: ${1:API contract}"),
    },
];

pub const SPEC_KEYS: &[KeySpec] = &[
    KeySpec {
        name: "id",
        required: true,
        value_type: "string",
        detail: "Unique specification ID (e.g. PAY-CHG-01)",
        doc: "Used by `@spec <ID>` test annotations and `see4spec context <ID>`.",
        snippet: Some("id: ${1:SPEC-01}"),
    },
    KeySpec {
        name: "title",
        required: true,
        value_type: "string",
        detail: "Concise spec headline",
        doc: "Displayed in viewer cards, traces table, and MCP/LSP hover.",
        snippet: Some("title: ${1:Behavior summary}"),
    },
    KeySpec {
        name: "kind",
        required: false,
        value_type: "functional | contract | invariant | nfr | security",
        detail: "Specification category",
        doc: "Defaults to `contract` on edges and `functional` on nodes/flows.",
        snippet: Some("kind: ${1:functional}"),
    },
    KeySpec {
        name: "status",
        required: false,
        value_type: "draft | accepted | deprecated",
        detail: "Lifecycle status",
        doc: "Defaults to `accepted`. Author unimplemented specs as `draft` until `@spec` tests pass.",
        snippet: Some("status: ${1:draft}"),
    },
    KeySpec {
        name: "text",
        required: false,
        value_type: "string",
        detail: "Narrative requirement statement",
        doc: "Concise prose requirement (leave blank when hydrating from `spec_ref`).",
        snippet: Some("text: ${1:System guarantees...}"),
    },
    KeySpec {
        name: "criteria",
        required: false,
        value_type: "[str]",
        detail: "Acceptance criteria bullets (YAML list)",
        doc: "List of testable invariants or assertions (`W002` warns if no content field is set).",
        snippet: Some("criteria:\n  - ${1:Returns expected output}"),
    },
    KeySpec {
        name: "scenarios",
        required: false,
        value_type: "[Scenario]",
        detail: "Gherkin Given/When/Then scenarios",
        doc: "Structured executable scenarios whose `then` items drive `@spec` tests.",
        snippet: Some("scenarios:\n  - name: ${1:Happy path}\n    when: ${2:action occurs}\n    then:\n      - ${3:observable outcome}"),
    },
    KeySpec {
        name: "docs",
        required: false,
        value_type: "[path]",
        detail: "Markdown doc paths relative to this YAML",
        doc: "Links supporting design docs or ADRs to this spec.",
        snippet: Some("docs:\n  - ../${1:docs/spec-notes.md}"),
    },
    KeySpec {
        name: "spec_ref",
        required: false,
        value_type: "object",
        detail: "External OpenSpec Markdown / source reference",
        doc: "Points `path` (supports `#section-slug`) to hydrate narrative, criteria, and scenarios automatically.",
        snippet: Some("spec_ref:\n  path: ../${1:specs/feature.md#section}"),
    },
];

pub const SCENARIO_KEYS: &[KeySpec] = &[
    KeySpec {
        name: "name",
        required: true,
        value_type: "string",
        detail: "Scenario title",
        doc: "Descriptive name of the behavior being tested.",
        snippet: Some("name: ${1:Scenario name}"),
    },
    KeySpec {
        name: "given",
        required: false,
        value_type: "[str]",
        detail: "Preconditions (YAML list)",
        doc: "Must be a YAML list of setup preconditions.",
        snippet: Some("given:\n  - ${1:Initial precondition}"),
    },
    KeySpec {
        name: "when",
        required: false,
        value_type: "string",
        detail: "Triggering action or event",
        doc: "Single scalar string describing what invokes the behavior.",
        snippet: Some("when: ${1:Action occurs}"),
    },
    KeySpec {
        name: "then",
        required: true,
        value_type: "[str]",
        detail: "Observable outcomes (YAML list)",
        doc: "Must be a YAML list of testable assertions.",
        snippet: Some("then:\n  - ${1:Expected assertion}"),
    },
];

pub const SPEC_REF_KEYS: &[KeySpec] = &[
    KeySpec {
        name: "path",
        required: true,
        value_type: "path",
        detail: "Markdown/file path relative to this YAML (supports #slug)",
        doc: "Path to an OpenSpec Markdown file (e.g. `../specs/diff-contract.md#visual-pr-diff`).",
        snippet: Some("path: ../${1:specs/feature.md#section}"),
    },
    KeySpec {
        name: "section",
        required: false,
        value_type: "string",
        detail: "Markdown heading or slug override",
        doc: "Overrides any `#slug` fragment on `path` when extracting a Markdown section.",
        snippet: Some("section: ${1:section-slug}"),
    },
    KeySpec {
        name: "line",
        required: false,
        value_type: "integer",
        detail: "1-based target line number",
        doc: "Optional line number used for IDE jump-to-definition.",
        snippet: Some("line: ${1:1}"),
    },
    KeySpec {
        name: "symbol",
        required: false,
        value_type: "string",
        detail: "Associated code symbol name",
        doc: "Optional symbol name linked to this spec reference.",
        snippet: Some("symbol: ${1:symbol_name}"),
    },
];

pub const FLOW_KEYS: &[KeySpec] = &[
    KeySpec {
        name: "id",
        required: true,
        value_type: "string",
        detail: "Unique flow ID",
        doc: "Canonical identifier (must be unique across all flows, `E003`).",
        snippet: Some("id: ${1:flow-id}"),
    },
    KeySpec {
        name: "name",
        required: true,
        value_type: "string",
        detail: "Human-readable flow name",
        doc: "Shown in the `<arch-viewer>` flow selector.",
        snippet: Some("name: ${1:Flow Name}"),
    },
    KeySpec {
        name: "summary",
        required: false,
        value_type: "string",
        detail: "Short flow summary",
        doc: "Explains the end-to-end journey.",
        snippet: Some("summary: ${1:End-to-end journey}"),
    },
    KeySpec {
        name: "tags",
        required: false,
        value_type: "[str]",
        detail: "Filterable tags (YAML list)",
        doc: "Must be a YAML list.",
        snippet: Some("tags: [${1:e2e}]"),
    },
    KeySpec {
        name: "steps",
        required: false,
        value_type: "[FlowStep]",
        detail: "Ordered sequence of steps",
        doc: "Each step references defined nodes `from -> to` backed by a topology edge (`W001`).",
        snippet: Some("steps:\n  - from: ${1:source}\n    to: ${2:target}\n    label: ${3:Step label}"),
    },
    KeySpec {
        name: "specs",
        required: false,
        value_type: "[Spec]",
        detail: "End-to-end flow specifications",
        doc: "Verifiable specs targeting this flow.",
        snippet: Some("specs:\n  - id: ${1:FLOW-01}\n    title: ${2:End-to-end guarantee}"),
    },
];

pub const FLOW_STEP_KEYS: &[KeySpec] = &[
    KeySpec {
        name: "from",
        required: true,
        value_type: "nodeId",
        detail: "Source node ID for this step",
        doc: "Must resolve to a defined node (`E004`).",
        snippet: Some("from: ${1:source}"),
    },
    KeySpec {
        name: "to",
        required: true,
        value_type: "nodeId",
        detail: "Target node ID for this step",
        doc: "Must resolve to a defined node (`E004`) and match a declared `uses:` / `relations:` edge (`W001` in `--strict`).",
        snippet: Some("to: ${1:target}"),
    },
    KeySpec {
        name: "label",
        required: true,
        value_type: "string",
        detail: "Step action label",
        doc: "Shown during flow playback.",
        snippet: Some("label: ${1:Step description}"),
    },
    KeySpec {
        name: "async",
        required: false,
        value_type: "bool",
        detail: "Marks step as asynchronous",
        doc: "Optional boolean flag.",
        snippet: Some("async: ${1:true}"),
    },
    KeySpec {
        name: "note",
        required: false,
        value_type: "string",
        detail: "Explanatory annotation for this step",
        doc: "Additional step context rendered in the flow player.",
        snippet: Some("note: ${1:Detail note}"),
    },
];

pub const ALL_NODE_KINDS: &[EnumSpec] = &[
    EnumSpec {
        value: "actor",
        detail: "C4 L1 Actor (human or AI agent)",
        doc: "Leaf entity representing a user or external agent (cannot have `children:`).",
    },
    EnumSpec {
        value: "system",
        detail: "C4 L1 System (top-level boundary)",
        doc: "Software system that may contain `container` children.",
    },
    EnumSpec {
        value: "container",
        detail: "C4 L2 Container (runtime/deployable/store)",
        doc: "Separately runnable unit or data store; may contain `component` children.",
    },
    EnumSpec {
        value: "component",
        detail: "C4 L3 Component (module inside a container)",
        doc: "Cohesive module or crate; may contain `code` children or auto-extracted L4 nodes.",
    },
    EnumSpec {
        value: "code",
        detail: "C4 L4 Code element (function/type/class)",
        doc: "Lowest C4 level (leaf node, cannot have children).",
    },
];

pub const ONLY_CONTAINER: &[EnumSpec] = &[ALL_NODE_KINDS[2]];
pub const ONLY_COMPONENT: &[EnumSpec] = &[ALL_NODE_KINDS[3]];
pub const ONLY_CODE: &[EnumSpec] = &[ALL_NODE_KINDS[4]];

pub const SPEC_KINDS: &[EnumSpec] = &[
    EnumSpec {
        value: "functional",
        detail: "Functional behavioral spec",
        doc: "Default on nodes and flows; verifies user/domain behavior.",
    },
    EnumSpec {
        value: "contract",
        detail: "Boundary / API / schema contract",
        doc: "Default on edges (`uses:` / `relations:`); verifies interface compatibility.",
    },
    EnumSpec {
        value: "invariant",
        detail: "Always-true system invariant",
        doc: "Safety or structural property that must hold unconditionally.",
    },
    EnumSpec {
        value: "nfr",
        detail: "Non-functional requirement",
        doc: "Latency, throughput, memory, size, or operational constraint.",
    },
    EnumSpec {
        value: "security",
        detail: "Security / sanitization / auth control",
        doc: "Threat-model, auth, XSS, or isolation guarantee.",
    },
];

pub const SPEC_STATUSES: &[EnumSpec] = &[
    EnumSpec {
        value: "draft",
        detail: "Work in progress (unimplemented)",
        doc: "Authored before implementation; promote to `accepted` once `@spec` tests pass.",
    },
    EnumSpec {
        value: "accepted",
        detail: "Active agreed specification (default)",
        doc: "Expected to remain verified by `@spec` tests.",
    },
    EnumSpec {
        value: "deprecated",
        detail: "Retired specification",
        doc: "Kept temporarily for transition; scheduled for removal.",
    },
];

pub const NODE_SHAPES: &[EnumSpec] = &[
    EnumSpec {
        value: "box",
        detail: "Standard rectangular service card",
        doc: "Default shape for systems, containers, components, and code.",
    },
    EnumSpec {
        value: "person",
        detail: "Actor stick-figure badge card",
        doc: "Default shape for `kind: actor`.",
    },
    EnumSpec {
        value: "database",
        detail: "Cylinder storage card",
        doc: "Use for SQL/NoSQL databases, caches, and ledgers.",
    },
    EnumSpec {
        value: "queue",
        detail: "Broker / queue card",
        doc: "Use for Kafka, SQS, RabbitMQ, or event buses.",
    },
    EnumSpec {
        value: "browser",
        detail: "Web frontend / SPA / Web Component card",
        doc: "Use for browser-executed UI containers and components.",
    },
    EnumSpec {
        value: "cli",
        detail: "Command-line / runner card",
        doc: "Use for terminal CLIs and CI runners.",
    },
    EnumSpec {
        value: "hex",
        detail: "Hexagonal adapter / daemon / agent card",
        doc: "Use for LSP/MCP servers, gateways, or coding agents.",
    },
];

pub const L4_MODES: &[EnumSpec] = &[
    EnumSpec {
        value: "auto",
        detail: "Auto-extract L4 symbols via Tree-sitter",
        doc: "Automatically populates `code` child nodes from exported types/functions in `source:`.",
    },
    EnumSpec {
        value: "manual",
        detail: "Manual YAML code children only",
        doc: "Disables automatic Tree-sitter L4 extraction for this scope.",
    },
    EnumSpec {
        value: "off",
        detail: "Hide Level 4 drill-down",
        doc: "Stops C4 drill-down at Level 3 Component.",
    },
];

pub const THEMES: &[EnumSpec] = &[
    EnumSpec {
        value: "dark",
        detail: "Dark slate canvas theme (default)",
        doc: "High-contrast dark theme.",
    },
    EnumSpec {
        value: "light",
        detail: "Light paper canvas theme",
        doc: "Clean light background suited for embedded docs.",
    },
    EnumSpec {
        value: "blueprint",
        detail: "Technical CAD blueprint theme",
        doc: "Blueprint grid and cyan linework aesthetic.",
    },
];

pub const CONTRACT_FORMATS: &[EnumSpec] = &[
    EnumSpec {
        value: "openapi",
        detail: "OpenAPI 3.x YAML/JSON",
        doc: "Renders HTTP method/endpoint summary tables in the viewer.",
    },
    EnumSpec {
        value: "asyncapi",
        detail: "AsyncAPI 2.x/3.x YAML/JSON",
        doc: "Renders channel & publish/subscribe operation tables.",
    },
    EnumSpec {
        value: "markdown",
        detail: "Markdown interface spec",
        doc: "Compiles and sanitizes Markdown contract documentation.",
    },
    EnumSpec {
        value: "proto",
        detail: "Protocol Buffers (.proto)",
        doc: "Renders sanitized Protobuf contract preview.",
    },
    EnumSpec {
        value: "graphql",
        detail: "GraphQL SDL (.graphql)",
        doc: "Renders sanitized GraphQL schema preview.",
    },
];

pub const BOOLEANS: &[EnumSpec] = &[
    EnumSpec {
        value: "true",
        detail: "Enable flag",
        doc: "Boolean true.",
    },
    EnumSpec {
        value: "false",
        detail: "Disable flag",
        doc: "Boolean false.",
    },
];

pub fn keys_for_scope(scope: &ObjectScope) -> &'static [KeySpec] {
    match scope {
        ObjectScope::Root => ROOT_KEYS,
        ObjectScope::Project => PROJECT_KEYS,
        ObjectScope::ProjectTheme => THEME_KEYS,
        ObjectScope::ProjectThemeTokens => &[],
        ObjectScope::Source => SOURCE_KEYS,
        ObjectScope::Node { .. } => NODE_KEYS,
        ObjectScope::InlineUse => INLINE_USE_KEYS,
        ObjectScope::Relation => RELATION_KEYS,
        ObjectScope::Contract => CONTRACT_KEYS,
        ObjectScope::Spec => SPEC_KEYS,
        ObjectScope::Scenario => SCENARIO_KEYS,
        ObjectScope::SpecRef => SPEC_REF_KEYS,
        ObjectScope::Flow => FLOW_KEYS,
        ObjectScope::FlowStep => FLOW_STEP_KEYS,
    }
}

pub fn allowed_child_kinds(parent_kind: Option<&str>) -> &'static [EnumSpec] {
    match parent_kind.map(|s| s.trim().to_ascii_lowercase()).as_deref() {
        None => ALL_NODE_KINDS,
        Some("system") => ONLY_CONTAINER,
        Some("container") => ONLY_COMPONENT,
        Some("component") => ONLY_CODE,
        Some("actor" | "code") => &[],
        Some(_) => ALL_NODE_KINDS,
    }
}

pub fn find_key_spec(scope: &ObjectScope, key: &str) -> Option<&'static KeySpec> {
    keys_for_scope(scope).iter().find(|k| k.name == key)
}

pub fn find_enum_spec(scope: &ObjectScope, key: &str, value: &str) -> Option<&'static EnumSpec> {
    let trimmed = value.trim();
    let list: &'static [EnumSpec] = match (scope, key) {
        (ObjectScope::Spec, "kind") => SPEC_KINDS,
        (ObjectScope::Node { .. }, "kind") => ALL_NODE_KINDS,
        (ObjectScope::Spec, "status") => SPEC_STATUSES,
        (ObjectScope::Node { .. }, "shape") => NODE_SHAPES,
        (_, "l4" | "l4_default") => L4_MODES,
        (ObjectScope::Contract, "format") => CONTRACT_FORMATS,
        (ObjectScope::ProjectTheme, "default") => THEMES,
        (_, "external" | "async") => BOOLEANS,
        _ => return None,
    };
    list.iter().find(|e| e.value.eq_ignore_ascii_case(trimmed))
}

pub fn edit_distance(a: &str, b: &str) -> usize {
    let a_bytes = a.as_bytes();
    let b_bytes = b.as_bytes();
    let mut dp: Vec<usize> = (0..=b_bytes.len()).collect();
    for (i, &ca) in a_bytes.iter().enumerate() {
        let mut prev = dp[0];
        dp[0] = i + 1;
        for (j, &cb) in b_bytes.iter().enumerate() {
            let tmp = dp[j + 1];
            dp[j + 1] = if ca == cb {
                prev
            } else {
                1 + prev.min(dp[j]).min(dp[j + 1])
            };
            prev = tmp;
        }
    }
    dp[b_bytes.len()]
}

pub fn closest_matches<'a>(
    needle: &str,
    candidates: impl IntoIterator<Item = &'a str>,
    max_dist: usize,
    limit: usize,
) -> Vec<&'a str> {
    let lower_needle = needle.to_ascii_lowercase();
    let mut scored: Vec<(usize, &'a str)> = candidates
        .into_iter()
        .filter_map(|cand| {
            let lower_cand = cand.to_ascii_lowercase();
            let dist = edit_distance(&lower_needle, &lower_cand);
            if dist <= max_dist || lower_cand.contains(&lower_needle) {
                let rank = if lower_cand == lower_needle {
                    0
                } else if lower_cand.starts_with(&lower_needle) {
                    1
                } else {
                    dist + 2
                };
                Some((rank, cand))
            } else {
                None
            }
        })
        .collect();
    scored.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(b.1)));
    scored.into_iter().take(limit).map(|(_, c)| c).collect()
}
