use std::os::unix::fs::symlink;
use std::path::Path;
use std::process::Command;

use app::vault::{
    GitIdentity, PatchMode, PeriodType, Vault, VaultError, VaultPath, acquire_sync_lock, content_hash, extract_links,
    extract_sections, extract_tags, extract_tasks, extract_title, find_block_ref_line, frontmatter_to_json, git_sync,
    parse_frontmatter, patch_markdown, periodic_note_path, recent_changes, resolve_link_target, serialize_frontmatter,
    toggle_task_line,
};
use laravel::testing::prelude::*;
use laravel::time::civil;
use tempfile::TempDir;

#[test]
fn path_validation_rejects_traversal_and_forbidden_paths() {
    assert!(matches!(
        VaultPath::new("../secret.md"),
        Err(VaultError::PathTraversal(_))
    ));
    assert!(matches!(
        VaultPath::new("00_raw/../../etc/passwd"),
        Err(VaultError::PathTraversal(_))
    ));
    assert!(matches!(VaultPath::new("/etc/passwd"), Err(VaultError::InvalidPath(_))));
    assert!(matches!(
        VaultPath::new("notes\0evil.md"),
        Err(VaultError::InvalidPath(_))
    ));
    assert!(matches!(VaultPath::new(""), Err(VaultError::InvalidPath(_))));
    assert!(matches!(VaultPath::new(".git"), Err(VaultError::ForbiddenPath(_))));
    assert!(matches!(
        VaultPath::new(".git/config"),
        Err(VaultError::ForbiddenPath(_))
    ));

    let normalized = VaultPath::new("./02_wiki//concepts/rust.md").unwrap();
    assert_eq!(normalized.as_str(), "02_wiki/concepts/rust.md");
    assert_eq!(normalized.folder(), "02_wiki/concepts");
    assert_eq!(normalized.file_name(), "rust.md");
    assert_eq!(normalized.file_stem(), "rust");
    assert_eq!(normalized.extension(), Some("md"));
}

#[test]
fn symlink_escape_outside_vault_is_rejected() {
    let outside_dir = TempDir::new().unwrap();
    let outside_file = outside_dir.path().join("secret.txt");
    std::fs::write(&outside_file, "top secret").unwrap();

    let vault_dir = TempDir::new().unwrap();
    let vault = Vault::new(vault_dir.path()).unwrap();

    symlink(&outside_file, vault_dir.path().join("leak.md")).unwrap();
    symlink(outside_dir.path(), vault_dir.path().join("outside_dir")).unwrap();
    symlink(
        outside_dir.path().join("nonexistent.md"),
        vault_dir.path().join("dangling.md"),
    )
    .unwrap();

    assert!(matches!(vault.resolve("leak.md"), Err(VaultError::PathTraversal(_))));
    assert!(matches!(
        vault.resolve("outside_dir/new_file.md"),
        Err(VaultError::PathTraversal(_))
    ));
    assert!(matches!(
        vault.resolve("dangling.md"),
        Err(VaultError::PathTraversal(_))
    ));
    assert!(matches!(vault.read_file("leak.md"), Err(VaultError::PathTraversal(_))));
    assert!(matches!(
        vault.write_atomic("outside_dir/pwn.md", "nope", true),
        Err(VaultError::PathTraversal(_))
    ));
}

#[laravel::test]
async fn atomic_write_overwrite_move_list_and_soft_delete(_app: Application) {
    let dir = TempDir::new().unwrap();
    let vault = Vault::new(dir.path()).unwrap();

    vault.create_dir(".git").ok();
    std::fs::create_dir_all(dir.path().join(".git")).unwrap();
    std::fs::write(dir.path().join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();

    let written = vault
        .write_atomic("00_raw/inbox/idea.md", "# Idea\nInitial", false)
        .unwrap();
    assert_eq!(written.as_str(), "00_raw/inbox/idea.md");

    let err = vault
        .write_atomic("00_raw/inbox/idea.md", "overwrite", false)
        .unwrap_err();
    assert!(matches!(err, VaultError::AlreadyExists(_)));

    vault
        .write_atomic("00_raw/inbox/idea.md", "# Idea\nUpdated", true)
        .unwrap();
    vault.append("00_raw/inbox/idea.md", "More text").unwrap();
    let content = vault.read_file("00_raw/inbox/idea.md").unwrap();
    assert_eq!(content, "# Idea\nUpdated\nMore text");
    assert_eq!(content_hash(&content).len(), 64);

    let batch = vault.batch_read(&["00_raw/inbox/idea.md".to_string(), "missing.md".to_string()]);
    assert!(batch[0].1.is_ok());
    assert!(matches!(batch[1].1, Err(VaultError::NotFound(_))));

    vault.write_atomic("01_projects/existing.md", "keep", false).unwrap();
    assert!(matches!(
        vault.move_file("00_raw/inbox/idea.md", "01_projects/existing.md"),
        Err(VaultError::AlreadyExists(_))
    ));
    vault.move_file("00_raw/inbox/idea.md", "01_projects/moved.md").unwrap();
    assert!(matches!(
        vault.read_file("00_raw/inbox/idea.md"),
        Err(VaultError::NotFound(_))
    ));

    let trash_path = vault
        .delete_file("01_projects/moved.md", false)
        .unwrap()
        .expect("soft delete returns trash path");
    assert!(trash_path.as_str().starts_with("04_archive/trash/"));
    assert!(trash_path.as_str().ends_with("_moved.md"));

    // Trash and .git are excluded from list_files and list_dir.
    let files = vault.list_files(true, Some("md")).unwrap();
    let names: Vec<&str> = files.iter().map(VaultPath::as_str).collect();
    assert_eq!(names, vec!["01_projects/existing.md"]);

    let root_entries = vault.list_dir("").unwrap();
    assert!(root_entries.iter().all(|e| e.name != ".git"));

    vault.delete_file("01_projects/existing.md", true).unwrap();
    assert!(vault.list_files(true, None).unwrap().is_empty());
}

#[test]
fn frontmatter_roundtrip_tags_and_title() {
    let raw = "---\ntitle: Rust Notes\ntags:\n  - rust\n  - \"#backend\"\ncount: 3\n---\n\n# Ignored H1\nBody with #inline_tag and #nested/tag\n\n```rust\nlet x = \"#not_a_tag\";\n```\n";
    let parsed = parse_frontmatter(raw).unwrap();
    assert!(parsed.has_frontmatter);

    let reserialized = serialize_frontmatter(&parsed.frontmatter, &parsed.body).unwrap();
    let reparsed = parse_frontmatter(&reserialized).unwrap();
    assert_eq!(parsed.frontmatter, reparsed.frontmatter);
    assert_eq!(parsed.body, reparsed.body);

    let json = frontmatter_to_json(&parsed.frontmatter);
    assert_eq!(json["title"], "Rust Notes");
    assert_eq!(json["count"], 3);

    let tags = extract_tags(&parsed.frontmatter, &parsed.body);
    assert_eq!(tags, vec!["rust", "backend", "inline_tag", "nested/tag"]);

    assert_eq!(
        extract_title(&parsed.frontmatter, &parsed.body, "02_wiki/rust.md"),
        "Rust Notes"
    );

    let no_fm = parse_frontmatter("```md\n# Fake\n```\n# Real Heading\nText").unwrap();
    assert!(!no_fm.has_frontmatter);
    assert_eq!(
        extract_title(&no_fm.frontmatter, &no_fm.body, "02_wiki/fallback.md"),
        "Real Heading"
    );
    assert_eq!(
        extract_title(&no_fm.frontmatter, "No headings here", "02_wiki/fallback.md"),
        "fallback"
    );
}

#[test]
fn markdown_sections_block_refs_and_all_patch_modes() {
    let raw = "---\nstatus: draft\ntags:\n  - init\n---\n# Project\nIntro ^intro-id\n\n## Tasks\n- [ ] First\n\n### Urgent\nDo now\n\n## Notes\nEnd\n";

    let sections = extract_sections(raw);
    assert_eq!(sections.len(), 4);
    assert_eq!(sections[2].breadcrumb, "Project > Tasks > Urgent");
    assert_eq!(find_block_ref_line(raw, "^intro-id"), Some(7));

    // 1. AppendToSection
    let appended = patch_markdown(raw, "Project::Tasks", "- [ ] Second", PatchMode::AppendToSection).unwrap();
    assert!(appended.contains("- [ ] First\n\n### Urgent\nDo now\n- [ ] Second"));

    // 2. PrependToSection
    let prepended = patch_markdown(raw, "## Tasks", "Task intro", PatchMode::PrependToSection).unwrap();
    assert!(prepended.contains("## Tasks\nTask intro\n- [ ] First"));

    // 3. ReplaceSection
    let replaced_sec = patch_markdown(raw, "## Notes", "Updated notes", PatchMode::ReplaceSection).unwrap();
    assert!(replaced_sec.ends_with("## Notes\nUpdated notes\n"));

    // 4. InsertBefore (on block ref)
    let inserted_before = patch_markdown(raw, "^intro-id", "Before intro", PatchMode::InsertBefore).unwrap();
    assert!(inserted_before.contains("Before intro\nIntro ^intro-id"));

    // 5. InsertAfter (on literal string)
    let inserted_after = patch_markdown(raw, "- [ ] First", "\n- [ ] Followup", PatchMode::InsertAfter).unwrap();
    assert!(inserted_after.contains("- [ ] First\n- [ ] Followup"));

    // 6. Replace (on frontmatter and literal)
    let fm_patched = patch_markdown(raw, "frontmatter::status", "active", PatchMode::Replace).unwrap();
    let fm_parsed = parse_frontmatter(&fm_patched).unwrap();
    assert_eq!(frontmatter_to_json(&fm_parsed.frontmatter)["status"], "active");

    let fm_appended = patch_markdown(
        fm_patched.as_str(),
        "frontmatter::tags",
        "phase1",
        PatchMode::AppendToSection,
    )
    .unwrap();
    let fm_tags_parsed = parse_frontmatter(&fm_appended).unwrap();
    assert_eq!(extract_tags(&fm_tags_parsed.frontmatter, ""), vec!["init", "phase1"]);

    let block_replaced = patch_markdown(raw, "^intro-id", "Revised intro", PatchMode::Replace).unwrap();
    assert!(block_replaced.contains("Revised intro ^intro-id"));

    assert!(matches!(
        patch_markdown(raw, "## Nonexistent", "x", PatchMode::AppendToSection),
        Err(VaultError::PatchTargetNotFound(_))
    ));
}

#[test]
fn link_extraction_and_resolution() {
    let body = "\
See [[02_wiki/concepts/rust#Ownership|Rust Guide]] and [[laravel]].
Also check [Project](01_projects/pentas-lirik.md) and [[#Local Section]].
Skip [Web](https://example.com/docs) and `[[inline_ignored]]`.
```
[[fenced_ignored]]
[ignored](secret.md)
```
";

    let links = extract_links(body);
    let targets: Vec<&str> = links.iter().map(|l| l.target_path.as_str()).collect();
    assert_eq!(
        targets,
        vec!["02_wiki/concepts/rust", "laravel", "01_projects/pentas-lirik.md"]
    );
    assert_eq!(links[0].line, 1);
    assert_eq!(links[2].line, 2);

    let known = vec![
        "01_projects/pentas-lirik.md".to_string(),
        "02_wiki/concepts/rust.md".to_string(),
        "02_wiki/entities/laravel.md".to_string(),
    ];

    assert_eq!(
        resolve_link_target(&links[0].target_path, &known).as_deref(),
        Some("02_wiki/concepts/rust.md")
    );
    assert_eq!(
        resolve_link_target(&links[1].target_path, &known).as_deref(),
        Some("02_wiki/entities/laravel.md")
    );
    assert_eq!(
        resolve_link_target(&links[2].target_path, &known).as_deref(),
        Some("01_projects/pentas-lirik.md")
    );
    assert_eq!(resolve_link_target("missing-note", &known), None);
}

#[test]
fn extract_links_skips_file_uris_while_keeping_broken_internal_links() {
    let body = "\
Host ref [[file:///tmp/foo.md]] and markdown [doc](file:///home/foo.md).
Broken internal [[missing-note]] link.
";

    let links = extract_links(body);
    let targets: Vec<&str> = links.iter().map(|l| l.target_path.as_str()).collect();
    assert_eq!(targets, vec!["missing-note"]);
    assert_eq!(links[0].line, 2);
}

#[test]
fn task_extraction_and_toggling() {
    let raw = "---\npriority: low\n---\n# Today\n- [ ] Write parser [high] due: 2026-12-20\n- [/] Wire indexer !medium 📅 2026-12-21\n- [X] Ship spike priority: high\n- [ ] Inherit frontmatter priority\n```md\n- [ ] Ignore code block task\n```\n";

    let tasks = extract_tasks(raw);
    assert_eq!(tasks.len(), 4);

    assert_eq!(tasks[0].line, 5);
    assert_eq!(tasks[0].status_str, "todo");
    assert_eq!(tasks[0].priority_str, "high");
    assert_eq!(tasks[0].due_on.as_deref(), Some("2026-12-20"));

    assert_eq!(tasks[1].line, 6);
    assert_eq!(tasks[1].status_str, "in_progress");
    assert_eq!(tasks[1].priority_str, "medium");
    assert_eq!(tasks[1].due_on.as_deref(), Some("2026-12-21"));

    assert_eq!(tasks[2].line, 7);
    assert_eq!(tasks[2].status_str, "done");
    assert_eq!(tasks[2].priority_str, "high");

    assert_eq!(tasks[3].line, 8);
    assert_eq!(tasks[3].priority_str, "low");

    let toggled = toggle_task_line(raw, 5, 'x').unwrap();
    assert!(toggled.contains("- [x] Write parser [high] due: 2026-12-20"));
}

#[laravel::test]
async fn periodic_note_paths_and_recent_changes(_app: Application) {
    let date = civil::date(2026, 12, 12);
    assert_eq!(
        periodic_note_path(PeriodType::Daily, date).as_str(),
        "03_daily/2026-12-12.md"
    );
    assert_eq!(
        periodic_note_path(PeriodType::Weekly, date).as_str(),
        "03_daily/2026-W50.md"
    );
    assert_eq!(
        periodic_note_path(PeriodType::Monthly, date).as_str(),
        "03_daily/2026-12.md"
    );
    assert_eq!(
        periodic_note_path(PeriodType::Quarterly, date).as_str(),
        "03_daily/2026-Q4.md"
    );
    assert_eq!(
        periodic_note_path(PeriodType::Yearly, date).as_str(),
        "03_daily/2026.md"
    );

    let dir = TempDir::new().unwrap();
    let vault = Vault::new(dir.path()).unwrap();
    vault.write_atomic("a.md", "first", false).unwrap();
    vault.write_atomic("b.md", "second", false).unwrap();

    let changes = recent_changes(&vault, 1, 7).unwrap();
    assert_eq!(changes.len(), 1);
}

fn run_git_cmd(cwd: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(args)
        .current_dir(cwd)
        .output()
        .expect("git command failed to spawn");
    assert!(
        out.status.success(),
        "git {:?} failed: {}",
        args,
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[laravel::test]
async fn git_sync_commits_pushes_and_enforces_lock(_app: Application) {
    let tmp = TempDir::new().unwrap();
    let bare = tmp.path().join("remote.git");
    let local = tmp.path().join("vault");
    std::fs::create_dir_all(&bare).unwrap();

    run_git_cmd(&bare, &["init", "--bare", "-b", "main"]);
    run_git_cmd(tmp.path(), &["clone", bare.to_str().unwrap(), local.to_str().unwrap()]);
    run_git_cmd(&local, &["checkout", "-B", "main"]);
    run_git_cmd(&local, &["config", "user.name", "Init"]);
    run_git_cmd(&local, &["config", "user.email", "init@example.com"]);
    std::fs::write(local.join("INDEX.md"), "# Index\n").unwrap();
    run_git_cmd(&local, &["add", "INDEX.md"]);
    run_git_cmd(&local, &["commit", "-m", "init"]);
    run_git_cmd(&local, &["push", "-u", "origin", "main"]);

    let vault = Vault::new(&local).unwrap();
    vault
        .write_atomic("00_raw/inbox/capture.md", "# Capture\nHello", false)
        .unwrap();

    let identity = GitIdentity {
        author_name: "Marcell".into(),
        author_email: "marcell@example.com".into(),
        committer_name: "Second Brain".into(),
        committer_email: "bot@example.com".into(),
    };

    // Contended lock fails fast.
    {
        let _held = acquire_sync_lock(&vault).unwrap();
        assert!(matches!(
            git_sync(&vault, &identity).await,
            Err(VaultError::LockFailed(_))
        ));
    }

    let result = git_sync(&vault, &identity).await.unwrap();
    assert!(result.committed);
    assert!(result.pushed);

    let log = run_git_cmd(&bare, &["log", "-1", "--format=%an <%ae> | %cn <%ce> | %s"]);
    assert!(log.contains("Marcell <marcell@example.com> | Second Brain <bot@example.com>"));

    // Second sync with clean tree is a no-op commit.
    let second = git_sync(&vault, &identity).await.unwrap();
    assert!(!second.committed);
    assert!(second.pushed);
}
