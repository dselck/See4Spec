use schemars::{schema_for, JsonSchema};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ArchSchemaDocument {
    /// Schema format version (currently "1")
    #[serde(default)]
    pub version: Option<String>,
    /// Project metadata (required in the root arch/index.yaml file)
    #[serde(default)]
    pub project: Option<ProjectSchema>,
    /// Source root configuration for code and test traceability
    #[serde(default)]
    pub source: Option<SourceSchema>,
    /// Explicit relative YAML files imported by this file
    #[serde(default)]
    pub imports: Vec<String>,
    /// Top-level C4 nodes (actors, systems, or containers)
    #[serde(default)]
    pub nodes: Vec<NodeSchema>,
    /// Top-level relationships between nodes
    #[serde(default)]
    pub relations: Vec<RelationSchema>,
    /// End-to-end or cross-cutting flows
    #[serde(default)]
    pub flows: Vec<FlowSchema>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProjectSchema {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub theme: Option<ThemeSchema>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ThemeSchema {
    #[serde(default)]
    pub default: Option<String>,
    #[serde(default)]
    pub tokens: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SourceSchema {
    #[serde(default)]
    pub roots: Vec<String>,
    /// Default Level 4 code extraction mode for L3 components: auto | manual | off
    #[serde(default)]
    pub l4_default: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NodeSchema {
    pub id: String,
    pub kind: NodeKindSchema,
    #[serde(default)]
    pub shape: Option<NodeShapeSchema>,
    #[serde(default)]
    pub external: Option<bool>,
    /// Optional override for Level 4 extraction on components: auto | manual | off
    #[serde(default)]
    pub l4: Option<String>,
    pub name: String,
    #[serde(default)]
    pub summary: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub tech: Vec<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub source: Vec<String>,
    #[serde(default)]
    pub docs: Vec<String>,
    #[serde(default)]
    pub uses: Vec<InlineUseSchema>,
    #[serde(default)]
    pub specs: Vec<SpecSchema>,
    #[serde(default)]
    pub children: Vec<NodeSchema>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum NodeKindSchema {
    Actor,
    System,
    Container,
    Component,
    Code,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum NodeShapeSchema {
    Box,
    Person,
    Database,
    Queue,
    Browser,
    Cli,
    Hex,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct InlineUseSchema {
    pub to: String,
    pub label: String,
    #[serde(default)]
    pub protocol: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub r#async: Option<bool>,
    #[serde(default)]
    pub contract: Option<ContractRefSchema>,
    #[serde(default)]
    pub docs: Vec<String>,
    #[serde(default)]
    pub specs: Vec<SpecSchema>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RelationSchema {
    #[serde(default)]
    pub id: Option<String>,
    pub from: String,
    pub to: String,
    pub label: String,
    #[serde(default)]
    pub protocol: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub r#async: Option<bool>,
    #[serde(default)]
    pub contract: Option<ContractRefSchema>,
    #[serde(default)]
    pub docs: Vec<String>,
    #[serde(default)]
    pub specs: Vec<SpecSchema>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ContractRefSchema {
    pub path: String,
    #[serde(default)]
    pub format: Option<String>,
    #[serde(default)]
    pub summary: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SpecSchema {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub criteria: Vec<String>,
    #[serde(default)]
    pub scenarios: Vec<ScenarioSchema>,
    #[serde(default)]
    pub docs: Vec<String>,
    #[serde(default)]
    pub spec_ref: Option<SpecRefSchema>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SpecRefSchema {
    pub path: String,
    #[serde(default)]
    pub line: Option<usize>,
    #[serde(default)]
    pub section: Option<String>,
    #[serde(default)]
    pub symbol: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ScenarioSchema {
    pub name: String,
    #[serde(default)]
    pub given: Vec<String>,
    #[serde(default)]
    pub when: Option<String>,
    #[serde(default)]
    pub then: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FlowSchema {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub summary: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub steps: Vec<FlowStepSchema>,
    #[serde(default)]
    pub specs: Vec<SpecSchema>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FlowStepSchema {
    pub from: String,
    pub to: String,
    pub label: String,
    #[serde(default)]
    pub r#async: Option<bool>,
    #[serde(default)]
    pub note: Option<String>,
}

/// @spec-def CORE-SCH-01: Export strict JSON Schema for architecture YAML validation
/// KIND: contract
/// WHEN `see4spec schema` or `export_json_schema` executes
/// THEN Emits valid JSON Schema covering root, project, source, node, relation, contract, spec, and flow objects
pub fn export_json_schema() -> Result<String, serde_json::Error> {
    let schema = schema_for!(ArchSchemaDocument);
    serde_json::to_string_pretty(&schema)
}
