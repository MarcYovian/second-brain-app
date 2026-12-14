use laravel::config::Section;
use laravel::http::StatusCode;
use laravel::prelude::*;
use serde_json::json;

use crate::actions::capture_telegram;
use crate::config::{TelegramConfig, VaultConfig};
use crate::models::VaultRecord;
use crate::vault::VaultContext;

#[laravel::input]
pub struct TelegramUpdate {
    pub message: Option<TelegramMessage>,
}

#[laravel::input]
pub struct TelegramMessage {
    pub message_id: Option<i64>,
    pub text: Option<String>,
    pub caption: Option<String>,
    pub chat: TelegramChat,
    pub from: Option<TelegramUser>,
}

#[laravel::input]
pub struct TelegramChat {
    pub id: i64,
}

#[laravel::input]
pub struct TelegramUser {
    pub username: Option<String>,
}

pub async fn store(
    telegram_config: Section<TelegramConfig>,
    vault_config: Section<VaultConfig>,
    request: Request,
) -> laravel::Result<Response> {
    let update: TelegramUpdate = request.json()?;

    let Some(message) = update.message else {
        return Ok((
            StatusCode::OK,
            Json(json!({ "ok": true, "path": serde_json::Value::Null })),
        )
            .into_response());
    };

    let allowed = telegram_config.allowed_chat_id.trim();
    if !allowed.is_empty() && message.chat.id.to_string() != allowed {
        return Ok((
            StatusCode::FORBIDDEN,
            Json(json!({ "ok": false, "message": "Chat is not allowed." })),
        )
            .into_response());
    }

    let raw_text = message.text.as_deref().or(message.caption.as_deref());
    let Some(text) = raw_text.map(str::trim).filter(|t| !t.is_empty()) else {
        return Ok((
            StatusCode::OK,
            Json(json!({ "ok": true, "path": serde_json::Value::Null })),
        )
            .into_response());
    };

    let active_vaults = VaultRecord::list_active().await?;
    if active_vaults.is_empty() {
        return Err(laravel::Error::msg(
            "no active vault configured; run vault:create or vault:adopt",
        ));
    }

    let (target_vault, clean_text) = match resolve_prefixed_vault(&active_vaults, text) {
        Some((vault, stripped)) => {
            if stripped.is_empty() {
                return Ok((
                    StatusCode::OK,
                    Json(json!({ "ok": true, "path": serde_json::Value::Null })),
                )
                    .into_response());
            }
            (vault, stripped)
        }
        None => {
            let default_vault = active_vaults.iter().find(|v| v.is_default).unwrap_or(&active_vaults[0]);
            (default_vault, text)
        }
    };

    let sender = message.from.as_ref().and_then(|u| u.username.as_deref());
    let ctx = VaultContext::from_record(target_vault, vec!["*".to_string()], &vault_config)?;
    let result = capture_telegram(&ctx, clean_text, sender, message.message_id).await?;

    Ok((StatusCode::CREATED, Json(json!({ "ok": true, "path": result.path }))).into_response())
}

fn resolve_prefixed_vault<'a>(vaults: &'a [VaultRecord], text: &'a str) -> Option<(&'a VaultRecord, &'a str)> {
    let mut candidates: Vec<(&VaultRecord, &str)> = vaults
        .iter()
        .filter_map(|vault| {
            let prefix = vault
                .settings
                .get("telegram_prefix")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())?;
            Some((vault, prefix))
        })
        .collect();

    // Match longest prefix first so e.g. `/ka` takes precedence over `/k`.
    candidates.sort_by_key(|a| std::cmp::Reverse(a.1.len()));

    for (vault, prefix) in candidates {
        if let Some(stripped) = strip_telegram_prefix(text, prefix) {
            return Some((vault, stripped));
        }
    }

    None
}

fn strip_telegram_prefix<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    let rest = text.strip_prefix(prefix)?;
    if rest.is_empty() {
        return Some("");
    }
    if rest.chars().next().is_some_and(char::is_whitespace) {
        return Some(rest.trim());
    }
    None
}
