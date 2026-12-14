use std::fs;
use std::path::{Path, PathBuf};

use laravel::db;
use laravel::model::create;
use laravel::process::Process;
use laravel::str::Str;
use laravel::time::Dates;
use serde_json::json;

use crate::config::VaultConfig;
use crate::models::VaultRecord;

use super::context::VaultContext;
use super::indexer::index_full_vault;
use super::path::VaultError;

pub const RESERVED_SLUGS: [&str; 8] = ["api", "v", "new", "admin", "default", "oauth", "up", "assets"];
pub const ALLOWED_KINDS: [&str; 3] = ["personal", "work", "freelance"];
pub const TEMPLATE_VERSION: u32 = 1;

const TEMPLATE_README: &str = include_str!("../../resources/vault-template/README.md");
const TEMPLATE_AGENTS: &str = include_str!("../../resources/vault-template/AGENTS.md");
const TEMPLATE_AGENTS_WORK: &str = include_str!("../../resources/vault-template/AGENTS.work.md");
const TEMPLATE_INDEX: &str = include_str!("../../resources/vault-template/INDEX.md");
const TEMPLATE_ACTIVE_STATE: &str = include_str!("../../resources/vault-template/ACTIVE_STATE.md");
const TEMPLATE_LOG: &str = include_str!("../../resources/vault-template/LOG.md");
const TEMPLATE_GITIGNORE: &str = include_str!("../../resources/vault-template/.gitignore");
const TEMPLATE_INBOX_README: &str = include_str!("../../resources/vault-template/00_raw/inbox/README.md");
const TEMPLATE_PROJECT: &str = include_str!("../../resources/vault-template/01_projects/_template.md");

const GITKEEP_PATHS: [&str; 10] = [
    "02_wiki/areas/.gitkeep",
    "02_wiki/concepts/.gitkeep",
    "02_wiki/entities/.gitkeep",
    "02_wiki/resources/.gitkeep",
    "02_wiki/architecture/.gitkeep",
    "02_wiki/standards/.gitkeep",
    "02_wiki/topics/.gitkeep",
    "02_wiki/user/.gitkeep",
    "03_daily/.gitkeep",
    "04_archive/.gitkeep",
];

#[derive(Debug, Clone)]
pub struct ProvisionVaultRequest<'a> {
    pub user_id: u64,
    pub name: &'a str,
    pub slug: Option<&'a str>,
    pub kind: &'a str,
    pub is_default: bool,
    pub notify_telegram: bool,
}

/// Derive a URL- and filesystem-safe slug (`[a-z0-9-]{2,32}`) from a vault display name.
pub fn derive_slug(name: &str) -> Result<String, VaultError> {
    let ascii = name.ascii();
    let mut slug = String::with_capacity(32);
    let mut prev_hyphen = true;

    for ch in ascii.chars() {
        let lower = ch.to_ascii_lowercase();
        if lower.is_ascii_lowercase() || lower.is_ascii_digit() {
            slug.push(lower);
            prev_hyphen = false;
        } else if !prev_hyphen {
            slug.push('-');
            prev_hyphen = true;
        }
        if slug.len() >= 32 {
            break;
        }
    }

    let trimmed = slug.trim_matches('-').to_string();
    validate_slug(&trimmed)
}

/// Validate an explicit or derived vault slug (`^[a-z0-9][a-z0-9-]{1,31}$`) and reject reserved words.
pub fn validate_slug(raw: &str) -> Result<String, VaultError> {
    let slug = raw.trim().to_ascii_lowercase();
    let bytes = slug.as_bytes();

    if !(2..=32).contains(&bytes.len()) {
        return Err(VaultError::InvalidSlug(format!(
            "slug must be 2 to 32 characters (got `{slug}`)"
        )));
    }

    if !bytes[0].is_ascii_lowercase() && !bytes[0].is_ascii_digit() {
        return Err(VaultError::InvalidSlug(format!(
            "slug must start with [a-z0-9] (got `{slug}`)"
        )));
    }

    if !bytes
        .iter()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'-')
    {
        return Err(VaultError::InvalidSlug(format!(
            "slug may only contain [a-z0-9-] (got `{slug}`)"
        )));
    }

    if RESERVED_SLUGS.contains(&slug.as_str()) {
        return Err(VaultError::InvalidSlug(format!(
            "slug `{slug}` is reserved and cannot be used"
        )));
    }

    Ok(slug)
}

/// Validate vault kind (`personal`, `work`, or `freelance`).
pub fn validate_kind(raw: &str) -> Result<&'static str, VaultError> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "personal" => Ok("personal"),
        "work" => Ok("work"),
        "freelance" => Ok("freelance"),
        other => Err(VaultError::ProvisionFailed(format!(
            "invalid vault kind `{other}`: expected personal, work, or freelance"
        ))),
    }
}

/// Render all embedded PARA template files with placeholder substitution.
pub fn render_template(kind: &str, name: &str, slug: &str, created_on: &str) -> Vec<(&'static str, String)> {
    let substitute = |tpl: &str| -> String {
        tpl.replace("{{name}}", name)
            .replace("{{slug}}", slug)
            .replace("{{kind}}", kind)
            .replace("{{created_on}}", created_on)
    };

    let mut agents = substitute(TEMPLATE_AGENTS);
    if kind == "work" {
        agents.push_str(&substitute(TEMPLATE_AGENTS_WORK));
    }

    let mut files = vec![
        ("README.md", substitute(TEMPLATE_README)),
        ("AGENTS.md", agents),
        ("INDEX.md", substitute(TEMPLATE_INDEX)),
        ("ACTIVE_STATE.md", substitute(TEMPLATE_ACTIVE_STATE)),
        ("LOG.md", substitute(TEMPLATE_LOG)),
        (".gitignore", TEMPLATE_GITIGNORE.to_string()),
        ("00_raw/inbox/README.md", substitute(TEMPLATE_INBOX_README)),
        ("01_projects/_template.md", substitute(TEMPLATE_PROJECT)),
    ];

    for gitkeep in GITKEEP_PATHS {
        files.push((gitkeep, String::new()));
    }

    files
}

/// Provision a new vault atomically: validate inputs, scaffold PARA template into a temp dir,
/// initialize git on `main`, rename into `VAULTS_ROOT/<slug>`, insert `vaults` row (cleaning up
/// the directory if DB fails), and run initial indexing.
pub async fn provision_vault(
    req: ProvisionVaultRequest<'_>,
    vault_config: &VaultConfig,
) -> laravel::Result<VaultRecord> {
    let clean_name = req.name.trim();
    if clean_name.is_empty() || clean_name.chars().count() > 100 {
        return Err(VaultError::ProvisionFailed("vault name must be 1 to 100 characters".into()).into());
    }

    let slug = match req.slug {
        Some(explicit) => validate_slug(explicit)?,
        None => derive_slug(clean_name)?,
    };
    let kind = validate_kind(req.kind)?;

    if VaultRecord::query()
        .filter(VaultRecord::slug.eq(slug.as_str()))
        .first()
        .await?
        .is_some()
    {
        return Err(VaultError::AlreadyExists(format!("vault slug `{slug}` already exists")).into());
    }

    fs::create_dir_all(&vault_config.vaults_root)?;
    let canonical_root = fs::canonicalize(&vault_config.vaults_root)?;
    let final_dir = canonical_root.join(&slug);

    if fs::symlink_metadata(&final_dir).is_ok() {
        return Err(
            VaultError::AlreadyExists(format!("vault directory already exists: {}", final_dir.display())).into(),
        );
    }

    ensure_no_nested_vault(&final_dir, &canonical_root).await?;

    let temp_dir = canonical_root.join(format!(".tmp-{slug}-{}", laravel::str::random(12)));
    let scaffold_result = scaffold_temp_dir(&temp_dir, kind, clean_name, &slug, vault_config).await;
    if let Err(err) = scaffold_result {
        let _ = fs::remove_dir_all(&temp_dir);
        return Err(err);
    }

    if let Err(err) = fs::rename(&temp_dir, &final_dir) {
        let _ = fs::remove_dir_all(&temp_dir);
        return Err(VaultError::Io(err).into());
    }

    let db_result = insert_vault_record(&req, clean_name, &slug, kind).await;
    let record = match db_result {
        Ok(rec) => rec,
        Err(err) => {
            let _ = fs::remove_dir_all(&final_dir);
            return Err(err);
        }
    };

    let ctx = VaultContext::from_record(&record, vec!["*".to_string()], vault_config)?;
    index_full_vault(&ctx, false).await?;

    Ok(record)
}

async fn insert_vault_record(
    req: &ProvisionVaultRequest<'_>,
    name: &str,
    slug: &str,
    kind: &str,
) -> laravel::Result<VaultRecord> {
    let user_id = req.user_id;
    let is_default = req.is_default;
    let notify_telegram = req.notify_telegram;

    db::transaction(async |_| {
        if is_default {
            let uid = user_id as i64;
            db::query!("UPDATE vaults SET is_default = FALSE WHERE user_id = {uid} AND is_default = TRUE")
                .update()
                .await?;
        }

        create!(VaultRecord {
            user_id,
            slug,
            name,
            root_path: slug,
            kind,
            is_default,
            notify_telegram,
            settings: json!({ "template_version": TEMPLATE_VERSION }),
        })
        .await
    })
    .await
}

async fn scaffold_temp_dir(
    temp_dir: &Path,
    kind: &str,
    name: &str,
    slug: &str,
    vault_config: &VaultConfig,
) -> laravel::Result<()> {
    fs::create_dir_all(temp_dir)?;
    let created_on = laravel::now().format("%Y-%m-%d");

    for (rel_path, content) in render_template(kind, name, slug, &created_on) {
        let target = temp_dir.join(rel_path);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&target, content)?;
    }

    init_git_repo(temp_dir, slug, vault_config).await?;
    Ok(())
}

async fn init_git_repo(dir: &Path, slug: &str, vault_config: &VaultConfig) -> Result<(), VaultError> {
    run_git_cmd(dir, ["init"], vault_config).await?;
    run_git_cmd(dir, ["branch", "-M", "main"], vault_config).await?;
    run_git_cmd(dir, ["add", "-A"], vault_config).await?;

    let commit_msg = format!("chore: scaffold vault {slug}");
    run_git_cmd(dir, ["commit", "-m", &commit_msg], vault_config).await?;
    Ok(())
}

async fn run_git_cmd<const N: usize>(
    dir: &Path,
    args: [&str; N],
    vault_config: &VaultConfig,
) -> Result<(), VaultError> {
    let mut argv = Vec::with_capacity(N + 1);
    argv.push("git");
    argv.extend_from_slice(&args);

    let res = Process::new(argv)
        .path(dir)
        .envs([
            ("GIT_AUTHOR_NAME", vault_config.git_author_name.as_str()),
            ("GIT_AUTHOR_EMAIL", vault_config.git_author_email.as_str()),
            ("GIT_COMMITTER_NAME", vault_config.git_committer_name.as_str()),
            ("GIT_COMMITTER_EMAIL", vault_config.git_committer_email.as_str()),
        ])
        .run()
        .await
        .map_err(|err| VaultError::GitFailed(err.to_string()))?;

    res.ensure_successful()
        .map_err(|err| VaultError::GitFailed(err.to_string()))?;
    Ok(())
}

pub(crate) async fn ensure_no_nested_vault(candidate: &Path, canonical_root: &Path) -> laravel::Result<()> {
    let existing = VaultRecord::query().get().await?;
    for rec in existing {
        let existing_path: PathBuf = canonical_root.join(&rec.root_path);
        let existing_cmp = fs::canonicalize(&existing_path).unwrap_or(existing_path);
        if candidate.starts_with(&existing_cmp) || existing_cmp.starts_with(candidate) {
            return Err(VaultError::ProvisionFailed(format!(
                "vault root `{}` cannot be nested with existing vault `{}`",
                candidate.display(),
                rec.slug
            ))
            .into());
        }
    }
    Ok(())
}
