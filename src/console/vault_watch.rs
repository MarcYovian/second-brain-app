use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

use laravel::console::{Console, command};
use laravel::task;
use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use tokio::sync::mpsc;
use tokio::time::Instant;

use crate::config::VaultConfig;
use crate::jobs::{IndexNote, RemoveNote};
use crate::models::VaultRecord;
use crate::vault::{Vault, VaultPath};

const DEBOUNCE_WINDOW: Duration = Duration::from_millis(300);
const VAULT_REFRESH_INTERVAL: Duration = Duration::from_secs(60);
const TRASH_PREFIX: &str = "04_archive/trash";

#[derive(Clone)]
struct WatchedVault {
    id: i64,
    slug: String,
    root: PathBuf,
    fs: Vault,
}

/// Watch all active vault directories under VAULTS_ROOT for markdown file changes and queue index updates.
#[command("vault:watch", long_running)]
pub async fn vault_watch(console: &mut Console) -> laravel::Result<u8> {
    let shutdown = console.trap_shutdown()?;
    let vaults_root = laravel::config().section::<VaultConfig>().vaults_root.clone();

    let (tx, mut rx) = mpsc::unbounded_channel();
    let mut watcher: RecommendedWatcher = notify::recommended_watcher(move |res| {
        let _ = tx.send(res);
    })?;

    let mut watched: HashMap<i64, WatchedVault> = HashMap::new();
    let mut pending: HashMap<(i64, String), Instant> = HashMap::new();

    reconcile_watched_vaults(&mut watcher, &mut watched, &vaults_root, &mut pending).await;
    console.info(format!(
        "Watching {} active vault(s) under {}...",
        watched.len(),
        vaults_root.display()
    ));

    let mut next_refresh = Instant::now() + VAULT_REFRESH_INTERVAL;

    loop {
        let next_wake = pending
            .values()
            .copied()
            .min()
            .map_or(next_refresh, |deadline| deadline.min(next_refresh));

        task::select! {
            _ = shutdown.wait() => {
                console.info("Vault watcher stopped.");
                return Ok(0);
            }
            maybe_ev = rx.recv() => {
                match maybe_ev {
                    Some(Ok(event)) => {
                        if matches!(event.kind, EventKind::Access(_)) {
                            continue;
                        }
                        let deadline = Instant::now() + DEBOUNCE_WINDOW;
                        for abs_path in &event.paths {
                            if let Some((vault_id, rel_path)) = match_watched_vault(&watched, abs_path) {
                                pending.insert((vault_id, rel_path), deadline);
                            }
                        }
                    }
                    Some(Err(err)) => {
                        tracing::warn!(%err, "vault watcher received error event");
                    }
                    None => {
                        tracing::warn!("vault watcher channel closed unexpectedly");
                        return Ok(1);
                    }
                }
            }
            _ = tokio::time::sleep_until(next_wake) => {
                let now = Instant::now();
                let ready: Vec<(i64, String)> = pending
                    .iter()
                    .filter(|(_, deadline)| **deadline <= now)
                    .map(|(key, _)| key.clone())
                    .collect();

                for key in ready {
                    pending.remove(&key);
                    let (vault_id, rel_path) = key;
                    if let Some(entry) = watched.get(&vault_id) {
                        dispatch_path_change(vault_id, &entry.fs, &rel_path).await;
                    }
                }

                if now >= next_refresh {
                    reconcile_watched_vaults(&mut watcher, &mut watched, &vaults_root, &mut pending).await;
                    next_refresh = Instant::now() + VAULT_REFRESH_INTERVAL;
                }
            }
        }
    }
}

async fn reconcile_watched_vaults(
    watcher: &mut RecommendedWatcher,
    watched: &mut HashMap<i64, WatchedVault>,
    vaults_root: &Path,
    pending: &mut HashMap<(i64, String), Instant>,
) {
    let active_records = match VaultRecord::list_active().await {
        Ok(records) => records,
        Err(err) => {
            tracing::warn!(%err, "failed to refresh active vaults for watcher");
            return;
        }
    };

    let mut desired: HashMap<i64, WatchedVault> = HashMap::with_capacity(active_records.len());
    for record in active_records {
        match record.open_fs(vaults_root) {
            Ok(fs) => {
                let root = fs.root().to_path_buf();
                desired.insert(
                    record.id,
                    WatchedVault {
                        id: record.id,
                        slug: record.slug,
                        root,
                        fs,
                    },
                );
            }
            Err(err) => {
                tracing::warn!(
                    vault_id = record.id,
                    slug = %record.slug,
                    %err,
                    "skipping vault in watcher due to filesystem error"
                );
            }
        }
    }

    let to_remove: Vec<i64> = watched
        .iter()
        .filter(|(id, existing)| desired.get(id).is_none_or(|next| next.root != existing.root))
        .map(|(id, _)| *id)
        .collect();

    for id in to_remove {
        if let Some(removed) = watched.remove(&id) {
            if let Err(err) = watcher.unwatch(&removed.root) {
                tracing::debug!(
                    vault_id = id,
                    slug = %removed.slug,
                    root = %removed.root.display(),
                    %err,
                    "unwatch returned error while dropping vault"
                );
            }
            pending.retain(|(pending_id, _), _| *pending_id != id);
            tracing::info!(
                vault_id = id,
                slug = %removed.slug,
                root = %removed.root.display(),
                "stopped watching vault"
            );
        }
    }

    for (id, entry) in desired {
        if watched.contains_key(&id) {
            continue;
        }

        if let Err(err) = watcher.watch(&entry.root, RecursiveMode::Recursive) {
            tracing::warn!(
                vault_id = id,
                slug = %entry.slug,
                root = %entry.root.display(),
                %err,
                "failed to start watching vault"
            );
            continue;
        }

        tracing::info!(
            vault_id = id,
            slug = %entry.slug,
            root = %entry.root.display(),
            "started watching vault"
        );
        watched.insert(id, entry);
    }
}

fn match_watched_vault(watched: &HashMap<i64, WatchedVault>, abs_path: &Path) -> Option<(i64, String)> {
    let best = watched
        .values()
        .filter(|entry| abs_path.starts_with(&entry.root))
        .max_by_key(|entry| entry.root.as_os_str().len())?;

    let rel = filter_watched_path(&best.root, abs_path)?;
    Some((best.id, rel))
}

/// Filter a filesystem event path to a relative `.md` vault path, ignoring hidden/temp/trash/git entries.
pub fn filter_watched_path(root: &Path, abs_path: &Path) -> Option<String> {
    let rel = abs_path.strip_prefix(root).ok()?;
    let mut segments = Vec::new();

    for comp in rel.components() {
        match comp {
            Component::Normal(part) => {
                let segment = part.to_str()?;
                if segment.is_empty() || segment.starts_with('.') || segment.starts_with('~') || segment.ends_with('~')
                {
                    return None;
                }
                segments.push(segment);
            }
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return None,
        }
    }

    let file_name = *segments.last()?;
    let lower_name = file_name.to_ascii_lowercase();
    if lower_name.ends_with(".tmp") || !lower_name.ends_with(".md") || file_name.len() <= 3 {
        return None;
    }

    let joined = segments.join("/");
    if joined == TRASH_PREFIX || joined.starts_with("04_archive/trash/") {
        return None;
    }

    VaultPath::new(&joined).ok().map(|vp| vp.to_string())
}

async fn dispatch_path_change(vault_id: i64, vault: &Vault, rel_path: &str) {
    let Ok((vp, abs)) = vault.resolve(rel_path) else {
        return;
    };

    match std::fs::metadata(&abs) {
        Ok(meta) if meta.is_file() => {
            if let Err(err) = (IndexNote {
                vault_id,
                path: vp.to_string(),
            })
            .dispatch()
            .await
            {
                tracing::warn!(vault_id, path = %vp, %err, "failed to dispatch IndexNote");
            } else {
                tracing::info!(vault_id, path = %vp, "dispatched IndexNote");
            }
        }
        Ok(_) => {}
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            if let Err(err) = (RemoveNote {
                vault_id,
                path: vp.to_string(),
            })
            .dispatch()
            .await
            {
                tracing::warn!(vault_id, path = %vp, %err, "failed to dispatch RemoveNote");
            } else {
                tracing::info!(vault_id, path = %vp, "dispatched RemoveNote");
            }
        }
        Err(err) => {
            tracing::warn!(vault_id, path = %vp, %err, "failed to inspect changed vault path");
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::path::Path;

    use crate::vault::Vault;

    use super::{WatchedVault, filter_watched_path, match_watched_vault};

    #[test]
    fn watched_path_filter_accepts_vault_markdown_and_rejects_noise() {
        let root = Path::new("/vault");

        assert_eq!(
            filter_watched_path(root, Path::new("/vault/02_wiki/concepts/rust.md")).as_deref(),
            Some("02_wiki/concepts/rust.md")
        );
        assert_eq!(
            filter_watched_path(root, Path::new("/vault/ACTIVE_STATE.md")).as_deref(),
            Some("ACTIVE_STATE.md")
        );

        assert_eq!(filter_watched_path(root, Path::new("/vault/.git/HEAD")), None);
        assert_eq!(filter_watched_path(root, Path::new("/vault/.git/objects/ab.md")), None);
        assert_eq!(
            filter_watched_path(root, Path::new("/vault/.obsidian/workspace.json")),
            None
        );
        assert_eq!(
            filter_watched_path(root, Path::new("/vault/04_archive/trash/deleted.md")),
            None
        );
        assert_eq!(filter_watched_path(root, Path::new("/vault/00_raw/.hidden.md")), None);
        assert_eq!(filter_watched_path(root, Path::new("/vault/00_raw/note.md.tmp")), None);
        assert_eq!(filter_watched_path(root, Path::new("/vault/00_raw/note.md~")), None);
        assert_eq!(filter_watched_path(root, Path::new("/vault/00_raw/~note.md")), None);
        assert_eq!(filter_watched_path(root, Path::new("/vault/assets/image.png")), None);
        assert_eq!(filter_watched_path(root, Path::new("/other/note.md")), None);
    }

    #[test]
    fn multi_vault_event_matches_correct_vault_id() {
        let dir = tempfile::tempdir().expect("temp dir");
        let personal_dir = dir.path().join("personal");
        let kantor_dir = dir.path().join("kantor");
        std::fs::create_dir_all(&personal_dir).unwrap();
        std::fs::create_dir_all(&kantor_dir).unwrap();

        let personal_fs = Vault::new(&personal_dir).unwrap();
        let kantor_fs = Vault::new(&kantor_dir).unwrap();

        let mut watched = HashMap::new();
        watched.insert(
            10,
            WatchedVault {
                id: 10,
                slug: "personal".to_string(),
                root: personal_fs.root().to_path_buf(),
                fs: personal_fs.clone(),
            },
        );
        watched.insert(
            20,
            WatchedVault {
                id: 20,
                slug: "kantor".to_string(),
                root: kantor_fs.root().to_path_buf(),
                fs: kantor_fs.clone(),
            },
        );

        let p_event = personal_fs.root().join("02_wiki/shared.md");
        let k_event = kantor_fs.root().join("02_wiki/shared.md");
        let outside_event = dir.path().join("other/02_wiki/shared.md");

        assert_eq!(
            match_watched_vault(&watched, &p_event),
            Some((10, "02_wiki/shared.md".to_string()))
        );
        assert_eq!(
            match_watched_vault(&watched, &k_event),
            Some((20, "02_wiki/shared.md".to_string()))
        );
        assert_eq!(match_watched_vault(&watched, &outside_event), None);
    }
}
