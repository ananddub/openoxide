use laravel::validation::Sometimes;

use crate::models::Destination;

#[laravel::input]
pub struct StoreDestination {
    #[validate(required, max_length(120))]
    pub name: String,
    #[validate(max_length(40))]
    pub provider: Option<String>,
    #[validate(required, max_length(120))]
    pub bucket: String,
    #[validate(max_length(64))]
    pub region: Option<String>,
    #[validate(max_length(255))]
    pub endpoint: Option<String>,
    #[validate(required, max_length(255))]
    pub access_key: String,
    #[validate(required, max_length(500))]
    pub secret_access_key: String,
    pub encryption_enabled: Option<bool>,
    #[validate(required_if(encryption_enabled, true), min_length(16), max_length(255))]
    pub encryption_key: Option<String>,
}

/// A field the request leaves out keeps its value.
#[laravel::input]
pub struct UpdateDestination {
    #[validate(required, max_length(120))]
    pub name: Sometimes<String>,
    #[validate(max_length(40))]
    pub provider: Sometimes<Option<String>>,
    #[validate(required, max_length(120))]
    pub bucket: Sometimes<String>,
    #[validate(max_length(64))]
    pub region: Sometimes<Option<String>>,
    #[validate(max_length(255))]
    pub endpoint: Sometimes<Option<String>>,
    #[validate(required, max_length(255))]
    pub access_key: Sometimes<String>,
    /// Empty keeps the stored secret, which the form never shows.
    #[validate(max_length(500))]
    pub secret_access_key: Option<String>,
    pub encryption_enabled: Sometimes<bool>,
    /// Empty keeps the stored key, which the form never shows. A stored key cannot be replaced.
    #[validate(min_length(16), max_length(255))]
    pub encryption_key: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct TestDestinationInput {
    /// The saved destination being edited, whose secret stands in for a blank one.
    pub id: Option<u64>,
    #[validate(max_length(40))]
    pub provider: Option<String>,
    #[validate(required, max_length(120))]
    pub bucket: String,
    #[validate(max_length(64))]
    pub region: Option<String>,
    #[validate(max_length(255))]
    pub endpoint: Option<String>,
    #[validate(required, max_length(255))]
    pub access_key: String,
    #[validate(max_length(500))]
    pub secret_access_key: Option<String>,
}

unique_name_per_user!(
    StoreDestination,
    Destination,
    "destination",
    "A destination with this name already exists."
);

unique_name_per_user!(
    UpdateDestination,
    Destination,
    "destination",
    "A destination with this name already exists."
);
