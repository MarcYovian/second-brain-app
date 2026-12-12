use laravel::http::{Middleware, Next, Request, Response, StatusCode};
use laravel::prelude::*;
use serde_json::json;

use crate::config::TelegramConfig;

/// Middleware verifying `X-Telegram-Bot-Api-Secret-Token` in constant time.
#[derive(Debug, Clone, Copy, Default)]
pub struct TelegramSecret;

impl Middleware for TelegramSecret {
    async fn handle(&self, request: Request, next: Next) -> laravel::Result<Response> {
        let secret = laravel::config().section::<TelegramConfig>().webhook_secret.clone();
        if secret.is_empty() {
            return Ok((
                StatusCode::FORBIDDEN,
                Json(json!({ "message": "Telegram webhook secret is not configured." })),
            )
                .into_response());
        }

        let provided = request.header("x-telegram-bot-api-secret-token").unwrap_or_default();
        if !constant_time_eq(provided.as_bytes(), secret.as_bytes()) {
            return Ok((
                StatusCode::FORBIDDEN,
                Json(json!({ "message": "Invalid webhook secret." })),
            )
                .into_response());
        }

        Ok(next.run(request).await)
    }
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}
