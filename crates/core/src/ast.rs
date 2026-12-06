use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceSpan {
    pub file: PathBuf,
    pub line: usize,   // 1-based
    pub col: usize,    // 1-based
}

impl SourceSpan {
    pub fn unknown(file: PathBuf) -> Self {
        Self {
            file,
            line: 1,
            col: 1,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Spanned<T> {
    pub value: T,
    pub span: SourceSpan,
}

impl<T> Spanned<T> {
    pub fn new(value: T, span: SourceSpan) -> Self {
        Self { value, span }
    }
}

#[derive(Debug, Clone)]
pub struct LoadedProject {
    pub entry: PathBuf,
    pub files: Vec<LoadedFile>,
    pub watched_paths: Vec<PathBuf>,
    pub base_dir: PathBuf,
}

#[derive(Debug, Clone)]
pub struct LoadedFile {
    pub path: PathBuf,
    pub source: String,
    pub ast: ArchFileAst,
}

#[derive(Debug, Clone, Default)]
pub struct ArchFileAst {
    pub version: Option<Spanned<String>>,
    pub project: Option<Spanned<ProjectAst>>,
    pub source: Option<Spanned<SourceConfigAst>>,
    pub imports: Vec<Spanned<String>>,
    pub nodes: Vec<Spanned<NodeAst>>,
    pub relations: Vec<Spanned<RelationAst>>,
    pub flows: Vec<Spanned<FlowAst>>,
}

#[derive(Debug, Clone)]
pub struct ProjectAst {
    pub id: Spanned<String>,
    pub name: Spanned<String>,
    pub description: Option<Spanned<String>>,
    pub theme: Option<ThemeAst>,
}

#[derive(Debug, Clone, Default)]
pub struct ThemeAst {
    pub default: Option<Spanned<String>>,
    pub tokens: Vec<(String, String)>,
}

#[derive(Debug, Clone, Default)]
pub struct SourceConfigAst {
    pub roots: Vec<Spanned<String>>,
    pub l4_default: Option<Spanned<String>>,
}

#[derive(Debug, Clone)]
pub struct NodeAst {
    pub id: Spanned<String>,
    pub kind: Spanned<String>,
    pub shape: Option<Spanned<String>>,
    pub external: bool,
    pub l4: Option<Spanned<String>>,
    pub name: Spanned<String>,
    pub summary: Option<Spanned<String>>,
    pub description: Option<Spanned<String>>,
    pub tech: Vec<Spanned<String>>,
    pub tags: Vec<Spanned<String>>,
    pub source: Vec<Spanned<String>>,
    pub docs: Vec<Spanned<String>>,
    pub uses: Vec<Spanned<InlineUseAst>>,
    pub specs: Vec<Spanned<SpecAst>>,
    pub children: Vec<Spanned<NodeAst>>,
}

#[derive(Debug, Clone)]
pub struct InlineUseAst {
    pub to: Spanned<String>,
    pub label: Spanned<String>,
    pub protocol: Option<Spanned<String>>,
    pub tags: Vec<Spanned<String>>,
    pub r#async: bool,
    pub contract: Option<Spanned<ContractRefAst>>,
    pub docs: Vec<Spanned<String>>,
    pub specs: Vec<Spanned<SpecAst>>,
}

#[derive(Debug, Clone)]
pub struct RelationAst {
    pub id: Option<Spanned<String>>,
    pub from: Spanned<String>,
    pub to: Spanned<String>,
    pub label: Spanned<String>,
    pub protocol: Option<Spanned<String>>,
    pub tags: Vec<Spanned<String>>,
    pub r#async: bool,
    pub contract: Option<Spanned<ContractRefAst>>,
    pub docs: Vec<Spanned<String>>,
    pub specs: Vec<Spanned<SpecAst>>,
}

#[derive(Debug, Clone)]
pub struct ContractRefAst {
    pub path: Spanned<String>,
    pub format: Option<Spanned<String>>,
    pub summary: Option<Spanned<String>>,
}

#[derive(Debug, Clone)]
pub struct SpecAst {
    pub id: Spanned<String>,
    pub title: Spanned<String>,
    pub kind: Option<Spanned<String>>,
    pub status: Option<Spanned<String>>,
    pub text: Option<Spanned<String>>,
    pub criteria: Vec<Spanned<String>>,
    pub scenarios: Vec<Spanned<ScenarioAst>>,
    pub docs: Vec<Spanned<String>>,
    pub spec_ref: Option<Spanned<SpecRefAst>>,
}

#[derive(Debug, Clone)]
pub struct SpecRefAst {
    pub path: Spanned<String>,
    pub line: Option<usize>,
    pub section: Option<Spanned<String>>,
    pub symbol: Option<Spanned<String>>,
}

#[derive(Debug, Clone)]
pub struct ScenarioAst {
    pub name: Spanned<String>,
    pub given: Vec<Spanned<String>>,
    pub when: Option<Spanned<String>>,
    pub then: Vec<Spanned<String>>,
}

#[derive(Debug, Clone)]
pub struct FlowAst {
    pub id: Spanned<String>,
    pub name: Spanned<String>,
    pub summary: Option<Spanned<String>>,
    pub tags: Vec<Spanned<String>>,
    pub steps: Vec<Spanned<FlowStepAst>>,
    pub specs: Vec<Spanned<SpecAst>>,
}

#[derive(Debug, Clone)]
pub struct FlowStepAst {
    pub from: Spanned<String>,
    pub to: Spanned<String>,
    pub label: Spanned<String>,
    pub r#async: bool,
    pub note: Option<Spanned<String>>,
}
