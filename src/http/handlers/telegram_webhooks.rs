use laravel::config::Section;
use laravel::http::StatusCode;
use laravel::prelude::*;
use serde_json::json;

use crate::actions::capture_telegram;
use crate::config::{TelegramConfig, VaultConfig};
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

    let sender = message.from.as_ref().and_then(|u| u.username.as_deref());
    let ctx = VaultContext::resolve_default_legacy(&vault_config).await?;
    let result = capture_telegram(&ctx, text, sender, message.message_id).await?;

    Ok((StatusCode::CREATED, Json(json!({ "ok": true, "path": result.path }))).into_response())
}
