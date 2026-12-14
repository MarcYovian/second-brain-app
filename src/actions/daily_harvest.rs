use std::collections::HashSet;

use laravel::time::civil::Date;
use serde::{Deserialize, Serialize};
use serde_yaml_ng::{Mapping, Value};

use crate::models::AutomationTrigger;
use crate::vault::{
    PatchMode, PeriodType, VaultContext, VaultError, extract_sections, index_single_note, patch_markdown,
    periodic_note_path, scope, serialize_frontmatter,
};

const HARVEST_HEADING: &str = "## Harvested Activity";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HarvestItem {
    pub source: String,
    pub text: String,
    #[serde(default, alias = "ref")]
    pub reference: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HarvestInput {
    #[serde(default)]
    pub date: Option<String>,
    pub items: Vec<HarvestItem>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HarvestResult {
    pub path: String,
    pub added_count: usize,
    pub skipped_duplicates: usize,
    pub total_items: usize,
}

/// Merge and deduplicate harvested activity items into `03_daily/YYYY-MM-DD.md` (manual trigger).
pub async fn run(ctx: &VaultContext, input: HarvestInput) -> laravel::Result<HarvestResult> {
    harvest(ctx, input, AutomationTrigger::Manual).await
}

/// Merge and deduplicate harvested activity items into `03_daily/YYYY-MM-DD.md`, recording an automation run.
pub async fn harvest(
    ctx: &VaultContext,
    input: HarvestInput,
    trigger: AutomationTrigger,
) -> laravel::Result<HarvestResult> {
    let mut result_holder: Option<HarvestResult> = None;

    scope::record_vault_run(ctx, "daily:harvest", trigger, || async {
        let res = apply_harvest(ctx, input).await?;
        let summary = format!(
            "Harvested {} item(s) into {} ({} duplicate(s) skipped, {} total)",
            res.added_count, res.path, res.skipped_duplicates, res.total_items
        );
        let output = format!("{summary}\n");
        result_holder = Some(res);
        Ok((summary, output))
    })
    .await?;

    result_holder.ok_or_else(|| laravel::Error::msg("harvest result missing after run"))
}

async fn apply_harvest(ctx: &VaultContext, input: HarvestInput) -> laravel::Result<HarvestResult> {
    let vault = ctx.fs();
    let date = resolve_harvest_date(input.date.as_deref())?;
    let daily_vp = periodic_note_path(PeriodType::Daily, date);
    let path = daily_vp.as_str().to_string();
    let date_str = format!("{:04}-{:02}-{:02}", date.year(), date.month(), date.day());

    let existing_opt = match vault.read_file(&path) {
        Ok(content) => Some(content),
        Err(VaultError::NotFound(_)) => None,
        Err(err) => return Err(err.into()),
    };

    let mut seen_keys: HashSet<String> = HashSet::new();
    let mut existing_count = 0usize;

    if let Some(ref existing) = existing_opt
        && let Some(section) = extract_sections(existing)
            .into_iter()
            .find(|s| s.level == 2 && s.heading == "Harvested Activity")
    {
        for line in section.content.lines() {
            let trimmed = line.trim();
            if trimmed.starts_with("- ") || trimmed.starts_with("* ") {
                let normalized = normalize_item_key(trimmed);
                if seen_keys.insert(normalized) {
                    existing_count += 1;
                }
            }
        }
    }

    let mut new_lines = Vec::new();
    let mut skipped_duplicates = 0usize;

    for item in &input.items {
        let Some(formatted) = format_harvest_bullet(item) else {
            continue;
        };
        let key = normalize_item_key(&formatted);
        if seen_keys.insert(key) {
            new_lines.push(formatted);
        } else {
            skipped_duplicates += 1;
        }
    }

    let added_count = new_lines.len();
    let total_items = existing_count + added_count;

    let should_write = existing_opt.is_none() || added_count > 0;
    if should_write {
        let updated = match existing_opt {
            None => {
                let mut fm = Mapping::new();
                fm.insert(Value::String("title".into()), Value::String(date_str.clone()));
                fm.insert(Value::String("date".into()), Value::String(date_str.clone()));
                fm.insert(
                    Value::String("tags".into()),
                    Value::Sequence(vec![Value::String("daily".into())]),
                );

                let section_body = if new_lines.is_empty() {
                    String::new()
                } else {
                    format!("{}\n", new_lines.join("\n"))
                };
                let body = format!("\n# {date_str}\n\n{HARVEST_HEADING}\n\n{section_body}");
                serialize_frontmatter(&fm, &body)?
            }
            Some(existing) => {
                let block = new_lines.join("\n");
                match patch_markdown(&existing, HARVEST_HEADING, &block, PatchMode::AppendToSection) {
                    Ok(patched) => patched,
                    Err(VaultError::PatchTargetNotFound(_)) => {
                        let trimmed = existing.trim_end();
                        if trimmed.is_empty() {
                            format!("{HARVEST_HEADING}\n\n{block}\n")
                        } else {
                            format!("{trimmed}\n\n{HARVEST_HEADING}\n\n{block}\n")
                        }
                    }
                    Err(err) => return Err(err.into()),
                }
            }
        };

        vault.write_atomic(&path, &updated, true)?;
        index_single_note(ctx, &path, false).await?;
    }

    Ok(HarvestResult {
        path,
        added_count,
        skipped_duplicates,
        total_items,
    })
}

fn resolve_harvest_date(raw: Option<&str>) -> laravel::Result<Date> {
    let Some(text) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(laravel::now().date());
    };

    text.parse::<Date>()
        .map_err(|_| laravel::Error::msg(format!("invalid harvest date `{text}`: expected YYYY-MM-DD")))
}

fn format_harvest_bullet(item: &HarvestItem) -> Option<String> {
    let clean_text = collapse_whitespace(&item.text);
    if clean_text.is_empty() {
        return None;
    }

    let clean_source = collapse_whitespace(&item.source);
    let source = if clean_source.is_empty() {
        "harvest".to_string()
    } else {
        clean_source
    };

    let clean_ref = item
        .reference
        .as_deref()
        .map(collapse_whitespace)
        .filter(|s| !s.is_empty());

    let bullet = match clean_ref {
        Some(reference) => format!("- [{source}] {clean_text} ({reference})"),
        None => format!("- [{source}] {clean_text}"),
    };
    Some(bullet)
}

fn collapse_whitespace(raw: &str) -> String {
    raw.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn normalize_item_key(line: &str) -> String {
    let stripped = line.trim().trim_start_matches(['-', '*']).trim();
    collapse_whitespace(stripped).to_ascii_lowercase()
}
