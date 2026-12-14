use laravel::model::{BelongsTo, model};
use laravel::time::Timestamp;

use crate::models::{ApiToken, OAuthClient, User};

#[model(table = "oauth_refresh_tokens")]
pub struct OAuthRefreshToken {
    pub id: i64,
    pub vault_id: i64,
    pub oauth_client_id: i64,
    pub user_id: u64,
    pub api_token_id: i64,
    #[serde(skip)]
    pub token_hash: String,
    pub scope: String,
    pub resource: Option<String>,
    pub expires_at: Timestamp,
    pub revoked_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub oauth_client: BelongsTo<OAuthClient>,
    #[belongs_to]
    pub user: BelongsTo<User>,
    #[belongs_to]
    pub api_token: BelongsTo<ApiToken>,
}

impl OAuthRefreshToken {
    /// Generate a rotating refresh token and its SHA-256 hash.
    pub fn generate_token() -> (String, String) {
        let plain = format!("sbr_{}", laravel::str::random(48));
        let hash = ApiToken::hash_token(&plain);
        (plain, hash)
    }

    pub fn is_expired(&self) -> bool {
        self.expires_at <= laravel::now().timestamp()
    }

    pub fn is_revoked(&self) -> bool {
        self.revoked_at.is_some()
    }
}
