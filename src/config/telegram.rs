use laravel::config::Section;

#[derive(Debug, Clone, Section)]
pub struct TelegramConfig {
    #[env("TELEGRAM_WEBHOOK_SECRET", default = "")]
    pub webhook_secret: String,

    #[env("TELEGRAM_BOT_TOKEN", default = "")]
    pub bot_token: String,

    #[env("TELEGRAM_ALLOWED_CHAT_ID", default = "")]
    pub allowed_chat_id: String,
}
