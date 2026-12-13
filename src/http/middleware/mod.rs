mod handle_inertia_requests;
mod telegram_secret;
mod token_ability;

use laravel::http::{Next, middleware};
use laravel::prelude::*;

pub use handle_inertia_requests::HandleInertiaRequests;
pub use telegram_secret::TelegramSecret;
pub use token_ability::{RequireAbility, RequireCaptureAbility, RequireHarvestAbility, RequireMcpAbility};

#[middleware]
pub async fn example_middleware(request: Request, next: Next) -> Response {
    next.run(request).await
}
