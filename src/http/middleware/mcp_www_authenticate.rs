use laravel::http::{Middleware, Next, Request, Response, StatusCode};
use laravel::url;

use crate::config::VaultConfig;
use crate::http::middleware::is_valid_slug_param;
use crate::vault::{HostVaultMatch, resolve_host_vault};

/// Attach RFC 9728 `WWW-Authenticate` challenge headers to `401` / `403` MCP responses.
#[derive(Debug, Clone, Copy, Default)]
pub struct McpWwwAuthenticate;

impl Middleware for McpWwwAuthenticate {
    async fn handle(&self, request: Request, next: Next) -> laravel::Result<Response> {
        let slug = request
            .route("slug")
            .filter(|s| is_valid_slug_param(s))
            .map(str::to_owned);
        let host = request.host().to_string();
        let response = next.run(request).await;
        let status = response.status();

        if status != StatusCode::UNAUTHORIZED && status != StatusCode::FORBIDDEN {
            return Ok(response);
        }

        let metadata_url = match slug {
            Some(ref s) => url::to(&format!("/.well-known/oauth-protected-resource/api/v/{s}/mcp")),
            None => {
                let app_cfg = laravel::config();
                let vault_config = app_cfg.section::<VaultConfig>();
                match resolve_host_vault(&host, vault_config).await? {
                    HostVaultMatch::Matched(_) => url::to("/.well-known/oauth-protected-resource"),
                    HostVaultMatch::PrimaryHost | HostVaultMatch::UnknownVaultHost => {
                        url::to("/.well-known/oauth-protected-resource/api/mcp")
                    }
                }
            }
        };
        let header_value = if status == StatusCode::FORBIDDEN {
            format!(r#"Bearer error="insufficient_scope", scope="mcp", resource_metadata="{metadata_url}""#)
        } else {
            format!(r#"Bearer resource_metadata="{metadata_url}", scope="mcp""#)
        };

        Ok(response.with_header("www-authenticate", header_value))
    }
}
