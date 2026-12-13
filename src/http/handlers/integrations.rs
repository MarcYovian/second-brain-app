use laravel::inertia::{self, Page, props};
use laravel::url;
use serde::Serialize;

use crate::mcp::tools::list_schemas;

#[derive(Serialize)]
struct IntegrationToolItem {
    name: &'static str,
    description: &'static str,
}

pub async fn index() -> Page {
    let app_url = url::to("/").trim_end_matches('/').to_string();
    let mcp_endpoint = url::to("/api/mcp");
    let capture_endpoint = url::to("/api/v1/captures");
    let web_clip_endpoint = url::to("/api/v1/web-clips");
    let telegram_webhook_endpoint = url::to("/api/v1/webhooks/telegram");

    let tools: Vec<IntegrationToolItem> = list_schemas()
        .into_iter()
        .map(|schema| IntegrationToolItem {
            name: schema.name,
            description: schema.description,
        })
        .collect();

    inertia::render(
        "Integrations/Index",
        props! {
            app_url,
            mcp_endpoint,
            capture_endpoint,
            web_clip_endpoint,
            telegram_webhook_endpoint,
            tools,
        },
    )
}
