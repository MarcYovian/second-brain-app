use laravel::auth::Authenticated;
use laravel::config::Section;
use laravel::db;
use laravel::inertia::{self, Page, props};
use laravel::model::update;
use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel::url;
use laravel::validation::invalid;
use serde::Serialize;

use crate::config::VaultConfig;
use crate::models::{User, VaultRecord};
use crate::vault::{
    ProvisionVaultRequest, VaultError, normalized_host_suffix, primary_app_host, provision_vault, validate_custom_host,
    validate_slug, vault_subdomain_mcp_url,
};

#[laravel::input]
#[validate(authenticated)]
pub struct StoreVaultInput {
    #[validate(required, max_length(120))]
    pub name: String,
    #[serde(default)]
    pub slug: Option<String>,
    #[validate(required, one_of("personal", "work", "freelance"))]
    pub kind: String,
    #[serde(default)]
    pub is_default: bool,
    #[serde(default)]
    pub notify_telegram: bool,
    #[serde(default)]
    pub custom_host: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct UpdateVaultInput {
    #[validate(required, max_length(120))]
    pub name: String,
    #[serde(default)]
    pub is_default: bool,
    #[serde(default)]
    pub notify_telegram: bool,
    #[serde(default)]
    pub custom_host: Option<String>,
}

#[derive(Serialize)]
struct VaultItemProp {
    id: i64,
    slug: String,
    name: String,
    kind: String,
    is_default: bool,
    notify_telegram: bool,
    custom_host: Option<String>,
    subdomain_mcp_url: Option<String>,
    archived_at: Option<Timestamp>,
}

fn to_vault_prop(record: VaultRecord, vault_config: &VaultConfig, app_url: &str) -> VaultItemProp {
    let custom_host = record.custom_host();
    let subdomain_mcp_url = vault_subdomain_mcp_url(&record, vault_config, app_url);
    VaultItemProp {
        id: record.id,
        slug: record.slug,
        name: record.name,
        kind: record.kind,
        is_default: record.is_default,
        notify_telegram: record.notify_telegram,
        custom_host,
        subdomain_mcp_url,
        archived_at: record.archived_at,
    }
}

async fn validate_and_check_unique_custom_host(
    raw: Option<&str>,
    exclude_vault_id: Option<i64>,
) -> laravel::Result<Option<String>> {
    let Some(trimmed) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };

    let clean_host = match validate_custom_host(trimmed, primary_app_host().as_deref()) {
        Ok(h) => h,
        Err(err) => invalid!(custom_host => err.to_string()),
    };

    let active = VaultRecord::list_active().await?;
    let conflict = active
        .iter()
        .any(|v| Some(v.id) != exclude_vault_id && v.custom_host().as_deref() == Some(clean_host.as_str()));
    if conflict {
        invalid!(custom_host => format!("Host `{clean_host}` is already assigned to another active vault."));
    }

    Ok(Some(clean_host))
}

pub(crate) async fn default_active_vault_for_user(user_id: u64) -> laravel::Result<Option<VaultRecord>> {
    VaultRecord::query()
        .filter(VaultRecord::user_id.eq(user_id) & VaultRecord::archived_at.is_null())
        .order_by(VaultRecord::is_default.desc())
        .order_by(VaultRecord::id.asc())
        .first()
        .await
}

pub(crate) async fn redirect_to_default_vault_path(user: &User, suffix_with_query: &str) -> laravel::Result<Redirect> {
    let target = match default_active_vault_for_user(user.id).await? {
        Some(vault) => format!("/v/{}{}", vault.slug, suffix_with_query),
        None => "/vaults".to_string(),
    };
    Ok(Redirect::to(&target))
}

/// Redirect legacy non-prefixed GET web routes (e.g. `/notes?tag=rust`) to `/v/{default_slug}/...`.
pub async fn redirect_legacy(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Redirect> {
    let path = request.path();
    let suffix = if path == "/" { "/dashboard" } else { path };
    let full_url = request.full_url();
    let target_suffix = match full_url.split_once('?') {
        Some((_, query)) if !query.is_empty() => format!("{suffix}?{query}"),
        _ => suffix.to_string(),
    };

    redirect_to_default_vault_path(&user, &target_suffix).await
}

pub async fn index(
    Authenticated(user): Authenticated<User>,
    vault_config: Section<VaultConfig>,
) -> laravel::Result<Page> {
    let app_url = url::to("/").trim_end_matches('/').to_string();
    let vault_host_suffix = normalized_host_suffix(&vault_config);
    let rows = VaultRecord::query()
        .filter(VaultRecord::user_id.eq(user.id))
        .order_by(VaultRecord::is_default.desc())
        .order_by(VaultRecord::id.asc())
        .get()
        .await?;

    let mut vaults = Vec::new();
    let mut archived_vaults = Vec::new();
    for row in rows {
        if row.archived_at.is_some() {
            archived_vaults.push(to_vault_prop(row, &vault_config, &app_url));
        } else {
            vaults.push(to_vault_prop(row, &vault_config, &app_url));
        }
    }

    Ok(inertia::render(
        "Vaults/Index",
        props! {
            vaults,
            archived_vaults,
            vault_host_suffix,
        },
    ))
}

pub async fn create(
    Authenticated(_user): Authenticated<User>,
    vault_config: Section<VaultConfig>,
) -> laravel::Result<Page> {
    let app_url = url::to("/").trim_end_matches('/').to_string();
    let vault_host_suffix = normalized_host_suffix(&vault_config);

    Ok(inertia::render(
        "Vaults/Create",
        props! {
            app_url,
            vault_host_suffix,
        },
    ))
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    vault_config: Section<VaultConfig>,
    Valid(input): Valid<StoreVaultInput>,
) -> laravel::Result<Redirect> {
    let clean_name = input.name.trim();
    if clean_name.is_empty() {
        invalid!(name => "The name field is required.");
    }

    let validated_slug = match input.slug.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw_slug) => match validate_slug(raw_slug) {
            Ok(slug) => Some(slug),
            Err(VaultError::InvalidSlug(msg)) => invalid!(slug => msg),
            Err(other) => return Err(other.into()),
        },
        None => None,
    };

    let validated_host = validate_and_check_unique_custom_host(input.custom_host.as_deref(), None).await?;

    let has_active_vault = default_active_vault_for_user(user.id).await?.is_some();
    let is_default = input.is_default || !has_active_vault;

    let mut record = match provision_vault(
        ProvisionVaultRequest {
            user_id: user.id,
            name: clean_name,
            slug: validated_slug.as_deref(),
            kind: &input.kind,
            is_default,
            notify_telegram: input.notify_telegram,
        },
        &vault_config,
    )
    .await
    {
        Ok(rec) => rec,
        Err(err) => {
            if let Some(vault_err) = err.downcast_ref::<VaultError>() {
                match vault_err {
                    VaultError::InvalidSlug(msg) | VaultError::AlreadyExists(msg) => {
                        invalid!(slug => msg.clone());
                    }
                    VaultError::ProvisionFailed(msg) => {
                        invalid!(name => msg.clone());
                    }
                    _ => {}
                }
            }
            return Err(err);
        }
    };

    if let Some(custom_host) = validated_host {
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

    inertia::flash("toast", format!("Vault `{}` created.", record.name))?;
    Ok(redirect!(index))
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    mut vault: VaultRecord,
    Valid(input): Valid<UpdateVaultInput>,
) -> laravel::Result<Redirect> {
    if vault.user_id != user.id || vault.archived_at.is_some() {
        return Err(laravel::abort(404));
    }

    let clean_name = input.name.trim();
    if clean_name.is_empty() {
        invalid!(name => "The name field is required.");
    }

    if vault.is_default && !input.is_default {
        invalid!(is_default => "Set another vault as default instead of unchecking the current default.");
    }

    let next_settings = if input.custom_host.is_some() {
        let next_host = validate_and_check_unique_custom_host(input.custom_host.as_deref(), Some(vault.id)).await?;
        let mut settings = match vault.settings.clone() {
            serde_json::Value::Object(map) => map,
            _ => serde_json::Map::new(),
        };
        match next_host {
            Some(h) => {
                settings.insert("host".to_string(), serde_json::Value::String(h));
            }
            None => {
                settings.remove("host");
            }
        }
        serde_json::Value::Object(settings)
    } else {
        vault.settings.clone()
    };

    let clean_name_owned = clean_name.to_string();
    let next_default = input.is_default;
    let next_notify = input.notify_telegram;
    let user_id = user.id as i64;

    db::transaction(async |_| {
        if next_default && !vault.is_default {
            db::query!("UPDATE vaults SET is_default = FALSE WHERE user_id = {user_id} AND is_default = TRUE")
                .update()
                .await?;
        }

        update!(vault {
            name: clean_name_owned,
            is_default: next_default,
            notify_telegram: next_notify,
            settings: next_settings,
        })
        .await?;

        Ok(())
    })
    .await?;

    inertia::flash("toast", format!("Vault `{clean_name}` updated."))?;
    Ok(redirect!(index))
}

pub async fn archive(Authenticated(user): Authenticated<User>, mut vault: VaultRecord) -> laravel::Result<Redirect> {
    if vault.user_id != user.id || vault.archived_at.is_some() {
        return Err(laravel::abort(404));
    }

    if vault.is_default {
        invalid!(vault => "Set another vault as default before archiving this vault.");
    }

    let active_count = VaultRecord::query()
        .filter(VaultRecord::user_id.eq(user.id) & VaultRecord::archived_at.is_null())
        .count()
        .await?;
    if active_count <= 1 {
        invalid!(vault => "Cannot archive your only active vault.");
    }

    let archived_at = laravel::now().timestamp();
    let vault_name = vault.name.clone();
    update!(vault {
        archived_at: Some(archived_at),
    })
    .await?;

    inertia::flash("toast", format!("Vault `{vault_name}` archived."))?;
    Ok(redirect!(index))
}
