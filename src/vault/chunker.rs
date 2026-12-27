use serde::Serialize;

use super::markdown::{extract_sections, frontmatter_line_count};

pub const DEFAULT_MAX_CHUNK_CHARS: usize = 1200;
const MAX_BREADCRUMB_TAGS: usize = 5;

#[derive(Debug, Clone, Copy)]
pub struct ChunkContext<'a> {
    pub title: &'a str,
    pub folder: &'a str,
    pub tags: &'a [String],
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NoteChunkDraft {
    pub position: i32,
    pub heading: String,
    pub breadcrumb: String,
    pub content: String,
}

/// Split a markdown note into non-overlapping heading-scoped chunks suitable for indexing.
pub fn chunk_markdown(title: &str, raw: &str, max_chars: usize) -> Vec<NoteChunkDraft> {
    chunk_markdown_inner(title, None, raw, max_chars)
}

/// Split a markdown note into chunks whose breadcrumbs include note title, folder, and tags.
pub fn chunk_markdown_with_context(ctx: &ChunkContext<'_>, raw: &str, max_chars: usize) -> Vec<NoteChunkDraft> {
    let prefix = format_context_prefix(ctx);
    chunk_markdown_inner(ctx.title, Some(&prefix), raw, max_chars)
}

fn format_context_prefix(ctx: &ChunkContext<'_>) -> String {
    let mut parts = Vec::new();
    let folder = ctx.folder.trim();
    if !folder.is_empty() {
        parts.push(format!("[{folder}]"));
    }

    let title = ctx.title.trim();
    if !title.is_empty() {
        parts.push(title.to_string());
    }

    let tag_tokens: Vec<String> = ctx
        .tags
        .iter()
        .map(|tag| tag.trim().trim_start_matches('#'))
        .filter(|tag| !tag.is_empty())
        .take(MAX_BREADCRUMB_TAGS)
        .map(|tag| format!("#{tag}"))
        .collect();
    if !tag_tokens.is_empty() {
        parts.push(format!("({})", tag_tokens.join(", ")));
    }

    parts.join(" ")
}

fn chunk_markdown_inner(title: &str, context_prefix: Option<&str>, raw: &str, max_chars: usize) -> Vec<NoteChunkDraft> {
    let clean = raw.strip_prefix('\u{feff}').unwrap_or(raw);
    let lines: Vec<&str> = clean.lines().collect();
    if lines.is_empty() {
        return Vec::new();
    }

    let limit = if max_chars == 0 {
        DEFAULT_MAX_CHUNK_CHARS
    } else {
        max_chars
    };
    let body_start_idx = frontmatter_line_count(clean).min(lines.len());
    let sections = extract_sections(clean);
    let mut drafts = Vec::new();

    let root_breadcrumb = context_prefix.filter(|prefix| !prefix.is_empty()).unwrap_or(title);

    if sections.is_empty() {
        let body = lines[body_start_idx..].join("\n");
        push_chunks(&mut drafts, title, root_breadcrumb, &body, limit);
        return drafts;
    }

    let first_heading_idx = sections[0].start_line.saturating_sub(1).min(lines.len());
    if body_start_idx < first_heading_idx {
        let preamble = lines[body_start_idx..first_heading_idx].join("\n");
        push_chunks(&mut drafts, title, root_breadcrumb, &preamble, limit);
    }

    for (idx, section) in sections.iter().enumerate() {
        let own_start_idx = section.start_line.min(lines.len());
        let own_end_idx = sections
            .get(idx + 1)
            .map(|next| next.start_line.saturating_sub(1).min(lines.len()))
            .unwrap_or(lines.len());

        if own_start_idx < own_end_idx {
            let body = lines[own_start_idx..own_end_idx].join("\n");
            let breadcrumb = match context_prefix.filter(|prefix| !prefix.is_empty()) {
                Some(prefix) if !section.breadcrumb.is_empty() => format!("{prefix} > {}", section.breadcrumb),
                Some(prefix) => prefix.to_string(),
                None => section.breadcrumb.clone(),
            };
            push_chunks(&mut drafts, &section.heading, &breadcrumb, &body, limit);
        }
    }

    drafts
}

fn push_chunks(out: &mut Vec<NoteChunkDraft>, heading: &str, breadcrumb: &str, raw_body: &str, max_chars: usize) {
    let trimmed = raw_body.trim();
    if trimmed.is_empty() {
        return;
    }

    for piece in split_text(trimmed, max_chars) {
        let position = out.len() as i32;
        out.push(NoteChunkDraft {
            position,
            heading: heading.to_string(),
            breadcrumb: breadcrumb.to_string(),
            content: piece,
        });
    }
}

fn split_text(text: &str, max_chars: usize) -> Vec<String> {
    if text.chars().count() <= max_chars {
        return vec![text.to_string()];
    }

    let mut chunks = Vec::new();
    let mut current = String::new();

    for paragraph in text.split("\n\n") {
        let para = paragraph.trim();
        if para.is_empty() {
            continue;
        }

        if para.chars().count() > max_chars {
            flush_chunk(&mut current, &mut chunks);
            split_by_lines(para, max_chars, &mut chunks);
            continue;
        }

        let needed = if current.is_empty() {
            para.chars().count()
        } else {
            current.chars().count() + 2 + para.chars().count()
        };

        if needed <= max_chars {
            if !current.is_empty() {
                current.push_str("\n\n");
            }
            current.push_str(para);
        } else {
            flush_chunk(&mut current, &mut chunks);
            current.push_str(para);
        }
    }

    flush_chunk(&mut current, &mut chunks);
    chunks
}

fn split_by_lines(paragraph: &str, max_chars: usize, out: &mut Vec<String>) {
    let mut current = String::new();

    for raw_line in paragraph.lines() {
        let line = raw_line.trim_end();
        if line.trim().is_empty() {
            continue;
        }

        if line.chars().count() > max_chars {
            flush_chunk(&mut current, out);
            split_long_line(line, max_chars, out);
            continue;
        }

        let needed = if current.is_empty() {
            line.chars().count()
        } else {
            current.chars().count() + 1 + line.chars().count()
        };

        if needed <= max_chars {
            if !current.is_empty() {
                current.push('\n');
            }
            current.push_str(line);
        } else {
            flush_chunk(&mut current, out);
            current.push_str(line);
        }
    }

    flush_chunk(&mut current, out);
}

fn split_long_line(line: &str, max_chars: usize, out: &mut Vec<String>) {
    let mut current = String::new();

    for word in line.split_whitespace() {
        let word_len = word.chars().count();
        if word_len > max_chars {
            flush_chunk(&mut current, out);
            let mut slice_start = 0usize;
            let mut count = 0usize;
            for (byte_idx, _) in word.char_indices() {
                if count == max_chars {
                    out.push(word[slice_start..byte_idx].to_string());
                    slice_start = byte_idx;
                    count = 0;
                }
                count += 1;
            }
            if slice_start < word.len() {
                out.push(word[slice_start..].to_string());
            }
            continue;
        }

        let needed = if current.is_empty() {
            word_len
        } else {
            current.chars().count() + 1 + word_len
        };

        if needed <= max_chars {
            if !current.is_empty() {
                current.push(' ');
            }
            current.push_str(word);
        } else {
            flush_chunk(&mut current, out);
            current.push_str(word);
        }
    }

    flush_chunk(&mut current, out);
}

fn flush_chunk(current: &mut String, out: &mut Vec<String>) {
    let trimmed = current.trim();
    if !trimmed.is_empty() {
        out.push(trimmed.to_string());
    }
    current.clear();
}
