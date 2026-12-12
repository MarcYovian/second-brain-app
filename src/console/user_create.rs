use laravel::console::{Console, command};
use laravel::hash;
use laravel::model::create;

use crate::models::User;

/// Create a new user account with a bcrypt-hashed password.
#[command("user:create")]
pub async fn user_create(
    /// Email address for the user.
    #[arg(long)]
    email: String,
    /// Display name for the user.
    #[arg(long)]
    name: String,
    /// Plaintext password to hash with bcrypt.
    #[arg(long)]
    password: String,
    console: &mut Console,
) -> laravel::Result<u8> {
    let normalized_email = email.trim().to_lowercase();
    if normalized_email.is_empty() {
        console.error("Email must not be empty.");
        return Ok(1);
    }
    if name.trim().is_empty() {
        console.error("Name must not be empty.");
        return Ok(1);
    }

    if User::first_where(User::email.eq(&normalized_email)).await?.is_some() {
        console.error(format!("User with email `{normalized_email}` already exists."));
        return Ok(1);
    }

    let password_hash = hash::make(&password).await?;

    let user = create!(User {
        name: name.trim(),
        email: &normalized_email,
        email_verified_at: laravel::now(),
        password: password_hash,
    })
    .await?;

    console.success(format!("Created user #{} ({}).", user.id, user.email));
    Ok(0)
}
