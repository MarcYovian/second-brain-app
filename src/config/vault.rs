use std::path::PathBuf;

use laravel::config::Section;

#[derive(Debug, Clone, Section)]
pub struct VaultConfig {
    #[env("VAULTS_ROOT", default = "/vaults")]
    pub vaults_root: PathBuf,

    /// Bootstrap fallback path used only for initial adoption and legacy test setup.
    #[env("VAULT_PATH", default = "/vault")]
    pub path: PathBuf,

    /// Optional hostname suffix for subdomain-per-vault routing (e.g. `-brain.example.com`).
    /// Empty disables suffix matching (only explicit `vaults.settings.host` overrides apply).
    #[env("VAULT_HOST_SUFFIX", default = "")]
    pub host_suffix: String,

    #[env("GIT_AUTHOR_NAME", default = "Second Brain")]
    pub git_author_name: String,

    #[env("GIT_AUTHOR_EMAIL", default = "second-brain@local")]
    pub git_author_email: String,

    #[env("GIT_COMMITTER_NAME", default = "Second Brain")]
    pub git_committer_name: String,

    #[env("GIT_COMMITTER_EMAIL", default = "second-brain@local")]
    pub git_committer_email: String,
}
