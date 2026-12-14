use laravel::model::{BelongsTo, model};
use laravel::time::Timestamp;

use crate::models::{ApiToken, VaultRecord};

#[model(table = "mcp_audit_logs")]
pub struct McpAuditLog {
    pub id: i64,
    pub vault_id: i64,
    pub api_token_id: Option<i64>,
    pub tool: String,
    pub path_hash: Option<String>,
    pub ok: bool,
    pub error_code: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to(foreign_key = "vault_id")]
    pub vault: BelongsTo<VaultRecord>,
    #[belongs_to]
    pub api_token: BelongsTo<Option<ApiToken>>,
}
