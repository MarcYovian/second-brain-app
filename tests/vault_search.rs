use std::path::PathBuf;

use app::config::VaultConfig;
use app::models::{Note, NoteChunk};
use app::vault::{
    ComplexFilter, DEFAULT_MAX_CHUNK_CHARS, Vault, chunk_markdown, complex_search, hybrid_search, index_full_vault,
    index_single_note, remove_note, search_by_tag, simple_search,
};
use laravel::db;
use laravel::testing::prelude::*;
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

fn test_vault() -> (Vault, VaultGuard) {
    let cfg = laravel::config().section::<VaultConfig>().clone();
    let vault = Vault::new(&cfg.path).expect("open isolated vault");
    (vault, VaultGuard(cfg.vaults_root))
}

#[test]
fn chunk_markdown_handles_no_headings_and_frontmatter() {
    let raw = "---\ntitle: Quick Note\ntags:\n  - memo\n---\n\nJust a single paragraph without headings.\n";
    let chunks = chunk_markdown("Quick Note", raw, DEFAULT_MAX_CHUNK_CHARS);

    assert_eq!(chunks.len(), 1);
    assert_eq!(chunks[0].position, 0);
    assert_eq!(chunks[0].heading, "Quick Note");
    assert_eq!(chunks[0].breadcrumb, "Quick Note");
    assert_eq!(chunks[0].content, "Just a single paragraph without headings.");
}

#[test]
fn chunk_markdown_emits_preamble_and_non_overlapping_nested_sections() {
    let raw = "\
---
title: Architecture
---
Overview before the first heading.

# Backend
Parent body only.

## Database
Postgres with pgvector.

### Indexing
HNSW index details.

## Empty Heading

# Frontend
Inertia and React.
";

    let chunks = chunk_markdown("Architecture", raw, DEFAULT_MAX_CHUNK_CHARS);
    assert_eq!(chunks.len(), 5);

    assert_eq!(chunks[0].position, 0);
    assert_eq!(chunks[0].heading, "Architecture");
    assert_eq!(chunks[0].breadcrumb, "Architecture");
    assert_eq!(chunks[0].content, "Overview before the first heading.");

    assert_eq!(chunks[1].position, 1);
    assert_eq!(chunks[1].heading, "Backend");
    assert_eq!(chunks[1].breadcrumb, "Backend");
    assert_eq!(chunks[1].content, "Parent body only.");

    assert_eq!(chunks[2].position, 2);
    assert_eq!(chunks[2].heading, "Database");
    assert_eq!(chunks[2].breadcrumb, "Backend > Database");
    assert_eq!(chunks[2].content, "Postgres with pgvector.");

    assert_eq!(chunks[3].position, 3);
    assert_eq!(chunks[3].heading, "Indexing");
    assert_eq!(chunks[3].breadcrumb, "Backend > Database > Indexing");
    assert_eq!(chunks[3].content, "HNSW index details.");

    assert_eq!(chunks[4].position, 4);
    assert_eq!(chunks[4].heading, "Frontend");
    assert_eq!(chunks[4].breadcrumb, "Frontend");
    assert_eq!(chunks[4].content, "Inertia and React.");

    assert!(chunk_markdown("Empty", "---\ntitle: Empty\n---\n\n# Only Heading\n\n   \n", 1200).is_empty());
}

#[test]
fn chunk_markdown_splits_oversized_sections_cleanly() {
    let p1 = "First paragraph about Rust ownership and borrowing rules.";
    let p2 = "Second paragraph explaining lifetimes and memory safety guarantees.";
    let p3 = "Third paragraph covering async runtimes and Tokio tasks.";
    let raw = format!("# Rust Guide\n{p1}\n\n{p2}\n\n{p3}\n");

    let chunks = chunk_markdown("Rust Guide", &raw, 80);
    assert!(chunks.len() >= 3);
    for (idx, chunk) in chunks.iter().enumerate() {
        assert_eq!(chunk.position, idx as i32);
        assert_eq!(chunk.heading, "Rust Guide");
        assert_eq!(chunk.breadcrumb, "Rust Guide");
        assert!(chunk.content.chars().count() <= 80);
        assert!(!chunk.content.trim().is_empty());
    }
    assert_eq!(chunks[0].content, p1);
    assert_eq!(chunks[1].content, p2);
    assert_eq!(chunks[2].content, p3);
}

#[laravel::test(app = isolated_vault_app)]
async fn index_single_note_populates_embeddings_and_updates_or_cascades(_app: Application) -> laravel::Result<()> {
    let (vault, _guard) = test_vault();
    let ctx = app::testing::vault_context().await?;

    vault.write_atomic(
        "02_wiki/concepts/rust.md",
        "---\ntitle: Rust Ownership\n---\n# Memory\nOwnership prevents data races.\n\n## Borrowing\nShared and mutable references.\n",
        true,
    )?;

    let outcome = index_single_note(&ctx, "02_wiki/concepts/rust.md", false).await?;
    let note_id = match outcome {
        app::vault::IndexOutcome::Indexed { note_id, chunks, .. } => {
            assert_eq!(chunks, 2);
            note_id
        }
        app::vault::IndexOutcome::Skipped { .. } => panic!("expected note to be indexed"),
    };

    let row = db::query!(
        "SELECT count(*)::bigint AS total, count(embedding)::bigint AS embedded FROM note_chunks WHERE note_id = {note_id}"
    )
    .select_one()
    .await?
    .expect("count row");
    let total: i64 = row.try_get("total")?;
    let embedded: i64 = row.try_get("embedded")?;
    assert_eq!(total, 2);
    assert_eq!(embedded, 2, "every chunk should have a non-null embedding");

    let dims_row =
        db::query!("SELECT vector_dims(embedding)::bigint AS dims FROM note_chunks WHERE note_id = {note_id} LIMIT 1")
            .select_one()
            .await?
            .expect("dims row");
    let dims: i64 = dims_row.try_get("dims")?;
    assert_eq!(dims, 384);

    // Updating note replaces old chunks cleanly.
    vault.write_atomic(
        "02_wiki/concepts/rust.md",
        "---\ntitle: Rust Ownership\n---\n# Summary\nOnly one chunk now.\n",
        true,
    )?;
    index_single_note(&ctx, "02_wiki/concepts/rust.md", false).await?;
    assert_eq!(
        NoteChunk::query()
            .filter(NoteChunk::note_id.eq(note_id))
            .count()
            .await?,
        1
    );

    // Removing note cascades to note_chunks.
    assert!(remove_note(&ctx, "02_wiki/concepts/rust.md").await?);
    assert_eq!(
        NoteChunk::query()
            .filter(NoteChunk::note_id.eq(note_id))
            .count()
            .await?,
        0
    );

    Ok(())
}

#[laravel::test(app = isolated_vault_app)]
async fn hybrid_and_simple_search_return_expected_hits(app: Application) -> laravel::Result<()> {
    let (vault, _guard) = test_vault();
    let ctx = app::testing::vault_context().await?;

    vault.write_atomic(
        "02_wiki/concepts/rust-ownership.md",
        "---\ntitle: Rust Ownership\ntags:\n  - rust\n  - systems/memory\nstatus: active\n---\n# Ownership\nRust enforces memory safety without a garbage collector.\n",
        true,
    )?;
    vault.write_atomic(
        "00_raw/inbox/nasi-goreng.md",
        "---\ntitle: Resep Nasi Goreng\ntags:\n  - cooking\nstatus: draft\n---\n# Cara Memasak\nTumis bawang putih lalu masukkan nasi dan kecap manis.\n",
        true,
    )?;
    vault.write_atomic(
        "01_projects/docker-deploy.md",
        "---\ntitle: Docker Compose Deploy\ntags:\n  - systems\nstatus: active\n---\n# Deployment\nRun docker compose up -d on the Linux server.\n",
        true,
    )?;

    let summary = index_full_vault(&ctx, false).await?;
    assert_eq!(summary.indexed, 3);
    assert_eq!(summary.chunks, 3);

    // Blank query returns empty without error.
    assert!(hybrid_search(&ctx, "   ", 5, 0.5, None).await?.is_empty());
    assert!(simple_search(&ctx, "   ", 5).await?.is_empty());

    // Text mode (alpha = 0.0).
    let text_hits = hybrid_search(&ctx, "docker", 5, 0.0, None).await?;
    assert_eq!(text_hits.len(), 1);
    assert_eq!(text_hits[0].path, "01_projects/docker-deploy.md");
    assert_eq!(text_hits[0].title, "Docker Compose Deploy");

    // Semantic mode (alpha = 1.0).
    let semantic_hits = hybrid_search(&ctx, "memory safety garbage collector", 5, 1.0, Some(0.1)).await?;
    assert!(!semantic_hits.is_empty());
    assert_eq!(semantic_hits[0].path, "02_wiki/concepts/rust-ownership.md");

    // Hybrid mode (alpha = 0.5).
    let hybrid_hits = hybrid_search(&ctx, "nasi kecap", 5, 0.5, Some(0.1)).await?;
    assert!(!hybrid_hits.is_empty());
    assert_eq!(hybrid_hits[0].path, "00_raw/inbox/nasi-goreng.md");

    // Simple case-insensitive substring search.
    let simple_hits = simple_search(&ctx, "BAWANG PUTIH", 5).await?;
    assert_eq!(simple_hits.len(), 1);
    assert_eq!(simple_hits[0].path, "00_raw/inbox/nasi-goreng.md");

    // Console command vault:search.
    app.command("vault:search docker --mode text --limit 3")
        .await
        .assert_successful()
        .assert_output_contains("01_projects/docker-deploy.md");

    Ok(())
}

#[laravel::test(app = isolated_vault_app)]
async fn tag_and_complex_search_filter_notes_accurately(_app: Application) -> laravel::Result<()> {
    let (vault, _guard) = test_vault();
    let ctx = app::testing::vault_context().await?;

    vault.write_atomic(
        "01_projects/alpha.md",
        "---\ntitle: Alpha Project\ntags:\n  - project\nstatus: active\npriority: 1\n---\n# Plan\nShip milestone alpha.\n",
        true,
    )?;
    vault.write_atomic(
        "01_projects/beta.md",
        "---\ntitle: Beta Project\ntags:\n  - project/web\nstatus: paused\n---\n# Backlog\nPending UI polish.\n",
        true,
    )?;
    vault.write_atomic(
        "02_wiki/docker.md",
        "---\ntitle: Docker Notes\ntags:\n  - infra\nstatus: active\n---\n# Containers\nUse compose healthchecks.\n",
        true,
    )?;

    index_full_vault(&ctx, false).await?;

    // Exact tag match ignores leading '#'.
    let exact_project = search_by_tag(&ctx, "#project", false).await?;
    let exact_paths: Vec<&str> = exact_project.iter().map(|n| n.path.as_str()).collect();
    assert_eq!(exact_paths, vec!["01_projects/alpha.md"]);

    // Nested tag match includes `project/web`.
    let nested_project = search_by_tag(&ctx, "project", true).await?;
    let mut nested_paths: Vec<&str> = nested_project.iter().map(|n| n.path.as_str()).collect();
    nested_paths.sort();
    assert_eq!(nested_paths, vec!["01_projects/alpha.md", "01_projects/beta.md"]);

    // Complex search: path_glob + frontmatter.
    let active_projects = complex_search(
        &ctx,
        &ComplexFilter {
            path_glob: Some("01_projects/*.md".into()),
            frontmatter: Some(json!({ "status": "active" })),
            ..Default::default()
        },
        10,
    )
    .await?;
    assert_eq!(active_projects.len(), 1);
    assert_eq!(active_projects[0].path, "01_projects/alpha.md");

    // Complex search: regex + modified_within_days.
    let regex_notes = complex_search(
        &ctx,
        &ComplexFilter {
            regex: Some("healthchecks".into()),
            modified_within_days: Some(7),
            ..Default::default()
        },
        10,
    )
    .await?;
    assert_eq!(regex_notes.len(), 1);
    assert_eq!(regex_notes[0].path, "02_wiki/docker.md");

    // Complex search: OR combining tag and regex.
    let or_notes = complex_search(
        &ctx,
        &ComplexFilter {
            or: vec![
                ComplexFilter {
                    tag: Some("infra".into()),
                    ..Default::default()
                },
                ComplexFilter {
                    regex: Some("milestone alpha".into()),
                    ..Default::default()
                },
            ],
            ..Default::default()
        },
        10,
    )
    .await?;
    let mut or_paths: Vec<&str> = or_notes.iter().map(|n| n.path.as_str()).collect();
    or_paths.sort();
    assert_eq!(or_paths, vec!["01_projects/alpha.md", "02_wiki/docker.md"]);

    // Complex search: AND combining path_glob and tag.
    let and_notes = complex_search(
        &ctx,
        &ComplexFilter {
            and: vec![
                ComplexFilter {
                    path_glob: Some("01_projects/**".into()),
                    ..Default::default()
                },
                ComplexFilter {
                    tag: Some("project/web".into()),
                    ..Default::default()
                },
            ],
            ..Default::default()
        },
        10,
    )
    .await?;
    assert_eq!(and_notes.len(), 1);
    assert_eq!(and_notes[0].path, "01_projects/beta.md");

    // Sanity check Note::chunks relation loads cleanly.
    let loaded = Note::query()
        .with(Note::chunks)
        .filter(Note::path.eq("01_projects/alpha.md"))
        .first()
        .await?
        .expect("alpha note");
    assert_eq!(loaded.chunks.len(), 1);

    Ok(())
}

#[laravel::test(app = isolated_vault_app)]
async fn hybrid_search_precision_filters_dedupe_and_recency_boost(_app: Application) -> laravel::Result<()> {
    use app::models::Note;
    use app::vault::{HybridSearchOptions, hybrid_search_with_options};
    use laravel::model::update;
    use laravel::time::{Dates, ToSpan};

    let (vault, _guard) = test_vault();
    let ctx = app::testing::vault_context().await?;

    // Active multi-section note matching "deploy" in 3 sections (tests dedupe_by_note).
    vault.write_atomic(
        "01_projects/app/deploy-guide.md",
        "---\ntitle: App Deploy Guide\ntags:\n  - ops/docker\nstatus: active\n---\n# Step 1\nDeploy container image cleanly.\n\n# Step 2\nDeploy postgres migrations safely.\n\n# Step 3\nDeploy healthcheck verification.\n",
        true,
    )?;
    // Second active note in another folder.
    vault.write_atomic(
        "02_wiki/legacy-deploy.md",
        "---\ntitle: Legacy Deploy\ntags:\n  - ops\nstatus: active\n---\n# Old Flow\nDeploy using legacy script.\n",
        true,
    )?;
    // Superseded active-folder note (excluded by default).
    vault.write_atomic(
        "02_wiki/superseded-deploy.md",
        "---\ntitle: Superseded Deploy\ntags:\n  - ops\nstatus: superseded\n---\n# Replaced\nDeploy via deprecated manual SSH.\n",
        true,
    )?;
    // Archived note (excluded by default).
    vault.write_atomic(
        "04_archive/old-deploy.md",
        "---\ntitle: Archived Deploy\ntags:\n  - ops\nstatus: archived\n---\n# Archive\nDeploy archive backup note.\n",
        true,
    )?;

    index_full_vault(&ctx, false).await?;

    // Age `legacy-deploy.md` by 45 days so modified_within_days and recency_boost can be verified.
    let mut legacy = Note::query()
        .filter(Note::vault_id.eq(ctx.id()))
        .filter(Note::path.eq("02_wiki/legacy-deploy.md"))
        .first()
        .await?
        .expect("legacy note indexed");
    let old_ts = laravel::now().minus(45.days()).timestamp();
    update!(legacy { modified_at: old_ts }).await?;

    // 1. Default options: excludes 04_archive and superseded, deduplicates multi-section note, includes metadata.
    let default_hits = hybrid_search(&ctx, "deploy", 10, 0.0, None).await?;
    let default_paths: Vec<&str> = default_hits.iter().map(|h| h.path.as_str()).collect();
    assert!(default_paths.contains(&"01_projects/app/deploy-guide.md"));
    assert!(default_paths.contains(&"02_wiki/legacy-deploy.md"));
    assert!(!default_paths.contains(&"02_wiki/superseded-deploy.md"));
    assert!(!default_paths.contains(&"04_archive/old-deploy.md"));
    assert_eq!(
        default_paths
            .iter()
            .filter(|&&p| p == "01_projects/app/deploy-guide.md")
            .count(),
        1,
        "multi-section note should be deduplicated by default"
    );
    let guide_hit = default_hits
        .iter()
        .find(|h| h.path == "01_projects/app/deploy-guide.md")
        .unwrap();
    assert_eq!(guide_hit.status.as_deref(), Some("active"));
    assert!(guide_hit.tags.iter().any(|t| t == "ops/docker"));

    // 2. Disabling dedupe_by_note returns multiple chunks from the same note.
    let undeduped = hybrid_search_with_options(
        &ctx,
        "deploy",
        10,
        0.0,
        None,
        &HybridSearchOptions {
            dedupe_by_note: false,
            ..Default::default()
        },
    )
    .await?;
    assert!(
        undeduped
            .iter()
            .filter(|h| h.path == "01_projects/app/deploy-guide.md")
            .count()
            >= 2
    );

    // 3. Disabling exclude_archive and exclude_statuses surfaces archived & superseded notes.
    let all_hits = hybrid_search_with_options(
        &ctx,
        "deploy",
        10,
        0.0,
        None,
        &HybridSearchOptions {
            exclude_archive: false,
            exclude_statuses: Vec::new(),
            ..Default::default()
        },
    )
    .await?;
    let all_paths: Vec<&str> = all_hits.iter().map(|h| h.path.as_str()).collect();
    assert!(all_paths.contains(&"02_wiki/superseded-deploy.md"));
    assert!(all_paths.contains(&"04_archive/old-deploy.md"));

    // 4. Folder + tag + modified_within_days filters + widened candidate pool (limit = 1).
    let filtered = hybrid_search_with_options(
        &ctx,
        "deploy",
        1,
        0.0,
        None,
        &HybridSearchOptions {
            folder: Some("01_projects/app".to_string()),
            tag: Some("#ops".to_string()),
            modified_within_days: Some(7),
            ..Default::default()
        },
    )
    .await?;
    assert_eq!(filtered.len(), 1);
    assert_eq!(filtered[0].path, "01_projects/app/deploy-guide.md");

    // 5. recency_boost promotes the fresh note above the 45-day-old note.
    let boosted = hybrid_search_with_options(
        &ctx,
        "deploy",
        5,
        0.0,
        None,
        &HybridSearchOptions {
            recency_boost: true,
            ..Default::default()
        },
    )
    .await?;
    assert_eq!(boosted[0].path, "01_projects/app/deploy-guide.md");

    Ok(())
}
