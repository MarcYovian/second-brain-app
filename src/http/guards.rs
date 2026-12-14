use laravel::auth::RequestGuard;
use laravel::container::singleton;
use laravel::model::update;
use laravel::prelude::*;

use crate::http::middleware::ResolvedVaultInfo;
use crate::models::{ApiToken, User};

const API_TOKEN_ID_KEY: &str = "api_token_id";
const API_TOKEN_ABILITIES_KEY: &str = "api_token_abilities";
pub(crate) const RESOLVED_VAULT_CONTEXT_KEY: &str = "resolved_vault";

#[singleton]
pub struct ApiTokens;

impl RequestGuard for ApiTokens {
    type User = User;

    async fn user(&self, request: &Request) -> laravel::Result<Option<User>> {
        laravel::context::forget_hidden(API_TOKEN_ID_KEY);
        laravel::context::forget_hidden(API_TOKEN_ABILITIES_KEY);
        laravel::context::forget_hidden(RESOLVED_VAULT_CONTEXT_KEY);

        let Some(token) = request.bearer_token() else {
            return Ok(None);
        };

        let hash = ApiToken::hash_token(token);
        let Some(mut token_row) = ApiToken::first_where(ApiToken::token_hash.eq(hash)).await? else {
            return Ok(None);
        };

        if token_row.is_expired() {
            return Ok(None);
        }

        let Some(user) = User::find(token_row.user_id).await? else {
            return Ok(None);
        };

        // Store token ID and abilities in request-scoped hidden context for downstream vault/ability middleware.
        laravel::context::add_hidden(API_TOKEN_ID_KEY, token_row.id);
        laravel::context::add_hidden(API_TOKEN_ABILITIES_KEY, &token_row.abilities);

        // Best-effort update of last_used_at without failing an otherwise valid request.
        let _ = update!(token_row {
            last_used_at: laravel::now(),
        })
        .await;

        Ok(Some(user))
    }
}

/// Return the authenticated API token ID for the current request, if authenticated via `ApiTokens`.
pub fn current_api_token_id() -> Option<i64> {
    laravel::context::get_hidden::<i64>(API_TOKEN_ID_KEY)
}

/// Return the authenticated API token's raw abilities JSON for the current request, if authenticated via `ApiTokens`.
pub fn current_api_token_abilities() -> Option<serde_json::Value> {
    laravel::context::get_hidden::<serde_json::Value>(API_TOKEN_ABILITIES_KEY)
}

/// Return true if the current request's authenticated API token grants `ability` or `"*"`.
///
/// Prefers effective abilities from `resolved_vault` hidden context when `ResolveVault` has run,
/// falling back to the raw token abilities otherwise.
pub fn current_token_has_ability(ability: &str) -> bool {
    if let Some(resolved) = laravel::context::get_hidden::<ResolvedVaultInfo>(RESOLVED_VAULT_CONTEXT_KEY) {
        return resolved.abilities.iter().any(|item| item == "*" || item == ability);
    }

    let Some(abilities) = current_api_token_abilities() else {
        return false;
    };
    ApiToken::abilities_contain(&abilities, ability)
}
