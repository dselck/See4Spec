export type NodeId = string;
export type EdgeId = string;
export type SpecId = string;
export type FlowId = string;
export type DocId = string;
export type ScopeId = string; // "root" or any parent NodeId

export type NodeKind = "actor" | "system" | "container" | "component" | "code";
export type NodeShape =
  | "box"
  | "person"
  | "database"
  | "queue"
  | "browser"
  | "cli"
  | "hex";

export type SpecKind =
  | "functional"
  | "contract"
  | "invariant"
  | "nfr"
  | "security";

export type SpecStatus = "draft" | "accepted" | "deprecated";

export type SpecLevel =
  | "system"
  | "container"
  | "component"
  | "code"
  | "contract"
  | "flow";

export type VerifyState =
  | "passed"
  | "failed"
  | "skipped"
  | "linked"
  | "untraced";

export type ThemeName = "dark" | "light" | "blueprint";

export interface VerificationRollup {
  total: number;
  passed: number;
  failed: number;
  skipped: number;
  linked: number;
  untraced: number;
}

export type DiffStatus = "added" | "modified" | "removed";

export interface EntityDiffDetail {
  status: DiffStatus;
  changes: string[];
}

export interface GraphDiffSummary {
  baseLabel: string;
  headLabel: string;
  counts: {
    added: number;
    modified: number;
    removed: number;
  };
  nodes: Record<NodeId, EntityDiffDetail>;
  edges: Record<EdgeId, EntityDiffDetail>;
  specs: Record<SpecId, EntityDiffDetail>;
  flows: Record<FlowId, EntityDiffDetail>;
}

export interface CompiledGraph {
  v: 1;
  meta: {
    id: string;
    name: string;
    description?: string;
    generatedAt: string;
    theme: {
      default: ThemeName;
      tokens?: Record<string, string>;
    };
  };
  nodes: Record<NodeId, GraphNode>;
  edges: Record<EdgeId, GraphEdge>;
  specs: Record<SpecId, GraphSpec>;
  flows: Record<FlowId, GraphFlow>;
  docs: Record<DocId, CompiledDoc>;
  scopes: Record<ScopeId, ScopeLayout>;
  facets: {
    tags: string[];
    kinds: NodeKind[];
    tech: string[];
  };
  diff?: GraphDiffSummary;
}

export interface GraphNode {
  id: NodeId;
  parent: NodeId | null;
  children: NodeId[];
  kind: NodeKind;
  shape: NodeShape;
  external?: boolean;
  name: string;
  summary?: string;
  descriptionHtml?: string;
  tech: string[];
  tags: string[];
  source?: string[];
  docIds: DocId[];
  specIds: SpecId[];
  health: VerificationRollup;
  autoExtracted?: boolean;
}

export interface EdgeContractRef {
  path: string;
  format?: string;
  summary?: string;
  previewHtml?: string;
}

export interface GraphEdge {
  id: EdgeId;
  from: NodeId;
  to: NodeId;
  label: string;
  protocol?: string;
  tags: string[];
  async?: boolean;
  contract?: EdgeContractRef;
  docIds: DocId[];
  specIds: SpecId[];
  health: VerificationRollup;
}

export interface SpecScenario {
  name: string;
  given?: string[];
  when?: string;
  then: string[];
}

export interface TestTrace {
  file: string;
  line: number;
  symbol: string;
  language: string;
  result?: {
    status: "passed" | "failed" | "skipped";
    durationMs?: number;
    message?: string;
  };
}

export interface GraphSpec {
  id: SpecId;
  title: string;
  kind: SpecKind;
  status: SpecStatus;
  level: SpecLevel;
  target: {
    type: "node" | "edge" | "flow";
    id: string;
  };
  text?: string;
  criteria?: string[];
  scenarios?: SpecScenario[];
  docIds: DocId[];
  sourceRef?: {
    path: string;
    line?: number;
    section?: string;
    symbol?: string;
  };
  traces: TestTrace[];
  verifyState: VerifyState;
}

export interface FlowStep {
  index: number;
  from: NodeId;
  to: NodeId;
  edgeId?: EdgeId;
  label: string;
  async?: boolean;
  note?: string;
}

export interface GraphFlow {
  id: FlowId;
  name: string;
  summary?: string;
  tags: string[];
  steps: FlowStep[];
  specIds: SpecId[];
  health: VerificationRollup;
}

export interface CompiledDoc {
  id: DocId;
  title: string;
  path: string;
  html: string;
}

export interface Point {
  x: number;
  y: number;
}

export interface ScopeNodeLayout {
  nodeId: NodeId;
  role: "internal" | "ghost_in" | "ghost_out";
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface ScopeEdgeLayout {
  id: string;
  from: NodeId;
  to: NodeId;
  underlyingEdgeIds: EdgeId[];
  label: string;
  protocol?: string;
  async?: boolean;
  points: Point[];
  labelPos: Point;
}

export interface ScopeLayout {
  scopeId: ScopeId;
  bounds: { width: number; height: number };
  frame?: { x: number; y: number; width: number; height: number };
  nodes: ScopeNodeLayout[];
  edges: ScopeEdgeLayout[];
}
