use laravel::console::{Console, command};
use laravel::model::update;
use laravel::str;

use crate::models::User;

/// Set a new random password for an account, for panels that cannot send reset emails.
#[command("user:reset-password")]
pub async fn reset_password(
    /// The account's email address.
    #[arg(long)]
    email: String,
    console: &mut Console,
) -> laravel::Result<u8> {
    let Some(mut user) = User::query()
        .filter(User::email.eq(email.trim().to_lowercase()))
        .first()
        .await?
    else {
        console.error("No account has that email address.");
        return Ok(1);
    };

    let password = str::password(20);
    update!(user {
        password: password.as_str()
    })
    .await?;
    console.info(&format!("New password for {}: {password}", user.email));
    Ok(0)
}
