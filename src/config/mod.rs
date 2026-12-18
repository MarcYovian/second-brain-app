mod cors;
mod database;
mod embedder;
mod oauth;
pub mod services;
mod telegram;
mod vault;

pub use embedder::{EmbedderConfig, EmbedderSettings, MAX_EMBEDDER_BATCH_SIZE, parse_app_host};
pub use oauth::OAuthConfig;
pub use telegram::TelegramConfig;
pub use vault::VaultConfig;
