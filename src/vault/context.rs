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

pub const MAX_INITIALIZE_INSTRUCTIONS_CHARS: usize = 2000;
const TRUNCATION_SUFFIX: &str = "\n...[truncated; read AGENTS.md for full rules]";

/// Build bounded MCP `initialize.instructions` from vault identity, a `recall_context` directive,
/// and the vault's `AGENTS.md` rules (when present), strictly capped at 2,000 Unicode characters.
pub fn build_initialize_instructions(ctx: &VaultContext) -> String {
    let header = format!(
        "Vault: {} ({}). All paths are relative to this vault.\nCall recall_context at session start or topic switch for live ACTIVE_STATE.md, recent handoffs, and topic search.",
        ctx.name(),
        ctx.kind()
    );

    let agents_raw = match ctx.fs().read_file("AGENTS.md") {
        Ok(content) => content,
        Err(_) => return truncate_to_chars(&header, MAX_INITIALIZE_INSTRUCTIONS_CHARS),
    };
    let agents = agents_raw.trim();
    if agents.is_empty() {
        return truncate_to_chars(&header, MAX_INITIALIZE_INSTRUCTIONS_CHARS);
    }

    let prefix = format!("{header}\n\nVault Rules (AGENTS.md):\n");
    let full = format!("{prefix}{agents}");
    if full.chars().count() <= MAX_INITIALIZE_INSTRUCTIONS_CHARS {
        return full;
    }

    let suffix_len = TRUNCATION_SUFFIX.chars().count();
    let prefix_len = prefix.chars().count();
    if prefix_len + suffix_len >= MAX_INITIALIZE_INSTRUCTIONS_CHARS {
        return truncate_to_chars(&header, MAX_INITIALIZE_INSTRUCTIONS_CHARS);
    }

    let remaining = MAX_INITIALIZE_INSTRUCTIONS_CHARS - prefix_len - suffix_len;
    let slice: String = agents.chars().take(remaining).collect();
    // Prefer trimming to the last newline boundary so rules stay readable when truncated.
    let body = match slice.rfind('\n') {
        Some(pos) if pos > 0 => slice[..pos].trim_end(),
        _ => slice.trim_end(),
    };

    format!("{prefix}{body}{TRUNCATION_SUFFIX}")
}

fn truncate_to_chars(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        text.to_string()
    } else {
        text.chars().take(max_chars).collect()
    }
}
