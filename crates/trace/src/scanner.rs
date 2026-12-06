use see4spec_core::ir::{CompiledGraph, TestTrace};
use ignore::WalkBuilder;
use regex::Regex;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use tree_sitter::{Node, Parser};

#[derive(Debug, Clone)]
pub struct DanglingSpecRef {
    pub spec_id: String,
    pub file: String,
    pub line: usize,
    pub col: usize,
    pub symbol: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceCommentSpan {
    pub start_byte: usize,
    pub end_byte: usize,
    pub symbol: Option<String>,
    pub language: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodeSpecTagKind {
    Trace,
    Def,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodeSpecTag {
    pub kind: CodeSpecTagKind,
    pub spec_id: String,
    pub line0: usize,
    pub tag_start_col0: usize,
    pub id_start_col0: usize,
    pub id_end_col0: usize,
    pub symbol: Option<String>,
    pub language: &'static str,
}

pub fn is_supported_source_ext(ext: &str) -> bool {
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "rs" | "ts"
            | "mts"
            | "tsx"
            | "js"
            | "mjs"
            | "jsx"
            | "py"
            | "go"
            | "java"
            | "kt"
            | "rb"
            | "sh"
            | "c"
            | "cc"
            | "cpp"
            | "h"
            | "cs"
    )
}

#[derive(Debug, Clone)]
pub struct TraceScanReport {
    pub files_scanned: usize,
    pub traces_linked: usize,
    pub dangling: Vec<DanglingSpecRef>,
}

pub trait LanguageScanner {
    fn language_name(&self) -> &'static str;
    fn supports_extension(&self, ext: &str) -> bool;
    fn scan(&self, source: &str, rel_path: &str) -> Vec<(String, TestTrace)>;
}

pub struct RustScanner;
pub struct TypeScriptScanner {
    tsx: bool,
}
pub struct PythonScanner;
pub struct GoScanner;
pub struct FallbackCommentScanner;

impl LanguageScanner for RustScanner {
    fn language_name(&self) -> &'static str {
        "rust"
    }

    fn supports_extension(&self, ext: &str) -> bool {
        ext.eq_ignore_ascii_case("rs")
    }

    fn scan(&self, source: &str, rel_path: &str) -> Vec<(String, TestTrace)> {
        let mut parser = Parser::new();
        if parser
            .set_language(&tree_sitter_rust::LANGUAGE.into())
            .is_err()
        {
            return Vec::new();
        }
        let Some(tree) = parser.parse(source, None) else {
            return Vec::new();
        };

        let re = spec_tag_regex();
        let mut out = Vec::new();
        let bytes = source.as_bytes();
        visit_ts_nodes(tree.root_node(), &mut |node| {
            let kind = node.kind();
            if kind == "line_comment" || kind == "block_comment" {
                if let Ok(text) = node.utf8_text(bytes) {
                    let line = node.start_position().row + 1;
                    let symbol = find_rust_symbol(node, bytes)
                        .unwrap_or_else(|| format!("line:{line}"));
                    for cap in re.captures_iter(text) {
                        if let Some(m) = cap.get(1) {
                            out.push((
                                m.as_str().to_string(),
                                TestTrace {
                                    file: rel_path.to_string(),
                                    line,
                                    symbol: symbol.clone(),
                                    language: "rust".to_string(),
                                    result: None,
                                },
                            ));
                        }
                    }
                }
            }
        });
        out
    }
}

impl LanguageScanner for TypeScriptScanner {
    fn language_name(&self) -> &'static str {
        if self.tsx {
            "tsx"
        } else {
            "typescript"
        }
    }

    fn supports_extension(&self, ext: &str) -> bool {
        if self.tsx {
            ext.eq_ignore_ascii_case("tsx") || ext.eq_ignore_ascii_case("jsx")
        } else {
            ext.eq_ignore_ascii_case("ts")
                || ext.eq_ignore_ascii_case("mts")
                || ext.eq_ignore_ascii_case("js")
                || ext.eq_ignore_ascii_case("mjs")
        }
    }

    fn scan(&self, source: &str, rel_path: &str) -> Vec<(String, TestTrace)> {
        let mut parser = Parser::new();
        let lang = if self.tsx {
            tree_sitter_typescript::LANGUAGE_TSX.into()
        } else {
            tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into()
        };
        if parser.set_language(&lang).is_err() {
            return Vec::new();
        }
        let Some(tree) = parser.parse(source, None) else {
            return Vec::new();
        };

        let re = spec_tag_regex();
        let mut out = Vec::new();
        let bytes = source.as_bytes();
        visit_ts_nodes(tree.root_node(), &mut |node| {
            if node.kind() == "comment" {
                if let Ok(text) = node.utf8_text(bytes) {
                    let line = node.start_position().row + 1;
                    let symbol = find_ts_symbol(node, bytes)
                        .unwrap_or_else(|| format!("line:{line}"));
                    for cap in re.captures_iter(text) {
                        if let Some(m) = cap.get(1) {
                            out.push((
                                m.as_str().to_string(),
                                TestTrace {
                                    file: rel_path.to_string(),
                                    line,
                                    symbol: symbol.clone(),
                                    language: self.language_name().to_string(),
                                    result: None,
                                },
                            ));
                        }
                    }
                }
            }
        });
        out
    }
}

impl LanguageScanner for PythonScanner {
    fn language_name(&self) -> &'static str {
        "python"
    }

    fn supports_extension(&self, ext: &str) -> bool {
        ext.eq_ignore_ascii_case("py")
    }

    fn scan(&self, source: &str, rel_path: &str) -> Vec<(String, TestTrace)> {
        let mut parser = Parser::new();
        if parser
            .set_language(&tree_sitter_python::LANGUAGE.into())
            .is_err()
        {
            return Vec::new();
        }
        let Some(tree) = parser.parse(source, None) else {
            return Vec::new();
        };

        let re = spec_tag_regex();
        let mut out = Vec::new();
        let bytes = source.as_bytes();
        visit_ts_nodes(tree.root_node(), &mut |node| {
            let is_docstring = node.kind() == "string"
                && node.parent().is_some_and(|p| p.kind() == "expression_statement")
                && node
                    .parent()
                    .and_then(|p| p.parent())
                    .is_some_and(|gp| gp.kind() == "block" || gp.kind() == "module");
            if node.kind() == "comment" || is_docstring {
                if let Ok(text) = node.utf8_text(bytes) {
                    let line = node.start_position().row + 1;
                    let symbol = find_python_symbol(node, bytes)
                        .unwrap_or_else(|| format!("line:{line}"));
                    for cap in re.captures_iter(text) {
                        if let Some(m) = cap.get(1) {
                            out.push((
                                m.as_str().to_string(),
                                TestTrace {
                                    file: rel_path.to_string(),
                                    line,
                                    symbol: symbol.clone(),
                                    language: "python".to_string(),
                                    result: None,
                                },
                            ));
                        }
                    }
                }
            }
        });
        out
    }
}

impl LanguageScanner for GoScanner {
    fn language_name(&self) -> &'static str {
        "go"
    }

    fn supports_extension(&self, ext: &str) -> bool {
        ext.eq_ignore_ascii_case("go")
    }

    fn scan(&self, source: &str, rel_path: &str) -> Vec<(String, TestTrace)> {
        let mut parser = Parser::new();
        if parser
            .set_language(&tree_sitter_go::LANGUAGE.into())
            .is_err()
        {
            return Vec::new();
        }
        let Some(tree) = parser.parse(source, None) else {
            return Vec::new();
        };

        let re = spec_tag_regex();
        let mut out = Vec::new();
        let bytes = source.as_bytes();
        visit_ts_nodes(tree.root_node(), &mut |node| {
            if node.kind() == "comment" {
                if let Ok(text) = node.utf8_text(bytes) {
                    let line = node.start_position().row + 1;
                    let symbol = find_go_symbol(node, bytes)
                        .unwrap_or_else(|| format!("line:{line}"));
                    for cap in re.captures_iter(text) {
                        if let Some(m) = cap.get(1) {
                            out.push((
                                m.as_str().to_string(),
                                TestTrace {
                                    file: rel_path.to_string(),
                                    line,
                                    symbol: symbol.clone(),
                                    language: "go".to_string(),
                                    result: None,
                                },
                            ));
                        }
                    }
                }
            }
        });
        out
    }
}

impl LanguageScanner for FallbackCommentScanner {
    fn language_name(&self) -> &'static str {
        "generic"
    }

    fn supports_extension(&self, ext: &str) -> bool {
        matches!(
            ext.to_ascii_lowercase().as_str(),
            "java" | "kt" | "rb" | "sh" | "c" | "cc" | "cpp" | "h" | "cs"
        )
    }

    fn scan(&self, source: &str, rel_path: &str) -> Vec<(String, TestTrace)> {
        let tag_re = spec_tag_regex();
        let fn_re =
            Regex::new(r"(?i)^\s*(?:async\s+)?(?:def|func|fn|function|test|it)\s+([A-Za-z0-9_]+)")
                .unwrap();
        let lines: Vec<&str> = source.lines().collect();
        let mut out = Vec::new();
        for (idx, line_str) in lines.iter().enumerate() {
            let trimmed = line_str.trim_start();
            let is_comment = trimmed.starts_with("//")
                || trimmed.starts_with('#')
                || trimmed.starts_with("/*")
                || trimmed.starts_with('*')
                || trimmed.starts_with("--");
            if !is_comment {
                continue;
            }
            let symbol = lines
                .get(idx + 1..)
                .and_then(|rest| rest.iter().take(6).find_map(|l| fn_re.captures(l)))
                .and_then(|c| c.get(1))
                .map(|m| m.as_str().to_string())
                .unwrap_or_else(|| format!("line:{}", idx + 1));

            for cap in tag_re.captures_iter(line_str) {
                if let Some(m) = cap.get(1) {
                    out.push((
                        m.as_str().to_string(),
                        TestTrace {
                            file: rel_path.to_string(),
                            line: idx + 1,
                            symbol: symbol.clone(),
                            language: "generic".to_string(),
                            result: None,
                        },
                    ));
                }
            }
        }
        out
    }
}

fn spec_tag_regex() -> Regex {
    Regex::new(r"@spec\s+([A-Za-z0-9][A-Za-z0-9_.:-]*)").unwrap()
}

fn visit_ts_nodes<F: FnMut(Node)>(root: Node, f: &mut F) {
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        f(node);
        let child_count = node.child_count();
        for i in (0..child_count).rev() {
            if let Some(ch) = node.child(i) {
                stack.push(ch);
            }
        }
    }
}

fn find_rust_symbol(comment: Node, bytes: &[u8]) -> Option<String> {
    // 1. Check following sibling function_item (including skipping attribute_item nodes)
    let mut sib = comment.next_named_sibling();
    while let Some(n) = sib {
        match n.kind() {
            "attribute_item" | "line_comment" | "block_comment" => {
                sib = n.next_named_sibling();
            }
            "function_item" => {
                if let Some(name) = n.child_by_field_name("name") {
                    return name.utf8_text(bytes).ok().map(|s| s.to_string());
                }
                break;
            }
            _ => break,
        }
    }

    // 2. Otherwise walk ancestors for enclosing function_item
    let mut curr = comment.parent();
    while let Some(n) = curr {
        if n.kind() == "function_item" {
            if let Some(name) = n.child_by_field_name("name") {
                return name.utf8_text(bytes).ok().map(|s| s.to_string());
            }
        }
        curr = n.parent();
    }
    None
}

fn find_ts_symbol(comment: Node, bytes: &[u8]) -> Option<String> {
    // Look at next sibling expression_statement -> call_expression (it("...", ...) / test("...", ...))
    // or function_declaration
    let mut sib = comment.next_named_sibling();
    while let Some(n) = sib {
        match n.kind() {
            "comment" => sib = n.next_named_sibling(),
            "expression_statement" => {
                if let Some(call) = n.named_child(0) {
                    if let Some(title) = extract_ts_test_call_name(call, bytes) {
                        return Some(title);
                    }
                }
                break;
            }
            "function_declaration" => {
                if let Some(name) = n.child_by_field_name("name") {
                    return name.utf8_text(bytes).ok().map(|s| s.to_string());
                }
                break;
            }
            _ => break,
        }
    }

    // Walk ancestors for enclosing test call or function
    let mut curr = comment.parent();
    while let Some(n) = curr {
        if n.kind() == "call_expression" {
            if let Some(title) = extract_ts_test_call_name(n, bytes) {
                return Some(title);
            }
        }
        if n.kind() == "function_declaration" || n.kind() == "method_definition" {
            if let Some(name) = n.child_by_field_name("name") {
                return name.utf8_text(bytes).ok().map(|s| s.to_string());
            }
        }
        curr = n.parent();
    }
    None
}

fn extract_ts_test_call_name(call: Node, bytes: &[u8]) -> Option<String> {
    if call.kind() != "call_expression" {
        return None;
    }
    let fn_node = call.child_by_field_name("function")?;
    let fn_name = fn_node.utf8_text(bytes).ok()?;
    if !matches!(fn_name, "it" | "test" | "describe" | "it.only" | "test.only") {
        return None;
    }
    let args = call.child_by_field_name("arguments")?;
    let first_arg = args.named_child(0)?;
    if first_arg.kind() == "string" || first_arg.kind() == "template_string" {
        let raw = first_arg.utf8_text(bytes).ok()?;
        let trimmed = raw.trim_matches(|c| c == '"' || c == '\'' || c == '`');
        return Some(trimmed.to_string());
    }
    None
}

fn find_python_symbol(node: Node, bytes: &[u8]) -> Option<String> {
    let start_node = if node.kind() == "string" {
        node.parent().unwrap_or(node)
    } else {
        node
    };
    let mut sib = start_node.next_named_sibling();
    while let Some(n) = sib {
        match n.kind() {
            "comment" => sib = n.next_named_sibling(),
            "decorated_definition" => {
                for i in 0..n.named_child_count() {
                    if let Some(ch) = n.named_child(i) {
                        if matches!(ch.kind(), "function_definition" | "class_definition") {
                            if let Some(name) = ch.child_by_field_name("name") {
                                return name.utf8_text(bytes).ok().map(|s| s.to_string());
                            }
                        }
                    }
                }
                break;
            }
            "function_definition" | "class_definition" => {
                if let Some(name) = n.child_by_field_name("name") {
                    return name.utf8_text(bytes).ok().map(|s| s.to_string());
                }
                break;
            }
            _ => break,
        }
    }

    let mut curr = start_node.parent();
    while let Some(n) = curr {
        if matches!(n.kind(), "function_definition" | "class_definition") {
            if let Some(name) = n.child_by_field_name("name") {
                return name.utf8_text(bytes).ok().map(|s| s.to_string());
            }
        }
        curr = n.parent();
    }
    None
}

fn find_go_symbol(comment: Node, bytes: &[u8]) -> Option<String> {
    let mut sib = comment.next_named_sibling();
    while let Some(n) = sib {
        match n.kind() {
            "comment" => sib = n.next_named_sibling(),
            "function_declaration" | "method_declaration" => {
                if let Some(name) = n.child_by_field_name("name") {
                    return name.utf8_text(bytes).ok().map(|s| s.to_string());
                }
                break;
            }
            _ => break,
        }
    }

    let mut curr = comment.parent();
    while let Some(n) = curr {
        if matches!(n.kind(), "function_declaration" | "method_declaration") {
            if let Some(name) = n.child_by_field_name("name") {
                return name.utf8_text(bytes).ok().map(|s| s.to_string());
            }
        }
        curr = n.parent();
    }
    None
}

fn spec_def_tag_regex() -> Regex {
    Regex::new(r"@spec-def\s+([A-Za-z0-9][A-Za-z0-9_.:-]*)").unwrap()
}

fn trim_trailing_line_end(bytes: &[u8], start: usize, mut end: usize) -> usize {
    while end > start && matches!(bytes[end - 1], b'\n' | b'\r') {
        end -= 1;
    }
    end
}

pub fn extract_source_comments(source: &str, ext: &str) -> Vec<SourceCommentSpan> {
    let ext_l = ext.to_ascii_lowercase();
    let bytes = source.as_bytes();
    let mut out = Vec::new();

    match ext_l.as_str() {
        "rs" => {
            let mut parser = Parser::new();
            if parser
                .set_language(&tree_sitter_rust::LANGUAGE.into())
                .is_ok()
            {
                if let Some(tree) = parser.parse(source, None) {
                    visit_ts_nodes(tree.root_node(), &mut |node| {
                        let kind = node.kind();
                        if kind == "line_comment" || kind == "block_comment" {
                            let sb = node.start_byte();
                            let eb = trim_trailing_line_end(bytes, sb, node.end_byte());
                            out.push(SourceCommentSpan {
                                start_byte: sb,
                                end_byte: eb,
                                symbol: find_rust_symbol(node, bytes),
                                language: "rust",
                            });
                        }
                    });
                }
            }
        }
        "ts" | "mts" | "js" | "mjs" | "tsx" | "jsx" => {
            let is_tsx = matches!(ext_l.as_str(), "tsx" | "jsx");
            let lang_name = if is_tsx { "tsx" } else { "typescript" };
            let ts_lang = if is_tsx {
                tree_sitter_typescript::LANGUAGE_TSX.into()
            } else {
                tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into()
            };
            let mut parser = Parser::new();
            if parser.set_language(&ts_lang).is_ok() {
                if let Some(tree) = parser.parse(source, None) {
                    visit_ts_nodes(tree.root_node(), &mut |node| {
                        if node.kind() == "comment" {
                            let sb = node.start_byte();
                            let eb = trim_trailing_line_end(bytes, sb, node.end_byte());
                            out.push(SourceCommentSpan {
                                start_byte: sb,
                                end_byte: eb,
                                symbol: find_ts_symbol(node, bytes),
                                language: lang_name,
                            });
                        }
                    });
                }
            }
        }
        "py" => {
            let mut parser = Parser::new();
            if parser
                .set_language(&tree_sitter_python::LANGUAGE.into())
                .is_ok()
            {
                if let Some(tree) = parser.parse(source, None) {
                    visit_ts_nodes(tree.root_node(), &mut |node| {
                        let is_docstring = node.kind() == "string"
                            && node.parent().is_some_and(|p| p.kind() == "expression_statement")
                            && node
                                .parent()
                                .and_then(|p| p.parent())
                                .is_some_and(|gp| gp.kind() == "block" || gp.kind() == "module");
                        if node.kind() == "comment" || is_docstring {
                            let sb = node.start_byte();
                            let eb = trim_trailing_line_end(bytes, sb, node.end_byte());
                            out.push(SourceCommentSpan {
                                start_byte: sb,
                                end_byte: eb,
                                symbol: find_python_symbol(node, bytes),
                                language: "python",
                            });
                        }
                    });
                }
            }
        }
        "go" => {
            let mut parser = Parser::new();
            if parser
                .set_language(&tree_sitter_go::LANGUAGE.into())
                .is_ok()
            {
                if let Some(tree) = parser.parse(source, None) {
                    visit_ts_nodes(tree.root_node(), &mut |node| {
                        if node.kind() == "comment" {
                            let sb = node.start_byte();
                            let eb = trim_trailing_line_end(bytes, sb, node.end_byte());
                            out.push(SourceCommentSpan {
                                start_byte: sb,
                                end_byte: eb,
                                symbol: find_go_symbol(node, bytes),
                                language: "go",
                            });
                        }
                    });
                }
            }
        }
        ext_other if FallbackCommentScanner.supports_extension(ext_other) => {
            let fn_re = Regex::new(
                r"(?i)^\s*(?:async\s+)?(?:def|func|fn|function|test|it)\s+([A-Za-z0-9_]+)",
            )
            .unwrap();
            let line_refs: Vec<&str> = source.lines().collect();
            let mut line_offsets = Vec::with_capacity(line_refs.len());
            let mut offset = 0usize;
            for segment in source.split_inclusive('\n') {
                let end = offset + segment.trim_end_matches(['\r', '\n']).len();
                line_offsets.push((offset, end));
                offset += segment.len();
            }
            for (idx, line_str) in line_refs.iter().enumerate() {
                let trimmed = line_str.trim_start();
                let is_comment = trimmed.starts_with("//")
                    || trimmed.starts_with('#')
                    || trimmed.starts_with("/*")
                    || trimmed.starts_with('*')
                    || trimmed.starts_with("--");
                if !is_comment {
                    continue;
                }
                let symbol = line_refs
                    .get(idx + 1..)
                    .and_then(|rest| rest.iter().take(6).find_map(|l| fn_re.captures(l)))
                    .and_then(|c| c.get(1))
                    .map(|m| m.as_str().to_string());
                if let Some(&(sb, eb)) = line_offsets.get(idx) {
                    out.push(SourceCommentSpan {
                        start_byte: sb,
                        end_byte: eb,
                        symbol,
                        language: "generic",
                    });
                }
            }
        }
        _ => {}
    }

    out.sort_by_key(|s| s.start_byte);
    out
}

fn compute_line_starts(source: &str) -> Vec<usize> {
    let mut starts = vec![0usize];
    for (idx, &b) in source.as_bytes().iter().enumerate() {
        if b == b'\n' {
            starts.push(idx + 1);
        }
    }
    starts
}

fn byte_to_line_col0(source: &str, line_starts: &[usize], byte_idx: usize) -> (usize, usize) {
    let clamped = byte_idx.min(source.len());
    let line0 = line_starts
        .partition_point(|&s| s <= clamped)
        .saturating_sub(1);
    let col0 = source[line_starts[line0]..clamped].chars().count();
    (line0, col0)
}

fn has_leading_tag_boundary(source: &str, abs_tag_start: usize) -> bool {
    source[..abs_tag_start]
        .chars()
        .next_back()
        .is_none_or(|c| !(c.is_ascii_alphanumeric() || c == '_'))
}

pub fn extract_code_spec_tags(source: &str, ext: &str) -> Vec<CodeSpecTag> {
    let comments = extract_source_comments(source, ext);
    if comments.is_empty() {
        return Vec::new();
    }
    let line_starts = compute_line_starts(source);
    let trace_re = spec_tag_regex();
    let def_re = spec_def_tag_regex();
    let mut tags = Vec::new();

    for c in comments {
        let Some(text) = source.get(c.start_byte..c.end_byte) else {
            continue;
        };

        for (kind, re) in [
            (CodeSpecTagKind::Def, &def_re),
            (CodeSpecTagKind::Trace, &trace_re),
        ] {
            for cap in re.captures_iter(text) {
                let (Some(full), Some(id_m)) = (cap.get(0), cap.get(1)) else {
                    continue;
                };
                let abs_tag_start = c.start_byte + full.start();
                if !has_leading_tag_boundary(source, abs_tag_start) {
                    continue;
                }
                let clean_id = id_m.as_str().trim_end_matches([':', '.']);
                if clean_id.is_empty() {
                    continue;
                }
                let abs_id_start = c.start_byte + id_m.start();
                let abs_id_end = abs_id_start + clean_id.len();
                let (tag_line0, tag_col0) = byte_to_line_col0(source, &line_starts, abs_tag_start);
                let (id_line0, id_start_col0) =
                    byte_to_line_col0(source, &line_starts, abs_id_start);
                let (id_end_line0, id_end_col0) =
                    byte_to_line_col0(source, &line_starts, abs_id_end);
                if id_end_line0 != id_line0 {
                    continue;
                }
                let tag_start_col0 = if tag_line0 == id_line0 { tag_col0 } else { 0 };
                tags.push(CodeSpecTag {
                    kind,
                    spec_id: clean_id.to_string(),
                    line0: id_line0,
                    tag_start_col0,
                    id_start_col0,
                    id_end_col0,
                    symbol: c.symbol.clone(),
                    language: c.language,
                });
            }
        }
    }

    tags.sort_by(|a, b| {
        a.line0
            .cmp(&b.line0)
            .then_with(|| a.id_start_col0.cmp(&b.id_start_col0))
    });
    tags
}

pub fn scan_traces(
    graph: &mut CompiledGraph,
    roots: &[PathBuf],
    workspace_root: &Path,
) -> TraceScanReport {
    scan_traces_with_overlays(graph, roots, workspace_root, &HashMap::new())
}

pub fn scan_traces_with_overlays(
    graph: &mut CompiledGraph,
    roots: &[PathBuf],
    workspace_root: &Path,
    overlays: &HashMap<PathBuf, String>,
) -> TraceScanReport {
    for spec in graph.specs.values_mut() {
        spec.traces.clear();
    }

    let canon_ws = fs::canonicalize(workspace_root).unwrap_or_else(|_| workspace_root.to_path_buf());
    let canon_roots: Vec<PathBuf> = roots
        .iter()
        .map(|r| fs::canonicalize(r).unwrap_or_else(|_| r.clone()))
        .collect();

    let mut files_scanned = 0usize;
    let mut traces_linked = 0usize;
    let mut dangling = Vec::new();
    let mut seen_files = HashSet::new();
    let mut collected: BTreeMap<String, Vec<TestTrace>> = BTreeMap::new();

    let mut scan_file = |canon: &Path, ext: &str, src: &str| {
        files_scanned += 1;
        let rel = canon
            .strip_prefix(&canon_ws)
            .or_else(|_| canon.strip_prefix(workspace_root))
            .unwrap_or(canon)
            .to_string_lossy()
            .replace('\\', "/");

        for tag in extract_code_spec_tags(src, ext) {
            if tag.kind != CodeSpecTagKind::Trace {
                continue;
            }
            let line = tag.line0 + 1;
            let symbol = tag.symbol.unwrap_or_else(|| format!("line:{line}"));
            if graph.specs.contains_key(&tag.spec_id) {
                collected.entry(tag.spec_id).or_default().push(TestTrace {
                    file: rel.clone(),
                    line,
                    symbol,
                    language: tag.language.to_string(),
                    result: None,
                });
            } else {
                dangling.push(DanglingSpecRef {
                    spec_id: tag.spec_id,
                    file: rel.clone(),
                    line,
                    col: tag.id_start_col0 + 1,
                    symbol,
                });
            }
        }
    };

    for root in roots {
        if !root.exists() {
            continue;
        }
        for entry in WalkBuilder::new(root).build().flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let Ok(canon) = fs::canonicalize(path) else {
                continue;
            };
            if !seen_files.insert(canon.clone()) {
                continue;
            }
            let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
                continue;
            };
            if !is_supported_source_ext(ext) {
                continue;
            }
            let src = if let Some(ov) = overlays.get(&canon).or_else(|| overlays.get(path)) {
                ov.clone()
            } else if let Ok(disk) = fs::read_to_string(&canon) {
                disk
            } else {
                continue;
            };
            scan_file(&canon, ext, &src);
        }
    }

    // Also include unsaved overlays for files not yet on disk under any source root
    for (ov_path, src) in overlays {
        let canon = fs::canonicalize(ov_path).unwrap_or_else(|_| ov_path.clone());
        if !seen_files.insert(canon.clone()) {
            continue;
        }
        let Some(ext) = canon.extension().and_then(|e| e.to_str()) else {
            continue;
        };
        if !is_supported_source_ext(ext) {
            continue;
        }
        if !canon_roots.iter().any(|r| canon.starts_with(r)) {
            continue;
        }
        scan_file(&canon, ext, src);
    }

    for (spec_id, mut traces) in collected {
        traces.sort_by(|a, b| a.file.cmp(&b.file).then(a.line.cmp(&b.line)));
        traces_linked += traces.len();
        if let Some(spec) = graph.specs.get_mut(&spec_id) {
            spec.traces = traces;
        }
    }

    see4spec_core::ir::recompute_verification_rollups(graph);

    TraceScanReport {
        files_scanned,
        traces_linked,
        dangling,
    }
}
