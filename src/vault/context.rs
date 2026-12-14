use std::path::PathBuf;

use laravel::config::app::Environment;
use laravel::model::create;

use crate::config::VaultConfig;
use crate::models::{User, VaultRecord};

use super::git::GitIdentity;
use super::path::{Vault, VaultError};

/// Request- or command-scoped handle to an authorized vault.
///
/// Constructible only within this crate (`pub(crate)`) so handlers and data-layer
/// functions cannot bypass vault resolution and authorization.
#[derive(Debug, Clone)]
pub struct VaultContext {
    id: i64,
    slug: String,
    name: String,
    kind: String,
    fs: Vault,
    abilities: Vec<String>,
    git_identity: GitIdentity,
}

impl VaultContext {
    pub(crate) fn new(record: &VaultRecord, fs: Vault, abilities: Vec<String>, vault_config: &VaultConfig) -> Self {
        Self {
            id: record.id,
            slug: record.slug.clone(),
            name: record.name.clone(),
            kind: record.kind.clone(),
            fs,
            abilities,
            git_identity: record.git_identity(vault_config),
        }
    }

    pub(crate) fn from_record(
        record: &VaultRecord,
        abilities: Vec<String>,
        vault_config: &VaultConfig,
    ) -> Result<Self, VaultError> {
        let fs = record.open_fs(&vault_config.vaults_root)?;
        Ok(Self::new(record, fs, abilities, vault_config))
    }

    pub fn id(&self) -> i64 {
        self.id
    }

    pub fn slug(&self) -> &str {
        &self.slug
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn kind(&self) -> &str {
        &self.kind
    }

    pub fn fs(&self) -> &Vault {
        &self.fs
    }

    pub fn abilities(&self) -> &[String] {
        &self.abilities
    }

    pub fn has_ability(&self, ability: &str) -> bool {
        self.abilities.iter().any(|item| item == "*" || item == ability)
    }

    pub fn git_identity(&self) -> &GitIdentity {
        &self.git_identity
    }

    /// Temporary Wave 1 helper for Wave 2 entrypoints (`jobs`, `console`, legacy HTTP/MCP handlers)
    /// until Wave 2 replaces them with explicit `ResolveVault` / `--vault` resolution.
    pub(crate) async fn resolve_default_legacy(vault_config: &VaultConfig) -> laravel::Result<Self> {
        if let Some(record) = VaultRecord::default_active().await? {
            return Ok(Self::from_record(&record, vec!["*".to_string()], vault_config)?);
        }

        if matches!(laravel::config().app.env, Environment::Testing) {
            return bootstrap_testing_default_vault(vault_config).await;
        }

        Err(laravel::Error::msg(
            "no active default vault configured; run vault:create or vault:adopt",
        ))
    }
}

async fn bootstrap_testing_default_vault(vault_config: &VaultConfig) -> laravel::Result<VaultContext> {
    let user = match User::query().order_by(User::id.asc()).first().await? {
        Some(existing) => existing,
        None => User::factory().create().await?,
    };

    std::fs::create_dir_all(&vault_config.vaults_root)?;
    let canonical_root = std::fs::canonicalize(&vault_config.vaults_root)?;

    let root_path = derive_testing_root_path(&canonical_root, &vault_config.path)?;
    let record = match VaultRecord::find_by_slug("personal").await? {
        Some(existing) => existing,
        None => {
            create!(VaultRecord {
                user_id: user.id,
                slug: "personal",
                name: "Personal",
                root_path: &root_path,
                kind: "personal",
                is_default: true,
                notify_telegram: true,
                settings: serde_json::json!({}),
            })
            .await?
        }
    };

    Ok(VaultContext::from_record(&record, vec!["*".to_string()], vault_config)?)
}

fn derive_testing_root_path(
    canonical_vaults_root: &std::path::Path,
    fallback_path: &PathBuf,
) -> laravel::Result<String> {
    if let Ok(canonical_fallback) = std::fs::canonicalize(fallback_path)
        && let Ok(rel) = canonical_fallback.strip_prefix(canonical_vaults_root)
    {
        let rel_str = rel.to_string_lossy().replace('\\', "/");
        if !rel_str.is_empty() {
            return Ok(rel_str);
        }
    }

    let personal_dir = canonical_vaults_root.join("personal");
    std::fs::create_dir_all(&personal_dir)?;
    Ok("personal".to_string())
}
