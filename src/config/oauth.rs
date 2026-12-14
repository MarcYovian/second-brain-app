use laravel::config::Section;

#[derive(Debug, Clone, Section)]
pub struct OAuthConfig {
    #[env("OAUTH_ALLOW_DCR", default = false)]
    pub allow_dcr: bool,

    #[env("OAUTH_ACCESS_TOKEN_TTL_SECS", default = 3600)]
    pub access_token_ttl_secs: i64,

    #[env("OAUTH_REFRESH_TOKEN_TTL_SECS", default = 2592000)]
    pub refresh_token_ttl_secs: i64,

    #[env("OAUTH_AUTH_CODE_TTL_SECS", default = 300)]
    pub auth_code_ttl_secs: i64,
}
