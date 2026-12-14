mod handle_inertia_requests;
mod mcp_www_authenticate;
mod resolve_vault;
mod telegram_secret;
mod token_ability;

use laravel::http::{Next, middleware};
use laravel::prelude::*;

pub use handle_inertia_requests::HandleInertiaRequests;
pub use mcp_www_authenticate::McpWwwAuthenticate;
pub use resolve_vault::{ResolveVault, ResolvedVaultInfo, throttle_vault_harvest, throttle_vault_mcp};
pub(crate) use resolve_vault::{is_valid_slug_param, resolve_single_grant_or_400};
pub use telegram_secret::TelegramSecret;
pub use token_ability::{RequireAbility, RequireCaptureAbility, RequireHarvestAbility, RequireMcpAbility};

#[middleware]
pub async fn example_middleware(request: Request, next: Next) -> Response {
    next.run(request).await
}
