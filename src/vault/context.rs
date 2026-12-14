use crate::config::VaultConfig;
use crate::models::VaultRecord;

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
}
