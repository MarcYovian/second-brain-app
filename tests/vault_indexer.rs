use std::path::PathBuf;

use app::config::{EmbedderConfig, VaultConfig};
use app::events::{NoteDeleted, NoteWritten};
use app::jobs::{IndexNote, RebuildIndex, RemoveNote};
use app::models::{Note, NoteLink, NoteTask, TaskPriority, TaskStatus};
use app::services::Embedder;
use app::services::embedder::fake_embed_texts;
use app::vault::{IndexOutcome, Vault, content_hash, index_full_vault, index_single_note, remove_note};
use laravel::console::Signal;
use laravel::db;
use laravel::http::client;
use laravel::queue;
use laravel::testing::prelude::*;
use laravel::time::civil;
use serde_json::json;
use tempfile::TempDir;

struct VaultGuard(PathBuf);

impl Drop for VaultGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn isolated_vault_app() -> Application {
    let dir = TempDir::new().expect("create temp vault");
    let root = dir.keep();
    let personal = root.join("personal");
    std::fs::create_dir_all(&personal).expect("create personal vault dir");
    app::testing::configure()
        .with_env("VAULTS_ROOT", root.to_string_lossy().as_ref())
        .with_env("VAULT_PATH", personal.to_string_lossy().as_ref())
        .create()
}

fn remote_embedder_vault_app() -> Application {
    let dir = TempDir::new().expect("create temp vault");
    let root = dir.keep();
    let personal = root.join("personal");
    std::fs::create_dir_all(&personal).expect("create personal vault dir");
    app::testing::configure()
        .with_env("VAULTS_ROOT", root.to_string_lossy().as_ref())
        .with_env("VAULT_PATH", personal.to_string_lossy().as_ref())
        .with_env("APP_URL", "https://brain.example.com")
        .with_env("EMBEDDER_URL", "http://app:8000/api/internal/embeddings")
        .with_env("EMBEDDER_INTERNAL_TOKEN", "retry-secret")
        .with_services(|app| {
            let embedder = Embedder::from_config(app.config().section::<EmbedderConfig>());
            app.instance(embedder.clone());
            app.search().embed_with(move |texts| {
                let embedder = embedder.clone();
                async move { embedder.embed_texts(texts).await }
            });
        })
        .create()
}

fn test_vault() -> (Vault, VaultGuard) {
    let cfg = laravel::config().section::<VaultConfig>().clone();
    let vault = Vault::new(&cfg.path).expect("open isolated vault");
    (vault, VaultGuard(cfg.vaults_root))
}

#[laravel::test(app = isolated_vault_app)]
async fn full_vault_index_creates_notes_links_and_tasks(app: Application) -> laravel::Result<()> {
    let (vault, _guard) = test_vault();
    let _ctx = app::testing::vault_context().await?;

    vault.write_atomic(
        "02_wiki/concepts/rust.md",
        "---\ntitle: Rust Language\ntags:\n  - rust\n  - systems\n---\n\nSee [[laravel]] and [[nonexistent-note]].\n- [ ] Read Rust book [high] due: 2026-12-20\n",
        true,
    )?;
    vault.write_atomic(
        "02_wiki/entities/laravel.md",
        "# Laravel Rust\n\nBuilt with #framework.\n- [/] Wire routes [medium]\n- [x] Setup DB [low]\n",
        true,
    )?;

    // Excluded paths should never be indexed.
    std::fs::create_dir_all(vault.root().join(".git"))?;
    std::fs::write(vault.root().join(".git/ignored.md"), "# Git Ignored")?;
    vault.write_atomic("04_archive/trash/old.md", "# Trashed", true)?;

    app.command("vault:index")
        .await
        .assert_successful()
        .assert_output_contains("Indexed: 2, Skipped: 0, Removed: 0, Chunks: 2, Links: 2, Tasks: 3")
        .assert_error_output_contains("Vault index synchronized.");

    assert_eq!(Note::query().count().await?, 2);

    let rust_note = Note::query()
        .filter(Note::path.eq("02_wiki/concepts/rust.md"))
        .first()
        .await?
        .expect("rust note indexed");
    assert_eq!(rust_note.title, "Rust Language");
    assert_eq!(rust_note.folder, "02_wiki/concepts");
    assert_eq!(rust_note.frontmatter["title"], "Rust Language");
    assert_eq!(rust_note.tags, serde_json::json!(["rust", "systems"]));

    let laravel_note = Note::query()
        .filter(Note::path.eq("02_wiki/entities/laravel.md"))
        .first()
        .await?
        .expect("laravel note indexed");
    assert_eq!(laravel_note.title, "Laravel Rust");
    assert_eq!(laravel_note.folder, "02_wiki/entities");
    assert_eq!(laravel_note.tags, serde_json::json!(["framework"]));

    let resolved_link = NoteLink::query()
        .filter(NoteLink::source_note_id.eq(rust_note.id) & NoteLink::target_path.eq("laravel"))
        .first()
        .await?
        .expect("resolved link exists");
    assert_eq!(resolved_link.target_note_id, Some(laravel_note.id));

    let broken_link = NoteLink::query()
        .filter(NoteLink::source_note_id.eq(rust_note.id) & NoteLink::target_path.eq("nonexistent-note"))
        .first()
        .await?
        .expect("broken link exists");
    assert_eq!(broken_link.target_note_id, None);

    let rust_task = NoteTask::query()
        .filter(NoteTask::note_id.eq(rust_note.id))
        .first()
        .await?
        .expect("rust task exists");
    assert_eq!(rust_task.status, TaskStatus::Todo);
    assert_eq!(rust_task.priority, TaskPriority::High);
    assert_eq!(rust_task.due_on, Some(civil::date(2026, 12, 20)));

    let laravel_tasks = NoteTask::query()
        .filter(NoteTask::note_id.eq(laravel_note.id))
        .order_by(NoteTask::line.asc())
        .get()
        .await?;
    assert_eq!(laravel_tasks.len(), 2);
    assert_eq!(laravel_tasks[0].status, TaskStatus::InProgress);
    assert_eq!(laravel_tasks[0].priority, TaskPriority::Medium);
    assert_eq!(laravel_tasks[0].due_on, None);
    assert_eq!(laravel_tasks[1].status, TaskStatus::Done);
    assert_eq!(laravel_tasks[1].priority, TaskPriority::Low);

    Ok(())
}

#[laravel::test(app = isolated_vault_app)]
async fn incremental_reindex_skips_unchanged_and_force_reindexes_all(app: Application) -> laravel::Result<()> {
    let (vault, _guard) = test_vault();
    let _ctx = app::testing::vault_context().await?;

    vault.write_atomic("00_raw/a.md", "# Alpha\n- [ ] Task A", true)?;
    vault.write_atomic("00_raw/b.md", "# Beta\n- [ ] Task B", true)?;

    app.command("vault:index")
        .await
        .assert_successful()
        .assert_output_contains("Indexed: 2, Skipped: 0");

    // Second run with no changes skips both.
    app.command("vault:index")
        .await
        .assert_successful()
        .assert_output_contains("Indexed: 0, Skipped: 2");

    // Modify one note; only that note re-indexes.
    vault.write_atomic("00_raw/a.md", "# Alpha Updated\n- [x] Task A\n- [ ] Task A2", true)?;
    app.command("vault:index")
        .await
        .assert_successful()
        .assert_output_contains("Indexed: 1, Skipped: 1, Removed: 0, Chunks: 2, Links: 0, Tasks: 3");

    let updated = Note::query()
        .filter(Note::path.eq("00_raw/a.md"))
        .first()
        .await?
        .expect("updated note");
    assert_eq!(updated.title, "Alpha Updated");

    // Force mode re-indexes everything regardless of matching content_hash.
    app.command("vault:index --force")
        .await
        .assert_successful()
        .assert_output_contains("Indexed: 2, Skipped: 0");

    Ok(())
}

#[laravel::test(app = isolated_vault_app)]
async fn deleted_file_is_pruned_and_cascades_relations(_app: Application) -> laravel::Result<()> {
    let (vault, _guard) = test_vault();
    let ctx = app::testing::vault_context().await?;

    vault.write_atomic("01_projects/a.md", "# A\nLinks to [[b]].\n- [ ] Task A", true)?;
    vault.write_atomic("01_projects/b.md", "# B\nLinks to [[a]].\n- [ ] Task B", true)?;

    let first = index_full_vault(&ctx, false).await?;
    assert_eq!(first.indexed, 2);
    assert_eq!(first.chunks, 2);
    assert_eq!(first.links, 2);
    assert_eq!(first.tasks, 2);

    // Delete b.md from disk and run full index; b should be pruned and its relations cascaded.
    vault.delete_file("01_projects/b.md", true)?;
    let second = index_full_vault(&ctx, false).await?;
    assert_eq!(second.removed, 1);
    assert_eq!(second.chunks, 1);
    assert_eq!(second.links, 1);
    assert_eq!(second.tasks, 1);

    assert_eq!(Note::query().count().await?, 1);
    assert!(
        Note::query()
            .filter(Note::path.eq("01_projects/b.md"))
            .first()
            .await?
            .is_none()
    );

    let remaining_link = NoteLink::query().first().await?.expect("a -> b link remains");
    assert_eq!(remaining_link.target_note_id, None);

    // Removing a.md directly removes the note and cascades its outgoing link and task.
    assert!(remove_note(&ctx, "01_projects/a.md").await?);
    assert!(!remove_note(&ctx, "01_projects/a.md").await?);
    assert_eq!(Note::query().count().await?, 0);
    assert_eq!(NoteLink::query().count().await?, 0);
    assert_eq!(NoteTask::query().count().await?, 0);

    Ok(())
}

#[laravel::test(app = isolated_vault_app)]
async fn single_note_index_resolves_incoming_broken_links(_app: Application) -> laravel::Result<()> {
    let (vault, _guard) = test_vault();
    let ctx = app::testing::vault_context().await?;

    vault.write_atomic("00_raw/source.md", "# Source\nSee [[target]].", true)?;
    let first = index_single_note(&ctx, "00_raw/source.md", false).await?;
    assert!(matches!(
        first,
        IndexOutcome::Indexed {
            chunks: 1,
            links: 1,
            ..
        }
    ));

    let link_before = NoteLink::query().first().await?.expect("link created");
    assert_eq!(link_before.target_note_id, None);

    vault.write_atomic("02_wiki/target.md", "# Target", true)?;
    let second = index_single_note(&ctx, "02_wiki/target.md", false).await?;
    let target_id = match second {
        IndexOutcome::Indexed { note_id, .. } => note_id,
        IndexOutcome::Skipped { .. } => panic!("expected target note to be indexed"),
    };

    let link_after = NoteLink::find_or_fail(link_before.id).await?;
    assert_eq!(link_after.target_note_id, Some(target_id));

    Ok(())
}

#[laravel::test]
async fn note_events_dispatch_index_and_remove_jobs(_app: Application) -> laravel::Result<()> {
    let queue = queue::fake();

    NoteWritten {
        vault_id: 42,
        path: "00_raw/inbox/idea.md".to_string(),
    }
    .dispatch()
    .await?;

    NoteDeleted {
        vault_id: 42,
        path: "00_raw/inbox/old.md".to_string(),
    }
    .dispatch()
    .await?;

    queue.assert_pushed_where::<IndexNote>(|job| job.vault_id == 42 && job.path == "00_raw/inbox/idea.md");
    queue.assert_pushed_where::<RemoveNote>(|job| job.vault_id == 42 && job.path == "00_raw/inbox/old.md");

    Ok(())
}

#[laravel::test(app = isolated_vault_app)]
async fn jobs_index_remove_and_rebuild_execute(app: Application) -> laravel::Result<()> {
    let (vault, _guard) = test_vault();
    let ctx = app::testing::vault_context().await?;
    vault.write_atomic("03_daily/2026-12-12.md", "# Daily\n- [ ] Ship Fase 1", true)?;

    app.job(RebuildIndex {
        vault_id: ctx.id(),
        force: false,
    })
    .await
    .assert_succeeded();
    assert_eq!(Note::query().count().await?, 1);
    assert_eq!(NoteTask::query().count().await?, 1);

    vault.write_atomic("03_daily/2026-12-12.md", "# Daily\n- [x] Ship Fase 1", true)?;
    app.job(IndexNote {
        vault_id: ctx.id(),
        path: "03_daily/2026-12-12.md".to_string(),
    })
    .await
    .assert_succeeded();

    let task = NoteTask::query().first().await?.expect("task exists");
    assert_eq!(task.status, TaskStatus::Done);

    app.job(RemoveNote {
        vault_id: ctx.id(),
        path: "03_daily/2026-12-12.md".to_string(),
    })
    .await
    .assert_succeeded();

    assert_eq!(Note::query().count().await?, 0);
    assert_eq!(NoteTask::query().count().await?, 0);

    Ok(())
}

#[laravel::test(app = isolated_vault_app)]
async fn vault_watch_shuts_down_cleanly_on_interrupt(app: Application) -> laravel::Result<()> {
    let (_vault, _guard) = test_vault();
    let _ctx = app::testing::vault_context().await?;

    app.command("vault:watch")
        .sends_signal(Signal::Interrupt)
        .await
        .assert_successful()
        .assert_error_output_contains("Vault watcher stopped.");

    Ok(())
}

fn fake_embedder_response(req: &client::Request) -> serde_json::Value {
    let texts: Vec<String> = req.data()["texts"]
        .as_array()
        .expect("texts array")
        .iter()
        .map(|v| v.as_str().expect("string").to_string())
        .collect();
    let vectors: Vec<Vec<f32>> = fake_embed_texts(texts).into_iter().map(Vec::from).collect();
    json!({ "embeddings": vectors })
}

#[laravel::test(app = remote_embedder_vault_app)]
async fn failed_embedding_sync_defers_content_hash_so_retry_completes_indexing(
    _app: Application,
) -> laravel::Result<()> {
    let (vault, _guard) = test_vault();
    let ctx = app::testing::vault_context().await?;

    let v1_body = "---\ntitle: Retry Note\n---\n# Retry\nFirst chunk content.\n";
    let v1_hash = content_hash(v1_body);
    vault.write_atomic("02_wiki/retry.md", v1_body, true)?;

    // 1. Simulate transient embedder failure during initial indexing.
    let failing_http = client::fake()
        .with("http://app:8000/api/internal/embeddings", 503)
        .prevent_stray_requests();
    let first_err = index_single_note(&ctx, "02_wiki/retry.md", false).await;
    assert!(
        first_err.is_err(),
        "index_single_note should fail when search::sync fails"
    );
    failing_http.assert_sent(|req| {
        req.has_header("host", "brain.example.com") && req.has_header("x-embedder-token", "retry-secret")
    });
    drop(failing_http);

    let pending_note = Note::query()
        .filter(Note::path.eq("02_wiki/retry.md"))
        .first()
        .await?
        .expect("note row created inside transaction");
    assert_eq!(pending_note.content_hash, "");

    let note_id = pending_note.id;
    let counts = db::query!(
        "SELECT count(*)::bigint AS total, count(embedding)::bigint AS embedded FROM note_chunks WHERE note_id = {note_id}"
    )
    .select_one()
    .await?
    .expect("count row");
    assert_eq!(counts.try_get::<i64>("total")?, 1);
    assert_eq!(counts.try_get::<i64>("embedded")?, 0);

    // 2. Retry with force = false once the embedder recovers: must NOT skip, and must embed + finalize hash.
    let ok_http = client::fake()
        .with("http://app:8000/api/internal/embeddings", fake_embedder_response)
        .prevent_stray_requests();

    let retried = index_single_note(&ctx, "02_wiki/retry.md", false).await?;
    assert!(matches!(retried, IndexOutcome::Indexed { chunks: 1, .. }));

    let finalized = Note::find_or_fail(pending_note.id).await?;
    assert_eq!(finalized.content_hash, v1_hash);

    let counts_after = db::query!(
        "SELECT count(*)::bigint AS total, count(embedding)::bigint AS embedded FROM note_chunks WHERE note_id = {note_id}"
    )
    .select_one()
    .await?
    .expect("count row");
    assert_eq!(counts_after.try_get::<i64>("total")?, 1);
    assert_eq!(counts_after.try_get::<i64>("embedded")?, 1);

    // 3. Unchanged note is now skipped as expected.
    let skipped = index_single_note(&ctx, "02_wiki/retry.md", false).await?;
    assert!(matches!(skipped, IndexOutcome::Skipped { .. }));
    drop(ok_http);

    // 4. Updating an already-indexed note clears its old hash if embedding fails, so retry re-indexes v2.
    let v2_body = "---\ntitle: Retry Note\n---\n# Retry\nUpdated chunk content.\n";
    let v2_hash = content_hash(v2_body);
    vault.write_atomic("02_wiki/retry.md", v2_body, true)?;

    let failing_v2 = client::fake()
        .with("http://app:8000/api/internal/embeddings", 503)
        .prevent_stray_requests();
    assert!(index_single_note(&ctx, "02_wiki/retry.md", false).await.is_err());
    drop(failing_v2);

    let cleared = Note::find_or_fail(pending_note.id).await?;
    assert_eq!(cleared.content_hash, "");

    let ok_v2 = client::fake()
        .with("http://app:8000/api/internal/embeddings", fake_embedder_response)
        .prevent_stray_requests();
    let recovered_v2 = index_single_note(&ctx, "02_wiki/retry.md", false).await?;
    assert!(matches!(recovered_v2, IndexOutcome::Indexed { chunks: 1, .. }));
    drop(ok_v2);

    let finalized_v2 = Note::find_or_fail(pending_note.id).await?;
    assert_eq!(finalized_v2.content_hash, v2_hash);

    Ok(())
}

#[laravel::test(app = isolated_vault_app)]
async fn enriched_breadcrumbs_include_title_folder_and_tags(_app: Application) -> laravel::Result<()> {
    use app::models::NoteChunk;

    let (vault, _guard) = test_vault();
    let ctx = app::testing::vault_context().await?;

    vault.write_atomic(
        "01_projects/alpha/guide.md",
        "---\ntitle: Alpha Service\ntags:\n  - rust\n  - backend\n---\n## Troubleshooting\nCheck database connection pool.\n",
        true,
    )?;
    vault.write_atomic(
        "01_projects/beta/guide.md",
        "---\ntitle: Beta Frontend\ntags:\n  - react\n---\n## Troubleshooting\nInspect Vite asset manifest.\n",
        true,
    )?;

    let summary = index_full_vault(&ctx, false).await?;
    assert_eq!(summary.indexed, 2);

    let chunks = NoteChunk::query()
        .filter(NoteChunk::vault_id.eq(ctx.id()))
        .order_by(NoteChunk::id.asc())
        .get()
        .await?;
    assert_eq!(chunks.len(), 2);

    let alpha_chunk = chunks
        .iter()
        .find(|c| c.content.contains("connection pool"))
        .expect("alpha chunk");
    assert!(alpha_chunk.breadcrumb.contains("[01_projects/alpha]"));
    assert!(alpha_chunk.breadcrumb.contains("Alpha Service"));
    assert!(alpha_chunk.breadcrumb.contains("#rust"));
    assert!(alpha_chunk.breadcrumb.ends_with("> Troubleshooting"));

    let beta_chunk = chunks
        .iter()
        .find(|c| c.content.contains("Vite asset manifest"))
        .expect("beta chunk");
    assert!(beta_chunk.breadcrumb.contains("[01_projects/beta]"));
    assert!(beta_chunk.breadcrumb.contains("Beta Frontend"));
    assert!(beta_chunk.breadcrumb.contains("#react"));
    assert!(beta_chunk.breadcrumb.ends_with("> Troubleshooting"));

    Ok(())
}

#[laravel::test(app = isolated_vault_app)]
async fn full_index_reconciles_out_of_band_changes_and_skips_unchanged(_app: Application) -> laravel::Result<()> {
    let (vault, _guard) = test_vault();
    let ctx = app::testing::vault_context().await?;

    vault.write_atomic(
        "02_wiki/steady.md",
        "---\ntitle: Steady\ntags: [core]\n---\nUnchanged note.\n",
        true,
    )?;
    vault.write_atomic(
        "02_wiki/removed.md",
        "---\ntitle: Removed\ntags: [core]\n---\nWill be deleted out of band.\n",
        true,
    )?;

    let first = index_full_vault(&ctx, false).await?;
    assert_eq!(first.indexed, 2);
    assert_eq!(first.skipped, 0);

    // Simulate out-of-band disk mutations missed by watcher.
    vault.write_atomic(
        "02_wiki/added.md",
        "---\ntitle: Added\ntags: [core]\n---\nAdded out of band.\n",
        true,
    )?;
    vault.delete_file("02_wiki/removed.md", true)?;

    let reconciled = index_full_vault(&ctx, false).await?;
    assert_eq!(reconciled.indexed, 1);
    assert_eq!(reconciled.skipped, 1);
    assert_eq!(reconciled.removed, 1);

    Ok(())
}
