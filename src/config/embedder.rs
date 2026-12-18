use std::path::PathBuf;
use std::time::Duration;

use laravel::config::Section;

pub const DEFAULT_FASTEMBED_CACHE_PATH: &str = "storage/app/fastembed";
pub const DEFAULT_EMBEDDER_BATCH_SIZE: usize = 16;
pub const MAX_EMBEDDER_BATCH_SIZE: usize = 256;
pub const DEFAULT_EMBEDDER_HTTP_TIMEOUT_SECS: u64 = 120;

#[derive(Debug, Clone, Section)]
pub struct EmbedderConfig {
    #[env("EMBEDDER_URL", default = "")]
    pub url: String,

    #[env("EMBEDDER_INTERNAL_TOKEN", default = "")]
    pub internal_token: String,

    #[env("EMBEDDER_INTRA_THREADS", default = 0)]
    pub intra_threads: usize,

    #[env("EMBEDDER_INTER_THREADS", default = 0)]
    pub inter_threads: usize,

    #[env("EMBEDDER_BATCH_SIZE", default = 16)]
    pub batch_size: usize,

    #[env("EMBEDDER_IDLE_TTL_SECS", default = 0)]
    pub idle_ttl_secs: u64,

    #[env("EMBEDDER_HTTP_TIMEOUT_SECS", default = 120)]
    pub http_timeout_secs: u64,

    #[env("FASTEMBED_CACHE_PATH", default = "storage/app/fastembed")]
    pub cache_path: PathBuf,

    #[env("APP_URL", default = "")]
    pub app_url: String,
}

impl EmbedderConfig {
    #[must_use]
    pub fn settings(&self) -> EmbedderSettings {
        EmbedderSettings::from_parts(
            &self.url,
            self.internal_token.clone(),
            self.intra_threads,
            self.inter_threads,
            self.batch_size,
            self.idle_ttl_secs,
            self.http_timeout_secs,
            self.cache_path.clone(),
            &self.app_url,
        )
    }
}

#[derive(Debug, Clone)]
pub struct EmbedderSettings {
    pub remote_url: Option<String>,
    pub internal_token: String,
    pub intra_threads: Option<usize>,
    pub inter_threads: Option<usize>,
    pub batch_size: usize,
    pub idle_ttl: Option<Duration>,
    pub http_timeout: Duration,
    pub cache_dir: PathBuf,
    pub app_host: Option<String>,
}

impl Default for EmbedderSettings {
    fn default() -> Self {
        Self::from_parts(
            "",
            String::new(),
            0,
            0,
            DEFAULT_EMBEDDER_BATCH_SIZE,
            0,
            DEFAULT_EMBEDDER_HTTP_TIMEOUT_SECS,
            PathBuf::from(DEFAULT_FASTEMBED_CACHE_PATH),
            "",
        )
    }
}

impl EmbedderSettings {
    #[must_use]
    #[allow(clippy::too_many_arguments)]
    pub fn from_parts(
        url: &str,
        internal_token: String,
        intra_threads: usize,
        inter_threads: usize,
        batch_size: usize,
        idle_ttl_secs: u64,
        http_timeout_secs: u64,
        cache_path: PathBuf,
        app_url: &str,
    ) -> Self {
        let remote_url = {
            let trimmed = url.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            }
        };

        let cache_dir = if cache_path.as_os_str().is_empty() {
            PathBuf::from(DEFAULT_FASTEMBED_CACHE_PATH)
        } else {
            cache_path
        };

        Self {
            remote_url,
            internal_token,
            intra_threads: (intra_threads > 0).then_some(intra_threads),
            inter_threads: (inter_threads > 0).then_some(inter_threads),
            batch_size: batch_size.clamp(1, MAX_EMBEDDER_BATCH_SIZE),
            idle_ttl: (idle_ttl_secs > 0).then(|| Duration::from_secs(idle_ttl_secs)),
            http_timeout: Duration::from_secs(http_timeout_secs.max(1)),
            cache_dir,
            app_host: parse_app_host(app_url),
        }
    }

    #[must_use]
    pub fn from_env() -> Self {
        let url = env_string("EMBEDDER_URL");
        let internal_token = env_string("EMBEDDER_INTERNAL_TOKEN");
        let intra_threads = env_parse("EMBEDDER_INTRA_THREADS", 0usize);
        let inter_threads = env_parse("EMBEDDER_INTER_THREADS", 0usize);
        let batch_size = env_parse("EMBEDDER_BATCH_SIZE", DEFAULT_EMBEDDER_BATCH_SIZE);
        let idle_ttl_secs = env_parse("EMBEDDER_IDLE_TTL_SECS", 0u64);
        let http_timeout_secs = env_parse("EMBEDDER_HTTP_TIMEOUT_SECS", DEFAULT_EMBEDDER_HTTP_TIMEOUT_SECS);
        let cache_path = std::env::var("FASTEMBED_CACHE_PATH")
            .ok()
            .filter(|value| !value.trim().is_empty())
            .map_or_else(|| PathBuf::from(DEFAULT_FASTEMBED_CACHE_PATH), PathBuf::from);
        let app_url = env_string("APP_URL");

        Self::from_parts(
            &url,
            internal_token,
            intra_threads,
            inter_threads,
            batch_size,
            idle_ttl_secs,
            http_timeout_secs,
            cache_path,
            &app_url,
        )
    }
}

/// Extract the hostname (without scheme, userinfo, port, or path) from `APP_URL`,
/// matching how `laravel::http::middleware::TrustHosts` evaluates `Host` headers.
#[must_use]
pub fn parse_app_host(app_url: &str) -> Option<String> {
    let trimmed = app_url.trim();
    if trimmed.is_empty() {
        return None;
    }

    let without_scheme = trimmed.split_once("://").map_or(trimmed, |(_, rest)| rest);
    let authority = without_scheme.split(['/', '?', '#']).next().unwrap_or_default();
    let host_port = authority.rsplit_once('@').map_or(authority, |(_, right)| right);

    let host = if let Some(rest) = host_port.strip_prefix('[') {
        let (ip, _) = rest.split_once(']')?;
        if ip.is_empty() {
            return None;
        }
        &host_port[..ip.len() + 2]
    } else {
        host_port.split(':').next().unwrap_or_default()
    };

    let host = host.trim();
    if host.is_empty() || !host.bytes().all(|byte| byte.is_ascii_graphic()) {
        return None;
    }

    Some(host.to_string())
}

fn env_string(key: &str) -> String {
    std::env::var(key).unwrap_or_default()
}

fn env_parse<T: std::str::FromStr>(key: &str, default: T) -> T {
    std::env::var(key)
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .and_then(|value| value.parse::<T>().ok())
        .unwrap_or(default)
}
