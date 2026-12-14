use laravel::model::{BelongsTo, model};
use laravel::time::Timestamp;

use crate::models::{ApiToken, User};

#[model(table = "oauth_clients")]
pub struct OAuthClient {
    pub id: i64,
    pub user_id: u64,
    pub name: String,
    pub client_id: String,
    #[serde(skip)]
    pub client_secret_hash: Option<String>,
    pub redirect_uris: serde_json::Value,
    #[default]
    pub is_dynamic: bool,
    pub last_used_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub user: BelongsTo<User>,
}

/// Compare two byte slices in constant time with respect to their contents.
pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

/// Validate an OAuth redirect URI: requires `https://` (non-empty host, no fragment) or `http://localhost` / `http://127.0.0.1`.
pub fn is_valid_redirect_uri(raw: &str) -> bool {
    let uri = raw.trim();
    if uri.is_empty() || uri.len() > 2048 || uri.contains('#') || uri.chars().any(char::is_whitespace) {
        return false;
    }

    if let Some(rest) = uri.strip_prefix("https://") {
        let authority = rest.split('/').next().unwrap_or("");
        return !authority.is_empty() && !authority.contains('@') && !authority.starts_with('.');
    }

    for prefix in ["http://localhost", "http://127.0.0.1"] {
        if let Some(rest) = uri.strip_prefix(prefix) {
            return rest.is_empty() || rest.starts_with('/') || rest.starts_with(':');
        }
    }

    false
}

impl OAuthClient {
    /// Generate a new `client_id` and, when `confidential` is true, `(plain_secret, secret_hash)`.
    pub fn generate_credentials(confidential: bool) -> (String, Option<(String, String)>) {
        let client_id = format!("sbo_{}", laravel::str::random(24));
        let secret = if confidential {
            let plain = format!("sbs_{}", laravel::str::random(40));
            let hash = ApiToken::hash_token(&plain);
            Some((plain, hash))
        } else {
            None
        };
        (client_id, secret)
    }

    /// Return the registered redirect URIs as strings.
    pub fn redirect_uri_list(&self) -> Vec<String> {
        self.redirect_uris
            .as_array()
            .map(|items| items.iter().filter_map(|v| v.as_str().map(ToOwned::to_owned)).collect())
            .unwrap_or_default()
    }

    /// Return true when `uri` matches one of this client's registered redirect URIs exactly.
    pub fn has_redirect_uri(&self, uri: &str) -> bool {
        self.redirect_uris
            .as_array()
            .is_some_and(|items| items.iter().filter_map(|v| v.as_str()).any(|u| u == uri))
    }

    /// Verify a plaintext client secret against the stored SHA-256 hash.
    pub fn verify_secret(&self, raw: &str) -> bool {
        let Some(expected_hash) = &self.client_secret_hash else {
            return false;
        };
        let candidate_hash = ApiToken::hash_token(raw);
        constant_time_eq(expected_hash.as_bytes(), candidate_hash.as_bytes())
    }
}
