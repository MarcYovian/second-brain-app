use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;

use laravel::time::Dates;
use serde::Serialize;
use sha2::{Digest, Sha256};
use tempfile::NamedTempFile;

use super::path::{Vault, VaultError, VaultPath};

const TRASH_PREFIX: &str = "04_archive/trash";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct VaultEntry {
    pub path: String,
    pub name: String,
    pub is_dir: bool,
    pub size: u64,
}

impl Vault {
    /// List files in the vault, excluding `.git` and `04_archive/trash`.
    pub fn list_files(&self, recursive: bool, extension: Option<&str>) -> Result<Vec<VaultPath>, VaultError> {
        let normalized_ext = extension.map(|ext| ext.trim_start_matches('.').to_ascii_lowercase());
        let mut results = Vec::new();
        self.collect_files(self.root(), "", recursive, normalized_ext.as_deref(), &mut results)?;
        results.sort();
        Ok(results)
    }

    /// List immediate children of a vault directory, excluding `.git` and `04_archive/trash`.
    pub fn list_dir(&self, dir_path: &str) -> Result<Vec<VaultEntry>, VaultError> {
        let (rel_dir, abs_dir) = self.resolve_dir(dir_path)?;
        if !abs_dir.exists() {
            return Err(VaultError::NotFound(dir_path.to_string()));
        }
        if !abs_dir.is_dir() {
            return Err(VaultError::InvalidPath(format!("not a directory: {dir_path}")));
        }

        let base_prefix = rel_dir.as_ref().map(|p| p.as_str()).unwrap_or("");
        let mut entries = Vec::new();

        for entry in fs::read_dir(&abs_dir)? {
            let entry = entry?;
            let file_name = entry.file_name();
            let Some(name) = file_name.to_str() else {
                continue;
            };
            let rel = join_rel(base_prefix, name);
            if is_excluded_rel(&rel) {
                continue;
            }

            let abs = entry.path();
            let Ok(canonical) = fs::canonicalize(&abs) else {
                continue;
            };
            if !canonical.starts_with(self.root()) {
                continue;
            }

            let meta = fs::metadata(&canonical)?;
            entries.push(VaultEntry {
                path: rel,
                name: name.to_string(),
                is_dir: meta.is_dir(),
                size: if meta.is_file() { meta.len() } else { 0 },
            });
        }

        entries.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then_with(|| a.name.cmp(&b.name)));
        Ok(entries)
    }

    pub fn read_file(&self, path: &str) -> Result<String, VaultError> {
        let (_, abs) = self.resolve(path)?;
        match fs::read_to_string(&abs) {
            Ok(content) => Ok(content),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Err(VaultError::NotFound(path.to_string())),
            Err(err) => Err(VaultError::Io(err)),
        }
    }

    pub fn batch_read(&self, paths: &[String]) -> Vec<(String, Result<String, VaultError>)> {
        paths.iter().map(|p| (p.clone(), self.read_file(p))).collect()
    }

    /// Write content atomically via temp file in the target directory, fsync, and rename.
    pub fn write_atomic(&self, path: &str, content: &str, overwrite: bool) -> Result<VaultPath, VaultError> {
        let (vp, abs) = self.resolve(path)?;

        if !overwrite && fs::symlink_metadata(&abs).is_ok() {
            return Err(VaultError::AlreadyExists(vp.to_string()));
        }

        let parent = abs.parent().ok_or_else(|| VaultError::InvalidPath(path.to_string()))?;
        fs::create_dir_all(parent)?;

        let mut temp = NamedTempFile::new_in(parent)?;
        temp.write_all(content.as_bytes())?;
        temp.as_file().sync_all()?;

        if overwrite {
            temp.persist(&abs).map_err(|err| VaultError::Io(err.error))?;
        } else {
            temp.persist_noclobber(&abs).map_err(|err| {
                if err.error.kind() == std::io::ErrorKind::AlreadyExists {
                    VaultError::AlreadyExists(vp.to_string())
                } else {
                    VaultError::Io(err.error)
                }
            })?;
        }

        Ok(vp)
    }

    /// Append content to a note atomically (creates the file if it does not exist).
    pub fn append(&self, path: &str, content: &str) -> Result<VaultPath, VaultError> {
        let existing = match self.read_file(path) {
            Ok(text) => text,
            Err(VaultError::NotFound(_)) => String::new(),
            Err(err) => return Err(err),
        };

        let combined = if existing.is_empty() {
            content.to_string()
        } else if existing.ends_with('\n') || content.starts_with('\n') || content.is_empty() {
            format!("{existing}{content}")
        } else {
            format!("{existing}\n{content}")
        };

        self.write_atomic(path, &combined, true)
    }

    pub fn move_file(&self, src: &str, dst: &str) -> Result<VaultPath, VaultError> {
        let (_, src_abs) = self.resolve(src)?;
        let (dst_vp, dst_abs) = self.resolve(dst)?;

        if fs::symlink_metadata(&src_abs).is_err() {
            return Err(VaultError::NotFound(src.to_string()));
        }
        if fs::symlink_metadata(&dst_abs).is_ok() {
            return Err(VaultError::AlreadyExists(dst_vp.to_string()));
        }

        if let Some(parent) = dst_abs.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::rename(&src_abs, &dst_abs)?;
        Ok(dst_vp)
    }

    /// Delete a file permanently or move it to `04_archive/trash/<YYYYMMDD_HHMMSS>_<filename>`.
    pub fn delete_file(&self, path: &str, permanent: bool) -> Result<Option<VaultPath>, VaultError> {
        let (vp, abs) = self.resolve(path)?;
        if fs::symlink_metadata(&abs).is_err() {
            return Err(VaultError::NotFound(path.to_string()));
        }
        if abs.is_dir() {
            return Err(VaultError::InvalidPath(format!(
                "cannot delete directory as file: {path}"
            )));
        }

        if permanent {
            fs::remove_file(&abs)?;
            return Ok(None);
        }

        let stamp = laravel::now().format("%Y%m%d_%H%M%S");
        let file_name = vp.file_name();
        let mut candidate_rel = format!("{TRASH_PREFIX}/{stamp}_{file_name}");
        let mut counter = 1usize;

        let (trash_vp, trash_abs) = loop {
            let (cand_vp, cand_abs) = self.resolve(&candidate_rel)?;
            if fs::symlink_metadata(&cand_abs).is_err() {
                break (cand_vp, cand_abs);
            }
            candidate_rel = format!("{TRASH_PREFIX}/{stamp}_{counter}_{file_name}");
            counter += 1;
        };

        if let Some(parent) = trash_abs.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::rename(&abs, &trash_abs)?;
        Ok(Some(trash_vp))
    }

    pub fn create_dir(&self, path: &str) -> Result<VaultPath, VaultError> {
        let (vp, abs) = self.resolve(path)?;
        fs::create_dir_all(&abs)?;
        Ok(vp)
    }

    pub(crate) fn open_lock_file(&self, name: &str) -> Result<fs::File, VaultError> {
        let lock_path = self.root().join(name);
        OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .open(lock_path)
            .map_err(VaultError::Io)
    }

    fn collect_files(
        &self,
        dir: &Path,
        rel_prefix: &str,
        recursive: bool,
        extension: Option<&str>,
        out: &mut Vec<VaultPath>,
    ) -> Result<(), VaultError> {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let file_name = entry.file_name();
            let Some(name) = file_name.to_str() else {
                continue;
            };
            let rel = join_rel(rel_prefix, name);
            if is_excluded_rel(&rel) {
                continue;
            }

            let abs = entry.path();
            let Ok(canonical) = fs::canonicalize(&abs) else {
                continue;
            };
            if !canonical.starts_with(self.root()) {
                continue;
            }

            let meta = fs::metadata(&canonical)?;
            if meta.is_dir() {
                if recursive {
                    self.collect_files(&abs, &rel, recursive, extension, out)?;
                }
                continue;
            }
            if !meta.is_file() {
                continue;
            }

            let vp = VaultPath::new(&rel)?;
            if let Some(expected_ext) = extension {
                let matches = vp.extension().is_some_and(|ext| ext.eq_ignore_ascii_case(expected_ext));
                if !matches {
                    continue;
                }
            }
            out.push(vp);
        }
        Ok(())
    }
}

/// Lowercase hex SHA-256 digest of file content.
pub fn content_hash(content: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(content.as_bytes());
    hex::encode(hasher.finalize())
}

fn join_rel(prefix: &str, name: &str) -> String {
    if prefix.is_empty() {
        name.to_string()
    } else {
        format!("{prefix}/{name}")
    }
}

fn is_excluded_rel(rel: &str) -> bool {
    rel == ".git"
        || rel.starts_with(".git/")
        || rel == ".git_sync.lock"
        || rel == TRASH_PREFIX
        || rel.starts_with("04_archive/trash/")
}
