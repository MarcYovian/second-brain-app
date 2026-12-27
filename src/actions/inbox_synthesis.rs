use laravel::model::update;
use laravel::str::Str;
use serde_yaml_ng::{Mapping, Value};

use crate::models::{AutomationRun, AutomationTrigger, InboxItem, InboxItemStatus, Note};
use crate::vault::{
    Vault, VaultContext, VaultPath, extract_tags, extract_title, index_single_note, parse_frontmatter, scope,
    serialize_frontmatter,
};

const MAX_SLUG_CHARS: usize = 80;
const MAX_UNIQUE_ATTEMPTS: usize = 1000;

/// Synthesize pending notes in `00_raw/inbox/` into normalized wiki notes in `02_wiki/`.
pub async fn run(ctx: &VaultContext, trigger: AutomationTrigger) -> laravel::Result<AutomationRun> {
    scope::record_vault_run(ctx, "inbox:synthesize", trigger, || async {
        let vault = ctx.fs();
        // Ensure any raw inbox files on disk are indexed before scanning `notes`.
        for vp in vault.list_files(true, Some("md"))? {
            if vp.as_str().starts_with("00_raw/inbox/") {
                index_single_note(ctx, vp.as_str(), false).await?;
            }
        }

        let inbox_notes = scope::notes(ctx)
            .filter(Note::path.starts_with("00_raw/inbox/"))
            .order_by(Note::path.asc())
            .get()
            .await?;

        let mut synthesized: Vec<(String, String)> = Vec::new();
        let mut skipped = 0usize;

        for note in inbox_notes {
            if is_excluded_inbox_file(&note.path) {
                continue;
            }

            let item = match scope::inbox_items(ctx)
                .filter(InboxItem::note_id.eq(note.id))
                .first()
                .await?
            {
                Some(existing) => existing,
                None => scope::create_pending_inbox_item(ctx, note.id).await?,
            };

            if item.status != InboxItemStatus::Pending {
                skipped += 1;
                continue;
            }

            let raw = match vault.read_file(&note.path) {
                Ok(text) => text,
                Err(_) => {
                    skipped += 1;
                    continue;
                }
            };

            let parsed = parse_frontmatter(&raw)?;
            if should_skip_synthesis(&parsed.frontmatter) {
                skipped += 1;
                continue;
            }
            let title = extract_title(&parsed.frontmatter, &parsed.body, &note.path);
            let tags = extract_tags(&parsed.frontmatter, &parsed.body);
            let target_path = unique_wiki_path(vault, &title, &note.path)?;

            let mut fm = Mapping::new();
            fm.insert(Value::String("title".into()), Value::String(title.clone()));
            fm.insert(
                Value::String("tags".into()),
                Value::Sequence(tags.into_iter().map(Value::String).collect()),
            );
            fm.insert(
                Value::String("source_inbox".into()),
                Value::String(format!("[[{}]]", note.path)),
            );

            let body = if parsed.body.trim().is_empty() {
                format!("\n# {title}\n")
            } else {
                format!("\n{}\n", parsed.body.trim())
            };

            let content = serialize_frontmatter(&fm, &body)?;
            vault.write_atomic(&target_path, &content, false)?;

            let mut item = item;
            update!(item {
                status: InboxItemStatus::Synthesized,
                synthesized_into: Some(&target_path),
                processed_at: Some(laravel::now().timestamp()),
            })
            .await?;

            index_single_note(ctx, &target_path, false).await?;

            synthesized.push((note.path, target_path));
        }

        let summary = format!(
            "Inbox synthesis complete: {} synthesized, {} skipped",
            synthesized.len(),
            skipped
        );

        let mut output = String::from("# Inbox Synthesis Report\n\n");
        if synthesized.is_empty() {
            output.push_str("- No pending inbox notes to synthesize.\n");
        } else {
            for (src, dst) in &synthesized {
                output.push_str(&format!("- `{src}` -> `{dst}`\n"));
            }
        }
        output.push_str(&format!("\nSkipped: {skipped}\n"));

        Ok((summary, output))
    })
    .await
}

fn is_excluded_inbox_file(path: &str) -> bool {
    let filename = path.rsplit('/').next().unwrap_or(path);
    filename.eq_ignore_ascii_case("readme.md") || filename.starts_with('_')
}

fn should_skip_synthesis(map: &Mapping) -> bool {
    if matches!(
        map.get(Value::String("auto_synthesize".into())),
        Some(Value::Bool(false))
    ) {
        return true;
    }

    if let Some(Value::String(status)) = map.get(Value::String("status".into()))
        && status.trim().eq_ignore_ascii_case("ephemeral")
    {
        return true;
    }

    if let Some(Value::String(kind)) = map.get(Value::String("kind".into()))
        && matches!(kind.trim().to_ascii_lowercase().as_str(), "handoff" | "lesson")
    {
        return true;
    }

    false
}

fn unique_wiki_path(vault: &Vault, title: &str, inbox_path: &str) -> laravel::Result<String> {
    let fallback_stem = VaultPath::new(inbox_path)
        .map(|vp| vp.file_stem().to_string())
        .unwrap_or_else(|_| "note".to_string());

    let slug = sanitize_slug(title, &sanitize_slug(&fallback_stem, "note"));

    for attempt in 0..MAX_UNIQUE_ATTEMPTS {
        let candidate = if attempt == 0 {
            format!("02_wiki/{slug}.md")
        } else {
            format!("02_wiki/{slug}-{}.md", attempt + 1)
        };

        let (_, abs) = vault.resolve(&candidate)?;
        if !abs.exists() {
            return Ok(candidate);
        }
    }

    Err(laravel::Error::msg(format!(
        "exhausted unique wiki path attempts for 02_wiki/{slug}.md"
    )))
}

fn sanitize_slug(raw: &str, fallback: &str) -> String {
    let slug = raw.ascii().slug();
    let trimmed: String = slug.chars().take(MAX_SLUG_CHARS).collect();
    let clean = trimmed.trim_matches('-');
    if clean.is_empty() {
        fallback.to_string()
    } else {
        clean.to_string()
    }
}
