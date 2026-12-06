use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

pub type NodeId = String;
pub type EdgeId = String;
pub type SpecId = String;
pub type FlowId = String;
pub type DocId = String;
pub type ScopeId = String;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NodeKind {
    Actor,
    System,
    Container,
    Component,
    Code,
}

impl NodeKind {
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "actor" | "person" => Some(Self::Actor),
            "system" => Some(Self::System),
            "container" => Some(Self::Container),
            "component" => Some(Self::Component),
            "code" => Some(Self::Code),
            _ => None,
        }
    }

    pub fn allows_child(self, child: Self) -> bool {
        matches!(
            (self, child),
            (Self::System, Self::Container)
                | (Self::Container, Self::Component)
                | (Self::Component, Self::Code)
        )
    }

    pub fn as_spec_level(self) -> SpecLevel {
        match self {
            Self::Actor | Self::System => SpecLevel::System,
            Self::Container => SpecLevel::Container,
            Self::Component => SpecLevel::Component,
            Self::Code => SpecLevel::Code,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NodeShape {
    Box,
    Person,
    Database,
    Queue,
    Browser,
    Cli,
    Hex,
}

impl NodeShape {
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "box" => Some(Self::Box),
            "person" => Some(Self::Person),
            "database" | "db" => Some(Self::Database),
            "queue" => Some(Self::Queue),
            "browser" | "web" => Some(Self::Browser),
            "cli" => Some(Self::Cli),
            "hex" | "hexagon" => Some(Self::Hex),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SpecKind {
    Functional,
    Contract,
    Invariant,
    Nfr,
    Security,
}

impl SpecKind {
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "functional" => Some(Self::Functional),
            "contract" => Some(Self::Contract),
            "invariant" => Some(Self::Invariant),
            "nfr" => Some(Self::Nfr),
            "security" => Some(Self::Security),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SpecStatus {
    Draft,
    Accepted,
    Deprecated,
}

impl SpecStatus {
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "draft" => Some(Self::Draft),
            "accepted" => Some(Self::Accepted),
            "deprecated" => Some(Self::Deprecated),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SpecLevel {
    System,
    Container,
    Component,
    Code,
    Contract,
    Flow,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum VerifyState {
    Passed,
    Failed,
    Skipped,
    Linked,
    Untraced,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeName {
    Dark,
    Light,
    Blueprint,
}

impl ThemeName {
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "dark" => Some(Self::Dark),
            "light" => Some(Self::Light),
            "blueprint" => Some(Self::Blueprint),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VerificationRollup {
    pub total: usize,
    pub passed: usize,
    pub failed: usize,
    pub skipped: usize,
    pub linked: usize,
    pub untraced: usize,
}

impl VerificationRollup {
    pub fn add_state(&mut self, state: VerifyState) {
        self.total += 1;
        match state {
            VerifyState::Passed => self.passed += 1,
            VerifyState::Failed => self.failed += 1,
            VerifyState::Skipped => self.skipped += 1,
            VerifyState::Linked => self.linked += 1,
            VerifyState::Untraced => self.untraced += 1,
        }
    }

    pub fn merge(&mut self, other: &Self) {
        self.total += other.total;
        self.passed += other.passed;
        self.failed += other.failed;
        self.skipped += other.skipped;
        self.linked += other.linked;
        self.untraced += other.untraced;
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum L4Mode {
    #[default]
    Auto,
    Manual,
    Off,
}

impl L4Mode {
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "auto" => Some(Self::Auto),
            "manual" => Some(Self::Manual),
            "off" | "none" => Some(Self::Off),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DiffStatus {
    Added,
    Modified,
    Removed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EntityDiffDetail {
    pub status: DiffStatus,
    pub changes: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffCounts {
    pub added: usize,
    pub modified: usize,
    pub removed: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphDiffSummary {
    pub base_label: String,
    pub head_label: String,
    pub counts: DiffCounts,
    pub nodes: BTreeMap<NodeId, EntityDiffDetail>,
    pub edges: BTreeMap<EdgeId, EntityDiffDetail>,
    pub specs: BTreeMap<SpecId, EntityDiffDetail>,
    pub flows: BTreeMap<FlowId, EntityDiffDetail>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompiledGraph {
    pub v: u32,
    pub meta: GraphMeta,
    pub nodes: BTreeMap<NodeId, GraphNode>,
    pub edges: BTreeMap<EdgeId, GraphEdge>,
    pub specs: BTreeMap<SpecId, GraphSpec>,
    pub flows: BTreeMap<FlowId, GraphFlow>,
    pub docs: BTreeMap<DocId, CompiledDoc>,
    pub scopes: BTreeMap<ScopeId, ScopeLayout>,
    pub facets: GraphFacets,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub diff: Option<GraphDiffSummary>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphMeta {
    pub id: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub generated_at: String,
    pub theme: ThemeConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThemeConfig {
    pub default: ThemeName,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tokens: Option<BTreeMap<String, String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphNode {
    pub id: NodeId,
    pub parent: Option<NodeId>,
    pub children: Vec<NodeId>,
    pub kind: NodeKind,
    pub shape: NodeShape,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub external: Option<bool>,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description_html: Option<String>,
    #[serde(skip_serializing)]
    pub description_markdown: Option<String>,
    pub tech: Vec<String>,
    pub tags: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<Vec<String>>,
    pub doc_ids: Vec<DocId>,
    pub spec_ids: Vec<SpecId>,
    pub health: VerificationRollup,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auto_extracted: Option<bool>,
    #[serde(skip_serializing, default)]
    pub l4_mode: L4Mode,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EdgeContractRef {
    pub path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub format: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preview_html: Option<String>,
    #[serde(skip_serializing, default)]
    pub fs_path: Option<PathBuf>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphEdge {
    pub id: EdgeId,
    pub from: NodeId,
    pub to: NodeId,
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub protocol: Option<String>,
    pub tags: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub r#async: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub contract: Option<EdgeContractRef>,
    pub doc_ids: Vec<DocId>,
    pub spec_ids: Vec<SpecId>,
    pub health: VerificationRollup,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpecScenario {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub given: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub when: Option<String>,
    pub then: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TestResultStatus {
    Passed,
    Failed,
    Skipped,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TestTraceResult {
    pub status: TestResultStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TestTrace {
    pub file: String,
    pub line: usize,
    pub symbol: String,
    pub language: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<TestTraceResult>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpecTarget {
    pub r#type: SpecTargetType,
    pub id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SpecTargetType {
    Node,
    Edge,
    Flow,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpecSourceRef {
    pub path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub section: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub symbol: Option<String>,
    #[serde(skip_serializing)]
    pub fs_path: Option<std::path::PathBuf>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphSpec {
    pub id: SpecId,
    pub title: String,
    pub kind: SpecKind,
    pub status: SpecStatus,
    pub level: SpecLevel,
    pub target: SpecTarget,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub criteria: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scenarios: Option<Vec<SpecScenario>>,
    pub doc_ids: Vec<DocId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_ref: Option<SpecSourceRef>,
    pub traces: Vec<TestTrace>,
    pub verify_state: VerifyState,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FlowStep {
    pub index: usize,
    pub from: NodeId,
    pub to: NodeId,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub edge_id: Option<EdgeId>,
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub r#async: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphFlow {
    pub id: FlowId,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    pub tags: Vec<String>,
    pub steps: Vec<FlowStep>,
    pub spec_ids: Vec<SpecId>,
    pub health: VerificationRollup,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompiledDoc {
    pub id: DocId,
    pub title: String,
    pub path: String,
    #[serde(skip_serializing)]
    pub fs_path: std::path::PathBuf,
    pub html: String,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScopeNodeRole {
    Internal,
    GhostIn,
    GhostOut,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScopeNodeLayout {
    pub node_id: NodeId,
    pub role: ScopeNodeRole,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScopeEdgeLayout {
    pub id: String,
    pub from: NodeId,
    pub to: NodeId,
    pub underlying_edge_ids: Vec<EdgeId>,
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub protocol: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub r#async: Option<bool>,
    pub points: Vec<Point>,
    pub label_pos: Point,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Bounds {
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FrameRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScopeLayout {
    pub scope_id: ScopeId,
    pub bounds: Bounds,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub frame: Option<FrameRect>,
    pub nodes: Vec<ScopeNodeLayout>,
    pub edges: Vec<ScopeEdgeLayout>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphFacets {
    pub tags: Vec<String>,
    pub kinds: Vec<NodeKind>,
    pub tech: Vec<String>,
}

/// Recomputes `verify_state` on every spec and rolls up verification health bottom-up
/// onto flows, edges, and nodes.
pub fn recompute_verification_rollups(graph: &mut CompiledGraph) {
    for spec in graph.specs.values_mut() {
        if spec.traces.is_empty() {
            spec.verify_state = VerifyState::Untraced;
            continue;
        }
        let mut has_fail = false;
        let mut has_pass = false;
        let mut has_skip = false;
        for tr in &spec.traces {
            if let Some(res) = &tr.result {
                match res.status {
                    TestResultStatus::Failed => has_fail = true,
                    TestResultStatus::Passed => has_pass = true,
                    TestResultStatus::Skipped => has_skip = true,
                }
            }
        }
        spec.verify_state = if has_fail {
            VerifyState::Failed
        } else if has_pass {
            VerifyState::Passed
        } else if has_skip {
            VerifyState::Skipped
        } else {
            VerifyState::Linked
        };
    }

    for flow in graph.flows.values_mut() {
        let mut rollup = VerificationRollup::default();
        for sid in &flow.spec_ids {
            if let Some(s) = graph.specs.get(sid) {
                rollup.add_state(s.verify_state);
            }
        }
        flow.health = rollup;
    }

    for edge in graph.edges.values_mut() {
        let mut rollup = VerificationRollup::default();
        for sid in &edge.spec_ids {
            if let Some(s) = graph.specs.get(sid) {
                rollup.add_state(s.verify_state);
            }
        }
        edge.health = rollup;
    }

    // Bottom-up rollup for nodes: process deepest nodes first by ID/depth
    let mut node_ids: Vec<String> = graph.nodes.keys().cloned().collect();
    node_ids.sort_by_key(|id| {
        let mut depth = 0usize;
        let mut curr = graph.nodes.get(id).and_then(|n| n.parent.clone());
        while let Some(p) = curr {
            depth += 1;
            curr = graph.nodes.get(&p).and_then(|n| n.parent.clone());
        }
        std::cmp::Reverse(depth)
    });

    for nid in node_ids {
        let (spec_ids, children) = {
            let n = &graph.nodes[&nid];
            (n.spec_ids.clone(), n.children.clone())
        };
        let mut rollup = VerificationRollup::default();
        for sid in &spec_ids {
            if let Some(s) = graph.specs.get(sid) {
                rollup.add_state(s.verify_state);
            }
        }
        for cid in &children {
            if let Some(child) = graph.nodes.get(cid) {
                rollup.merge(&child.health);
            }
        }
        if let Some(n) = graph.nodes.get_mut(&nid) {
            n.health = rollup;
        }
    }
}

/// Rebuilds `graph.facets` from current nodes, edges, and flows.
pub fn rebuild_facets(graph: &mut CompiledGraph) {
    let mut tag_set = std::collections::BTreeSet::new();
    let mut kind_set = std::collections::BTreeSet::new();
    let mut tech_set = std::collections::BTreeSet::new();

    for n in graph.nodes.values() {
        kind_set.insert(n.kind);
        for t in &n.tags {
            tag_set.insert(t.clone());
        }
        for tc in &n.tech {
            tech_set.insert(tc.clone());
        }
    }
    for e in graph.edges.values() {
        for t in &e.tags {
            tag_set.insert(t.clone());
        }
    }
    for f in graph.flows.values() {
        for t in &f.tags {
            tag_set.insert(t.clone());
        }
    }

    graph.facets = GraphFacets {
        tags: tag_set.into_iter().collect(),
        kinds: kind_set.into_iter().collect(),
        tech: tech_set.into_iter().collect(),
    };
}
