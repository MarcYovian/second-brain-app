use laravel::auth::RequestGuard;
use laravel::container::singleton;
use laravel::model::update;
use laravel::prelude::*;

use crate::models::{ApiToken, User};

const API_TOKEN_ABILITIES_KEY: &str = "api_token_abilities";

#[singleton]
pub struct ApiTokens;

impl RequestGuard for ApiTokens {
    type User = User;

    async fn user(&self, request: &Request) -> laravel::Result<Option<User>> {
        laravel::context::forget_hidden(API_TOKEN_ABILITIES_KEY);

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

        // Store abilities in request-scoped hidden context for downstream ability middleware.
        laravel::context::add_hidden(API_TOKEN_ABILITIES_KEY, &token_row.abilities);

        // Best-effort update of last_used_at without failing an otherwise valid request.
        let _ = update!(token_row {
            last_used_at: laravel::now(),
        })
        .await;

        Ok(Some(user))
    }
}

/// Return true if the current request's authenticated API token grants `ability` or `"*"`.
pub fn current_token_has_ability(ability: &str) -> bool {
    let Some(abilities) = laravel::context::get_hidden::<serde_json::Value>(API_TOKEN_ABILITIES_KEY) else {
        return false;
    };
    ApiToken::abilities_contain(&abilities, ability)
}
