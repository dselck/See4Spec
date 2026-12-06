use crate::schema_meta::ObjectScope;
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CursorKind {
    MappingKey { prefix: String },
    MappingValue { key: String, prefix: String },
    SequenceItem { list_key: String, prefix: String },
}

#[derive(Debug, Clone)]
pub struct CursorContext {
    pub scope: ObjectScope,
    pub cursor: CursorKind,
    pub existing_keys: HashSet<String>,
    pub sibling_values: HashMap<String, String>,
    pub replace_start_char: usize,
    pub replace_end_char: usize,
}

#[derive(Debug, Clone)]
enum StackFrameKind {
    Mapping {
        scope: ObjectScope,
        map_indent: usize,
        node_kind: Option<String>,
    },
    SeqList {
        list_key: String,
        parent_node_kind: Option<String>,
        seq_indent: Option<usize>,
    },
}

#[derive(Debug, Clone)]
struct StackFrame {
    owner_indent: usize,
    kind: StackFrameKind,
}

fn is_scalar_list_key(key: &str) -> bool {
    matches!(
        key,
        "imports"
            | "docs"
            | "source"
            | "roots"
            | "tags"
            | "tech"
            | "given"
            | "then"
            | "criteria"
    )
}

fn is_object_list_key(key: &str) -> bool {
    matches!(
        key,
        "nodes"
            | "children"
            | "uses"
            | "relations"
            | "specs"
            | "scenarios"
            | "flows"
            | "steps"
    )
}

fn child_scope_for_mapping_key(parent: &ObjectScope, key: &str) -> Option<ObjectScope> {
    match (parent, key) {
        (ObjectScope::Root, "project") => Some(ObjectScope::Project),
        (ObjectScope::Root, "source") => Some(ObjectScope::Source),
        (ObjectScope::Project, "theme") => Some(ObjectScope::ProjectTheme),
        (ObjectScope::ProjectTheme, "tokens") => Some(ObjectScope::ProjectThemeTokens),
        (ObjectScope::InlineUse | ObjectScope::Relation, "contract") => Some(ObjectScope::Contract),
        (ObjectScope::Spec, "spec_ref") => Some(ObjectScope::SpecRef),
        _ => None,
    }
}

fn item_scope_for_list_key(list_key: &str, parent_node_kind: Option<String>) -> Option<ObjectScope> {
    match list_key {
        "nodes" => Some(ObjectScope::Node { parent_kind: None }),
        "children" => Some(ObjectScope::Node {
            parent_kind: parent_node_kind,
        }),
        "uses" => Some(ObjectScope::InlineUse),
        "relations" => Some(ObjectScope::Relation),
        "specs" => Some(ObjectScope::Spec),
        "scenarios" => Some(ObjectScope::Scenario),
        "flows" => Some(ObjectScope::Flow),
        "steps" => Some(ObjectScope::FlowStep),
        _ => None,
    }
}

fn strip_comment(line: &str) -> &str {
    let mut in_single = false;
    let mut in_double = false;
    let mut escaped = false;
    for (idx, ch) in line.char_indices() {
        if in_double {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_double = false;
            }
            continue;
        }
        if in_single {
            if ch == '\'' {
                in_single = false;
            }
            continue;
        }
        match ch {
            '"' => in_double = true,
            '\'' => in_single = true,
            '#' if idx == 0 || line[..idx].ends_with(char::is_whitespace) => {
                return &line[..idx];
            }
            _ => {}
        }
    }
    line
}

fn unquote_scalar(s: &str) -> String {
    let t = s.trim();
    if t.len() >= 2 && ((t.starts_with('"') && t.ends_with('"')) || (t.starts_with('\'') && t.ends_with('\''))) {
        t[1..t.len() - 1].to_string()
    } else {
        t.to_string()
    }
}

fn split_kv(content: &str) -> Option<(&str, &str)> {
    let mut in_single = false;
    let mut in_double = false;
    let mut escaped = false;
    for (idx, ch) in content.char_indices() {
        if in_double {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_double = false;
            }
            continue;
        }
        if in_single {
            if ch == '\'' {
                in_single = false;
            }
            continue;
        }
        match ch {
            '"' => in_double = true,
            '\'' => in_single = true,
            ':' => {
                let after = &content[idx + 1..];
                if after.is_empty() || after.starts_with(char::is_whitespace) {
                    let key = content[..idx].trim();
                    if !key.is_empty() && !key.contains('[') && !key.contains('{') {
                        return Some((key, after.trim_start()));
                    }
                }
            }
            _ => {}
        }
    }
    None
}

fn is_dash_item(trimmed: &str) -> Option<&str> {
    if trimmed == "-" {
        Some("")
    } else {
        trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("-\t"))
    }
}

fn pop_frames_for_indent(stack: &mut Vec<StackFrame>, indent: usize, is_dash: bool) {
    while stack.len() > 1 {
        let top = stack.last().unwrap();
        let should_pop = match &top.kind {
            StackFrameKind::SeqList { seq_indent, .. } => {
                if indent < top.owner_indent {
                    true
                } else if indent == top.owner_indent {
                    !is_dash
                } else if let Some(si) = seq_indent {
                    indent < *si || (indent == *si && !is_dash)
                } else {
                    false
                }
            }
            StackFrameKind::Mapping { map_indent, .. } => {
                if indent < *map_indent {
                    true
                } else {
                    indent == *map_indent && is_dash
                }
            }
        };
        if should_pop {
            stack.pop();
        } else {
            break;
        }
    }
}

fn block_scalar_header(val: &str) -> bool {
    let t = val.trim();
    t == "|" || t == "|-" || t == "|+" || t == ">" || t == ">-" || t == ">+"
}

fn collect_mapping_siblings(
    lines: &[&str],
    cursor_line0: usize,
    active_map_indent: usize,
    scan_backward: bool,
) -> (HashSet<String>, HashMap<String, String>) {
    let mut keys = HashSet::new();
    let mut values = HashMap::new();
    let mut in_block_scalar_above: Option<usize> = None;

    if scan_backward && cursor_line0 > 0 {
        let mut back_keys: Vec<(String, Option<String>)> = Vec::new();
        let mut idx = cursor_line0 - 1;
        loop {
            let raw = lines[idx];
            let no_comment = strip_comment(raw);
            let trimmed = no_comment.trim();
            if !trimmed.is_empty() && trimmed != "---" && trimmed != "..." {
                let indent = no_comment.chars().take_while(|c| *c == ' ').count();
                let dash = is_dash_item(trimmed);
                if indent < active_map_indent {
                    // Check if this is `- key: val` starting the current mapping item at `seq_indent = active_map_indent - 2`
                    if let Some(after_dash) = dash {
                        if indent + 2 == active_map_indent {
                            if let Some((k, v)) = split_kv(after_dash.trim_start()) {
                                let clean_v = unquote_scalar(v);
                                back_keys.push((
                                    k.to_string(),
                                    if clean_v.is_empty() { None } else { Some(clean_v) },
                                ));
                            }
                        }
                    }
                    break;
                }
                if indent == active_map_indent {
                    if dash.is_some() {
                        break;
                    }
                    if let Some((k, v)) = split_kv(trimmed) {
                        if block_scalar_header(v) {
                            in_block_scalar_above = Some(indent);
                        }
                        let clean_v = unquote_scalar(v);
                        back_keys.push((
                            k.to_string(),
                            if clean_v.is_empty() { None } else { Some(clean_v) },
                        ));
                    }
                }
            }
            if idx == 0 {
                break;
            }
            idx -= 1;
        }
        let _ = in_block_scalar_above;
        for (k, v) in back_keys {
            keys.insert(k.clone());
            if let Some(val) = v {
                values.entry(k).or_insert(val);
            }
        }
    }

    // Scan forward for sibling keys in the same mapping item below cursor
    let mut fwd_block_scalar: Option<usize> = None;
    for raw in lines.iter().skip(cursor_line0 + 1) {
        let no_comment = strip_comment(raw);
        let trimmed = no_comment.trim();
        if trimmed.is_empty() || trimmed == "---" || trimmed == "..." {
            continue;
        }
        let indent = no_comment.chars().take_while(|c| *c == ' ').count();
        if let Some(b_indent) = fwd_block_scalar {
            if indent > b_indent {
                continue;
            }
            fwd_block_scalar = None;
        }
        let dash = is_dash_item(trimmed);
        if indent < active_map_indent {
            break;
        }
        if indent == active_map_indent {
            if dash.is_some() {
                break;
            }
            if let Some((k, v)) = split_kv(trimmed) {
                if block_scalar_header(v) {
                    fwd_block_scalar = Some(indent);
                }
                keys.insert(k.to_string());
                let clean_v = unquote_scalar(v);
                if !clean_v.is_empty() {
                    values.entry(k.to_string()).or_insert(clean_v);
                }
            }
        }
    }

    (keys, values)
}

fn find_inline_flow_list(prefix_before_cursor: &str) -> Option<(&str, String, usize)> {
    let (key, val_part) = split_kv(prefix_before_cursor.trim_start())?;
    let val_bytes = val_part.as_bytes();
    if !val_part.trim_start().starts_with('[') {
        return None;
    }
    let abs_val_start = prefix_before_cursor.len() - val_part.len();
    let open_rel = val_part.find('[')?;
    // Ignore if already closed before cursor (accounting for quotes)
    let after_open = &val_part[open_rel + 1..];
    let mut in_s = false;
    let mut in_d = false;
    let mut esc = false;
    let mut last_sep_byte = abs_val_start + open_rel + 1;
    let mut closed = false;
    for (idx, ch) in after_open.char_indices() {
        if in_d {
            if esc {
                esc = false;
            } else if ch == '\\' {
                esc = true;
            } else if ch == '"' {
                in_d = false;
            }
            continue;
        }
        if in_s {
            if ch == '\'' {
                in_s = false;
            }
            continue;
        }
        match ch {
            '"' => in_d = true,
            '\'' => in_s = true,
            ',' => last_sep_byte = abs_val_start + open_rel + 1 + idx + 1,
            ']' => {
                closed = true;
                break;
            }
            _ => {}
        }
    }
    if closed || val_bytes.is_empty() {
        return None;
    }
    let slice_after_sep = &prefix_before_cursor[last_sep_byte..];
    let ws_len = slice_after_sep
        .char_indices()
        .find(|(_, c)| !c.is_whitespace())
        .map(|(i, _)| i)
        .unwrap_or(slice_after_sep.len());
    let mut token_start_byte = last_sep_byte + ws_len;
    let raw_tok = &prefix_before_cursor[token_start_byte..];
    if raw_tok.starts_with('"') || raw_tok.starts_with('\'') {
        token_start_byte += 1;
    }
    let token_prefix = prefix_before_cursor[token_start_byte..].to_string();
    let replace_start_char = prefix_before_cursor[..token_start_byte].chars().count();
    Some((key, token_prefix, replace_start_char))
}

fn find_value_replace_start(line_prefix: &str, key_end_in_trimmed_plus_ws: usize) -> usize {
    let slice = &line_prefix[key_end_in_trimmed_plus_ws..];
    let mut char_start = line_prefix[..key_end_in_trimmed_plus_ws].chars().count();
    if slice.starts_with('"') || slice.starts_with('\'') {
        char_start += 1;
    }
    char_start
}

pub fn analyze_cursor(text: &str, line0: usize, char0: usize) -> CursorContext {
    let lines: Vec<&str> = text.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l)).collect();
    let mut stack = vec![StackFrame {
        owner_indent: 0,
        kind: StackFrameKind::Mapping {
            scope: ObjectScope::Root,
            map_indent: 0,
            node_kind: None,
        },
    }];

    let mut block_scalar_indent: Option<usize> = None;

    for raw in lines.iter().take(line0) {
        let no_comment = strip_comment(raw);
        let trimmed = no_comment.trim();
        if trimmed.is_empty() || trimmed == "---" || trimmed == "..." {
            continue;
        }
        let indent = no_comment.chars().take_while(|c| *c == ' ').count();

        if let Some(b_indent) = block_scalar_indent {
            if indent > b_indent {
                continue;
            }
            block_scalar_indent = None;
        }

        let dash_rest = is_dash_item(trimmed);
        pop_frames_for_indent(&mut stack, indent, dash_rest.is_some());

        if let Some(after_dash) = dash_rest {
            // Update seq_indent on the active SeqList if present
            let seq_info = if let Some(top) = stack.last_mut() {
                if let StackFrameKind::SeqList {
                    list_key,
                    parent_node_kind,
                    seq_indent,
                } = &mut top.kind
                {
                    if seq_indent.is_none() {
                        *seq_indent = Some(indent);
                    }
                    Some((list_key.clone(), parent_node_kind.clone()))
                } else {
                    None
                }
            } else {
                None
            };

            if let Some((list_key, parent_node_kind)) = seq_info {
                if let Some(item_scope) = item_scope_for_list_key(&list_key, parent_node_kind) {
                    let item_map_indent = indent + 2;
                    let mut initial_node_kind = None;
                    let mut nested_after: Option<(String, String)> = None;

                    let after_ws = after_dash.trim_start();
                    if let Some((k, v)) = split_kv(after_ws) {
                        let clean_v = unquote_scalar(v);
                        if matches!(item_scope, ObjectScope::Node { .. }) && k == "kind" && !clean_v.is_empty()
                        {
                            initial_node_kind = Some(clean_v);
                        } else if v.is_empty() {
                            nested_after = Some((k.to_string(), v.to_string()));
                        } else if block_scalar_header(v) {
                            block_scalar_indent = Some(item_map_indent);
                        }
                    }

                    stack.push(StackFrame {
                        owner_indent: indent,
                        kind: StackFrameKind::Mapping {
                            scope: item_scope.clone(),
                            map_indent: item_map_indent,
                            node_kind: initial_node_kind.clone(),
                        },
                    });

                    if let Some((nk, _)) = nested_after {
                        if let Some(child_scope) = child_scope_for_mapping_key(&item_scope, &nk) {
                            stack.push(StackFrame {
                                owner_indent: item_map_indent,
                                kind: StackFrameKind::Mapping {
                                    scope: child_scope,
                                    map_indent: item_map_indent + 2,
                                    node_kind: None,
                                },
                            });
                        } else if is_scalar_list_key(&nk) || is_object_list_key(&nk) {
                            stack.push(StackFrame {
                                owner_indent: item_map_indent,
                                kind: StackFrameKind::SeqList {
                                    list_key: nk,
                                    parent_node_kind: initial_node_kind,
                                    seq_indent: None,
                                },
                            });
                        }
                    }
                }
            }
            continue;
        }

        // Ordinary `key: value` line
        if let Some((k, v)) = split_kv(trimmed) {
            if let Some(top) = stack.last_mut() {
                if let StackFrameKind::Mapping {
                    scope, node_kind, ..
                } = &mut top.kind
                {
                    let cur_scope = scope.clone();
                    if matches!(cur_scope, ObjectScope::Node { .. }) && k == "kind" {
                        let clean_v = unquote_scalar(v);
                        if !clean_v.is_empty() {
                            *node_kind = Some(clean_v);
                        }
                    }
                    let cur_node_kind = node_kind.clone();
                    if v.is_empty() {
                        if let Some(child_scope) = child_scope_for_mapping_key(&cur_scope, k) {
                            stack.push(StackFrame {
                                owner_indent: indent,
                                kind: StackFrameKind::Mapping {
                                    scope: child_scope,
                                    map_indent: indent + 2,
                                    node_kind: None,
                                },
                            });
                        } else if is_scalar_list_key(k) || is_object_list_key(k) {
                            stack.push(StackFrame {
                                owner_indent: indent,
                                kind: StackFrameKind::SeqList {
                                    list_key: k.to_string(),
                                    parent_node_kind: cur_node_kind,
                                    seq_indent: None,
                                },
                            });
                        }
                    } else if block_scalar_header(v) {
                        block_scalar_indent = Some(indent);
                    }
                }
            }
        }
    }

    // Now analyze cursor line itself
    let current_line = lines.get(line0).copied().unwrap_or("");
    let line_prefix: String = current_line.chars().take(char0).collect();
    let indent = line_prefix.chars().take_while(|c| *c == ' ').count();
    let trimmed_prefix = line_prefix.trim_start();
    let dash_cursor = is_dash_item(trimmed_prefix);

    pop_frames_for_indent(&mut stack, indent, dash_cursor.is_some());

    let replace_end_char = char0;

    // 1. Check inline flow array `[a, b` before normal key: val check
    let check_flow_target = if let Some(after_dash) = dash_cursor {
        let offset = line_prefix.len() - after_dash.len();
        find_inline_flow_list(after_dash).map(|(k, p, ch)| (k, p, line_prefix[..offset].chars().count() + ch))
    } else {
        find_inline_flow_list(&line_prefix)
    };
    if let Some((list_key, prefix, r_start)) = check_flow_target {
        let scope = match stack.last().map(|f| &f.kind) {
            Some(StackFrameKind::Mapping { scope, .. }) => scope.clone(),
            _ => ObjectScope::Root,
        };
        return CursorContext {
            scope,
            cursor: CursorKind::SequenceItem {
                list_key: list_key.to_string(),
                prefix,
            },
            existing_keys: HashSet::new(),
            sibling_values: HashMap::new(),
            replace_start_char: r_start,
            replace_end_char,
        };
    }

    // 2. Check cursor on `- ...` line
    if let Some(after_dash) = dash_cursor {
        let after_dash_trimmed = after_dash.trim_start();
        let dash_content_byte = line_prefix.len() - after_dash_trimmed.len();

        // Check active SeqList vs Mapping parent
        let seq_top = stack.iter().rev().find_map(|f| match &f.kind {
            StackFrameKind::SeqList {
                list_key,
                parent_node_kind,
                ..
            } if f.owner_indent <= indent => Some((list_key.clone(), parent_node_kind.clone())),
            _ => None,
        });

        if let Some((list_key, parent_node_kind)) = seq_top {
            if is_scalar_list_key(&list_key) {
                let mut r_byte = dash_content_byte;
                if after_dash_trimmed.starts_with('"') || after_dash_trimmed.starts_with('\'') {
                    r_byte += 1;
                }
                let prefix = line_prefix[r_byte..].to_string();
                let r_start = line_prefix[..r_byte].chars().count();
                return CursorContext {
                    scope: ObjectScope::Root,
                    cursor: CursorKind::SequenceItem { list_key, prefix },
                    existing_keys: HashSet::new(),
                    sibling_values: HashMap::new(),
                    replace_start_char: r_start,
                    replace_end_char,
                };
            }

            if let Some(item_scope) = item_scope_for_list_key(&list_key, parent_node_kind) {
                let item_map_indent = indent + 2;
                let (mut existing_keys, mut sibling_values) =
                    collect_mapping_siblings(&lines, line0, item_map_indent, false);

                if let Some((k, v)) = split_kv(after_dash_trimmed) {
                    let colon_rel = after_dash_trimmed.find(':').unwrap_or(after_dash_trimmed.len());
                    let after_colon = &after_dash_trimmed[colon_rel + 1..];
                    let ws_after_colon = after_colon.len() - after_colon.trim_start().len();
                    let val_start_byte = dash_content_byte + colon_rel + 1 + ws_after_colon;
                    let r_start = find_value_replace_start(&line_prefix, val_start_byte);
                    let prefix = line_prefix
                        .chars()
                        .skip(r_start)
                        .collect::<String>();
                    existing_keys.insert(k.to_string());
                    let clean_v = unquote_scalar(v);
                    if !clean_v.is_empty() {
                        sibling_values.insert(k.to_string(), clean_v);
                    }
                    return CursorContext {
                        scope: item_scope,
                        cursor: CursorKind::MappingValue {
                            key: k.to_string(),
                            prefix,
                        },
                        existing_keys,
                        sibling_values,
                        replace_start_char: r_start,
                        replace_end_char,
                    };
                }

                let r_start = line_prefix[..dash_content_byte].chars().count();
                return CursorContext {
                    scope: item_scope,
                    cursor: CursorKind::MappingKey {
                        prefix: after_dash_trimmed.to_string(),
                    },
                    existing_keys,
                    sibling_values,
                    replace_start_char: r_start,
                    replace_end_char,
                };
            }
        }
    }

    // 3. Ordinary mapping line (`key: value` or typing a new key)
    let active_frame = stack
        .iter()
        .rev()
        .find_map(|f| match &f.kind {
            StackFrameKind::Mapping {
                scope, map_indent, ..
            } => Some((scope.clone(), *map_indent)),
            _ => None,
        })
        .unwrap_or((ObjectScope::Root, 0));

    let (scope, active_map_indent) = active_frame;
    let (existing_keys, sibling_values) =
        collect_mapping_siblings(&lines, line0, active_map_indent, true);

    if let Some((k, _)) = split_kv(trimmed_prefix) {
        let trimmed_start_byte = line_prefix.len() - trimmed_prefix.len();
        let colon_rel = trimmed_prefix.find(':').unwrap_or(trimmed_prefix.len());
        let after_colon = &trimmed_prefix[colon_rel + 1..];
        let ws_after_colon = after_colon.len() - after_colon.trim_start().len();
        let val_start_byte = trimmed_start_byte + colon_rel + 1 + ws_after_colon;
        let r_start = find_value_replace_start(&line_prefix, val_start_byte);
        let prefix: String = line_prefix.chars().skip(r_start).collect();
        return CursorContext {
            scope,
            cursor: CursorKind::MappingValue {
                key: k.to_string(),
                prefix,
            },
            existing_keys,
            sibling_values,
            replace_start_char: r_start,
            replace_end_char,
        };
    }

    let trimmed_start_byte = line_prefix.len() - trimmed_prefix.len();
    let r_start = line_prefix[..trimmed_start_byte].chars().count();
    CursorContext {
        scope,
        cursor: CursorKind::MappingKey {
            prefix: trimmed_prefix.to_string(),
        },
        existing_keys,
        sibling_values,
        replace_start_char: r_start,
        replace_end_char,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_spec_kind_separately_from_node_kind_and_child_kind() {
        let yaml = r#"nodes:
  - id: plat
    kind: system
    name: Platform
    children:
      - id: api
        kind: container
        name: API
        specs:
          - id: API-01
            title: Health
            kind: "#;
        // line 12: `            kind: ` (char 18)
        let ctx_spec = analyze_cursor(yaml, 11, 18);
        assert_eq!(ctx_spec.scope, ObjectScope::Spec);
        assert_eq!(
            ctx_spec.cursor,
            CursorKind::MappingValue {
                key: "kind".into(),
                prefix: "".into()
            }
        );

        let yaml_child = r#"nodes:
  - id: plat
    kind: system
    name: Platform
    children:
      - id: api
        kind: "#;
        let ctx_child = analyze_cursor(yaml_child, 6, 14);
        assert_eq!(
            ctx_child.scope,
            ObjectScope::Node {
                parent_kind: Some("system".into())
            }
        );
    }

    #[test]
    fn collects_existing_keys_above_and_below_and_inline_flow_lists() {
        let yaml = r#"nodes:
  - id: web
    
    name: Web
    tags: [frontend, auth"#;
        let ctx_mid = analyze_cursor(yaml, 2, 4);
        assert!(matches!(ctx_mid.scope, ObjectScope::Node { .. }));
        assert_eq!(
            ctx_mid.cursor,
            CursorKind::MappingKey {
                prefix: "".into()
            }
        );
        assert!(ctx_mid.existing_keys.contains("id"));
        assert!(ctx_mid.existing_keys.contains("name"));
        assert!(!ctx_mid.existing_keys.contains("kind"));

        let ctx_flow = analyze_cursor(yaml, 4, yaml.lines().nth(4).unwrap().chars().count());
        assert_eq!(
            ctx_flow.cursor,
            CursorKind::SequenceItem {
                list_key: "tags".into(),
                prefix: "auth".into()
            }
        );
    }
}
