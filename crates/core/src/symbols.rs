use crate::ast::SourceSpan;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SymbolSpan {
    pub file: PathBuf,
    pub line: usize, // 1-based
    pub col: usize,  // 1-based, points to inner text (after opening quote if quoted)
    pub len: usize,  // UTF-8 char count of token text
}

#[derive(Debug, Clone)]
pub struct NodeDefSymbol {
    pub canonical_id: String,
    pub raw_id: String,
    pub parent_id: Option<String>,
    pub span: SymbolSpan,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileRefKind {
    Import,
    Doc,
    Contract,
    SpecRef,
}

#[derive(Debug, Clone)]
pub struct FileRefSymbol {
    pub target: PathBuf,
    pub raw_path: String,
    pub kind: FileRefKind,
    pub span: SymbolSpan,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextEditPlan {
    pub span: SymbolSpan,
    pub new_text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SymbolHit {
    NodeDef(String),
    NodeRef(String),
    SpecDef(String),
    FlowDef(String),
    FileRef(PathBuf),
}

#[derive(Debug, Clone, Default)]
pub struct SymbolIndex {
    pub node_defs: BTreeMap<String, NodeDefSymbol>,
    pub node_refs: Vec<(String, SymbolSpan)>,
    pub spec_defs: BTreeMap<String, SymbolSpan>,
    pub flow_defs: BTreeMap<String, SymbolSpan>,
    pub file_refs: Vec<FileRefSymbol>,
}

/// Converts a `marked_yaml` scalar `SourceSpan` into an exact inner-text `SymbolSpan`,
/// skipping an opening single/double quote so rename edits preserve surrounding quotes.
pub fn locate_token_span(source: &str, span: &SourceSpan, value: &str) -> SymbolSpan {
    let mut col = span.col.max(1);
    if let Some(line_str) = source.lines().nth(span.line.saturating_sub(1)) {
        if let Some(ch) = line_str.chars().nth(col.saturating_sub(1)) {
            if ch == '"' || ch == '\'' {
                col += 1;
            }
        }
    }
    SymbolSpan {
        file: span.file.clone(),
        line: span.line.max(1),
        col,
        len: value.chars().count(),
    }
}

fn paths_match(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(ca), Ok(cb)) => ca == cb,
        _ => false,
    }
}

fn span_contains(span: &SymbolSpan, file: &Path, line: usize, col: usize) -> bool {
    if span.line != line || !paths_match(&span.file, file) {
        return false;
    }
    col >= span.col && col <= span.col + span.len
}

fn is_valid_identifier(s: &str) -> bool {
    !s.is_empty()
        && !s.starts_with('.')
        && !s.ends_with('.')
        && !s.contains("..")
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '-')
}

impl SymbolIndex {
    pub fn symbol_at(&self, file: &Path, line: usize, col: usize) -> Option<(SymbolHit, SymbolSpan)> {
        for (id, def) in &self.node_defs {
            if span_contains(&def.span, file, line, col) {
                return Some((SymbolHit::NodeDef(id.clone()), def.span.clone()));
            }
        }
        for (id, sp) in &self.node_refs {
            if span_contains(sp, file, line, col) {
                return Some((SymbolHit::NodeRef(id.clone()), sp.clone()));
            }
        }
        for (id, sp) in &self.spec_defs {
            if span_contains(sp, file, line, col) {
                return Some((SymbolHit::SpecDef(id.clone()), sp.clone()));
            }
        }
        for (id, sp) in &self.flow_defs {
            if span_contains(sp, file, line, col) {
                return Some((SymbolHit::FlowDef(id.clone()), sp.clone()));
            }
        }
        for fr in &self.file_refs {
            if span_contains(&fr.span, file, line, col) {
                return Some((SymbolHit::FileRef(fr.target.clone()), fr.span.clone()));
            }
        }
        None
    }

    pub fn references_for_node(&self, canonical_id: &str, include_decl: bool) -> Vec<SymbolSpan> {
        let mut out = Vec::new();
        if include_decl {
            if let Some(def) = self.node_defs.get(canonical_id) {
                out.push(def.span.clone());
            }
        }
        for (id, sp) in &self.node_refs {
            if id == canonical_id {
                out.push(sp.clone());
            }
        }
        out
    }

    pub fn plan_rename(&self, hit: &SymbolHit, new_name: &str) -> Result<Vec<TextEditPlan>, String> {
        let trimmed = new_name.trim();
        match hit {
            SymbolHit::NodeDef(old_canonical) | SymbolHit::NodeRef(old_canonical) => {
                if !is_valid_identifier(trimmed) {
                    return Err(format!(
                        "Invalid node identifier `{trimmed}`; use `[A-Za-z0-9._-]` without leading/trailing dots."
                    ));
                }
                let def = self
                    .node_defs
                    .get(old_canonical)
                    .ok_or_else(|| format!("Node `{old_canonical}` is not defined in YAML"))?;

                let (new_canonical, new_def_raw) = if let Some(pid) = &def.parent_id {
                    let prefix = format!("{pid}.");
                    let local_suffix = if trimmed.contains('.') {
                        trimmed.strip_prefix(&prefix).ok_or_else(|| {
                            format!(
                                "Cannot reparent child `{old_canonical}` via rename; expected prefix `{prefix}` or a local segment"
                            )
                        })?
                    } else {
                        trimmed
                    };
                    let next_canon = format!("{pid}.{local_suffix}");
                    let raw = if def.raw_id.contains('.') {
                        next_canon.clone()
                    } else {
                        local_suffix.to_string()
                    };
                    (next_canon, raw)
                } else {
                    (trimmed.to_string(), trimmed.to_string())
                };

                if new_canonical == *old_canonical {
                    return Ok(Vec::new());
                }
                if self.node_defs.contains_key(&new_canonical) {
                    return Err(format!(
                        "A node with canonical ID `{new_canonical}` already exists"
                    ));
                }

                let old_prefix = format!("{old_canonical}.");
                let mut edits = Vec::new();

                // Check collisions for any descendant moved under the new prefix
                for other_id in self.node_defs.keys() {
                    if let Some(rest) = other_id.strip_prefix(&old_prefix) {
                        let moved = format!("{new_canonical}.{rest}");
                        if self.node_defs.contains_key(&moved) {
                            return Err(format!(
                                "Renaming `{old_canonical}` -> `{new_canonical}` collides with existing node `{moved}`"
                            ));
                        }
                    }
                }

                // Target node's own YAML id field
                edits.push(TextEditPlan {
                    span: def.span.clone(),
                    new_text: new_def_raw,
                });

                // Descendant definitions that wrote a fully-qualified `id:` containing old_canonical prefix
                // (relative `id:` children inherit the parent prefix automatically).
                for (other_id, other_def) in &self.node_defs {
                    if other_id == old_canonical {
                        continue;
                    }
                    if let Some(rest) = other_def.raw_id.strip_prefix(&old_prefix) {
                        edits.push(TextEditPlan {
                            span: other_def.span.clone(),
                            new_text: format!("{new_canonical}.{rest}"),
                        });
                    }
                }

                // All node references (exact match or descendant path starting with `old_canonical.`)
                for (ref_id, ref_span) in &self.node_refs {
                    if ref_id == old_canonical {
                        edits.push(TextEditPlan {
                            span: ref_span.clone(),
                            new_text: new_canonical.clone(),
                        });
                    } else if let Some(rest) = ref_id.strip_prefix(&old_prefix) {
                        edits.push(TextEditPlan {
                            span: ref_span.clone(),
                            new_text: format!("{new_canonical}.{rest}"),
                        });
                    }
                }

                Ok(edits)
            }
            SymbolHit::SpecDef(old_spec_id) => {
                if !is_valid_identifier(trimmed) {
                    return Err(format!("Invalid spec identifier `{trimmed}`"));
                }
                let sp = self
                    .spec_defs
                    .get(old_spec_id)
                    .ok_or_else(|| format!("Spec `{old_spec_id}` is not defined"))?;
                if trimmed == old_spec_id {
                    return Ok(Vec::new());
                }
                if self.spec_defs.contains_key(trimmed) {
                    return Err(format!("Specification `{trimmed}` already exists"));
                }
                Ok(vec![TextEditPlan {
                    span: sp.clone(),
                    new_text: trimmed.to_string(),
                }])
            }
            SymbolHit::FlowDef(old_flow_id) => {
                if !is_valid_identifier(trimmed) {
                    return Err(format!("Invalid flow identifier `{trimmed}`"));
                }
                let sp = self
                    .flow_defs
                    .get(old_flow_id)
                    .ok_or_else(|| format!("Flow `{old_flow_id}` is not defined"))?;
                if trimmed == old_flow_id {
                    return Ok(Vec::new());
                }
                if self.flow_defs.contains_key(trimmed) {
                    return Err(format!("Flow `{trimmed}` already exists"));
                }
                Ok(vec![TextEditPlan {
                    span: sp.clone(),
                    new_text: trimmed.to_string(),
                }])
            }
            SymbolHit::FileRef(_) => Err("Renaming file paths is not supported".to_string()),
        }
    }
}
