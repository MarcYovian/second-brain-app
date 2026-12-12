use laravel::console::{Console, command};
use laravel::model::create;

use crate::models::{ApiToken, User};

/// Create a new API token for a user and print the plaintext token once to stdout.
#[command("token:create")]
pub async fn token_create(
    /// Email address of the owning user.
    #[arg(long)]
    email: String,
    /// Descriptive name for the API token.
    #[arg(long)]
    name: String,
    /// Comma-separated token abilities (e.g. mcp,capture).
    #[arg(long, default_value = "")]
    abilities: String,
    console: &mut Console,
) -> laravel::Result<u8> {
    let normalized_email = email.trim().to_lowercase();
    let Some(user) = User::first_where(User::email.eq(&normalized_email)).await? else {
        console.error(format!("User with email `{normalized_email}` not found."));
        return Ok(1);
    };

    let token_name = name.trim();
    if token_name.is_empty() {
        console.error("Token name must not be empty.");
        return Ok(1);
    }

    let abilities_list: Vec<String> = abilities
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .collect();

    let (plain_token, token_hash) = ApiToken::generate_token();

    create!(ApiToken {
        user_id: user.id,
        name: token_name,
        token_hash: &token_hash,
        abilities: serde_json::json!(abilities_list),
    })
    .await?;

    console.success(format!(
        "Created API token `{token_name}` for {} (save this token, it will not be shown again).",
        user.email
    ));
    console.line(&plain_token);

    Ok(0)
}
