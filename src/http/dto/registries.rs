use laravel::validation::Sometimes;

use crate::models::Registry;

#[laravel::input]
pub struct StoreRegistry {
    #[validate(required, max_length(120))]
    pub name: String,
    #[validate(required, max_length(255))]
    pub registry_url: String,
    #[validate(required, max_length(120))]
    pub username: String,
    #[validate(required, max_length(2000))]
    pub password: String,
    pub server_id: Option<u64>,
}

/// A field the request leaves out keeps its value.
#[laravel::input]
pub struct UpdateRegistry {
    #[validate(required, max_length(120))]
    pub name: Sometimes<String>,
    #[validate(required, max_length(255))]
    pub registry_url: Sometimes<String>,
    #[validate(required, max_length(120))]
    pub username: Sometimes<String>,
    /// Empty keeps the stored password, which the form never shows.
    #[validate(max_length(2000))]
    pub password: Option<String>,
    pub server_id: Sometimes<Option<u64>>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct TestRegistryInput {
    /// The saved registry being edited, whose password stands in for a blank one.
    pub id: Option<u64>,
    #[validate(required, max_length(255))]
    pub registry_url: String,
    #[validate(required, max_length(120))]
    pub username: String,
    #[validate(max_length(2000))]
    pub password: Option<String>,
    /// Where to run `docker login`; without one the panel checks the registry over HTTP.
    pub server_id: Option<u64>,
}

unique_name_per_user!(
    StoreRegistry,
    Registry,
    "registry",
    "A registry with this name already exists."
);

unique_name_per_user!(
    UpdateRegistry,
    Registry,
    "registry",
    "A registry with this name already exists."
);
