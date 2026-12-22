mod handle_inertia_requests;
mod internal_embedder_secret;
mod mcp_www_authenticate;
mod resolve_vault;
mod telegram_secret;
mod token_ability;

use laravel::http::{Next, middleware};
use laravel::prelude::*;

pub use handle_inertia_requests::HandleInertiaRequests;
pub use internal_embedder_secret::InternalEmbedderSecret;
pub use mcp_www_authenticate::McpWwwAuthenticate;
pub(crate) use resolve_vault::is_valid_slug_param;
pub use resolve_vault::{
    RejectUnknownVaultHost, ResolveHostOrLegacyVault, ResolveVault, ResolvedVaultInfo, RestrictWebToPrimaryHost,
    throttle_vault_harvest, throttle_vault_mcp,
};
pub use telegram_secret::TelegramSecret;
pub use token_ability::{RequireAbility, RequireCaptureAbility, RequireHarvestAbility, RequireMcpAbility};

#[middleware]
pub async fn example_middleware(request: Request, next: Next) -> Response {
    next.run(request).await
}

pub(crate) fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}
