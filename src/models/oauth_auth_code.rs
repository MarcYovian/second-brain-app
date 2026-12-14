use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use laravel::model::{BelongsTo, model};
use laravel::time::Timestamp;
use sha2::{Digest, Sha256};

use crate::models::oauth_client::constant_time_eq;
use crate::models::{ApiToken, OAuthClient, User};

#[model(table = "oauth_auth_codes")]
pub struct OAuthAuthCode {
    pub id: i64,
    pub vault_id: i64,
    pub oauth_client_id: i64,
    pub user_id: u64,
    #[serde(skip)]
    pub code_hash: String,
    pub redirect_uri: String,
    pub scope: String,
    pub resource: Option<String>,
    pub code_challenge: String,
    pub code_challenge_method: String,
    pub expires_at: Timestamp,
    pub used_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub oauth_client: BelongsTo<OAuthClient>,
    #[belongs_to]
    pub user: BelongsTo<User>,
}

impl OAuthAuthCode {
    /// Generate a one-time authorization code and its SHA-256 hash.
    pub fn generate_code() -> (String, String) {
        let plain = format!("sbc_{}", laravel::str::random(40));
        let hash = ApiToken::hash_token(&plain);
        (plain, hash)
    }

    pub fn is_expired(&self) -> bool {
        self.expires_at <= laravel::now().timestamp()
    }

    pub fn is_used(&self) -> bool {
        self.used_at.is_some()
    }

    /// Validate a PKCE `code_verifier` (RFC 7636) using `S256`.
    pub fn verify_pkce_s256(&self, verifier: &str) -> bool {
        if self.code_challenge_method != "S256" || !(43..=128).contains(&verifier.len()) {
            return false;
        }
        let valid_chars = verifier
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~'));
        if !valid_chars {
            return false;
        }

        let digest = Sha256::digest(verifier.as_bytes());
        let computed = URL_SAFE_NO_PAD.encode(digest);
        constant_time_eq(computed.as_bytes(), self.code_challenge.as_bytes())
    }
}
