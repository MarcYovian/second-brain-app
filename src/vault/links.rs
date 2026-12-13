use std::sync::LazyLock;

use regex::Regex;
use serde::Serialize;

use super::frontmatter::{detect_fence_toggle, strip_inline_code};

static WIKILINK_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\[\[([^\[\]]+)\]\]").expect("wikilink regex"));
static MARKDOWN_LINK_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(!?)\[([^\]]*)\]\(([^)\s]+)\)").expect("markdown link regex"));

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ExtractedLink {
    pub target_path: String,
    pub line: i32,
    pub context: String,
}

/// Extract wikilinks and relative markdown links from note body, skipping code blocks and web URLs.
pub fn extract_links(body: &str) -> Vec<ExtractedLink> {
    let mut links = Vec::new();
    let mut in_fence = false;
    let mut fence_char = '`';

    for (idx, line) in body.lines().enumerate() {
        if let Some(fc) = detect_fence_toggle(line, in_fence, fence_char) {
            in_fence = !in_fence;
            fence_char = fc;
            continue;
        }
        if in_fence {
            continue;
        }

        let cleaned = strip_inline_code(line);
        let context = truncate_context(line.trim(), 240);
        let line_num = (idx + 1) as i32;

        for cap in WIKILINK_RE.captures_iter(&cleaned) {
            if let Some(inner) = cap.get(1)
                && let Some(target) = normalize_wikilink_target(inner.as_str())
            {
                links.push(ExtractedLink {
                    target_path: target,
                    line: line_num,
                    context: context.clone(),
                });
            }
        }

        for cap in MARKDOWN_LINK_RE.captures_iter(&cleaned) {
            let is_embed = cap.get(1).is_some_and(|m| m.as_str() == "!");
            if is_embed {
                continue;
            }
            if let Some(raw_url) = cap.get(3)
                && let Some(target) = normalize_markdown_link_target(raw_url.as_str())
            {
                links.push(ExtractedLink {
                    target_path: target,
                    line: line_num,
                    context: context.clone(),
                });
            }
        }
    }

    links
}

/// Resolve an extracted link target against known relative vault paths.
pub fn resolve_link_target(target: &str, known_paths: &[String]) -> Option<String> {
    let stripped = target
        .split('|')
        .next()
        .unwrap_or(target)
        .split('#')
        .next()
        .unwrap_or(target)
        .trim()
        .replace('\\', "/");

    let clean = stripped.trim_start_matches("./").trim_start_matches('/');
    if clean.is_empty() {
        return None;
    }

    let with_md = if clean.to_ascii_lowercase().ends_with(".md") {
        clean.to_string()
    } else {
        format!("{clean}.md")
    };

    // 1. Exact relative path match (case-sensitive, then case-insensitive).
    if let Some(found) = known_paths.iter().find(|p| *p == clean || *p == &with_md) {
        return Some(found.clone());
    }

    let clean_lower = clean.to_ascii_lowercase();
    let with_md_lower = with_md.to_ascii_lowercase();
    if let Some(found) = known_paths.iter().find(|p| {
        let lower = p.to_ascii_lowercase();
        lower == clean_lower || lower == with_md_lower
    }) {
        return Some(found.clone());
    }

    // 2. Suffix path match when a partial relative path like `concepts/rust` is given.
    if clean.contains('/') {
        let suffix = format!("/{clean_lower}");
        let suffix_md = format!("/{with_md_lower}");
        if let Some(found) = known_paths.iter().find(|p| {
            let lower = p.to_ascii_lowercase();
            lower.ends_with(&suffix) || lower.ends_with(&suffix_md)
        }) {
            return Some(found.clone());
        }
    }

    // 3. Fallback to filename or stem match for Obsidian-style short wikilinks like `[[rust]]`.
    let wanted_name = with_md.rsplit('/').next().unwrap_or(&with_md);
    let wanted_lower = wanted_name.to_ascii_lowercase();

    let mut matches: Vec<&String> = known_paths
        .iter()
        .filter(|p| {
            let file_name = p.rsplit('/').next().unwrap_or(p.as_str());
            file_name.to_ascii_lowercase() == wanted_lower
        })
        .collect();

    matches.sort_by_key(|p| (p.len(), p.as_str()));
    matches.first().map(|p| (*p).clone())
}

fn is_external_uri(target: &str) -> bool {
    let lower = target.trim().to_ascii_lowercase();
    lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("mailto:")
        || lower.starts_with("tel:")
        || lower.starts_with("file://")
}

fn normalize_wikilink_target(inner: &str) -> Option<String> {
    let before_alias = inner.split('|').next().unwrap_or(inner);
    let before_heading = before_alias.split('#').next().unwrap_or(before_alias);
    let trimmed = before_heading.trim().replace('\\', "/");
    if is_external_uri(&trimmed) {
        return None;
    }
    let clean = trimmed.trim_start_matches("./").trim_start_matches('/');
    if clean.is_empty() {
        None
    } else {
        Some(clean.to_string())
    }
}

fn normalize_markdown_link_target(raw_url: &str) -> Option<String> {
    let trimmed = raw_url.trim();
    if trimmed.is_empty() || trimmed.starts_with('#') || is_external_uri(trimmed) {
        return None;
    }

    let before_heading = trimmed.split('#').next().unwrap_or(trimmed);
    let decoded = before_heading.replace("%20", " ").replace('\\', "/");
    let clean = decoded.trim().trim_start_matches("./").trim_start_matches('/');
    if clean.is_empty() {
        None
    } else {
        Some(clean.to_string())
    }
}

fn truncate_context(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    text.chars().take(max_chars).collect()
}
