use std::collections::{BTreeMap, HashMap, HashSet};

use laravel::time::{Dates, ToSpan};

use crate::models::{AutomationRun, AutomationTrigger, Note, NoteLink};
use crate::vault::{VaultContext, scope};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VaultLintReport {
    pub missing_frontmatter: Vec<(String, Vec<&'static str>)>,
    pub missing_index_folders: Vec<(String, usize)>,
    pub broken_links: Vec<(String, i32, String)>,
    pub orphan_notes: Vec<String>,
    pub stale_projects: Vec<(String, String)>,
}

/// Lint the indexed vault for frontmatter, folder INDEX.md, broken links, orphans, and stale projects.
pub async fn run(ctx: &VaultContext, trigger: AutomationTrigger) -> laravel::Result<AutomationRun> {
    scope::record_vault_run(ctx, "vault:lint", trigger, || async {
        let report = inspect(ctx).await?;
        let total = report.missing_frontmatter.len()
            + report.missing_index_folders.len()
            + report.broken_links.len()
            + report.orphan_notes.len()
            + report.stale_projects.len();

        let summary = format!(
            "Lint complete: {} issue(s) (frontmatter: {}, missing_index: {}, broken_links: {}, orphans: {}, stale_projects: {})",
            total,
            report.missing_frontmatter.len(),
            report.missing_index_folders.len(),
            report.broken_links.len(),
            report.orphan_notes.len(),
            report.stale_projects.len(),
        );
        let output = render_markdown(&report);
        Ok((summary, output))
    })
    .await
}

pub async fn inspect(ctx: &VaultContext) -> laravel::Result<VaultLintReport> {
    let vault = ctx.fs();
    let notes = scope::notes(ctx).order_by(Note::path.asc()).get().await?;
    let links = scope::links(ctx)
        .order_by(NoteLink::source_note_id.asc())
        .order_by(NoteLink::line.asc())
        .get()
        .await?;

    let note_by_id: HashMap<i64, &Note> = notes.iter().map(|n| (n.id, n)).collect();
    let indexed_paths: HashSet<&str> = notes.iter().map(|n| n.path.as_str()).collect();

    let mut missing_frontmatter = Vec::new();
    let mut folder_counts: BTreeMap<String, usize> = BTreeMap::new();

    for note in &notes {
        let mut missing_fields = Vec::new();
        if !has_frontmatter_title(&note.frontmatter) {
            missing_fields.push("title");
        }
        if !has_frontmatter_tags(&note.frontmatter) {
            missing_fields.push("tags");
        }
        if !missing_fields.is_empty() {
            missing_frontmatter.push((note.path.clone(), missing_fields));
        }

        if !note.folder.is_empty() && !is_template_note(&note.path) {
            *folder_counts.entry(note.folder.clone()).or_insert(0) += 1;
        }
    }

    let mut missing_index_folders = Vec::new();
    for (folder, count) in folder_counts {
        if count < 2 || is_excluded_index_folder(&folder) {
            continue;
        }
        let index_rel = format!("{folder}/INDEX.md");
        let on_disk = vault.resolve(&index_rel).is_ok_and(|(_, abs)| abs.is_file());
        if !indexed_paths.contains(index_rel.as_str()) && !on_disk {
            missing_index_folders.push((folder, count));
        }
    }

    let mut broken_links = Vec::new();
    let mut outlink_notes: HashSet<i64> = HashSet::new();
    let mut inlink_notes: HashSet<i64> = HashSet::new();

    for link in &links {
        outlink_notes.insert(link.source_note_id);
        if let Some(target_id) = link.target_note_id {
            inlink_notes.insert(target_id);
        } else {
            let source_path = note_by_id
                .get(&link.source_note_id)
                .map_or_else(|| format!("note#{}", link.source_note_id), |n| n.path.clone());
            broken_links.push((source_path, link.line, link.target_path.clone()));
        }
    }

    let stale_cutoff = laravel::now().minus(14.days()).timestamp();
    let mut orphan_notes = Vec::new();
    let mut stale_projects = Vec::new();

    for note in &notes {
        if !is_excluded_orphan(&note.path) && !outlink_notes.contains(&note.id) && !inlink_notes.contains(&note.id) {
            orphan_notes.push(note.path.clone());
        }

        if is_project_note(&note.path) && note.modified_at < stale_cutoff {
            stale_projects.push((note.path.clone(), note.modified_at.format("%Y-%m-%d")));
        }
    }

    Ok(VaultLintReport {
        missing_frontmatter,
        missing_index_folders,
        broken_links,
        orphan_notes,
        stale_projects,
    })
}

fn is_template_note(path: &str) -> bool {
    path.rsplit('/').next().is_some_and(|name| name == "_template.md")
}

fn is_excluded_index_folder(folder: &str) -> bool {
    const EXCLUDED: [&str; 3] = ["00_raw", "03_daily", "04_archive"];
    EXCLUDED
        .iter()
        .any(|prefix| folder == *prefix || folder.strip_prefix(prefix).is_some_and(|rest| rest.starts_with('/')))
}

fn is_excluded_orphan(path: &str) -> bool {
    path.starts_with("00_raw/")
        || path.starts_with("03_daily/")
        || path.starts_with("04_archive/")
        || path == "task_plan.md"
        || is_template_note(path)
}

fn is_project_note(path: &str) -> bool {
    (path.starts_with("01_projects/") || path.starts_with("04_projects/")) && !is_template_note(path)
}

fn has_frontmatter_title(frontmatter: &serde_json::Value) -> bool {
    frontmatter
        .get("title")
        .and_then(|v| v.as_str())
        .is_some_and(|s| !s.trim().is_empty())
}

fn has_frontmatter_tags(frontmatter: &serde_json::Value) -> bool {
    match frontmatter.get("tags") {
        Some(serde_json::Value::Array(items)) => items
            .iter()
            .any(|item| item.as_str().is_some_and(|s| !s.trim().is_empty())),
        Some(serde_json::Value::String(s)) => !s.trim().is_empty(),
        _ => false,
    }
}

fn render_markdown(report: &VaultLintReport) -> String {
    let mut out = String::from("# Vault Lint Report\n\n");

    out.push_str("## Missing or Empty Frontmatter (title/tags)\n");
    if report.missing_frontmatter.is_empty() {
        out.push_str("- None\n");
    } else {
        for (path, fields) in &report.missing_frontmatter {
            out.push_str(&format!("- `{path}`: missing {}\n", fields.join(", ")));
        }
    }

    out.push_str("\n## Folders Missing INDEX.md\n");
    if report.missing_index_folders.is_empty() {
        out.push_str("- None\n");
    } else {
        for (folder, count) in &report.missing_index_folders {
            out.push_str(&format!("- `{folder}/` ({count} notes)\n"));
        }
    }

    out.push_str("\n## Broken Links\n");
    if report.broken_links.is_empty() {
        out.push_str("- None\n");
    } else {
        for (source, line, target) in &report.broken_links {
            out.push_str(&format!("- `{source}:{line}` -> `[[{target}]]`\n"));
        }
    }

    out.push_str("\n## Orphan Notes\n");
    if report.orphan_notes.is_empty() {
        out.push_str("- None\n");
    } else {
        for path in &report.orphan_notes {
            out.push_str(&format!("- `{path}`\n"));
        }
    }

    out.push_str("\n## Stale Projects (> 14 days)\n");
    if report.stale_projects.is_empty() {
        out.push_str("- None\n");
    } else {
        for (path, modified_date) in &report.stale_projects {
            out.push_str(&format!("- `{path}` (last modified {modified_date})\n"));
        }
    }

    out
}
