use laravel::http::{Middleware, Next, Request, Response, StatusCode};
use laravel::prelude::*;
use serde_json::json;

use crate::http::guards::current_token_has_ability;
use crate::vault::VaultContext;

/// Middleware requiring the authenticated API token to have a specific ability.
#[derive(Debug, Clone, Copy)]
pub struct RequireAbility(pub &'static str);

impl Middleware for RequireAbility {
    async fn handle(&self, request: Request, next: Next) -> laravel::Result<Response> {
        require_ability_response(request, next, self.0).await
    }
}

/// Middleware requiring the `"mcp"` ability on the authenticated API token.
#[derive(Debug, Clone, Copy, Default)]
pub struct RequireMcpAbility;

impl Middleware for RequireMcpAbility {
    async fn handle(&self, request: Request, next: Next) -> laravel::Result<Response> {
        require_ability_response(request, next, "mcp").await
    }
}

/// Middleware requiring the `"capture"` ability on the authenticated API token.
#[derive(Debug, Clone, Copy, Default)]
pub struct RequireCaptureAbility;

impl Middleware for RequireCaptureAbility {
    async fn handle(&self, request: Request, next: Next) -> laravel::Result<Response> {
        require_ability_response(request, next, "capture").await
    }
}

/// Middleware requiring the `"harvest"` ability on the authenticated API token.
#[derive(Debug, Clone, Copy, Default)]
pub struct RequireHarvestAbility;

impl Middleware for RequireHarvestAbility {
    async fn handle(&self, request: Request, next: Next) -> laravel::Result<Response> {
        require_ability_response(request, next, "harvest").await
    }
}

async fn require_ability_response(request: Request, next: Next, ability: &str) -> laravel::Result<Response> {
    let allowed = match request.extension::<VaultContext>() {
        Some(ctx) => ctx.has_ability(ability),
        None => current_token_has_ability(ability),
    };

    if !allowed {
        return Ok((
            StatusCode::FORBIDDEN,
            Json(json!({ "message": format!("Token lacks required ability: {ability}") })),
        )
            .into_response());
    }

    Ok(next.run(request).await)
}
