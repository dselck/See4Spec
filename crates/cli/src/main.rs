mod docs;

use see4spec_bundle::{compile_all_docs, render_embed_js, render_standalone_html, write_bundle};
use see4spec_core::context::{extract_context, render_context_markdown};
use see4spec_core::diff::{compute_graph_diff, render_diff_markdown};
use see4spec_core::ir::{CompiledGraph, VerifyState};
use see4spec_core::loader::{load_project, LoadDiagnostic};
use see4spec_core::schema::export_json_schema;
use see4spec_core::validate::{compile_project, Diagnostic, DiagnosticSeverity};
use see4spec_layout::{
    layout_graph, layout_graph_with_overrides, load_layout_overrides, merge_scope_overrides,
    save_layout_overrides, LayoutOverrides,
};
use see4spec_lsp::{serve_lsp, LspConfig};
use see4spec_mcp::{serve_stdio, McpServerConfig};
use see4spec_trace::{
    extract_l4_nodes, hydrate_and_import_specs, ingest_results, scan_traces, TraceScanReport,
};
use clap::{CommandFactory, Parser, Subcommand, ValueEnum};
use miette::{Diagnostic as MietteDiagnostic, NamedSource, Report, Severity, SourceSpan as MietteSpan};
use notify::{RecommendedWatcher, RecursiveMode, Watcher};
use serde::Serialize;
use std::fs;
use std::io::{self, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};
use tempfile::TempDir;
use tiny_http::{Header, Method, Response, Server, StatusCode};

/// Architecture-first Visual Spec-Driven Development compiler
///
/// See4Spec compiles explicit multi-file C4 YAML models, executable specs,
/// external Markdown docs/contracts, Tree-sitter `@spec` code traces, and CI
/// test reports into a self-contained HTML explorer (`index.html`) and Shadow
/// DOM Web Component (`embed.js`), while powering live IDE diagnostics (`lsp`)
/// and scoped AI coding agent queries (`mcp`, `context`).
#[derive(Parser)]
#[command(
    name = "see4spec",
    version,
    about = "Architecture-first Visual Spec-Driven Development compiler"
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Scaffold starter arch/index.yaml, sample system/flow YAML, and JSON schema
    ///
    /// Creates an initial `arch/` directory layout with `index.yaml`, a sample
    /// `systems/core.yaml` C4 model, a sample `flows/request.yaml` journey, and
    /// `arch/arch.schema.json` for editor validation. Existing files are left
    /// untouched so `init` is safe to re-run.
    #[command(after_long_help = "Examples:\n  see4spec init\n  see4spec init --dir architecture")]
    Init {
        /// Target directory where the starter architecture files and JSON Schema are written
        #[arg(long, default_value = "arch")]
        dir: PathBuf,
    },
    /// Validate YAML imports, referential integrity, C4 nesting, and optionally trace tags
    ///
    /// Loads `arch/index.yaml` and its explicit `imports:` DAG, enforcing import
    /// cycle checks (`E002`), unique canonical IDs (`E003`), resolved node targets
    /// (`E004`), strict C4 containment (`E005`), and valid enum values (`E006`).
    /// Combine `--strict` and `--check-traces` in CI to fail on flow topology
    /// mismatches (`W001`) or dangling `@spec` test annotations (`T001`).
    #[command(after_long_help = "Examples:\n  see4spec check\n  see4spec check --strict --check-traces\n  see4spec check --entry architecture/index.yaml --strict")]
    Check {
        /// Path to the root architecture YAML entrypoint
        #[arg(long, default_value = "arch/index.yaml")]
        entry: PathBuf,
        /// Escalate warnings (such as flow steps missing a backing topology edge, W001) to errors
        #[arg(long)]
        strict: bool,
        /// Scan source roots for `@spec <ID>` annotations and fail (`T001`) if any reference an undefined spec
        #[arg(long)]
        check_traces: bool,
    },
    /// Compile architecture, specs, traces, and layouts into standalone HTML & embed.js
    ///
    /// Executes the full compilation pipeline: loads explicit YAML imports,
    /// hydrates `spec_ref` Markdown sections and `@spec-def` code blocks, extracts
    /// Level 4 code nodes via Tree-sitter, links `@spec` tests, ingests optional
    /// JUnit XML / CTRF JSON test results, sanitizes docs and OpenAPI/AsyncAPI
    /// contracts, computes 3-zone Sugiyama C4 scope layouts (applying `.arch-layout.json`
    /// if present), and emits offline `index.html` and `embed.js`.
    #[command(after_long_help = "Examples:\n  see4spec build --out dist --emit-json\n  see4spec build --out dist --results target/junit.xml --results ctrf.json --strict\n  see4spec build --out docs/demo --layout arch/.arch-layout.json")]
    Build {
        /// Path to the root architecture YAML entrypoint
        #[arg(long, default_value = "arch/index.yaml")]
        entry: PathBuf,
        /// Output directory where `index.html`, `embed.js`, and optional `graph.json` are written
        #[arg(long, default_value = "dist")]
        out: PathBuf,
        /// JUnit XML or CTRF JSON test report files to ingest for pass/fail/skipped health rollups (repeatable)
        #[arg(long = "results")]
        results: Vec<PathBuf>,
        /// Path to an optional `.arch-layout.json` node-pinning sidecar (defaults to `<entry-dir>/.arch-layout.json`)
        #[arg(long)]
        layout: Option<PathBuf>,
        /// Also write the compiled `CompiledGraph` IR payload as pretty-printed `graph.json`
        #[arg(long)]
        emit_json: bool,
        /// Fail the build on strict validation warnings (`W001`) in addition to errors
        #[arg(long)]
        strict: bool,
    },
    /// Serve live interactive explorer with file watching and auto-reload
    ///
    /// Starts a local HTTP server watching `arch/`, linked docs/contracts, source
    /// roots, and `.arch-layout.json`. When changes are saved on disk, the browser
    /// automatically reloads via `/__reload`. Enabling Layout Edit mode in the
    /// viewer lets you drag cards on an 8px grid and persist positions via
    /// `POST /__layout` or reset scopes via `DELETE /__layout`.
    #[command(after_long_help = "Examples:\n  see4spec serve\n  see4spec serve --port 8080 --results ctrf.json\n  see4spec serve --entry arch/index.yaml --layout arch/.arch-layout.json")]
    Serve {
        /// Path to the root architecture YAML entrypoint
        #[arg(long, default_value = "arch/index.yaml")]
        entry: PathBuf,
        /// Localhost TCP port to bind the HTTP explorer server on
        #[arg(long, default_value_t = 4040)]
        port: u16,
        /// JUnit XML or CTRF JSON test report files to ingest for live health badges (repeatable)
        #[arg(long = "results")]
        results: Vec<PathBuf>,
        /// Path to `.arch-layout.json` read on startup and updated when saving dragged node positions
        #[arg(long)]
        layout: Option<PathBuf>,
    },
    /// Output spec-to-test traceability matrix and CI verification summary
    ///
    /// Scans source roots with Tree-sitter AST comment queries across Rust,
    /// TypeScript/TSX, Python, and Go (plus comment fallback for other languages),
    /// matches `@spec <ID>` annotations to enclosing test functions while ignoring
    /// string literals, and reports per-spec verification state (`passed`,
    /// `failed`, `skipped`, `linked`, `untraced`) plus any dangling references.
    #[command(after_long_help = "Examples:\n  see4spec trace\n  see4spec trace --results target/junit.xml --format text\n  see4spec trace --results ctrf.json --format json")]
    Trace {
        /// Path to the root architecture YAML entrypoint
        #[arg(long, default_value = "arch/index.yaml")]
        entry: PathBuf,
        /// JUnit XML or CTRF JSON test report files to match against traced test symbols (repeatable)
        #[arg(long = "results")]
        results: Vec<PathBuf>,
        /// Output format for the traceability matrix and dangling-tag summary
        #[arg(long, value_enum, default_value_t = TraceFormat::Text)]
        format: TraceFormat,
    },
    /// Extract minimal architectural + spec + test context for AI coding agents
    ///
    /// Given any canonical node ID (such as `see4spec.core.diff`) or specification
    /// ID (such as `CORE-DIFF-01`), slices the target entity, its N-hop neighbors,
    /// attached edge contracts, structured specs, and linked `@spec` test file/line
    /// locations into concise Markdown or JSON for focused agent context windows.
    #[command(after_long_help = "Examples:\n  see4spec context CORE-DIFF-01\n  see4spec context see4spec.core.validator --hops 2 --format md\n  see4spec context API-HEALTH-01 --format json")]
    Context {
        /// Canonical Node ID (e.g. `platform.api`) or Specification ID (e.g. `API-HEALTH-01`)
        target: String,
        /// Path to the root architecture YAML entrypoint
        #[arg(long, default_value = "arch/index.yaml")]
        entry: PathBuf,
        /// Number of incoming/outgoing graph hops to include around the target node
        #[arg(long, default_value_t = 1)]
        hops: usize,
        /// Output format for the extracted architectural context slice
        #[arg(long, value_enum, default_value_t = ContextFormat::Md)]
        format: ContextFormat,
    },
    /// Export JSON Schema for IDE YAML validation & autocomplete
    ///
    /// Writes the JSON Schema describing `arch/index.yaml` and imported architecture
    /// files so editors using `yaml-language-server` get schema validation and
    /// completion even without running `see4spec lsp`.
    #[command(after_long_help = "Examples:\n  see4spec schema\n  see4spec schema --out architecture/arch.schema.json")]
    Schema {
        /// File path where the generated JSON Schema will be written
        #[arg(long, default_value = "arch/arch.schema.json")]
        out: PathBuf,
    },
    /// Run stdio Model Context Protocol (MCP) server for AI coding agents
    ///
    /// Speaks JSON-RPC 2.0 over stdin/stdout, recompiling fresh per request to
    /// expose 5 live tools (`list_nodes`, `get_context`, `search_specs`,
    /// `get_trace_coverage`, `validate_arch`) and architectural resources
    /// (`see4spec://graph/summary`, `see4spec://docs/<doc_id>`).
    #[command(after_long_help = "Examples:\n  see4spec mcp\n  see4spec mcp --entry arch/index.yaml --results ctrf.json")]
    Mcp {
        /// Path to the root architecture YAML entrypoint
        #[arg(long, default_value = "arch/index.yaml")]
        entry: PathBuf,
        /// JUnit XML or CTRF JSON test report files reflected in live tool responses (repeatable)
        #[arg(long = "results")]
        results: Vec<PathBuf>,
    },
    /// Run stdio Language Server Protocol (LSP) server for architecture YAML files
    ///
    /// Pure-Rust LSP server supporting unsaved editor overlays across YAML and
    /// source files: publishes live semantic/trace diagnostics, go-to-definition,
    /// find-references, Markdown hover with `@spec` links, context-aware field
    /// completion, code lenses, inlay hints, quick fixes, and cross-file rename.
    #[command(after_long_help = "Examples:\n  see4spec lsp\n  see4spec lsp --entry arch/index.yaml --strict\n  see4spec lsp --entry arch/index.yaml --results target/junit.xml")]
    Lsp {
        /// Path to the root architecture YAML entrypoint
        #[arg(long, default_value = "arch/index.yaml")]
        entry: PathBuf,
        /// JUnit XML or CTRF JSON test report files used to annotate hover & lenses (repeatable)
        #[arg(long = "results")]
        results: Vec<PathBuf>,
        /// Escalate strict validation warnings (`W001`) to LSP error diagnostics
        #[arg(long)]
        strict: bool,
    },
    /// Compare two git refs or directories and render a visual architecture diff
    ///
    /// Compiles both `<base>` and `[head]` snapshots (supporting git refs such as
    /// `main` or `HEAD~1` as well as filesystem paths to YAML files/directories),
    /// computes deterministic node, edge, spec, and flow deltas (`+added`,
    /// `~modified`, `-removed`), and emits an interactive diff explorer (`html`),
    /// PR summary (`md`), or structured `json`.
    #[command(after_long_help = "Examples:\n  see4spec diff main\n  see4spec diff main HEAD --format md\n  see4spec diff v0.1.0 HEAD --out dist-diff --format html")]
    Diff {
        /// Base git ref (e.g. `main`, `HEAD~1`) or path to a base YAML file or directory
        base: String,
        /// Head git ref or path to compare against (defaults to the current working tree)
        head: Option<String>,
        /// Path to the root architecture YAML entrypoint within each snapshot
        #[arg(long, default_value = "arch/index.yaml")]
        entry: PathBuf,
        /// Output directory when `--format html` compiles an interactive diff bundle
        #[arg(long, default_value = "dist-diff")]
        out: PathBuf,
        /// Output format for the architecture comparison report
        #[arg(long, value_enum, default_value_t = DiffFormat::Html)]
        format: DiffFormat,
    },
    /// Export machine-readable CLI, YAML schema, diagnostic, and MCP reference docs
    ///
    /// Introspects the CLI's live `clap` command tree and Rust docstrings,
    /// the LSP's YAML schema metadata tables, compiler diagnostic definitions,
    /// and MCP tool schemas directly from the compiled binary so documentation
    /// sites and handbooks never drift from the implementation.
    #[command(after_long_help = "Examples:\n  see4spec docs --format json --out docs/reference.json\n  see4spec docs --format md")]
    Docs {
        /// Output format for the exported reference documentation
        #[arg(long, value_enum, default_value_t = DocsFormat::Json)]
        format: DocsFormat,
        /// Optional file path to write output to (writes to stdout if omitted)
        #[arg(long)]
        out: Option<PathBuf>,
    },
}

/// Output format for `see4spec trace`
#[derive(Copy, Clone, ValueEnum)]
enum TraceFormat {
    /// Human-readable table of specs and linked test locations
    Text,
    /// Structured JSON report with coverage counts and dangling references
    Json,
}

/// Output format for `see4spec context`
#[derive(Copy, Clone, ValueEnum)]
enum ContextFormat {
    /// Concise Markdown slice optimized for AI agent prompts
    Md,
    /// Structured JSON slice with neighbor nodes, edges, specs, and traces
    Json,
}

/// Output format for `see4spec diff`
#[derive(Copy, Clone, ValueEnum)]
enum DiffFormat {
    /// Interactive HTML/JS diff explorer highlighting added, modified, and ghosted removed elements
    Html,
    /// Markdown summary suitable for pull request descriptions and comments
    Md,
    /// Structured JSON diff payload
    Json,
}

/// Output format for `see4spec docs`
#[derive(Copy, Clone, ValueEnum)]
enum DocsFormat {
    /// Structured JSON combining CLI docstrings, YAML schema keys/enums, diagnostics, and MCP schemas
    Json,
    /// Formatted Markdown reference manual
    Md,
}

#[derive(Debug)]
struct PrettyDiag {
    code: String,
    message: String,
    help: Option<String>,
    severity: Severity,
    src: NamedSource<String>,
    span: MietteSpan,
}

impl std::fmt::Display for PrettyDiag {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for PrettyDiag {}

impl MietteDiagnostic for PrettyDiag {
    fn code<'a>(&'a self) -> Option<Box<dyn std::fmt::Display + 'a>> {
        Some(Box::new(self.code.clone()))
    }
    fn severity(&self) -> Option<Severity> {
        Some(self.severity)
    }
    fn help<'a>(&'a self) -> Option<Box<dyn std::fmt::Display + 'a>> {
        self.help
            .as_ref()
            .map(|h| Box::new(h.clone()) as Box<dyn std::fmt::Display + 'a>)
    }
    fn source_code(&self) -> Option<&dyn miette::SourceCode> {
        Some(&self.src)
    }
    fn labels(&self) -> Option<Box<dyn Iterator<Item = miette::LabeledSpan> + '_>> {
        Some(Box::new(std::iter::once(miette::LabeledSpan::at(
            self.span,
            "here",
        ))))
    }
}

fn line_col_to_offset(src: &str, line: usize, col: usize) -> usize {
    let mut curr_line = 1usize;
    let mut idx = 0usize;
    for (pos, ch) in src.char_indices() {
        if curr_line == line {
            for (c, (sub_pos, _)) in (1usize..).zip(src[pos..].char_indices()) {
                if c >= col {
                    return pos + sub_pos;
                }
            }
            return pos;
        }
        if ch == '\n' {
            curr_line += 1;
        }
        idx = pos + ch.len_utf8();
    }
    idx
}

fn print_diagnostic(
    code: &str,
    severity: Severity,
    message: &str,
    help: Option<&str>,
    file: &Path,
    line: usize,
    col: usize,
) {
    let content = fs::read_to_string(file).unwrap_or_default();
    let offset = line_col_to_offset(&content, line, col);
    let len = if offset < content.len() { 1 } else { 0 };
    let diag = PrettyDiag {
        code: code.to_string(),
        message: message.to_string(),
        help: help.map(|h| h.to_string()),
        severity,
        src: NamedSource::new(file.display().to_string(), content),
        span: (offset, len).into(),
    };
    eprintln!("{:?}", Report::new(diag));
}

fn print_load_errors(errs: &[LoadDiagnostic]) {
    for e in errs {
        print_diagnostic(
            e.code,
            Severity::Error,
            &e.message,
            e.help.as_deref(),
            &e.span.file,
            e.span.line,
            e.span.col,
        );
    }
}

fn print_compile_diagnostics(diags: &[Diagnostic]) -> bool {
    let mut has_error = false;
    for d in diags {
        let sev = match d.severity {
            DiagnosticSeverity::Error => {
                has_error = true;
                Severity::Error
            }
            DiagnosticSeverity::Warning => Severity::Warning,
        };
        print_diagnostic(
            d.code,
            sev,
            &d.message,
            d.help.as_deref(),
            &d.span.file,
            d.span.line,
            d.span.col,
        );
    }
    has_error
}

struct PipelineResult {
    graph: CompiledGraph,
    trace_report: TraceScanReport,
    watched_paths: Vec<PathBuf>,
    source_roots: Vec<PathBuf>,
    has_errors: bool,
}

fn resolve_layout_path(entry: &Path, explicit: Option<&Path>) -> PathBuf {
    if let Some(p) = explicit {
        p.to_path_buf()
    } else {
        entry
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."))
            .join(".arch-layout.json")
    }
}

fn run_pipeline(
    entry: &Path,
    results: &[PathBuf],
    strict: bool,
    with_layout_and_docs: bool,
    with_l4: bool,
    layout_overrides: Option<&LayoutOverrides>,
) -> Result<PipelineResult, i32> {
    let loaded = match load_project(entry) {
        Ok(p) => p,
        Err(errs) => {
            print_load_errors(&errs);
            return Err(1);
        }
    };

    let mut compiled = compile_project(&loaded, strict);
    let has_errors = print_compile_diagnostics(&compiled.diagnostics);

    let workspace_root = std::env::current_dir().unwrap_or_else(|_| {
        compiled
            .source_roots
            .first()
            .cloned()
            .unwrap_or_else(|| PathBuf::from("."))
    });
    let roots = if compiled.source_roots.is_empty() {
        vec![workspace_root.clone()]
    } else {
        compiled.source_roots.clone()
    };

    hydrate_and_import_specs(&mut compiled.graph, &roots, &workspace_root);
    if with_l4 {
        extract_l4_nodes(&mut compiled.graph, &workspace_root);
    }

    let trace_report = scan_traces(&mut compiled.graph, &roots, &workspace_root);

    if !results.is_empty() {
        if let Err(err) = ingest_results(&mut compiled.graph, results) {
            eprintln!("error: {err}");
            return Err(1);
        }
    }

    if with_layout_and_docs {
        compile_all_docs(&mut compiled.graph);
        layout_graph_with_overrides(&mut compiled.graph, layout_overrides);
    }

    Ok(PipelineResult {
        graph: compiled.graph,
        trace_report,
        watched_paths: compiled.watched_paths,
        source_roots: roots,
        has_errors,
    })
}

fn main() {
    let cli = Cli::parse();
    let exit_code = match cli.command {
        Commands::Init { dir } => cmd_init(&dir),
        Commands::Check {
            entry,
            strict,
            check_traces,
        } => cmd_check(&entry, strict, check_traces),
        Commands::Build {
            entry,
            out,
            results,
            layout,
            emit_json,
            strict,
        } => cmd_build(&entry, &out, &results, layout.as_deref(), emit_json, strict),
        Commands::Serve {
            entry,
            port,
            results,
            layout,
        } => cmd_serve(&entry, port, &results, layout.as_deref()),
        Commands::Trace {
            entry,
            results,
            format,
        } => cmd_trace(&entry, &results, format),
        Commands::Context {
            target,
            entry,
            hops,
            format,
        } => cmd_context(&target, &entry, hops, format),
        Commands::Schema { out } => cmd_schema(&out),
        Commands::Mcp { entry, results } => cmd_mcp(&entry, &results),
        Commands::Lsp { entry, results, strict } => cmd_lsp(&entry, &results, strict),
        Commands::Diff {
            base,
            head,
            entry,
            out,
            format,
        } => cmd_diff(&base, head.as_deref(), &entry, &out, format),
        Commands::Docs { format, out } => cmd_docs(format, out.as_deref()),
    };
    if exit_code != 0 {
        std::process::exit(exit_code);
    }
}

fn cmd_init(dir: &Path) -> i32 {
    let systems_dir = dir.join("systems");
    let flows_dir = dir.join("flows");
    if let Err(e) = fs::create_dir_all(&systems_dir).and_then(|_| fs::create_dir_all(&flows_dir)) {
        eprintln!("error: failed to create `{}`: {e}", dir.display());
        return 1;
    }

    let index_path = dir.join("index.yaml");
    if !index_path.exists() {
        let index_yaml = r#"# yaml-language-server: $schema=./arch.schema.json
version: "1"
project:
  id: my-system
  name: My System Architecture
  description: Visual Spec-Driven Development model
  theme:
    default: dark
source:
  roots:
    - src
    - tests
imports:
  - ./systems/core.yaml
  - ./flows/request.yaml
"#;
        if let Err(e) = fs::write(&index_path, index_yaml) {
            eprintln!("error: failed to write {}: {e}", index_path.display());
            return 1;
        }
    }

    let core_path = systems_dir.join("core.yaml");
    if !core_path.exists() {
        let core_yaml = r#"nodes:
  - id: user
    kind: actor
    name: End User
    summary: Interacts with the platform
    uses:
      - to: platform.api
        label: Sends requests
        protocol: HTTPS/JSON
  - id: platform
    kind: system
    name: Core Platform
    summary: Primary application boundary
    children:
      - id: api
        kind: container
        shape: box
        name: API Service
        tech: [Rust, HTTP]
        uses:
          - to: platform.db
            label: Reads and writes state
            protocol: SQL
        specs:
          - id: API-HEALTH-01
            title: Healthcheck responds with 200 OK
            kind: functional
            scenarios:
              - name: Healthy startup
                when: GET /healthz is requested
                then:
                  - Returns HTTP 200 with status=ok
      - id: db
        kind: container
        shape: database
        name: Primary Database
        tech: [PostgreSQL]
"#;
        if let Err(e) = fs::write(&core_path, core_yaml) {
            eprintln!("error: failed to write {}: {e}", core_path.display());
            return 1;
        }
    }

    let flow_path = flows_dir.join("request.yaml");
    if !flow_path.exists() {
        let flow_yaml = r#"flows:
  - id: primary-request
    name: Primary Request Flow
    summary: Request journey from user through API to database
    steps:
      - from: user
        to: platform.api
        label: Invoke endpoint
      - from: platform.api
        to: platform.db
        label: Persist record
"#;
        if let Err(e) = fs::write(&flow_path, flow_yaml) {
            eprintln!("error: failed to write {}: {e}", flow_path.display());
            return 1;
        }
    }

    let schema_path = dir.join("arch.schema.json");
    if cmd_schema(&schema_path) != 0 {
        return 1;
    }

    println!("Initialized architecture workspace in `{}`", dir.display());
    0
}

fn cmd_check(entry: &Path, strict: bool, check_traces: bool) -> i32 {
    let Ok(res) = run_pipeline(entry, &[], strict, false, false, None) else {
        return 1;
    };

    let mut failed = res.has_errors;
    if check_traces && !res.trace_report.dangling.is_empty() {
        for d in &res.trace_report.dangling {
            eprintln!(
                "error[T001]: Dangling `@spec {}` in `{}:{}` ({})",
                d.spec_id, d.file, d.line, d.symbol
            );
        }
        failed = true;
    }

    if failed {
        return 1;
    }

    println!(
        "OK: {} nodes, {} edges, {} flows, {} specs ({} traced across {} source files)",
        res.graph.nodes.len(),
        res.graph.edges.len(),
        res.graph.flows.len(),
        res.graph.specs.len(),
        res.trace_report.traces_linked,
        res.trace_report.files_scanned
    );
    0
}

fn cmd_build(
    entry: &Path,
    out: &Path,
    results: &[PathBuf],
    layout: Option<&Path>,
    emit_json: bool,
    strict: bool,
) -> i32 {
    let layout_path = resolve_layout_path(entry, layout);
    if layout.is_some() && !layout_path.exists() {
        eprintln!("error: layout file `{}` does not exist", layout_path.display());
        return 1;
    }
    let overrides = match load_layout_overrides(&layout_path) {
        Ok(o) => o,
        Err(e) => {
            eprintln!("error: {e}");
            return 1;
        }
    };

    let Ok(res) = run_pipeline(entry, results, strict, true, true, overrides.as_ref()) else {
        return 1;
    };

    if res.has_errors {
        return 1;
    }

    let summary = match write_bundle(&res.graph, out, emit_json) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("error: {e}");
            return 1;
        }
    };

    let total_specs = res.graph.specs.len();
    let traced_specs = res
        .graph
        .specs
        .values()
        .filter(|s| s.verify_state != VerifyState::Untraced)
        .count();
    let pct = (traced_specs * 100).checked_div(total_specs).unwrap_or(100);

    println!(
        "Built `{}`: {} nodes, {} edges, {} flows, {}/{} specs traced ({}%)",
        out.display(),
        res.graph.nodes.len(),
        res.graph.edges.len(),
        res.graph.flows.len(),
        traced_specs,
        total_specs,
        pct
    );
    println!(
        "  index.html: {:.1} KB | embed.js: {:.1} KB{}",
        summary.index_html_bytes as f64 / 1024.0,
        summary.embed_js_bytes as f64 / 1024.0,
        summary
            .graph_json_bytes
            .map(|b| format!(" | graph.json: {:.1} KB", b as f64 / 1024.0))
            .unwrap_or_default()
    );
    0
}

fn is_relevant_fs_event(res: &Result<notify::Event, notify::Error>) -> bool {
    match res {
        Ok(ev) => matches!(
            ev.kind,
            notify::EventKind::Create(_)
                | notify::EventKind::Modify(_)
                | notify::EventKind::Remove(_)
        ),
        Err(_) => false,
    }
}

fn percent_decode(s: &str) -> String {
    let mut bytes = Vec::with_capacity(s.len());
    let raw = s.as_bytes();
    let mut i = 0;
    while i < raw.len() {
        if raw[i] == b'%' && i + 2 < raw.len() {
            if let Ok(hex) = std::str::from_utf8(&raw[i + 1..i + 3]) {
                if let Ok(val) = u8::from_str_radix(hex, 16) {
                    bytes.push(val);
                    i += 3;
                    continue;
                }
            }
        } else if raw[i] == b'+' {
            bytes.push(b' ');
            i += 1;
            continue;
        }
        bytes.push(raw[i]);
        i += 1;
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

fn query_param(query: &str, name: &str) -> Option<String> {
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            if k == name {
                return Some(percent_decode(v));
            }
        }
    }
    None
}

fn cmd_serve(entry: &Path, port: u16, results: &[PathBuf], layout: Option<&Path>) -> i32 {
    let layout_path = resolve_layout_path(entry, layout);
    let reload_script = r#"<script>
(function() {
  window.__SEE4SPEC_SERVE__ = true;
  let ver = null;
  window.__SEE4SPEC_SET_VERSION__ = function(v) { ver = String(v); };
  setInterval(async () => {
    try {
      const r = await fetch('/__reload', { cache: 'no-store' });
      const v = await r.text();
      if (ver !== null && v !== ver) location.reload();
      ver = v;
    } catch {}
  }, 800);
})();
</script>"#;

    struct ServeArtifacts {
        html: String,
        embed: String,
        graph: CompiledGraph,
        watched_paths: Vec<PathBuf>,
        source_roots: Vec<PathBuf>,
    }

    let build_artifacts = || -> Result<ServeArtifacts, String> {
        let overrides = load_layout_overrides(&layout_path)?;
        let res = run_pipeline(entry, results, false, true, true, overrides.as_ref())
            .map_err(|_| "Architecture compilation failed".to_string())?;
        if res.has_errors {
            return Err("Architecture validation reported errors".to_string());
        }
        let html = render_standalone_html(&res.graph, Some(reload_script))
            .map_err(|e| e.to_string())?;
        let embed = render_embed_js(&res.graph).map_err(|e| e.to_string())?;
        Ok(ServeArtifacts {
            html,
            embed,
            graph: res.graph,
            watched_paths: res.watched_paths,
            source_roots: res.source_roots,
        })
    };

    let init = match build_artifacts() {
        Ok(v) => v,
        Err(e) => {
            eprintln!("error: {e}");
            return 1;
        }
    };
    let watched_paths = init.watched_paths;
    let source_roots = init.source_roots;

    let state = Arc::new(RwLock::new((init.html, init.embed)));
    let version = Arc::new(AtomicU64::new(1));

    // Start file watcher thread
    let watch_state = Arc::clone(&state);
    let watch_ver = Arc::clone(&version);
    let entry_buf = entry.to_path_buf();
    let results_buf = results.to_vec();
    let watch_layout_path = layout_path.clone();
    let _watcher_handle = std::thread::spawn(move || {
        let (tx, rx) = std::sync::mpsc::channel();
        let Ok(mut watcher) = RecommendedWatcher::new(tx, notify::Config::default()) else {
            return;
        };
        if let Some(arch_dir) = entry_buf.parent() {
            let _ = watcher.watch(arch_dir, RecursiveMode::Recursive);
        }
        if let Some(layout_dir) = watch_layout_path.parent() {
            if !layout_dir.as_os_str().is_empty() && layout_dir.exists() {
                let _ = watcher.watch(layout_dir, RecursiveMode::NonRecursive);
            }
        }
        for p in &watched_paths {
            let _ = watcher.watch(p, RecursiveMode::NonRecursive);
        }
        for r in &source_roots {
            if r.exists() {
                let _ = watcher.watch(r, RecursiveMode::Recursive);
            }
        }
        while let Ok(event_res) = rx.recv() {
            let mut relevant = is_relevant_fs_event(&event_res);
            std::thread::sleep(std::time::Duration::from_millis(120));
            while let Ok(more) = rx.try_recv() {
                if is_relevant_fs_event(&more) {
                    relevant = true;
                }
            }
            if !relevant {
                continue;
            }
            let overrides = load_layout_overrides(&watch_layout_path).ok().flatten();
            if let Ok(res) = run_pipeline(
                &entry_buf,
                &results_buf,
                false,
                true,
                true,
                overrides.as_ref(),
            ) {
                if !res.has_errors {
                    if let (Ok(html), Ok(embed)) = (
                        render_standalone_html(&res.graph, Some(reload_script)),
                        render_embed_js(&res.graph),
                    ) {
                        if let Ok(mut guard) = watch_state.write() {
                            if guard.0 != html || guard.1 != embed {
                                *guard = (html, embed);
                                let next_v = watch_ver.fetch_add(1, Ordering::SeqCst) + 1;
                                println!("Rebuilt architecture (v{next_v})");
                            }
                        }
                    }
                }
            }
        }
    });

    let addr = format!("127.0.0.1:{port}");
    let server = match Server::http(&addr) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("error: failed to bind `{addr}`: {e}");
            return 1;
        }
    };
    println!("Serving architecture explorer at http://{addr}");

    for mut req in server.incoming_requests() {
        let full_url = req.url().to_string();
        let (url, query) = full_url.split_once('?').unwrap_or((full_url.as_str(), ""));
        if url == "/__reload" {
            let v = version.load(Ordering::SeqCst).to_string();
            let _ = req.respond(Response::from_string(v));
            continue;
        }
        if url == "/__layout" && *req.method() == Method::Post {
            let mut body = String::new();
            const MAX_BODY: u64 = 2 * 1024 * 1024;
            if req.as_reader().take(MAX_BODY + 1).read_to_string(&mut body).is_err()
                || body.len() as u64 > MAX_BODY
            {
                let _ = req.respond(
                    Response::from_string(r#"{"error":"Invalid or oversized payload"}"#)
                        .with_status_code(StatusCode(400)),
                );
                continue;
            }
            let incoming: LayoutOverrides = match serde_json::from_str(&body) {
                Ok(v) => v,
                Err(e) => {
                    let _ = req.respond(
                        Response::from_string(
                            serde_json::json!({ "error": format!("Invalid JSON: {e}") }).to_string(),
                        )
                        .with_status_code(StatusCode(400)),
                    );
                    continue;
                }
            };
            let mut existing = load_layout_overrides(&layout_path)
                .ok()
                .flatten()
                .unwrap_or_default();
            merge_scope_overrides(&mut existing, incoming);
            if let Err(e) = save_layout_overrides(&layout_path, &existing) {
                let _ = req.respond(
                    Response::from_string(serde_json::json!({ "error": e }).to_string())
                        .with_status_code(StatusCode(500)),
                );
                continue;
            }
            match build_artifacts() {
                Ok(built) => {
                    if let Ok(mut guard) = state.write() {
                        *guard = (built.html, built.embed);
                    }
                    let next_v = version.fetch_add(1, Ordering::SeqCst) + 1;
                    let json_resp = serde_json::json!({ "ok": true, "version": next_v }).to_string();
                    let resp = Response::from_string(json_resp).with_header(
                        Header::from_bytes("Content-Type", "application/json; charset=utf-8").unwrap(),
                    );
                    let _ = req.respond(resp);
                }
                Err(e) => {
                    let _ = req.respond(
                        Response::from_string(serde_json::json!({ "error": e }).to_string())
                            .with_status_code(StatusCode(500)),
                    );
                }
            }
            continue;
        }
        if url == "/__layout" && *req.method() == Method::Delete {
            let scope_param = query_param(query, "scope");
            let mut existing = load_layout_overrides(&layout_path)
                .ok()
                .flatten()
                .unwrap_or_default();
            if let Some(ref sid) = scope_param {
                existing.scopes.remove(sid);
            } else {
                existing.scopes.clear();
            }
            if let Err(e) = save_layout_overrides(&layout_path, &existing) {
                let _ = req.respond(
                    Response::from_string(serde_json::json!({ "error": e }).to_string())
                        .with_status_code(StatusCode(500)),
                );
                continue;
            }
            match build_artifacts() {
                Ok(built) => {
                    if let Ok(mut guard) = state.write() {
                        *guard = (built.html, built.embed);
                    }
                    let next_v = version.fetch_add(1, Ordering::SeqCst) + 1;
                    let scope_layout = scope_param
                        .as_deref()
                        .and_then(|sid| built.graph.scopes.get(sid));
                    let json_resp = serde_json::json!({
                        "ok": true,
                        "version": next_v,
                        "scope": scope_layout,
                    })
                    .to_string();
                    let resp = Response::from_string(json_resp).with_header(
                        Header::from_bytes("Content-Type", "application/json; charset=utf-8").unwrap(),
                    );
                    let _ = req.respond(resp);
                }
                Err(e) => {
                    let _ = req.respond(
                        Response::from_string(serde_json::json!({ "error": e }).to_string())
                            .with_status_code(StatusCode(500)),
                    );
                }
            }
            continue;
        }
        if url == "/embed.js" {
            let embed = state
                .read()
                .map(|g| g.1.clone())
                .unwrap_or_default();
            let resp = Response::from_string(embed).with_header(
                Header::from_bytes("Content-Type", "application/javascript; charset=utf-8").unwrap(),
            );
            let _ = req.respond(resp);
            continue;
        }
        let html = state
            .read()
            .map(|g| g.0.clone())
            .unwrap_or_default();
        let resp = Response::from_string(html).with_header(
            Header::from_bytes("Content-Type", "text/html; charset=utf-8").unwrap(),
        );
        let _ = req.respond(resp);
    }

    0
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct TraceJsonOutput<'a> {
    total_specs: usize,
    traced_specs: usize,
    dangling_count: usize,
    specs: Vec<&'a see4spec_core::ir::GraphSpec>,
    dangling: Vec<DanglingJson<'a>>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DanglingJson<'a> {
    spec_id: &'a str,
    file: &'a str,
    line: usize,
    symbol: &'a str,
}

fn cmd_trace(entry: &Path, results: &[PathBuf], format: TraceFormat) -> i32 {
    let Ok(res) = run_pipeline(entry, results, false, false, true, None) else {
        return 1;
    };
    if res.has_errors {
        return 1;
    }

    let total_specs = res.graph.specs.len();
    let traced_specs = res
        .graph
        .specs
        .values()
        .filter(|s| s.verify_state != VerifyState::Untraced)
        .count();

    match format {
        TraceFormat::Json => {
            let payload = TraceJsonOutput {
                total_specs,
                traced_specs,
                dangling_count: res.trace_report.dangling.len(),
                specs: res.graph.specs.values().collect(),
                dangling: res
                    .trace_report
                    .dangling
                    .iter()
                    .map(|d| DanglingJson {
                        spec_id: &d.spec_id,
                        file: &d.file,
                        line: d.line,
                        symbol: &d.symbol,
                    })
                    .collect(),
            };
            println!("{}", serde_json::to_string_pretty(&payload).unwrap());
        }
        TraceFormat::Text => {
            println!(
                "Specification Traceability ({traced_specs}/{total_specs} specs traced, {} source files scanned)",
                res.trace_report.files_scanned
            );
            println!("{:<16} {:<10} {:<10} TITLE", "SPEC ID", "STATE", "TRACES");
            for sp in res.graph.specs.values() {
                println!(
                    "{:<16} {:<10} {:<10} {}",
                    sp.id,
                    format!("{:?}", sp.verify_state).to_lowercase(),
                    sp.traces.len(),
                    sp.title
                );
                for tr in &sp.traces {
                    let res_str = tr
                        .result
                        .as_ref()
                        .map(|r| format!(" [{:?}]", r.status).to_lowercase())
                        .unwrap_or_default();
                    println!("    -> {} ({}:{}){}", tr.symbol, tr.file, tr.line, res_str);
                }
            }
            if !res.trace_report.dangling.is_empty() {
                println!("\nDangling @spec annotations:");
                for d in &res.trace_report.dangling {
                    println!("  - {} at {}:{} ({})", d.spec_id, d.file, d.line, d.symbol);
                }
            }
        }
    }
    0
}

fn cmd_context(target: &str, entry: &Path, hops: usize, format: ContextFormat) -> i32 {
    let Ok(res) = run_pipeline(entry, &[], false, false, true, None) else {
        return 1;
    };
    let Some(slice) = extract_context(&res.graph, target, hops) else {
        eprintln!("error: node or spec ID `{target}` not found");
        return 1;
    };

    match format {
        ContextFormat::Json => {
            println!("{}", serde_json::to_string_pretty(&slice).unwrap());
        }
        ContextFormat::Md => {
            print!("{}", render_context_markdown(&slice));
        }
    }
    0
}

fn cmd_schema(out: &Path) -> i32 {
    if let Some(parent) = out.parent() {
        if !parent.as_os_str().is_empty() {
            if let Err(e) = fs::create_dir_all(parent) {
                eprintln!("error: failed to create directory `{}`: {e}", parent.display());
                return 1;
            }
        }
    }
    match export_json_schema() {
        Ok(json) => {
            if let Err(e) = fs::write(out, json) {
                eprintln!("error: failed to write schema `{}`: {e}", out.display());
                return 1;
            }
            println!("Wrote JSON Schema to `{}`", out.display());
            0
        }
        Err(e) => {
            eprintln!("error: failed to generate JSON Schema: {e}");
            1
        }
    }
}

fn cmd_mcp(entry: &Path, results: &[PathBuf]) -> i32 {
    let workspace_root = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let cfg = McpServerConfig {
        entry: entry.to_path_buf(),
        results: results.to_vec(),
        workspace_root,
    };
    let stdin = io::stdin();
    let stdout = io::stdout();
    if let Err(e) = serve_stdio(&cfg, BufReader::new(stdin.lock()), stdout.lock()) {
        eprintln!("error: MCP stdio loop failed: {e}");
        return 1;
    }
    0
}

fn cmd_lsp(entry: &Path, results: &[PathBuf], strict: bool) -> i32 {
    let mut cfg = LspConfig::new(entry.to_path_buf(), results.to_vec());
    cfg.strict = strict;
    let stdin = io::stdin();
    let stdout = io::stdout();
    if let Err(e) = serve_lsp(BufReader::new(stdin.lock()), stdout.lock(), cfg) {
        eprintln!("error: LSP stdio loop failed: {e}");
        return 1;
    }
    0
}

enum ResolvedSnapshot {
    Path { entry: PathBuf, root: PathBuf },
    TempGit { _tmp: TempDir, entry: PathBuf, root: PathBuf },
}

impl ResolvedSnapshot {
    fn entry(&self) -> &Path {
        match self {
            Self::Path { entry, .. } | Self::TempGit { entry, .. } => entry,
        }
    }
    fn root(&self) -> &Path {
        match self {
            Self::Path { root, .. } | Self::TempGit { root, .. } => root,
        }
    }
}

fn resolve_diff_target(spec: &str, default_entry: &Path) -> Result<ResolvedSnapshot, String> {
    let p = Path::new(spec);
    if p.exists() {
        if p.is_file() {
            let root = p
                .parent()
                .and_then(|d| d.parent())
                .unwrap_or_else(|| Path::new("."))
                .to_path_buf();
            return Ok(ResolvedSnapshot::Path {
                entry: p.to_path_buf(),
                root,
            });
        }
        let candidate_arch = p.join(default_entry);
        if candidate_arch.exists() {
            return Ok(ResolvedSnapshot::Path {
                entry: candidate_arch,
                root: p.to_path_buf(),
            });
        }
        let candidate_idx = p.join("index.yaml");
        if candidate_idx.exists() {
            return Ok(ResolvedSnapshot::Path {
                entry: candidate_idx,
                root: p.to_path_buf(),
            });
        }
        return Err(format!(
            "Directory `{}` contains neither `{}` nor `index.yaml`",
            p.display(),
            default_entry.display()
        ));
    }

    let tmp = TempDir::new().map_err(|e| format!("Failed to create temp dir: {e}"))?;
    let mut git = Command::new("git")
        .args(["archive", "--format=tar", spec])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Failed to invoke `git archive`: {e}"))?;

    let git_stdout = git.stdout.take().ok_or("Missing git archive stdout")?;
    let tar_status = Command::new("tar")
        .arg("-xf")
        .arg("-")
        .arg("-C")
        .arg(tmp.path())
        .stdin(git_stdout)
        .status()
        .map_err(|e| format!("Failed to invoke `tar`: {e}"))?;

    let git_out = git
        .wait_with_output()
        .map_err(|e| format!("Failed waiting on git archive: {e}"))?;
    if !git_out.status.success() || !tar_status.success() {
        let stderr = String::from_utf8_lossy(&git_out.stderr);
        return Err(format!(
            "Could not resolve `{spec}` as a path or git ref ({})",
            stderr.trim()
        ));
    }

    let entry = tmp.path().join(default_entry);
    if !entry.exists() {
        return Err(format!(
            "Entry `{}` not found at git ref `{spec}`",
            default_entry.display()
        ));
    }
    let root = tmp.path().to_path_buf();
    Ok(ResolvedSnapshot::TempGit {
        _tmp: tmp,
        entry,
        root,
    })
}

fn compile_snapshot_for_diff(snap: &ResolvedSnapshot) -> Result<CompiledGraph, i32> {
    let loaded = match load_project(snap.entry()) {
        Ok(p) => p,
        Err(errs) => {
            print_load_errors(&errs);
            return Err(1);
        }
    };
    let mut compiled = compile_project(&loaded, false);
    if print_compile_diagnostics(&compiled.diagnostics) {
        return Err(1);
    }
    let roots = if compiled.source_roots.is_empty() {
        vec![snap.root().to_path_buf()]
    } else {
        compiled
            .source_roots
            .iter()
            .map(|r| {
                if r.is_absolute() {
                    r.clone()
                } else {
                    snap.root().join(r)
                }
            })
            .collect()
    };
    hydrate_and_import_specs(&mut compiled.graph, &roots, snap.root());
    Ok(compiled.graph)
}

fn cmd_diff(
    base: &str,
    head: Option<&str>,
    entry: &Path,
    out: &Path,
    format: DiffFormat,
) -> i32 {
    let base_snap = match resolve_diff_target(base, entry) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("error: {e}");
            return 1;
        }
    };
    let head_label = head.unwrap_or("WORKTREE");
    let head_snap = if let Some(h) = head {
        match resolve_diff_target(h, entry) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("error: {e}");
                return 1;
            }
        }
    } else {
        let root = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        ResolvedSnapshot::Path {
            entry: entry.to_path_buf(),
            root,
        }
    };

    let Ok(base_graph) = compile_snapshot_for_diff(&base_snap) else {
        return 1;
    };
    let Ok(head_graph) = compile_snapshot_for_diff(&head_snap) else {
        return 1;
    };

    let (mut merged, summary) = compute_graph_diff(&base_graph, &head_graph, base, head_label);

    match format {
        DiffFormat::Json => {
            println!("{}", serde_json::to_string_pretty(&summary).unwrap());
        }
        DiffFormat::Md => {
            print!("{}", render_diff_markdown(&summary));
        }
        DiffFormat::Html => {
            compile_all_docs(&mut merged);
            layout_graph(&mut merged);
            if let Err(e) = write_bundle(&merged, out, true) {
                eprintln!("error: {e}");
                return 1;
            }
            println!(
                "Diff `{}` → `{}` written to `{}` (+{} added, ~{} modified, -{} removed)",
                summary.base_label,
                summary.head_label,
                out.display(),
                summary.counts.added,
                summary.counts.modified,
                summary.counts.removed
            );
        }
    }
    0
}

fn cmd_docs(format: DocsFormat, out: Option<&Path>) -> i32 {
    let reference = docs::build_reference_doc(&Cli::command());
    let rendered = match format {
        DocsFormat::Json => match serde_json::to_string_pretty(&reference) {
            Ok(mut s) => {
                s.push('\n');
                s
            }
            Err(e) => {
                eprintln!("error: failed to serialize reference docs: {e}");
                return 1;
            }
        },
        DocsFormat::Md => docs::render_reference_markdown(&reference),
    };

    if let Some(path) = out {
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            if let Err(e) = fs::create_dir_all(parent) {
                eprintln!("error: failed to create `{}`: {e}", parent.display());
                return 1;
            }
        }
        if let Err(e) = fs::write(path, rendered) {
            eprintln!("error: failed to write `{}`: {e}", path.display());
            return 1;
        }
        println!("Wrote reference docs to `{}`", path.display());
    } else {
        print!("{rendered}");
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_helpers_decode_query_params_resolve_layout_and_compute_offsets() {
        assert_eq!(percent_decode("hello%20world+ok%2F1"), "hello world ok/1");
        assert_eq!(query_param("a=1&scope=see4spec.core&b=2", "scope").as_deref(), Some("see4spec.core"));
        assert_eq!(query_param("a=1", "missing"), None);

        assert_eq!(
            resolve_layout_path(Path::new("arch/index.yaml"), None),
            PathBuf::from("arch/.arch-layout.json")
        );
        assert_eq!(
            resolve_layout_path(Path::new("arch/index.yaml"), Some(Path::new("custom.json"))),
            PathBuf::from("custom.json")
        );

        let src = "line1\nline2_abc\nline3";
        assert_eq!(line_col_to_offset(src, 1, 1), 0);
        assert_eq!(line_col_to_offset(src, 2, 3), 8);
    }
}
