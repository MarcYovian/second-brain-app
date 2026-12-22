use laravel::auth::Authenticate;
use laravel::http::middleware::Timeout;
use laravel::prelude::*;
use laravel::time::ToSpan;
use serde_json::json;

use crate::config::EmbedderSettings;
use crate::http::guards::ApiTokens;
use crate::http::handlers::{captures, daily_harvests, internal_embeddings, mcp, telegram_webhooks, web_clips};
use crate::http::middleware::{
    InternalEmbedderSecret, McpWwwAuthenticate, RejectUnknownVaultHost, RequireCaptureAbility, RequireHarvestAbility,
    RequireMcpAbility, ResolveHostOrLegacyVault, ResolveVault, TelegramSecret, throttle_vault_harvest,
    throttle_vault_mcp,
};

pub fn routes(route: &mut Router) {
    route.get("/version", async || Json(json!({ "laravel": laravel::VERSION })));

    // Per-vault API routes (/api/v/{slug}/...)
    route
        .prefix("/v/{slug}")
        .middleware((
            RejectUnknownVaultHost,
            McpWwwAuthenticate,
            Authenticate::via::<ApiTokens>(),
            ResolveVault,
            RequireMcpAbility,
            throttle_vault_mcp,
        ))
        .group(|route| {
            route.post("/mcp", mcp::store_vault);
            route.get("/mcp", mcp::show);
        });

    route
        .prefix("/v/{slug}")
        .middleware((
            RejectUnknownVaultHost,
            Authenticate::via::<ApiTokens>(),
            ResolveVault,
            RequireCaptureAbility,
        ))
        .group(|route| {
            route.post("/captures", captures::store_vault);
            route.post("/web-clips", web_clips::store_vault);
        });

    route
        .post("/v/{slug}/daily-harvests", daily_harvests::store_vault)
        .middleware((
            RejectUnknownVaultHost,
            Authenticate::via::<ApiTokens>(),
            ResolveVault,
            RequireHarvestAbility,
            throttle_vault_harvest,
        ));

    // Subdomain-scoped or legacy single-grant compatibility routes
    route
        .prefix("/v1")
        .middleware((
            RejectUnknownVaultHost,
            Authenticate::via::<ApiTokens>(),
            ResolveHostOrLegacyVault,
            RequireCaptureAbility,
        ))
        .group(|route| {
            route.post("/captures", captures::store);
            route.post("/web-clips", web_clips::store);
        });

    route.post("/v1/daily-harvests", daily_harvests::store).middleware((
        RejectUnknownVaultHost,
        Authenticate::via::<ApiTokens>(),
        ResolveHostOrLegacyVault,
        RequireHarvestAbility,
        throttle_vault_harvest,
    ));

    route
        .post("/v1/webhooks/telegram", telegram_webhooks::store)
        .middleware(TelegramSecret);

    let embedder_timeout_secs =
        i64::try_from(EmbedderSettings::from_env().http_timeout.as_secs().max(1)).unwrap_or(120);
    route
        .post("/internal/embeddings", internal_embeddings::store)
        .middleware((InternalEmbedderSecret, Timeout::after(embedder_timeout_secs.seconds())));

    route
        .middleware((
            RejectUnknownVaultHost,
            McpWwwAuthenticate,
            Authenticate::via::<ApiTokens>(),
            ResolveHostOrLegacyVault,
            RequireMcpAbility,
            throttle_vault_mcp,
        ))
        .group(|route| {
            route.post("/mcp", mcp::store);
            route.get("/mcp", mcp::show);
        });
}
