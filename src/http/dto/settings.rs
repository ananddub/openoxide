use laravel::hash::Password;

use crate::models::User;

#[laravel::input]
#[validate(authenticated)]
pub struct UpdateProfile {
    #[validate(required, max_length(120))]
    pub name: String,
    #[transform(lowercase)]
    #[validate(required, email, max_length(200), unique(User::email, ignore = user))]
    pub email: String,
    pub avatar: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct UpdatePassword {
    #[validate(required, current_password)]
    pub current_password: Password,
    #[validate(required, min_length(8), confirmed)]
    pub password: Password,
}
