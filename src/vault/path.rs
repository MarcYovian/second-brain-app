use std::fmt;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum VaultError {
    #[error("invalid vault path: {0}")]
    InvalidPath(String),

    #[error("path traversal rejected: {0}")]
    PathTraversal(String),

    #[error("forbidden vault path: {0}")]
    ForbiddenPath(String),

    #[error("vault entry not found: {0}")]
    NotFound(String),

    #[error("vault entry already exists: {0}")]
    AlreadyExists(String),

    #[error("io error: {0}")]
    Io(#[from] std::io::Error),

    #[error("yaml error: {0}")]
    Yaml(#[from] serde_yaml_ng::Error),

    #[error("patch target not found: {0}")]
    PatchTargetNotFound(String),

    #[error("git operation failed: {0}")]
    GitFailed(String),

    #[error("lock failed: {0}")]
    LockFailed(String),

    #[error("invalid vault slug: {0}")]
    InvalidSlug(String),

    #[error("vault provisioning failed: {0}")]
    ProvisionFailed(String),
}

/// Normalized relative UTF-8 path inside a vault using `/` separators.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct VaultPath(String);

impl VaultPath {
    /// Validate and normalize a relative vault path.
    pub fn new(raw: &str) -> Result<Self, VaultError> {
        let segments = normalize_segments(raw)?;
        if segments.is_empty() {
            return Err(VaultError::InvalidPath("path cannot be empty".into()));
        }

        Ok(Self(segments.join("/")))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn as_rel_path(&self) -> &Path {
        Path::new(&self.0)
    }

    /// Parent folder relative to vault root using `/`, or empty string for root-level files.
    pub fn folder(&self) -> String {
        match self.0.rsplit_once('/') {
            Some((dir, _)) => dir.to_string(),
            None => String::new(),
        }
    }

    pub fn file_name(&self) -> &str {
        self.0.rsplit_once('/').map_or(self.0.as_str(), |(_, name)| name)
    }

    pub fn file_stem(&self) -> &str {
        let name = self.file_name();
        match name.rsplit_once('.') {
            Some((stem, _)) if !stem.is_empty() => stem,
            _ => name,
        }
    }

    pub fn extension(&self) -> Option<&str> {
        let name = self.file_name();
        match name.rsplit_once('.') {
            Some((stem, ext)) if !stem.is_empty() && !ext.is_empty() => Some(ext),
            _ => None,
        }
    }
}

impl fmt::Display for VaultPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl AsRef<str> for VaultPath {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl AsRef<Path> for VaultPath {
    fn as_ref(&self) -> &Path {
        Path::new(&self.0)
    }
}

/// Rooted handle to an Obsidian-compatible markdown vault on disk.
#[derive(Debug, Clone)]
pub struct Vault {
    root: PathBuf,
}

impl Vault {
    /// Open and canonicalize an existing vault directory.
    pub fn new(root: impl AsRef<Path>) -> Result<Self, VaultError> {
        let raw_root = root.as_ref();
        let canonical = std::fs::canonicalize(raw_root).map_err(|err| {
            if err.kind() == std::io::ErrorKind::NotFound {
                VaultError::NotFound(raw_root.display().to_string())
            } else {
                VaultError::Io(err)
            }
        })?;

        if !canonical.is_dir() {
            return Err(VaultError::InvalidPath(format!(
                "vault root is not a directory: {}",
                canonical.display()
            )));
        }

        Ok(Self { root: canonical })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Validate a relative path and verify no symlinked ancestor escapes the vault root.
    pub fn resolve(&self, rel: &str) -> Result<(VaultPath, PathBuf), VaultError> {
        let vault_path = VaultPath::new(rel)?;
        let candidate = self.root.join(vault_path.as_rel_path());
        self.verify_within_root(&candidate, rel)?;
        Ok((vault_path, candidate))
    }

    /// Resolve a directory path, treating `""` or `"."` as the vault root itself.
    pub fn resolve_dir(&self, dir_path: &str) -> Result<(Option<VaultPath>, PathBuf), VaultError> {
        let trimmed = dir_path.trim();
        if trimmed.is_empty() || trimmed == "." || trimmed == "./" {
            return Ok((None, self.root.clone()));
        }

        let (vp, abs) = self.resolve(dir_path)?;
        Ok((Some(vp), abs))
    }

    fn verify_within_root(&self, candidate: &Path, raw_label: &str) -> Result<(), VaultError> {
        // Walk from vault root down existing components first so symlinked parents
        // and dangling symlinks cannot escape before the deepest real ancestor check.
        let rel = candidate
            .strip_prefix(&self.root)
            .map_err(|_| VaultError::PathTraversal(raw_label.to_string()))?;

        let mut cursor = self.root.clone();
        for comp in rel.components() {
            cursor.push(comp);
            match std::fs::symlink_metadata(&cursor) {
                Ok(meta) => {
                    if meta.file_type().is_symlink() {
                        let resolved = std::fs::canonicalize(&cursor).map_err(|err| {
                            if err.kind() == std::io::ErrorKind::NotFound {
                                VaultError::PathTraversal(format!("dangling symlink rejected: {raw_label}"))
                            } else {
                                VaultError::Io(err)
                            }
                        })?;
                        if !resolved.starts_with(&self.root) {
                            return Err(VaultError::PathTraversal(raw_label.to_string()));
                        }
                    }
                }
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => break,
                Err(err) => return Err(VaultError::Io(err)),
            }
        }

        // Verify the deepest existing ancestor resolves inside the canonical vault root.
        let mut ancestor = candidate;
        loop {
            match std::fs::canonicalize(ancestor) {
                Ok(canonical) => {
                    if !canonical.starts_with(&self.root) {
                        return Err(VaultError::PathTraversal(raw_label.to_string()));
                    }
                    return Ok(());
                }
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                    ancestor = ancestor
                        .parent()
                        .ok_or_else(|| VaultError::PathTraversal(raw_label.to_string()))?;
                }
                Err(err) => return Err(VaultError::Io(err)),
            }
        }
    }
}

fn normalize_segments(raw: &str) -> Result<Vec<String>, VaultError> {
    if raw.contains('\0') {
        return Err(VaultError::InvalidPath("null byte in path".into()));
    }

    let replaced = raw.replace('\\', "/");
    if replaced.starts_with('/') {
        return Err(VaultError::InvalidPath(format!("leading slash is not allowed: {raw}")));
    }

    let mut segments = Vec::new();
    for part in replaced.split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." {
            return Err(VaultError::PathTraversal(raw.to_string()));
        }
        if part == ".git" {
            return Err(VaultError::ForbiddenPath(raw.to_string()));
        }
        segments.push(part.to_string());
    }

    // Double check via std::path::Path components for any edge-case prefix/parent markers.
    for comp in Path::new(&replaced).components() {
        match comp {
            Component::Prefix(_) | Component::RootDir | Component::ParentDir => {
                return Err(VaultError::PathTraversal(raw.to_string()));
            }
            Component::CurDir | Component::Normal(_) => {}
        }
    }

    Ok(segments)
}
