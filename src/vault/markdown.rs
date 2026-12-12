use serde::Serialize;

use super::frontmatter::{detect_fence_toggle, split_frontmatter};

/// Heading section extracted from markdown with 1-based inclusive line bounds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HeadingSection {
    pub level: u8,
    pub heading: String,
    pub breadcrumb: String,
    pub start_line: usize,
    pub end_line: usize,
    pub content: String,
}

/// Extract all ATX headings (`#`..`######`) and their full section line spans.
pub fn extract_sections(raw: &str) -> Vec<HeadingSection> {
    let lines: Vec<&str> = raw.lines().collect();
    if lines.is_empty() {
        return Vec::new();
    }

    let body_start_idx = frontmatter_line_count(raw);
    let mut raw_headings: Vec<(u8, String, usize)> = Vec::new();
    let mut in_fence = false;
    let mut fence_char = '`';

    for (idx, line) in lines.iter().enumerate().skip(body_start_idx) {
        if let Some(fc) = detect_fence_toggle(line, in_fence, fence_char) {
            in_fence = !in_fence;
            fence_char = fc;
            continue;
        }
        if in_fence {
            continue;
        }

        if let Some((level, heading)) = parse_atx_heading(line) {
            raw_headings.push((level, heading, idx + 1));
        }
    }

    let mut stack: Vec<(u8, String)> = Vec::new();
    let mut sections = Vec::with_capacity(raw_headings.len());

    for (pos, (level, heading, start_line)) in raw_headings.iter().enumerate() {
        while let Some((top_level, _)) = stack.last() {
            if *top_level >= *level {
                stack.pop();
            } else {
                break;
            }
        }
        stack.push((*level, heading.clone()));

        let breadcrumb = stack.iter().map(|(_, h)| h.as_str()).collect::<Vec<_>>().join(" > ");

        let end_line = raw_headings[pos + 1..]
            .iter()
            .find(|(next_level, _, _)| *next_level <= *level)
            .map(|(_, _, next_start)| next_start - 1)
            .unwrap_or(lines.len());

        let content = if *start_line < end_line {
            lines[*start_line..end_line].join("\n")
        } else {
            String::new()
        };

        sections.push(HeadingSection {
            level: *level,
            heading: heading.clone(),
            breadcrumb,
            start_line: *start_line,
            end_line,
            content,
        });
    }

    sections
}

/// Find the 1-based line number of an Obsidian block reference (`^block-id`).
pub fn find_block_ref_line(raw: &str, block_id: &str) -> Option<usize> {
    let id = block_id.trim().strip_prefix('^').unwrap_or(block_id.trim());
    if id.is_empty() {
        return None;
    }

    let marker = format!("^{id}");
    let body_start_idx = frontmatter_line_count(raw);
    let mut in_fence = false;
    let mut fence_char = '`';

    for (idx, line) in raw.lines().enumerate().skip(body_start_idx) {
        if let Some(fc) = detect_fence_toggle(line, in_fence, fence_char) {
            in_fence = !in_fence;
            fence_char = fc;
            continue;
        }
        if in_fence {
            continue;
        }

        let trimmed = line.trim_end();
        if trimmed == marker
            || trimmed
                .strip_suffix(&marker)
                .is_some_and(|prefix| prefix.ends_with(char::is_whitespace))
        {
            return Some(idx + 1);
        }
    }

    None
}

pub(crate) fn frontmatter_line_count(raw: &str) -> usize {
    let trimmed = raw.strip_prefix('\u{feff}').unwrap_or(raw);
    let Some((_, body)) = split_frontmatter(trimmed) else {
        return 0;
    };
    let consumed = trimmed.len() - body.len();
    trimmed[..consumed].lines().count()
}

pub(crate) fn parse_atx_heading(line: &str) -> Option<(u8, String)> {
    let trimmed = line.trim_start();
    let hashes = trimmed.bytes().take_while(|b| *b == b'#').count();
    if hashes == 0 || hashes > 6 {
        return None;
    }

    let rest = &trimmed[hashes..];
    if !rest.starts_with(' ') && !rest.starts_with('\t') {
        return None;
    }

    let text = rest.trim().trim_end_matches('#').trim();
    if text.is_empty() {
        return None;
    }

    Some((hashes as u8, text.to_string()))
}
