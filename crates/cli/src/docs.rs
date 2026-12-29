use clap::{ArgAction, Command};
use see4spec_core::validate::{DiagnosticDoc, DIAGNOSTIC_DOCS};
use see4spec_lsp::schema_meta::{
    EnumSpec, KeySpec, ALL_NODE_KINDS, CONTRACT_FORMATS, CONTRACT_KEYS, FLOW_KEYS,
    FLOW_STEP_KEYS, INLINE_USE_KEYS, L4_MODES, NODE_KEYS, NODE_SHAPES, PROJECT_KEYS,
    RELATION_KEYS, ROOT_KEYS, SCENARIO_KEYS, SOURCE_KEYS, SPEC_KINDS, SPEC_KEYS, SPEC_REF_KEYS,
    SPEC_STATUSES, THEMES, THEME_KEYS,
};
use see4spec_mcp::{resource_templates, tool_definitions};
use serde::Serialize;
use serde_json::Value;
use std::fmt::Write as _;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReferenceDoc {
    pub cli: CliDoc,
    pub yaml_schema: Vec<SchemaSectionDoc>,
    pub yaml_enums: Vec<SchemaEnumDoc>,
    pub diagnostics: &'static [DiagnosticDoc],
    pub mcp: McpDoc,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CliDoc {
    pub name: String,
    pub version: Option<String>,
    pub about: Option<String>,
    pub long_about: Option<String>,
    pub commands: Vec<CommandDoc>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandDoc {
    pub name: String,
    pub usage: String,
    pub about: Option<String>,
    pub long_about: Option<String>,
    pub examples: Option<String>,
    pub args: Vec<ArgDoc>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ArgDoc {
    pub id: String,
    pub positional: bool,
    pub short: Option<String>,
    pub long: Option<String>,
    pub value_name: Option<String>,
    pub help: Option<String>,
    pub long_help: Option<String>,
    pub required: bool,
    pub multiple: bool,
    pub takes_value: bool,
    pub default_values: Vec<String>,
    pub possible_values: Vec<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SchemaSectionDoc {
    pub id: &'static str,
    pub title: &'static str,
    pub description: &'static str,
    pub keys: Vec<SchemaKeyDoc>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SchemaKeyDoc {
    pub name: &'static str,
    pub required: bool,
    pub value_type: &'static str,
    pub detail: &'static str,
    pub doc: &'static str,
    pub snippet: Option<&'static str>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SchemaEnumDoc {
    pub id: &'static str,
    pub title: &'static str,
    pub values: Vec<EnumValueDoc>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EnumValueDoc {
    pub value: &'static str,
    pub detail: &'static str,
    pub doc: &'static str,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct McpDoc {
    pub tools: Value,
    pub resources: Value,
}

fn clean_examples(raw: Option<String>) -> Option<String> {
    let raw = raw?;
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let body = trimmed
        .strip_prefix("Examples:")
        .map(str::trim_start)
        .unwrap_or(trimmed);

    let dedented: Vec<&str> = body
        .lines()
        .map(|line| line.strip_prefix("  ").unwrap_or(line))
        .collect();
    let out = dedented.join("\n").trim().to_string();
    if out.is_empty() {
        None
    } else {
        Some(out)
    }
}

fn extract_command(sub: &Command) -> CommandDoc {
    let name = sub.get_name().to_string();
    let mut clone = sub.clone();
    clone.set_bin_name(format!("see4spec {name}"));
    let raw_usage = clone.render_usage().to_string();
    let usage = raw_usage
        .trim()
        .strip_prefix("Usage: ")
        .unwrap_or(raw_usage.trim())
        .to_string();

    let about = sub.get_about().map(|s| s.to_string());
    let long_about = sub
        .get_long_about()
        .map(|s| s.to_string())
        .or_else(|| about.clone());
    let examples = clean_examples(sub.get_after_long_help().map(|s| s.to_string()));

    let mut args = Vec::new();
    for arg in sub.get_arguments() {
        let id = arg.get_id().as_str();
        if matches!(id, "help" | "version") {
            continue;
        }
        let help = arg.get_help().map(|s| s.to_string());
        let long_help = arg
            .get_long_help()
            .map(|s| s.to_string())
            .or_else(|| help.clone());
        let value_name = arg
            .get_value_names()
            .and_then(|vals| vals.first().map(|v| v.to_string()));
        let default_values: Vec<String> = arg
            .get_default_values()
            .iter()
            .map(|v| v.to_string_lossy().into_owned())
            .collect();
        let possible_values: Vec<String> = arg
            .get_possible_values()
            .into_iter()
            .filter(|pv| !pv.is_hide_set())
            .map(|pv| pv.get_name().to_string())
            .collect();

        args.push(ArgDoc {
            id: id.to_string(),
            positional: arg.is_positional(),
            short: arg.get_short().map(|c| format!("-{c}")),
            long: arg.get_long().map(|l| format!("--{l}")),
            value_name,
            help,
            long_help,
            required: arg.is_required_set(),
            multiple: matches!(arg.get_action(), ArgAction::Append),
            takes_value: arg.get_action().takes_values(),
            default_values,
            possible_values,
        });
    }

    CommandDoc {
        name,
        usage,
        about,
        long_about,
        examples,
        args,
    }
}

fn map_keys(keys: &[KeySpec]) -> Vec<SchemaKeyDoc> {
    keys.iter()
        .map(|k| SchemaKeyDoc {
            name: k.name,
            required: k.required,
            value_type: k.value_type,
            detail: k.detail,
            doc: k.doc,
            snippet: k.snippet,
        })
        .collect()
}

fn map_enums(values: &[EnumSpec]) -> Vec<EnumValueDoc> {
    values
        .iter()
        .map(|e| EnumValueDoc {
            value: e.value,
            detail: e.detail,
            doc: e.doc,
        })
        .collect()
}

/// @spec-def CLI-DOCS-01: Generate CLI, YAML schema, diagnostic, and MCP reference docs from Rust metadata
/// KIND: functional
/// WHEN `see4spec docs` inspects `clap`, `schema_meta`, `DIAGNOSTIC_DOCS`, and `see4spec_mcp`
/// THEN Emits synchronized JSON and Markdown reference documentation for all commands, schema keys, diagnostics, and MCP tools
pub fn build_reference_doc(root_cmd: &Command) -> ReferenceDoc {
    let mut commands = Vec::new();
    for sub in root_cmd.get_subcommands() {
        if sub.get_name() == "help" {
            continue;
        }
        commands.push(extract_command(sub));
    }

    let yaml_schema = vec![
        SchemaSectionDoc {
            id: "root",
            title: "Root file (arch/index.yaml)",
            description: "Top-level keys accepted in `arch/index.yaml` and any imported YAML file.",
            keys: map_keys(ROOT_KEYS),
        },
        SchemaSectionDoc {
            id: "project",
            title: "project",
            description: "Project identity and default viewer appearance (required in `arch/index.yaml`).",
            keys: map_keys(PROJECT_KEYS),
        },
        SchemaSectionDoc {
            id: "project-theme",
            title: "project.theme",
            description: "Viewer default theme and CSS custom property overrides.",
            keys: map_keys(THEME_KEYS),
        },
        SchemaSectionDoc {
            id: "source",
            title: "source",
            description: "Workspace source roots scanned by Tree-sitter and default Level 4 extraction mode.",
            keys: map_keys(SOURCE_KEYS),
        },
        SchemaSectionDoc {
            id: "nodes",
            title: "nodes[]",
            description: "C4 entities (`actor`, `system`, `container`, `component`, `code`) and their nested children.",
            keys: map_keys(NODE_KEYS),
        },
        SchemaSectionDoc {
            id: "uses",
            title: "nodes[].uses[]",
            description: "Inline outbound relationships declared directly on a source node.",
            keys: map_keys(INLINE_USE_KEYS),
        },
        SchemaSectionDoc {
            id: "relations",
            title: "relations[]",
            description: "Top-level explicit `from -> to` relationships between any two canonical node IDs.",
            keys: map_keys(RELATION_KEYS),
        },
        SchemaSectionDoc {
            id: "contract",
            title: "contract",
            description: "Edge API or message contract reference compiled into sanitized endpoint tables.",
            keys: map_keys(CONTRACT_KEYS),
        },
        SchemaSectionDoc {
            id: "specs",
            title: "specs[]",
            description: "Executable requirements attached to nodes, relationships, or flows.",
            keys: map_keys(SPEC_KEYS),
        },
        SchemaSectionDoc {
            id: "scenarios",
            title: "specs[].scenarios[]",
            description: "Given/When/Then behavioral scenarios.",
            keys: map_keys(SCENARIO_KEYS),
        },
        SchemaSectionDoc {
            id: "spec-ref",
            title: "specs[].spec_ref",
            description: "Reference to an OpenSpec Markdown heading (`path#slug`) or source location.",
            keys: map_keys(SPEC_REF_KEYS),
        },
        SchemaSectionDoc {
            id: "flows",
            title: "flows[]",
            description: "End-to-end or cross-cutting animated journeys across architecture nodes.",
            keys: map_keys(FLOW_KEYS),
        },
        SchemaSectionDoc {
            id: "flow-steps",
            title: "flows[].steps[]",
            description: "Individual ordered transitions rendered by the viewer flow player.",
            keys: map_keys(FLOW_STEP_KEYS),
        },
    ];

    let yaml_enums = vec![
        SchemaEnumDoc {
            id: "node-kind",
            title: "node.kind",
            values: map_enums(ALL_NODE_KINDS),
        },
        SchemaEnumDoc {
            id: "node-shape",
            title: "node.shape",
            values: map_enums(NODE_SHAPES),
        },
        SchemaEnumDoc {
            id: "l4-mode",
            title: "l4 / source.l4_default",
            values: map_enums(L4_MODES),
        },
        SchemaEnumDoc {
            id: "spec-kind",
            title: "spec.kind",
            values: map_enums(SPEC_KINDS),
        },
        SchemaEnumDoc {
            id: "spec-status",
            title: "spec.status",
            values: map_enums(SPEC_STATUSES),
        },
        SchemaEnumDoc {
            id: "contract-format",
            title: "contract.format",
            values: map_enums(CONTRACT_FORMATS),
        },
        SchemaEnumDoc {
            id: "theme-default",
            title: "project.theme.default",
            values: map_enums(THEMES),
        },
    ];

    ReferenceDoc {
        cli: CliDoc {
            name: root_cmd.get_name().to_string(),
            version: root_cmd.get_version().map(|v| v.to_string()),
            about: root_cmd.get_about().map(|s| s.to_string()),
            long_about: root_cmd.get_long_about().map(|s| s.to_string()),
            commands,
        },
        yaml_schema,
        yaml_enums,
        diagnostics: DIAGNOSTIC_DOCS,
        mcp: McpDoc {
            tools: tool_definitions(),
            resources: resource_templates(),
        },
    }
}

pub fn render_reference_markdown(doc: &ReferenceDoc) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "# {} Reference\n", doc.cli.name);
    if let Some(long) = doc.cli.long_about.as_deref().or(doc.cli.about.as_deref()) {
        let _ = writeln!(out, "{long}\n");
    }

    let _ = writeln!(out, "## CLI Commands\n");
    for cmd in &doc.cli.commands {
        let _ = writeln!(out, "### `see4spec {}`\n", cmd.name);
        let _ = writeln!(out, "```bash\n{}\n```\n", cmd.usage);
        if let Some(desc) = cmd.long_about.as_deref().or(cmd.about.as_deref()) {
            let _ = writeln!(out, "{desc}\n");
        }
        if !cmd.args.is_empty() {
            let _ = writeln!(out, "| Argument / Flag | Default | Description |");
            let _ = writeln!(out, "|---|---|---|");
            for arg in &cmd.args {
                let label = if arg.positional {
                    format!("`<{}>`", arg.value_name.as_deref().unwrap_or(&arg.id))
                } else {
                    let mut parts = Vec::new();
                    if let Some(s) = &arg.short {
                        parts.push(s.clone());
                    }
                    if let Some(l) = &arg.long {
                        if arg.takes_value {
                            parts.push(format!(
                                "{l} <{}>",
                                arg.value_name.as_deref().unwrap_or("VALUE")
                            ));
                        } else {
                            parts.push(l.clone());
                        }
                    }
                    format!("`{}`", parts.join(", "))
                };
                let def = if arg.default_values.is_empty() {
                    if arg.required {
                        "required".to_string()
                    } else {
                        "—".to_string()
                    }
                } else {
                    format!("`{}`", arg.default_values.join(", "))
                };
                let desc = arg
                    .long_help
                    .as_deref()
                    .or(arg.help.as_deref())
                    .unwrap_or("")
                    .replace('\n', " ");
                let _ = writeln!(out, "| {label} | {def} | {desc} |");
            }
            let _ = writeln!(out);
        }
        if let Some(ex) = &cmd.examples {
            let _ = writeln!(out, "**Examples:**\n\n```bash\n{ex}\n```\n");
        }
    }

    let _ = writeln!(out, "## YAML Authoring Schema\n");
    for sec in &doc.yaml_schema {
        let _ = writeln!(out, "### `{}`\n\n{}\n", sec.title, sec.description);
        let _ = writeln!(out, "| Key | Type | Required | Description |");
        let _ = writeln!(out, "|---|---|---|---|");
        for k in &sec.keys {
            let req = if k.required { "yes" } else { "no" };
            let _ = writeln!(
                out,
                "| `{}` | `{}` | {} | {} |",
                k.name,
                k.value_type,
                req,
                k.doc.replace('\n', " ")
            );
        }
        let _ = writeln!(out);
    }

    let _ = writeln!(out, "## YAML Enums\n");
    for en in &doc.yaml_enums {
        let _ = writeln!(out, "### `{}`\n", en.title);
        let _ = writeln!(out, "| Value | Description |");
        let _ = writeln!(out, "|---|---|");
        for v in &en.values {
            let _ = writeln!(out, "| `{}` | {} |", v.value, v.doc.replace('\n', " "));
        }
        let _ = writeln!(out);
    }

    let _ = writeln!(out, "## Diagnostics\n");
    let _ = writeln!(out, "| Code | Severity | Meaning | Remediation |");
    let _ = writeln!(out, "|---|---|---|---|");
    for d in doc.diagnostics {
        let _ = writeln!(
            out,
            "| `{}` | {} | **{}** — {} | {} |",
            d.code, d.severity, d.title, d.summary, d.remediation
        );
    }
    let _ = writeln!(out);

    let _ = writeln!(out, "## MCP Tools\n");
    if let Some(tools) = doc.mcp.tools.as_array() {
        for t in tools {
            let name = t.get("name").and_then(|v| v.as_str()).unwrap_or("");
            let desc = t.get("description").and_then(|v| v.as_str()).unwrap_or("");
            let _ = writeln!(out, "- **`{name}`**: {desc}");
        }
    }
    let _ = writeln!(out);

    let _ = writeln!(out, "## MCP Resources\n");
    if let Some(resources) = doc.mcp.resources.as_array() {
        let _ = writeln!(out, "| URI | Name | MIME Type | Description |");
        let _ = writeln!(out, "|---|---|---|---|");
        for r in resources {
            let uri = r.get("uri").and_then(|v| v.as_str()).unwrap_or("");
            let name = r.get("name").and_then(|v| v.as_str()).unwrap_or("");
            let mime = r.get("mimeType").and_then(|v| v.as_str()).unwrap_or("");
            let desc = r.get("description").and_then(|v| v.as_str()).unwrap_or("");
            let _ = writeln!(out, "| `{uri}` | {name} | `{mime}` | {desc} |");
        }
    }
    out
}
