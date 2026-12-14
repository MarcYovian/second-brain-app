use laravel::db::{self, Condition};

pub mod api_tokens;
pub mod automation_runs;
pub mod captures;
pub mod daily_harvests;
pub mod dashboard;
pub mod graph;
pub mod index_rebuilds;
pub mod integrations;
pub mod mcp;
pub mod notes;
pub mod oauth;
pub mod oauth_clients;
pub mod oauth_metadata;
pub mod search;
pub mod sessions;
pub mod tasks;
pub mod telegram_webhooks;
pub mod vault_syncs;
pub mod web_clips;

pub(crate) fn tags_from_json(value: &serde_json::Value) -> Vec<String> {
    value
        .as_array()
        .map(|items| items.iter().filter_map(|v| v.as_str().map(ToOwned::to_owned)).collect())
        .unwrap_or_default()
}

pub(crate) async fn distinct_note_folders() -> laravel::Result<Vec<String>> {
    let folders: Vec<String> = db::table("notes")
        .select(["folder"])
        .distinct()
        .order_by("folder")
        .get()
        .await?;

    Ok(folders.into_iter().filter(|f| !f.is_empty()).collect())
}

pub(crate) fn escape_like_pattern(raw: &str) -> String {
    let mut escaped = String::with_capacity(raw.len() + 4);
    escaped.push('%');
    for ch in raw.chars() {
        match ch {
            '\\' | '%' | '_' => {
                escaped.push('\\');
                escaped.push(ch);
            }
            other => escaped.push(other),
        }
    }
    escaped.push('%');
    escaped
}

pub(crate) fn tag_filter_condition(raw_tag: &str) -> Option<Condition> {
    let normalized = raw_tag.trim().trim_start_matches('#').trim();
    if normalized.is_empty() {
        return None;
    }
    let tag_lower = normalized.to_ascii_lowercase();
    let nested_prefix = format!("{tag_lower}/");
    Some(
        db::raw!(
            "EXISTS (SELECT 1 FROM json_array_elements_text(\"notes\".\"tags\") AS t(val) WHERE lower(t.val) = {tag_lower} OR starts_with(lower(t.val), {nested_prefix}))"
        )
        .into(),
    )
}
