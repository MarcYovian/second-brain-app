use laravel::http::{Middleware, Next, Request, Response, StatusCode};
use laravel::prelude::*;
use serde_json::json;

use super::constant_time_eq;
use crate::config::EmbedderConfig;

/// Middleware verifying `X-Embedder-Token` in constant time for internal embedding calls.
#[derive(Debug, Clone, Copy, Default)]
pub struct InternalEmbedderSecret;

impl Middleware for InternalEmbedderSecret {
    async fn handle(&self, request: Request, next: Next) -> laravel::Result<Response> {
        let secret = laravel::config().section::<EmbedderConfig>().internal_token.clone();
        if secret.is_empty() {
            return Ok((
                StatusCode::FORBIDDEN,
                Json(json!({ "message": "Internal embedder token is not configured." })),
            )
                .into_response());
        }

        let provided = request.header("x-embedder-token").unwrap_or_default();
        if !constant_time_eq(provided.as_bytes(), secret.as_bytes()) {
            return Ok((
                StatusCode::FORBIDDEN,
                Json(json!({ "message": "Invalid internal embedder token." })),
            )
                .into_response());
        }

        Ok(next.run(request).await)
    }
}
