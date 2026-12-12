use serde::{Deserialize, Serialize};
use serde_yaml_ng::Value;

use super::frontmatter::{parse_frontmatter, serialize_frontmatter};
use super::markdown::{HeadingSection, extract_sections, find_block_ref_line, parse_atx_heading};
use super::path::VaultError;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PatchMode {
    AppendToSection,
    PrependToSection,
    ReplaceSection,
    InsertBefore,
    InsertAfter,
    Replace,
}

/// Patch markdown content targeting frontmatter keys, block refs, headings, or literal strings.
pub fn patch_markdown(raw: &str, target: &str, content: &str, mode: PatchMode) -> Result<String, VaultError> {
    if let Some(key) = target.strip_prefix("frontmatter::") {
        return patch_frontmatter_key(raw, key.trim(), content, mode);
    }

    if let Some(block_id) = target.strip_prefix('^') {
        return patch_block_ref(raw, block_id, content, mode);
    }

    if is_heading_target(target) {
        return patch_heading_section(raw, target, content, mode);
    }

    patch_literal(raw, target, content, mode)
}

fn patch_frontmatter_key(raw: &str, key: &str, content: &str, mode: PatchMode) -> Result<String, VaultError> {
    if key.is_empty() {
        return Err(VaultError::PatchTargetNotFound("empty frontmatter key".into()));
    }

    let mut parsed = parse_frontmatter(raw)?;
    let yaml_key = Value::String(key.to_string());
    let new_val = parse_yaml_scalar_or_value(content);

    match mode {
        PatchMode::Replace | PatchMode::ReplaceSection => {
            parsed.frontmatter.insert(yaml_key, new_val);
        }
        PatchMode::AppendToSection | PatchMode::InsertAfter => {
            let updated = match parsed.frontmatter.get(&yaml_key).cloned() {
                Some(Value::Sequence(mut seq)) => {
                    append_yaml_items(&mut seq, new_val);
                    Value::Sequence(seq)
                }
                Some(Value::String(existing)) => Value::String(format!("{existing}{content}")),
                _ => new_val,
            };
            parsed.frontmatter.insert(yaml_key, updated);
        }
        PatchMode::PrependToSection | PatchMode::InsertBefore => {
            let updated = match parsed.frontmatter.get(&yaml_key).cloned() {
                Some(Value::Sequence(mut seq)) => {
                    prepend_yaml_items(&mut seq, new_val);
                    Value::Sequence(seq)
                }
                Some(Value::String(existing)) => Value::String(format!("{content}{existing}")),
                _ => new_val,
            };
            parsed.frontmatter.insert(yaml_key, updated);
        }
    }

    serialize_frontmatter(&parsed.frontmatter, &parsed.body)
}

fn patch_block_ref(raw: &str, block_id: &str, content: &str, mode: PatchMode) -> Result<String, VaultError> {
    let line_1based =
        find_block_ref_line(raw, block_id).ok_or_else(|| VaultError::PatchTargetNotFound(format!("^{block_id}")))?;

    let (mut lines, trailing_nl) = split_lines_preserving_nl(raw);
    let idx = line_1based - 1;
    let insert_lines = split_content_lines(content);

    match mode {
        PatchMode::Replace | PatchMode::ReplaceSection => {
            let marker = format!("^{}", block_id.trim());
            let replaced = if content.trim_end().ends_with(&marker) {
                content.to_string()
            } else {
                format!("{} {marker}", content.trim_end())
            };
            let new_lines = split_content_lines(&replaced);
            lines.splice(idx..=idx, new_lines);
        }
        PatchMode::InsertBefore | PatchMode::PrependToSection => {
            lines.splice(idx..idx, insert_lines);
        }
        PatchMode::InsertAfter | PatchMode::AppendToSection => {
            lines.splice(idx + 1..idx + 1, insert_lines);
        }
    }

    Ok(join_lines_preserving_nl(&lines, trailing_nl))
}

fn patch_heading_section(raw: &str, target: &str, content: &str, mode: PatchMode) -> Result<String, VaultError> {
    let sections = extract_sections(raw);
    let section =
        find_matching_section(&sections, target).ok_or_else(|| VaultError::PatchTargetNotFound(target.to_string()))?;

    let (mut lines, trailing_nl) = split_lines_preserving_nl(raw);
    let start_idx = section.start_line - 1;
    let end_idx = section.end_line - 1;
    let insert_lines = split_content_lines(content);

    match mode {
        PatchMode::AppendToSection => {
            // Insert before trailing blank lines inside the section to keep section spacing clean.
            let mut insert_at = end_idx + 1;
            while insert_at > start_idx + 1 && lines[insert_at - 1].trim().is_empty() {
                insert_at -= 1;
            }
            lines.splice(insert_at..insert_at, insert_lines);
        }
        PatchMode::PrependToSection | PatchMode::InsertAfter => {
            lines.splice(start_idx + 1..start_idx + 1, insert_lines);
        }
        PatchMode::ReplaceSection => {
            lines.splice(start_idx + 1..=end_idx, insert_lines);
        }
        PatchMode::InsertBefore => {
            lines.splice(start_idx..start_idx, insert_lines);
        }
        PatchMode::Replace => {
            lines.splice(start_idx..=start_idx, insert_lines);
        }
    }

    Ok(join_lines_preserving_nl(&lines, trailing_nl))
}

fn patch_literal(raw: &str, target: &str, content: &str, mode: PatchMode) -> Result<String, VaultError> {
    if target.is_empty() {
        return Err(VaultError::PatchTargetNotFound("empty target".into()));
    }

    let Some(pos) = raw.find(target) else {
        return Err(VaultError::PatchTargetNotFound(target.to_string()));
    };

    let end = pos + target.len();
    let result = match mode {
        PatchMode::Replace | PatchMode::ReplaceSection => {
            format!("{}{content}{}", &raw[..pos], &raw[end..])
        }
        PatchMode::InsertBefore | PatchMode::PrependToSection => {
            format!("{}{content}{}", &raw[..pos], &raw[pos..])
        }
        PatchMode::InsertAfter | PatchMode::AppendToSection => {
            format!("{}{content}{}", &raw[..end], &raw[end..])
        }
    };

    Ok(result)
}

fn is_heading_target(target: &str) -> bool {
    target.contains("::") || parse_atx_heading(target).is_some()
}

fn find_matching_section<'a>(sections: &'a [HeadingSection], target: &str) -> Option<&'a HeadingSection> {
    if target.contains("::") {
        let wanted: Vec<String> = target
            .split("::")
            .map(|part| {
                let trimmed = part.trim();
                parse_atx_heading(trimmed)
                    .map(|(_, h)| h)
                    .unwrap_or_else(|| trimmed.trim_start_matches('#').trim().to_string())
            })
            .collect();

        return sections.iter().find(|sec| {
            let parts: Vec<&str> = sec.breadcrumb.split(" > ").collect();
            parts.len() >= wanted.len()
                && parts[parts.len() - wanted.len()..]
                    .iter()
                    .zip(wanted.iter())
                    .all(|(a, b)| a == b)
        });
    }

    if let Some((level, heading)) = parse_atx_heading(target) {
        return sections.iter().find(|sec| sec.level == level && sec.heading == heading);
    }

    None
}

fn parse_yaml_scalar_or_value(content: &str) -> Value {
    match serde_yaml_ng::from_str::<Value>(content) {
        Ok(Value::Null) | Err(_) => Value::String(content.to_string()),
        Ok(val) => val,
    }
}

fn append_yaml_items(seq: &mut Vec<Value>, val: Value) {
    match val {
        Value::Sequence(items) => seq.extend(items),
        other => seq.push(other),
    }
}

fn prepend_yaml_items(seq: &mut Vec<Value>, val: Value) {
    match val {
        Value::Sequence(items) => {
            for (idx, item) in items.into_iter().enumerate() {
                seq.insert(idx, item);
            }
        }
        other => seq.insert(0, other),
    }
}

fn split_lines_preserving_nl(raw: &str) -> (Vec<String>, bool) {
    let trailing_nl = raw.ends_with('\n');
    let lines = raw.lines().map(ToString::to_string).collect();
    (lines, trailing_nl)
}

fn split_content_lines(content: &str) -> Vec<String> {
    if content.is_empty() {
        return Vec::new();
    }
    let normalized = content.strip_suffix('\n').unwrap_or(content);
    normalized
        .split('\n')
        .map(|s| s.strip_suffix('\r').unwrap_or(s).to_string())
        .collect()
}

fn join_lines_preserving_nl(lines: &[String], trailing_nl: bool) -> String {
    if lines.is_empty() {
        return String::new();
    }
    let mut joined = lines.join("\n");
    if trailing_nl {
        joined.push('\n');
    }
    joined
}
