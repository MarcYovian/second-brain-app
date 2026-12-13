use std::collections::HashSet;

use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::model::create;
use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel::validation::invalid;
use serde::Serialize;

use crate::http::handlers::tags_from_json;
use crate::models::{ApiToken, User};

const AVAILABLE_ABILITIES: [&str; 3] = ["mcp", "capture", "harvest"];

#[laravel::input]
#[validate(authenticated)]
pub struct StoreApiTokenInput {
    #[validate(required, max_length(255))]
    pub name: String,
    #[validate(required)]
    pub abilities: Vec<String>,
}

#[derive(Serialize)]
struct ApiTokenItem {
    id: i64,
    name: String,
    abilities: Vec<String>,
    last_used_at: Option<Timestamp>,
    expires_at: Option<Timestamp>,
    created_at: Timestamp,
}

pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let rows = ApiToken::query()
        .filter(ApiToken::user_id.eq(user.id))
        .order_by(ApiToken::created_at.desc())
        .order_by(ApiToken::id.desc())
        .get()
        .await?;

    let tokens: Vec<ApiTokenItem> = rows
        .into_iter()
        .map(|token| ApiTokenItem {
            id: token.id,
            name: token.name,
            abilities: tags_from_json(&token.abilities),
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

    let (plain, token_hash) = ApiToken::generate_token();

    create!(ApiToken {
        user_id: user.id,
        name: clean_name,
        token_hash: &token_hash,
        abilities: serde_json::json!(clean_abilities),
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
