use serde::Serialize;

use crate::models::ApiToken;

#[laravel::input]
#[validate(authenticated)]
pub struct StoreApiToken {
    #[validate(required, max_length(80))]
    pub name: String,
}

/// The only response that ever carries the plaintext token.
#[derive(Serialize)]
pub struct IssuedApiToken {
    pub token: String,
    pub record: ApiToken,
}
