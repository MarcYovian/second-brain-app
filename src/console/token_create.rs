use std::collections::{HashMap, HashSet};

use laravel::console::{Console, command};
use laravel::db;
use laravel::model::create;

use crate::models::{ApiToken, ApiTokenVault, User, VaultRecord};

/// Create a new API token for a user with explicit vault grants and print the plaintext token once to stdout.
#[command("token:create")]
pub async fn token_create(
    /// Email address of the owning user.
    #[arg(long)]
    email: String,
    /// Descriptive name for the API token.
    #[arg(long)]
    name: String,
    /// Comma-separated token abilities (e.g. mcp,capture).
    #[arg(long, default_value = "")]
    abilities: String,
    /// Vault slug(s) to grant access to (repeatable or comma-separated).
    #[arg(long = "vault", required = true)]
    vaults: Vec<String>,
    console: &mut Console,
) -> laravel::Result<u8> {
    let normalized_email = email.trim().to_lowercase();
    let Some(user) = User::first_where(User::email.eq(&normalized_email)).await? else {
        console.error(format!("User with email `{normalized_email}` not found."));
        return Ok(1);
    };

    let token_name = name.trim();
    if token_name.is_empty() {
        console.error("Token name must not be empty.");
        return Ok(1);
    }

    let mut seen_slugs = HashSet::new();
    let mut requested_slugs = Vec::new();
    for raw in &vaults {
        for part in raw.split(',') {
            let slug = part.trim().to_ascii_lowercase();
            if !slug.is_empty() && seen_slugs.insert(slug.clone()) {
                requested_slugs.push(slug);
            }
        }
    }

    if requested_slugs.is_empty() {
        console.error("At least one --vault <slug> is required.");
        return Ok(1);
    }

    let matching_vaults = VaultRecord::query()
        .filter(VaultRecord::slug.is_in(requested_slugs.clone()))
        .get()
        .await?;
    let by_slug: HashMap<String, VaultRecord> = matching_vaults
        .into_iter()
        .map(|record| (record.slug.clone(), record))
        .collect();

    let mut grant_vault_ids = Vec::with_capacity(requested_slugs.len());
    for slug in &requested_slugs {
        let Some(record) = by_slug.get(slug) else {
            console.error(format!("Vault `{slug}` not found."));
            return Ok(1);
        };
        if record.archived_at.is_some() {
            console.error(format!("Vault `{slug}` is archived."));
            return Ok(1);
        }
        if record.user_id != user.id {
            console.error(format!("Vault `{slug}` is not owned by {}.", user.email));
            return Ok(1);
        }
        grant_vault_ids.push(record.id);
    }

    let abilities_list: Vec<String> = abilities
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .collect();

    let (plain_token, token_hash) = ApiToken::generate_token();
    let user_id = user.id;
    let token_name_owned = token_name.to_string();

    db::transaction(async |_| {
        let token = create!(ApiToken {
            user_id,
            name: token_name_owned,
            token_hash: &token_hash,
            abilities: serde_json::json!(abilities_list),
        })
        .await?;

        for vault_id in grant_vault_ids {
            ApiTokenVault::grant(token.id, vault_id, None).await?;
        }

        Ok(())
    })
    .await?;

    console.success(format!(
        "Created API token `{token_name}` for {} with vault grant(s): {} (save this token, it will not be shown again).",
        user.email,
        requested_slugs.join(", ")
    ));
    console.line(&plain_token);

    Ok(0)
}
