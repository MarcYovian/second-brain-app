use laravel::auth::Authenticate;
use laravel::http::middleware::Throttle;
use laravel::prelude::*;
use serde_json::json;

use crate::http::guards::ApiTokens;
use crate::http::handlers::{captures, daily_harvests, mcp, telegram_webhooks, web_clips};
use crate::http::middleware::{
    McpWwwAuthenticate, RequireCaptureAbility, RequireHarvestAbility, RequireMcpAbility, TelegramSecret,
};

pub fn routes(route: &mut Router) {
    route.get("/version", async || Json(json!({ "laravel": laravel::VERSION })));

    route
        .prefix("/v1")
        .middleware((Authenticate::via::<ApiTokens>(), RequireCaptureAbility))
        .group(|route| {
            route.post("/captures", captures::store);
            route.post("/web-clips", web_clips::store);
        });

    route.post("/v1/daily-harvests", daily_harvests::store).middleware((
        Authenticate::via::<ApiTokens>(),
        RequireHarvestAbility,
        Throttle::per_minute(60).bucket("harvest"),
    ));

    route
        .post("/v1/webhooks/telegram", telegram_webhooks::store)
        .middleware(TelegramSecret);

    route
        .middleware((
            McpWwwAuthenticate,
            Authenticate::via::<ApiTokens>(),
            RequireMcpAbility,
            Throttle::per_minute(120).bucket("mcp"),
        ))
        .group(|route| {
            route.post("/mcp", mcp::store);
            route.get("/mcp", mcp::show);
        });
}
