use std::path::{Component, Path};

use laravel::model::{BelongsTo, HasMany, model};
use laravel::time::Timestamp;

use crate::config::VaultConfig;
use crate::models::{ApiTokenVault, Note, User};
use crate::vault::{GitIdentity, Vault, VaultError};

#[model(table = "vaults")]
pub struct VaultRecord {
    pub id: i64,
    pub user_id: u64,
    pub slug: String,
    pub name: String,
    pub root_path: String,
    #[default]
    pub kind: String,
    #[default]
    pub is_default: bool,
    #[default]
    pub notify_telegram: bool,
    #[default]
    pub settings: serde_json::Value,
    pub archived_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub user: BelongsTo<User>,
    #[has_many(foreign_key = "vault_id")]
    pub notes: HasMany<Note>,
    #[has_many(foreign_key = "vault_id")]
    pub token_grants: HasMany<ApiTokenVault>,
}

impl VaultRecord {
    /// Find an active (non-archived) vault by its immutable URL slug.
    pub async fn find_by_slug(slug: &str) -> laravel::Result<Option<Self>> {
        Self::query()
            .filter(Self::slug.eq(slug) & Self::archived_at.is_null())
            .first()
            .await
    }

    /// Find the active default vault for a given user.
    pub async fn default_for(user_id: u64) -> laravel::Result<Option<Self>> {
        Self::query()
            .filter(Self::user_id.eq(user_id) & Self::is_default.eq(true) & Self::archived_at.is_null())
            .first()
            .await
    }

    /// Find the active default vault, falling back to the earliest active vault if none is marked default.
    pub async fn default_active() -> laravel::Result<Option<Self>> {
        Self::query()
            .filter(Self::archived_at.is_null())
            .order_by(Self::is_default.desc())
            .order_by(Self::id.asc())
            .first()
            .await
    }

    /// List all non-archived vaults ordered by default status then id.
    pub async fn list_active() -> laravel::Result<Vec<Self>> {
        Self::query()
            .filter(Self::archived_at.is_null())
            .order_by(Self::is_default.desc())
            .order_by(Self::id.asc())
            .get()
            .await
    }

    /// Open and validate the filesystem handle for this vault relative to `vaults_root`.
    ///
    /// Rejects non-relative `root_path` values, path traversal, and symlinks resolving outside `vaults_root`.
    pub fn open_fs(&self, vaults_root: &Path) -> Result<Vault, VaultError> {
        validate_relative_root_path(&self.root_path)?;

        let canonical_root = std::fs::canonicalize(vaults_root).map_err(|err| {
            if err.kind() == std::io::ErrorKind::NotFound {
                VaultError::NotFound(vaults_root.display().to_string())
            } else {
                VaultError::Io(err)
            }
        })?;

        if !canonical_root.is_dir() {
            return Err(VaultError::InvalidPath(format!(
                "VAULTS_ROOT is not a directory: {}",
                canonical_root.display()
            )));
        }

        let joined = canonical_root.join(&self.root_path);
        let vault = Vault::new(&joined)?;

        if !vault.root().starts_with(&canonical_root) || vault.root() == canonical_root {
            return Err(VaultError::PathTraversal(format!(
                "vault root escapes VAULTS_ROOT: {}",
                self.root_path
            )));
        }

        Ok(vault)
    }

    /// Return the optional explicit custom MCP hostname stored in `settings.host`.
    pub fn custom_host(&self) -> Option<String> {
        self.settings
            .get("host")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.to_ascii_lowercase())
    }

    /// Build `GitIdentity` from per-vault `settings` JSON, falling back to global `VaultConfig`.
    pub fn git_identity(&self, fallback: &VaultConfig) -> GitIdentity {
        let setting_str = |key: &str| {
            self.settings
                .get(key)
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned)
        };

        GitIdentity {
            author_name: setting_str("git_author_name").unwrap_or_else(|| fallback.git_author_name.clone()),
            author_email: setting_str("git_author_email").unwrap_or_else(|| fallback.git_author_email.clone()),
            committer_name: setting_str("git_committer_name").unwrap_or_else(|| fallback.git_committer_name.clone()),
            committer_email: setting_str("git_committer_email").unwrap_or_else(|| fallback.git_committer_email.clone()),
        }
    }
}

/// Validate that a stored `root_path` is strictly relative and free of traversal or backslash tricks.
pub fn validate_relative_root_path(root_path: &str) -> Result<(), VaultError> {
    if root_path.is_empty() || root_path.contains('\0') {
        return Err(VaultError::InvalidPath("root_path cannot be empty".into()));
    }
    if root_path.contains('\\') || root_path.starts_with('/') {
        return Err(VaultError::PathTraversal(format!(
            "root_path must be relative: {root_path}"
        )));
    }

    let mut normal_count = 0usize;
    for comp in Path::new(root_path).components() {
        match comp {
            Component::Normal(part) => {
                if part == ".git" {
                    return Err(VaultError::ForbiddenPath(root_path.to_string()));
                }
                normal_count += 1;
            }
            Component::ParentDir | Component::RootDir | Component::Prefix(_) | Component::CurDir => {
                return Err(VaultError::PathTraversal(format!(
                    "disallowed path component in root_path: {root_path}"
                )));
            }
        }
    }

    if normal_count == 0 {
        return Err(VaultError::InvalidPath("root_path cannot be empty".into()));
    }

    Ok(())
}
