use std::fs;

use laravel::console::{Console, command};
use laravel::db;
use laravel::model::{create, update};
use serde_json::json;

use crate::config::VaultConfig;
use crate::models::{User, VaultRecord, validate_relative_root_path};
use crate::vault::provision::ensure_no_nested_vault;
use crate::vault::{
    ProvisionVaultRequest, primary_app_host, provision_vault, validate_custom_host, validate_kind, validate_slug,
    vault_subdomain_mcp_url,
};

/// Create and scaffold a new vault under VAULTS_ROOT and build its initial index.
#[command("vault:create")]
pub async fn vault_create(
    /// Display name for the new vault.
    #[arg(long)]
    name: String,
    /// Optional immutable URL slug (derived from --name if omitted).
    #[arg(long)]
    slug: Option<String>,
    /// Vault category: personal, work, or freelance.
    #[arg(long, default_value = "personal")]
    kind: String,
    /// Mark this vault as the default vault (clears any previous default).
    #[arg(long = "default")]
    is_default: bool,
    /// Enable Telegram daily reminders for this vault.
    #[arg(long)]
    notify_telegram: bool,
    /// Optional explicit MCP hostname override stored in settings.host (e.g. work.example.com).
    #[arg(long)]
    host: Option<String>,
    /// Email of the owning user (defaults to the earliest user if omitted).
    #[arg(long)]
    email: Option<String>,
    console: &mut Console,
) -> laravel::Result<u8> {
    let Some(user) = resolve_owner(email.as_deref(), console).await? else {
        return Ok(1);
    };

    let clean_host = match validate_cli_custom_host(host.as_deref(), console).await? {
        Ok(h) => h,
        Err(code) => return Ok(code),
    };

    let has_active = has_active_vault(user.id).await?;
    let effective_default = is_default || !has_active;
    let vault_config = laravel::config().section::<VaultConfig>().clone();

    let mut record = match provision_vault(
        ProvisionVaultRequest {
            user_id: user.id,
            name: &name,
            slug: slug.as_deref(),
            kind: &kind,
            is_default: effective_default,
            notify_telegram,
        },
        &vault_config,
    )
    .await
    {
        Ok(rec) => rec,
        Err(err) => {
            console.error(format!("Failed to create vault: {err}"));
            return Ok(1);
        }
    };

    if let Some(custom_host) = clean_host {
        let mut settings = match record.settings.clone() {
            serde_json::Value::Object(map) => map,
            _ => serde_json::Map::new(),
        };
        settings.insert("host".to_string(), serde_json::Value::String(custom_host));
        update!(record {
            settings: serde_json::Value::Object(settings),
        })
        .await?;
    }

    console.line(format!("MCP endpoint: /api/v/{}/mcp", record.slug));
    if let Some(sub_url) = vault_subdomain_mcp_url(&record, &vault_config, &laravel::config().app.url) {
        console.line(format!("Subdomain MCP endpoint: {sub_url}"));
    }
    console.success(format!(
        "Created vault `{}` (id={}, slug={}, root_path={}, default={}).",
        record.name, record.id, record.slug, record.root_path, record.is_default
    ));

    Ok(0)
}

/// Adopt an existing vault directory under VAULTS_ROOT without writing any files.
#[command("vault:adopt")]
pub async fn vault_adopt(
    /// Immutable URL slug for the vault.
    #[arg(long)]
    slug: String,
    /// Relative directory path under VAULTS_ROOT (e.g. "personal").
    #[arg(long = "path")]
    rel_path: String,
    /// Display name for the vault (derived from --slug if omitted).
    #[arg(long)]
    name: Option<String>,
    /// Vault category: personal, work, or freelance.
    #[arg(long, default_value = "personal")]
    kind: String,
    /// Mark this vault as the default vault (clears any previous default).
    #[arg(long = "default")]
    is_default: bool,
    /// Enable Telegram daily reminders for this vault.
    #[arg(long)]
    notify_telegram: bool,
    /// Optional explicit MCP hostname override stored in settings.host (e.g. work.example.com).
    #[arg(long)]
    host: Option<String>,
    /// Email of the owning user (defaults to the earliest user if omitted).
    #[arg(long)]
    email: Option<String>,
    console: &mut Console,
) -> laravel::Result<u8> {
    let Some(user) = resolve_owner(email.as_deref(), console).await? else {
        return Ok(1);
    };

    let clean_host = match validate_cli_custom_host(host.as_deref(), console).await? {
        Ok(h) => h,
        Err(code) => return Ok(code),
    };

    let clean_slug = match validate_slug(&slug) {
        Ok(s) => s,
        Err(err) => {
            console.error(err.to_string());
            return Ok(1);
        }
    };

    let clean_kind = match validate_kind(&kind) {
        Ok(k) => k,
        Err(err) => {
            console.error(err.to_string());
            return Ok(1);
        }
    };

    let clean_path = rel_path.trim().trim_end_matches('/').to_string();
    if let Err(err) = validate_relative_root_path(&clean_path) {
        console.error(err.to_string());
        return Ok(1);
    }

    let display_name = match name.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(explicit) => {
            if explicit.chars().count() > 100 {
                console.error("Vault name must not exceed 100 characters.");
                return Ok(1);
            }
            explicit.to_string()
        }
        None => default_display_name(&clean_slug),
    };

    if VaultRecord::query()
        .filter(VaultRecord::slug.eq(clean_slug.as_str()))
        .first()
        .await?
        .is_some()
    {
        console.error(format!("Vault slug `{clean_slug}` already exists."));
        return Ok(1);
    }

    if VaultRecord::query()
        .filter(VaultRecord::root_path.eq(clean_path.as_str()))
        .first()
        .await?
        .is_some()
    {
        console.error(format!("Vault root_path `{clean_path}` is already registered."));
        return Ok(1);
    }

    let vault_config = laravel::config().section::<VaultConfig>().clone();
    let canonical_root = match fs::canonicalize(&vault_config.vaults_root) {
        Ok(path) if path.is_dir() => path,
        Ok(path) => {
            console.error(format!("VAULTS_ROOT is not a directory: {}", path.display()));
            return Ok(1);
        }
        Err(err) => {
            console.error(format!(
                "Cannot open VAULTS_ROOT ({}): {err}",
                vault_config.vaults_root.display()
            ));
            return Ok(1);
        }
    };

    let candidate = canonical_root.join(&clean_path);
    let canonical_target = match fs::canonicalize(&candidate) {
        Ok(path) if path.is_dir() => path,
        Ok(path) => {
            console.error(format!("Target vault path is not a directory: {}", path.display()));
            return Ok(1);
        }
        Err(err) => {
            console.error(format!(
                "Existing vault directory not found at {}: {err}",
                candidate.display()
            ));
            return Ok(1);
        }
    };

    if !canonical_target.starts_with(&canonical_root) || canonical_target == canonical_root {
        console.error(format!("Target path `{clean_path}` escapes or equals VAULTS_ROOT."));
        return Ok(1);
    }

    if let Err(err) = ensure_no_nested_vault(&canonical_target, &canonical_root).await {
        console.error(err.to_string());
        return Ok(1);
    }

    let has_active = has_active_vault(user.id).await?;
    let effective_default = is_default || !has_active;
    let user_id = user.id;

    let record = db::transaction(async |_| {
        if effective_default {
            let uid = user_id as i64;
            db::query!("UPDATE vaults SET is_default = FALSE WHERE user_id = {uid} AND is_default = TRUE")
                .update()
                .await?;
        }

        let settings_val = match clean_host.as_deref() {
            Some(h) => json!({ "host": h }),
            None => json!({}),
        };

        create!(VaultRecord {
            user_id,
            slug: &clean_slug,
            name: &display_name,
            root_path: &clean_path,
            kind: clean_kind,
            is_default: effective_default,
            notify_telegram,
            settings: settings_val,
        })
        .await
    })
    .await?;

    console.info(format!(
        "Run `vault:index --vault {}` to index existing markdown notes.",
        record.slug
    ));
    console.success(format!(
        "Adopted vault `{}` (id={}, slug={}, root_path={}, default={}).",
        record.name, record.id, record.slug, record.root_path, record.is_default
    ));

    Ok(0)
}

async fn validate_cli_custom_host(
    raw: Option<&str>,
    console: &mut Console,
) -> laravel::Result<Result<Option<String>, u8>> {
    let Some(trimmed) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(Ok(None));
    };

    let clean = match validate_custom_host(trimmed, primary_app_host().as_deref()) {
        Ok(h) => h,
        Err(err) => {
            console.error(err.to_string());
            return Ok(Err(1));
        }
    };

    let active = VaultRecord::list_active().await?;
    if active
        .iter()
        .any(|v| v.custom_host().as_deref() == Some(clean.as_str()))
    {
        console.error(format!(
            "Custom host `{clean}` is already assigned to another active vault."
        ));
        return Ok(Err(1));
    }

    Ok(Ok(Some(clean)))
}

/// List all vaults in a table.
#[command("vault:list")]
pub async fn vault_list(console: &mut Console) -> laravel::Result<u8> {
    let vaults = VaultRecord::query()
        .order_by(VaultRecord::is_default.desc())
        .order_by(VaultRecord::id.asc())
        .get()
        .await?;

    if vaults.is_empty() {
        console.info("No vaults found.");
        return Ok(0);
    }

    let rows: Vec<[String; 8]> = vaults
        .into_iter()
        .map(|v| {
            [
                v.id.to_string(),
                v.slug,
                v.name,
                v.kind,
                v.root_path,
                v.is_default.to_string(),
                v.notify_telegram.to_string(),
                v.archived_at.map_or_else(|| "-".to_string(), |ts| ts.to_string()),
            ]
        })
        .collect();

    console.table(
        [
            "id",
            "slug",
            "name",
            "kind",
            "root_path",
            "default",
            "notify_telegram",
            "archived_at",
        ],
        rows,
    );

    Ok(0)
}

/// Archive a vault by slug without deleting files or indexed data.
#[command("vault:archive")]
pub async fn vault_archive(
    /// Slug of the vault to archive.
    #[arg(long)]
    slug: String,
    console: &mut Console,
) -> laravel::Result<u8> {
    let clean_slug = slug.trim().to_ascii_lowercase();
    let Some(mut vault) = VaultRecord::query()
        .filter(VaultRecord::slug.eq(clean_slug.as_str()))
        .first()
        .await?
    else {
        console.error(format!("Vault `{clean_slug}` not found."));
        return Ok(1);
    };

    if vault.archived_at.is_some() {
        console.error(format!("Vault `{clean_slug}` is already archived."));
        return Ok(1);
    }

    if vault.is_default {
        console.error("Set another vault as default before archiving this vault.");
        return Ok(1);
    }

    let active_count = VaultRecord::query()
        .filter(VaultRecord::user_id.eq(vault.user_id) & VaultRecord::archived_at.is_null())
        .count()
        .await?;
    if active_count <= 1 {
        console.error("Cannot archive the only active vault.");
        return Ok(1);
    }

    let archived_at = laravel::now().timestamp();
    update!(vault {
        archived_at: Some(archived_at),
    })
    .await?;

    console.success(format!("Vault `{clean_slug}` archived."));
    Ok(0)
}

async fn resolve_owner(email: Option<&str>, console: &mut Console) -> laravel::Result<Option<User>> {
    if let Some(raw_email) = email {
        let normalized = raw_email.trim().to_lowercase();
        let Some(user) = User::first_where(User::email.eq(&normalized)).await? else {
            console.error(format!("User with email `{normalized}` not found."));
            return Ok(None);
        };
        return Ok(Some(user));
    }

    let Some(user) = User::query().order_by(User::id.asc()).first().await? else {
        console.error("No user found; run user:create first.");
        return Ok(None);
    };
    Ok(Some(user))
}

async fn has_active_vault(user_id: u64) -> laravel::Result<bool> {
    Ok(VaultRecord::query()
        .filter(VaultRecord::user_id.eq(user_id) & VaultRecord::archived_at.is_null())
        .first()
        .await?
        .is_some())
}

fn default_display_name(slug: &str) -> String {
    slug.split('-')
        .filter(|part| !part.is_empty())
        .map(|part| {
            let mut chars = part.chars();
            match chars.next() {
                Some(first) => format!("{}{}", first.to_ascii_uppercase(), chars.as_str()),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}
