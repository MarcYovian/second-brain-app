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
use crate::vault::{ProvisionVaultRequest, VaultError, provision_vault, validate_slug};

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
}

#[derive(Serialize)]
struct VaultItemProp {
    id: i64,
    slug: String,
    name: String,
    kind: String,
    is_default: bool,
    notify_telegram: bool,
    archived_at: Option<Timestamp>,
}

fn to_vault_prop(record: VaultRecord) -> VaultItemProp {
    VaultItemProp {
        id: record.id,
        slug: record.slug,
        name: record.name,
        kind: record.kind,
        is_default: record.is_default,
        notify_telegram: record.notify_telegram,
        archived_at: record.archived_at,
    }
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

pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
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
            archived_vaults.push(to_vault_prop(row));
        } else {
            vaults.push(to_vault_prop(row));
        }
    }

    Ok(inertia::render(
        "Vaults/Index",
        props! {
            vaults,
            archived_vaults,
        },
    ))
}

pub async fn create(Authenticated(_user): Authenticated<User>) -> laravel::Result<Page> {
    let app_url = url::to("/").trim_end_matches('/').to_string();

    Ok(inertia::render(
        "Vaults/Create",
        props! {
            app_url,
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

    let has_active_vault = default_active_vault_for_user(user.id).await?.is_some();
    let is_default = input.is_default || !has_active_vault;

    let record = match provision_vault(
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
