use laravel::auth::Auth;
use laravel::prelude::*;

use crate::http::handlers::{auth, projects};
use crate::models::User;

pub async fn show(auth: Auth<User>) -> laravel::Result<Redirect> {
    if auth.check().await? {
        Ok(redirect!(projects::index))
    } else {
        Ok(redirect!(auth::show_login))
    }
}
