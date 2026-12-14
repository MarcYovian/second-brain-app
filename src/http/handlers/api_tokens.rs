use std::collections::{HashMap, HashSet};

use laravel::auth::Authenticated;
use laravel::db;
use laravel::inertia::{self, Page, props};
use laravel::model::create;
use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel::validation::invalid;
use serde::Serialize;

use crate::http::handlers::tags_from_json;
use crate::models::{ApiToken, ApiTokenVault, User, VaultRecord};

const AVAILABLE_ABILITIES: [&str; 3] = ["mcp", "capture", "harvest"];

#[laravel::input]
#[validate(authenticated)]
pub struct StoreApiTokenInput {
    #[validate(required, max_length(255))]
    pub name: String,
    #[validate(required)]
    pub abilities: Vec<String>,
    #[serde(default)]
    pub vault_ids: Vec<i64>,
    #[serde(default)]
    pub vault_id: Option<i64>,
}

#[derive(Serialize)]
struct ApiTokenVaultProp {
    id: i64,
    slug: String,
    name: String,
    kind: String,
}

#[derive(Serialize)]
struct VaultSummaryProp {
    id: i64,
    slug: String,
    name: String,
    kind: String,
    is_default: bool,
    notify_telegram: bool,
    archived_at: Option<Timestamp>,
}

#[derive(Serialize)]
struct ApiTokenItem {
    id: i64,
    name: String,
    abilities: Vec<String>,
    vaults: Vec<ApiTokenVaultProp>,
    last_used_at: Option<Timestamp>,
    expires_at: Option<Timestamp>,
    created_at: Timestamp,
}

pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let vault_rows = VaultRecord::query()
        .filter(VaultRecord::user_id.eq(user.id) & VaultRecord::archived_at.is_null())
        .order_by(VaultRecord::is_default.desc())
        .order_by(VaultRecord::id.asc())
        .get()
        .await?;

    let vaults: Vec<VaultSummaryProp> = vault_rows
        .into_iter()
        .map(|v| VaultSummaryProp {
            id: v.id,
            slug: v.slug,
            name: v.name,
            kind: v.kind,
            is_default: v.is_default,
            notify_telegram: v.notify_telegram,
            archived_at: v.archived_at,
        })
        .collect();

    let rows = ApiToken::query()
        .filter(ApiToken::user_id.eq(user.id))
        .order_by(ApiToken::created_at.desc())
        .order_by(ApiToken::id.desc())
        .get()
        .await?;

    let token_ids: Vec<i64> = rows.iter().map(|t| t.id).collect();
    let mut grants_by_token: HashMap<i64, Vec<ApiTokenVaultProp>> = HashMap::new();
    if !token_ids.is_empty() {
        let grants = ApiTokenVault::query()
            .with(ApiTokenVault::vault)
            .filter(ApiTokenVault::api_token_id.is_in(token_ids))
            .order_by(ApiTokenVault::vault_id.asc())
            .get()
            .await?;

        for grant in grants {
            if grant.vault.archived_at.is_none() {
                grants_by_token
                    .entry(grant.api_token_id)
                    .or_default()
                    .push(ApiTokenVaultProp {
                        id: grant.vault.id,
                        slug: grant.vault.slug.clone(),
                        name: grant.vault.name.clone(),
                        kind: grant.vault.kind.clone(),
                    });
            }
        }
    }

    let tokens: Vec<ApiTokenItem> = rows
        .into_iter()
        .map(|token| ApiTokenItem {
            id: token.id,
            name: token.name,
            abilities: tags_from_json(&token.abilities),
            vaults: grants_by_token.remove(&token.id).unwrap_or_default(),
            last_used_at: token.last_used_at,
            expires_at: token.expires_at,
            created_at: token.created_at,
        })
        .collect();

    let available_abilities: Vec<&'static str> = AVAILABLE_ABILITIES.to_vec();

    Ok(inertia::render(
        "ApiTokens/Index",
        props! {
            tokens,
            available_abilities,
            vaults,
        },
    ))
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Valid(input): Valid<StoreApiTokenInput>,
) -> laravel::Result<Redirect> {
    let clean_name = input.name.trim();
    if clean_name.is_empty() {
        invalid!(name => "The name field is required.");
    }

    let mut seen = HashSet::new();
    let mut clean_abilities = Vec::new();
    for raw in &input.abilities {
        let ability = raw.trim().to_ascii_lowercase();
        if ability.is_empty() {
            continue;
        }
        if !AVAILABLE_ABILITIES.contains(&ability.as_str()) {
            invalid!(abilities => format!("Unsupported ability `{ability}`."));
        }
        if seen.insert(ability.clone()) {
            clean_abilities.push(ability);
        }
    }

    if clean_abilities.is_empty() {
        invalid!(abilities => "Select at least one ability.");
    }

    let mut seen_vaults = HashSet::new();
    let mut requested_vault_ids = Vec::new();
    for vid in input.vault_ids.iter().copied().chain(input.vault_id) {
        if vid > 0 && seen_vaults.insert(vid) {
            requested_vault_ids.push(vid);
        }
    }

    if requested_vault_ids.is_empty() {
        invalid!(vault_ids => "Select at least one vault.");
    }

    let valid_vaults = VaultRecord::query()
        .filter(
            VaultRecord::id.is_in(requested_vault_ids.clone())
                & VaultRecord::user_id.eq(user.id)
                & VaultRecord::archived_at.is_null(),
        )
        .get()
        .await?;

    if valid_vaults.len() != requested_vault_ids.len() {
        invalid!(vault_ids => "One or more selected vaults are invalid or archived.");
    }

    let (plain, token_hash) = ApiToken::generate_token();

    db::transaction(async |_| {
        let token = create!(ApiToken {
            user_id: user.id,
            name: clean_name,
            token_hash: &token_hash,
            abilities: serde_json::json!(clean_abilities),
        })
        .await?;

        for &vault_id in &requested_vault_ids {
            ApiTokenVault::grant(token.id, vault_id, None).await?;
        }

        Ok(())
    })
    .await?;

    inertia::flash("created_token", plain)?;
    inertia::flash("toast", "API token created. Copy it now; it will not be shown again.")?;

    Ok(redirect!(index))
}

pub async fn destroy(Authenticated(user): Authenticated<User>, api_token: ApiToken) -> laravel::Result<Redirect> {
    if api_token.user_id != user.id {
        return Err(laravel::abort(403));
    }

    ApiToken::query().filter(ApiToken::id.eq(api_token.id)).delete().await?;

    inertia::flash("toast", "API token revoked.")?;
    Ok(redirect!(index))
}
