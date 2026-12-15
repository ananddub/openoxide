use laravel::validation::Sometimes;

use crate::models::VaultProvider;

#[laravel::input]
pub struct SaveVaultProvider {
    #[validate(required, max_length(120))]
    pub name: String,
    #[validate(max_length(40))]
    pub provider_type: Option<String>,
    #[validate(max_length(255))]
    pub api_url: Option<String>,
    #[validate(max_length(2000))]
    pub auth_token: Option<String>,
    #[validate(max_length(120))]
    pub namespace: Option<String>,
    #[validate(max_length(8000))]
    pub config_json: Option<String>,
}

/// A field the request leaves out keeps its value.
#[laravel::input]
pub struct UpdateVaultProvider {
    #[validate(required, max_length(120))]
    pub name: Sometimes<String>,
    #[validate(max_length(40))]
    pub provider_type: Option<String>,
    #[validate(max_length(255))]
    pub api_url: Sometimes<Option<String>>,
    /// Empty keeps the stored token, which the form never shows.
    #[validate(max_length(2000))]
    pub auth_token: Option<String>,
    #[validate(max_length(120))]
    pub namespace: Sometimes<Option<String>>,
    #[validate(max_length(8000))]
    pub config_json: Sometimes<Option<String>>,
}

unique_name_per_user!(
    UpdateVaultProvider,
    VaultProvider,
    "vault_provider",
    "A vault provider with this name already exists."
);

#[laravel::input]
#[validate(authenticated)]
pub struct TestVaultInput {
    /// The saved provider being edited, whose stored token stands in for a blank one.
    pub id: Option<u64>,
    #[validate(max_length(40))]
    pub provider_type: Option<String>,
    #[validate(max_length(255))]
    pub api_url: Option<String>,
    #[validate(max_length(2000))]
    pub auth_token: Option<String>,
    #[validate(max_length(120))]
    pub namespace: Option<String>,
    #[validate(max_length(8000))]
    pub config_json: Option<String>,
}

unique_name_per_user!(
    SaveVaultProvider,
    VaultProvider,
    "vault_provider",
    "A vault provider with this name already exists."
);
