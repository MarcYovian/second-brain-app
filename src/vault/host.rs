use std::net::IpAddr;

use laravel::config::app::Environment;

use crate::config::VaultConfig;
use crate::http::middleware::is_valid_slug_param;
use crate::models::VaultRecord;

use super::path::VaultError;

/// Result of resolving an incoming HTTP `Host` header against active vaults.
#[derive(Debug, Clone)]
pub enum HostVaultMatch {
    /// Host maps directly to a specific active vault (via `settings.host` or `VAULT_HOST_SUFFIX`).
    Matched(Box<VaultRecord>),
    /// Host does not match any active vault or the primary app host (fail closed with 404).
    UnknownVaultHost,
    /// Host is the primary application host (or suffix matching is disabled).
    PrimaryHost,
}

/// Normalize an HTTP `Host` header value to lowercase hostname without port or trailing dot.
pub fn normalize_host(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_end_matches('.');
    if trimmed.is_empty()
        || trimmed
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || c == '/' || c == '\\' || c == '?' || c == '#' || c == '@')
    {
        return None;
    }

    let without_port = if let Some(rest) = trimmed.strip_prefix('[') {
        let (ipv6, after) = rest.split_once(']')?;
        if !after.is_empty() && !after.starts_with(':') {
            return None;
        }
        if let Some(port) = after.strip_prefix(':')
            && (port.is_empty() || !port.bytes().all(|b| b.is_ascii_digit()))
        {
            return None;
        }
        ipv6
    } else if let Some((host, port)) = trimmed.rsplit_once(':') {
        if port.is_empty() || !port.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        host
    } else {
        trimmed
    };

    let clean = without_port.trim_end_matches('.').to_ascii_lowercase();
    if clean.is_empty() { None } else { Some(clean) }
}

/// Extract the normalized hostname from an application URL string.
pub fn extract_host_from_url(app_url: &str) -> Option<String> {
    let app_url = app_url.trim();
    let without_scheme = app_url
        .strip_prefix("https://")
        .or_else(|| app_url.strip_prefix("http://"))
        .unwrap_or(app_url);
    let authority = without_scheme.split(['/', '?', '#']).next().unwrap_or_default();
    normalize_host(authority)
}

/// Extract the normalized hostname from `APP_URL`.
pub fn primary_app_host() -> Option<String> {
    extract_host_from_url(&laravel::config().app.url)
}

fn is_valid_parent_zone(zone: &str) -> bool {
    if zone.len() > 253 || !zone.contains('.') || zone.parse::<IpAddr>().is_ok() {
        return false;
    }

    zone.split('.').all(|label| {
        let bytes = label.as_bytes();
        !bytes.is_empty()
            && bytes.len() <= 63
            && bytes[0] != b'-'
            && bytes[bytes.len() - 1] != b'-'
            && bytes
                .iter()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'-')
    })
}

/// Build the `TrustHosts` allowlist needed for `VAULT_HOST_SUFFIX` routing in production.
///
/// Returns `None` when `VAULT_HOST_SUFFIX` is empty or its parent zone is invalid, leaving
/// Laravel's default `TrustHosts` behavior unchanged.
#[must_use]
pub fn vault_trusted_hosts(app_url: &str, vault_config: &VaultConfig) -> Option<Vec<String>> {
    let suffix = normalized_host_suffix(vault_config)?;
    let (_, parent_zone) = suffix.split_once('.')?;
    if !is_valid_parent_zone(parent_zone) {
        return None;
    }

    let mut hosts = Vec::with_capacity(3);
    if let Some(app_host) = extract_host_from_url(app_url) {
        hosts.push(app_host.clone());
        let app_wildcard = format!("*.{app_host}");
        if !hosts.contains(&app_wildcard) {
            hosts.push(app_wildcard);
        }
    }

    let parent_wildcard = format!("*.{parent_zone}");
    if !hosts.contains(&parent_wildcard) {
        hosts.push(parent_wildcard);
    }

    if hosts.is_empty() { None } else { Some(hosts) }
}

/// Extract the normalized hostname suffix from `VaultConfig`.
pub fn normalized_host_suffix(vault_config: &VaultConfig) -> Option<String> {
    let suffix = vault_config
        .host_suffix
        .trim()
        .trim_end_matches('.')
        .to_ascii_lowercase();
    if suffix.is_empty() { None } else { Some(suffix) }
}

/// Validate an explicit per-vault custom hostname stored in `vaults.settings.host`.
pub fn validate_custom_host(raw: &str, primary_host: Option<&str>) -> Result<String, VaultError> {
    let trimmed = raw.trim().trim_end_matches('.');
    if trimmed.is_empty() {
        return Err(VaultError::InvalidPath("custom host cannot be empty".into()));
    }
    if trimmed.contains("://")
        || trimmed.contains(':')
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return Err(VaultError::InvalidPath(
            "custom host must be a bare hostname without scheme, port, or path".into(),
        ));
    }

    let host = trimmed.trim_end_matches('.').to_ascii_lowercase();
    if host.len() > 253 || !host.contains('.') {
        return Err(VaultError::InvalidPath(
            "custom host must be a valid domain name (e.g. work.example.com)".into(),
        ));
    }
    if host.parse::<IpAddr>().is_ok() {
        return Err(VaultError::InvalidPath("custom host cannot be an IP address".into()));
    }

    for label in host.split('.') {
        if label.is_empty() || label.len() > 63 {
            return Err(VaultError::InvalidPath(format!("invalid hostname label `{label}`")));
        }
        let bytes = label.as_bytes();
        if bytes[0] == b'-' || bytes[bytes.len() - 1] == b'-' {
            return Err(VaultError::InvalidPath(format!(
                "hostname label `{label}` cannot start or end with `-`"
            )));
        }
        if !bytes
            .iter()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'-')
        {
            return Err(VaultError::InvalidPath(format!(
                "hostname label `{label}` must contain only lowercase letters, digits, or `-`"
            )));
        }
    }

    if let Some(primary) = primary_host
        && host == primary
    {
        return Err(VaultError::InvalidPath(
            "custom host cannot match the primary application host".into(),
        ));
    }

    Ok(host)
}

/// Resolve an HTTP `Host` header dynamically against active vaults in the database.
///
/// Never hardcodes vault slugs; any newly created or updated vault takes effect immediately.
pub async fn resolve_host_vault(raw_host: &str, vault_config: &VaultConfig) -> laravel::Result<HostVaultMatch> {
    let Some(host) = normalize_host(raw_host) else {
        return Ok(HostVaultMatch::UnknownVaultHost);
    };

    let active_vaults = VaultRecord::list_active().await?;

    if let Some(matched) = active_vaults
        .iter()
        .find(|v| v.custom_host().as_deref() == Some(host.as_str()))
    {
        return Ok(HostVaultMatch::Matched(Box::new(matched.clone())));
    }

    if let Some(suffix) = normalized_host_suffix(vault_config) {
        if let Some(prefix) = host.strip_suffix(&suffix) {
            if is_valid_slug_param(prefix)
                && let Some(matched) = active_vaults.into_iter().find(|v| v.slug == prefix)
            {
                return Ok(HostVaultMatch::Matched(Box::new(matched)));
            }
            return Ok(HostVaultMatch::UnknownVaultHost);
        }

        if is_primary_or_loopback(&host) {
            return Ok(HostVaultMatch::PrimaryHost);
        }

        return Ok(HostVaultMatch::UnknownVaultHost);
    }

    Ok(HostVaultMatch::PrimaryHost)
}

/// Return the effective subdomain hostname for a vault (`settings.host` or `{slug}{VAULT_HOST_SUFFIX}`).
pub fn vault_subdomain_host(record: &VaultRecord, vault_config: &VaultConfig) -> Option<String> {
    if let Some(custom) = record.custom_host() {
        return Some(custom);
    }
    normalized_host_suffix(vault_config).map(|suffix| format!("{}{suffix}", record.slug))
}

/// Build the full subdomain MCP endpoint URL (e.g. `https://{slug}-brain.example.com/api/mcp`).
pub fn vault_subdomain_mcp_url(record: &VaultRecord, vault_config: &VaultConfig, app_url: &str) -> Option<String> {
    let host = vault_subdomain_host(record, vault_config)?;
    let scheme = if app_url.trim().to_ascii_lowercase().starts_with("http://") {
        "http"
    } else {
        "https"
    };
    Some(format!("{scheme}://{host}/api/mcp"))
}

fn is_primary_or_loopback(host: &str) -> bool {
    if primary_app_host().as_deref() == Some(host) {
        return true;
    }

    matches!(laravel::config().app.env, Environment::Local | Environment::Testing)
        && matches!(host, "localhost" | "127.0.0.1" | "::1")
}
