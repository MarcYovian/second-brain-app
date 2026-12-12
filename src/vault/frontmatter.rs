use std::collections::HashSet;
use std::path::Path;

use regex::Regex;
use serde_yaml_ng::{Mapping, Value};
use std::sync::LazyLock;

use super::path::VaultError;

static INLINE_TAG_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?:^|[\s(\[{])#([A-Za-z_][A-Za-z0-9_/-]*)").expect("tag regex"));

#[derive(Debug, Clone, PartialEq)]
pub struct ParsedNote {
    pub frontmatter: Mapping,
    pub body: String,
    pub has_frontmatter: bool,
}

/// Parse optional YAML frontmatter from a markdown note.
pub fn parse_frontmatter(raw: &str) -> Result<ParsedNote, VaultError> {
    let trimmed_bom = raw.strip_prefix('\u{feff}').unwrap_or(raw);
    let Some((yaml_block, body)) = split_frontmatter(trimmed_bom) else {
        return Ok(ParsedNote {
            frontmatter: Mapping::new(),
            body: trimmed_bom.to_string(),
            has_frontmatter: false,
        });
    };

    if yaml_block.trim().is_empty() {
        return Ok(ParsedNote {
            frontmatter: Mapping::new(),
            body: body.to_string(),
            has_frontmatter: true,
        });
    }

    let parsed: Value = serde_yaml_ng::from_str(yaml_block)?;
    let frontmatter = match parsed {
        Value::Null => Mapping::new(),
        Value::Mapping(map) => map,
        _ => {
            return Err(VaultError::InvalidPath("frontmatter must be a YAML mapping".into()));
        }
    };

    Ok(ParsedNote {
        frontmatter,
        body: body.to_string(),
        has_frontmatter: true,
    })
}

/// Serialize YAML frontmatter (preserving key order) and markdown body.
pub fn serialize_frontmatter(frontmatter: &Mapping, body: &str) -> Result<String, VaultError> {
    if frontmatter.is_empty() {
        return Ok(body.to_string());
    }

    let yaml = serde_yaml_ng::to_string(&Value::Mapping(frontmatter.clone()))?;
    let yaml_clean = yaml.strip_prefix("---\n").unwrap_or(&yaml);
    let yaml_with_nl = if yaml_clean.ends_with('\n') {
        yaml_clean.to_string()
    } else {
        format!("{yaml_clean}\n")
    };

    Ok(format!("---\n{yaml_with_nl}---\n{body}"))
}

/// Convert a YAML `Mapping` to a `serde_json::Value` object.
pub fn frontmatter_to_json(frontmatter: &Mapping) -> serde_json::Value {
    let mut map = serde_json::Map::new();
    for (k, v) in frontmatter {
        let key = yaml_key_to_string(k);
        map.insert(key, yaml_value_to_json(v));
    }
    serde_json::Value::Object(map)
}

/// Extract deduplicated tags from YAML `tags` and inline `#tag` tokens outside fenced code blocks.
pub fn extract_tags(frontmatter: &Mapping, body: &str) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut tags = Vec::new();

    if let Some(val) = frontmatter.get(Value::String("tags".into())) {
        collect_yaml_tags(val, &mut seen, &mut tags);
    }
    if let Some(val) = frontmatter.get(Value::String("tag".into())) {
        collect_yaml_tags(val, &mut seen, &mut tags);
    }

    let mut in_fence = false;
    let mut fence_char = '`';

    for line in body.lines() {
        if let Some(fc) = detect_fence_toggle(line, in_fence, fence_char) {
            in_fence = !in_fence;
            fence_char = fc;
            continue;
        }
        if in_fence {
            continue;
        }

        let cleaned = strip_inline_code(line);
        for cap in INLINE_TAG_RE.captures_iter(&cleaned) {
            if let Some(m) = cap.get(1) {
                let tag = m.as_str().trim_end_matches('/').to_string();
                if !tag.is_empty() && seen.insert(tag.clone()) {
                    tags.push(tag);
                }
            }
        }
    }

    tags
}

/// Resolve note title from YAML `title`, then first H1 outside code blocks, then filename stem.
pub fn extract_title(frontmatter: &Mapping, body: &str, rel_path: &str) -> String {
    if let Some(Value::String(title)) = frontmatter.get(Value::String("title".into())) {
        let trimmed = title.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }

    let mut in_fence = false;
    let mut fence_char = '`';
    for line in body.lines() {
        if let Some(fc) = detect_fence_toggle(line, in_fence, fence_char) {
            in_fence = !in_fence;
            fence_char = fc;
            continue;
        }
        if in_fence {
            continue;
        }

        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("# ") {
            let heading = rest.trim().trim_end_matches('#').trim();
            if !heading.is_empty() {
                return heading.to_string();
            }
        }
    }

    let file_name = Path::new(rel_path)
        .file_name()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or(rel_path);

    file_name
        .strip_suffix(".md")
        .or_else(|| file_name.strip_suffix(".MD"))
        .unwrap_or(file_name)
        .to_string()
}

pub(crate) fn split_frontmatter(raw: &str) -> Option<(&str, &str)> {
    let after_open = raw.strip_prefix("---\r\n").or_else(|| raw.strip_prefix("---\n"))?;

    let mut offset = 0usize;
    for segment in after_open.split_inclusive('\n') {
        let line_no_nl = segment.trim_end_matches(['\r', '\n']);
        if line_no_nl == "---" {
            let yaml_block = &after_open[..offset];
            let body = &after_open[offset + segment.len()..];
            return Some((yaml_block, body));
        }
        offset += segment.len();
    }

    // Handle closing `---` at EOF with no trailing newline.
    let tail = &after_open[offset..];
    if tail == "---" {
        return Some((&after_open[..offset], ""));
    }

    None
}

pub(crate) fn detect_fence_toggle(line: &str, in_fence: bool, current_char: char) -> Option<char> {
    let trimmed = line.trim_start();
    if trimmed.starts_with("```") {
        if !in_fence || current_char == '`' {
            return Some('`');
        }
    } else if trimmed.starts_with("~~~") && (!in_fence || current_char == '~') {
        return Some('~');
    }
    None
}

pub(crate) fn strip_inline_code(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut in_code = false;
    for ch in line.chars() {
        if ch == '`' {
            in_code = !in_code;
            out.push(' ');
        } else if !in_code {
            out.push(ch);
        }
    }
    out
}

fn collect_yaml_tags(val: &Value, seen: &mut HashSet<String>, out: &mut Vec<String>) {
    match val {
        Value::String(s) => {
            for part in s.split([',', ' ']) {
                let cleaned = part.trim().trim_start_matches('#').trim();
                if !cleaned.is_empty() && seen.insert(cleaned.to_string()) {
                    out.push(cleaned.to_string());
                }
            }
        }
        Value::Sequence(items) => {
            for item in items {
                if let Value::String(s) = item {
                    let cleaned = s.trim().trim_start_matches('#').trim();
                    if !cleaned.is_empty() && seen.insert(cleaned.to_string()) {
                        out.push(cleaned.to_string());
                    }
                }
            }
        }
        _ => {}
    }
}

fn yaml_key_to_string(key: &Value) -> String {
    match key {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Null => "null".to_string(),
        other => serde_yaml_ng::to_string(other).unwrap_or_default().trim().to_string(),
    }
}

fn yaml_value_to_json(val: &Value) -> serde_json::Value {
    match val {
        Value::Null => serde_json::Value::Null,
        Value::Bool(b) => serde_json::Value::Bool(*b),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                serde_json::Value::Number(i.into())
            } else if let Some(u) = n.as_u64() {
                serde_json::Value::Number(u.into())
            } else if let Some(f) = n.as_f64().and_then(serde_json::Number::from_f64) {
                serde_json::Value::Number(f)
            } else {
                serde_json::Value::Null
            }
        }
        Value::String(s) => serde_json::Value::String(s.clone()),
        Value::Sequence(seq) => serde_json::Value::Array(seq.iter().map(yaml_value_to_json).collect()),
        Value::Mapping(map) => frontmatter_to_json(map),
        Value::Tagged(tagged) => yaml_value_to_json(&tagged.value),
    }
}
