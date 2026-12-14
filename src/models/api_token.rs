use laravel::model::{BelongsTo, HasMany, model};
use laravel::time::Timestamp;
use sha2::{Digest, Sha256};

use crate::models::{ApiTokenVault, User, VaultRecord};

#[model(table = "api_tokens")]
pub struct ApiToken {
    pub id: i64,
    pub user_id: u64,
    pub name: String,
    #[serde(skip)]
    pub token_hash: String,
    pub abilities: serde_json::Value,
    pub last_used_at: Option<Timestamp>,
    pub expires_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub user: BelongsTo<User>,
    #[has_many]
    pub vault_grants: HasMany<ApiTokenVault>,
}

impl ApiToken {
    /// Compute the lowercase hex SHA-256 digest of a raw bearer token.
    pub fn hash_token(raw: &str) -> String {
        hex::encode(Sha256::digest(raw.as_bytes()))
    }

    /// Generate a new random plaintext bearer token and its SHA-256 hash.
    pub fn generate_token() -> (String, String) {
        let plain = laravel::str::random(40);
        let hash = Self::hash_token(&plain);
        (plain, hash)
    }

    /// Return true if this token grants `ability` or wildcard `"*"`.
    pub fn has_ability(&self, ability: &str) -> bool {
        Self::abilities_contain(&self.abilities, ability)
    }

    /// Check whether a JSON abilities array contains `ability` or `"*"`.
    pub fn abilities_contain(abilities: &serde_json::Value, ability: &str) -> bool {
        abilities.as_array().is_some_and(|items| {
            items
                .iter()
                .filter_map(|v| v.as_str())
                .any(|item| item == "*" || item == ability)
        })
    }

    /// Return true if `expires_at` is set and in the past (or equal to now).
    pub fn is_expired(&self) -> bool {
        self.expires_at
            .is_some_and(|expires_at| expires_at <= laravel::now().timestamp())
    }

    /// Load all active (non-archived) vaults granted to this token.
    pub async fn vaults(&self) -> laravel::Result<Vec<VaultRecord>> {
        let grants = ApiTokenVault::query()
            .with(ApiTokenVault::vault)
            .filter(ApiTokenVault::api_token_id.eq(self.id))
            .order_by(ApiTokenVault::vault_id.asc())
            .get()
            .await?;

        Ok(grants
            .into_iter()
            .filter(|g| g.vault.archived_at.is_none())
            .map(|g| (*g.vault).clone())
            .collect())
    }
}
