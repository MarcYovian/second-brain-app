use std::collections::HashMap;
use std::path::{Component, Path};
use std::time::Duration;

use laravel::console::{Console, command};
use laravel::task;
use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use tokio::sync::mpsc;
use tokio::time::Instant;

use crate::config::VaultConfig;
use crate::jobs::{IndexNote, RemoveNote};
use crate::vault::{Vault, VaultPath};

const DEBOUNCE_WINDOW: Duration = Duration::from_millis(300);
const TRASH_PREFIX: &str = "04_archive/trash";

/// Watch the vault directory for markdown file changes and queue index updates.
#[command("vault:watch", long_running)]
pub async fn vault_watch(console: &mut Console) -> laravel::Result<u8> {
    let shutdown = console.trap_shutdown()?;
    let vault_path = laravel::config().section::<VaultConfig>().path.clone();
    let vault = Vault::new(&vault_path)?;
    let root = vault.root().to_path_buf();

    let (tx, mut rx) = mpsc::unbounded_channel();
    let mut watcher: RecommendedWatcher = notify::recommended_watcher(move |res| {
        let _ = tx.send(res);
    })?;
    watcher.watch(&root, RecursiveMode::Recursive)?;

    console.info(format!("Watching vault at {}...", root.display()));

    let mut pending: HashMap<String, Instant> = HashMap::new();

    loop {
        let next_deadline = pending.values().copied().min();
        let sleep_fut = async {
            match next_deadline {
                Some(deadline) => tokio::time::sleep_until(deadline).await,
                None => std::future::pending::<()>().await,
            }
        };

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
                            if let Some(rel_path) = filter_watched_path(&root, abs_path) {
                                pending.insert(rel_path, deadline);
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
            _ = sleep_fut => {
                let now = Instant::now();
                let ready: Vec<String> = pending
                    .iter()
                    .filter(|(_, deadline)| **deadline <= now)
                    .map(|(path, _)| path.clone())
                    .collect();

                for rel_path in ready {
                    pending.remove(&rel_path);
                    dispatch_path_change(&vault, &rel_path).await;
                }
            }
        }
    }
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

async fn dispatch_path_change(vault: &Vault, rel_path: &str) {
    let Ok((vp, abs)) = vault.resolve(rel_path) else {
        return;
    };

    match std::fs::metadata(&abs) {
        Ok(meta) if meta.is_file() => {
            if let Err(err) = (IndexNote { path: vp.to_string() }).dispatch().await {
                tracing::warn!(path = %vp, %err, "failed to dispatch IndexNote");
            } else {
                tracing::info!(path = %vp, "dispatched IndexNote");
            }
        }
        Ok(_) => {}
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            if let Err(err) = (RemoveNote { path: vp.to_string() }).dispatch().await {
                tracing::warn!(path = %vp, %err, "failed to dispatch RemoveNote");
            } else {
                tracing::info!(path = %vp, "dispatched RemoveNote");
            }
        }
        Err(err) => {
            tracing::warn!(path = %vp, %err, "failed to inspect changed vault path");
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::filter_watched_path;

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
}
