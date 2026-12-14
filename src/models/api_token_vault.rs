use laravel::model::{BelongsTo, create, model, update};
use laravel::time::Timestamp;

use crate::models::{ApiToken, VaultRecord};

#[model(table = "api_token_vaults")]
pub struct ApiTokenVault {
    pub id: i64,
    pub api_token_id: i64,
    pub vault_id: i64,
    pub abilities: Option<serde_json::Value>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub api_token: BelongsTo<ApiToken>,
    #[belongs_to(foreign_key = "vault_id")]
    pub vault: BelongsTo<VaultRecord>,
}

impl ApiTokenVault {
    /// Grant `api_token_id` access to `vault_id` with optional per-vault ability subset.
    pub async fn grant(
        api_token_id: i64,
        vault_id: i64,
        abilities: Option<serde_json::Value>,
    ) -> laravel::Result<Self> {
        if let Some(mut existing) = Self::query()
            .filter(Self::api_token_id.eq(api_token_id) & Self::vault_id.eq(vault_id))
            .first()
            .await?
        {
            update!(existing { abilities }).await?;
            return Ok(existing);
        }

        create!(ApiTokenVault {
            api_token_id,
            vault_id,
            abilities,
        })
        .await
    }
}
