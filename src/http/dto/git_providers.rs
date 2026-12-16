use laravel::time::Timestamp;
use laravel::validation::Sometimes;
use serde::Serialize;

use crate::models::GitProvider;

#[derive(Serialize)]
pub struct GitProviderView {
    pub id: u64,
    pub name: String,
    pub provider_type: String,
    pub url: Option<String>,
    pub configured: bool,
    pub last_test_status: Option<String>,
    pub app_name: Option<String>,
    pub app_id: Option<String>,
    pub installation_id: Option<String>,
    /// Where a manifest-created GitHub App is installed on accounts and repositories.
    pub install_url: Option<String>,
    pub client_id: Option<String>,
    pub account_login: Option<String>,
    pub account_avatar_url: Option<String>,
    pub account_url: Option<String>,
    pub account_type: Option<String>,
    pub username: Option<String>,
    pub workspace: Option<String>,
    pub email: Option<String>,
    pub internal_url: Option<String>,
    pub group_name: Option<String>,
    pub ssh_key_id: Option<u64>,
    /// Names of the secrets that are saved; their values never leave the server.
    pub stored_secrets: Vec<&'static str>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// A managed key a provider can clone with; the private half never leaves the server.
#[derive(Serialize)]
pub struct SshKeyOption {
    pub id: u64,
    pub name: String,
    pub key_type: Option<String>,
    pub fingerprint: Option<String>,
}

#[laravel::input]
pub struct SaveGitProvider {
    /// Blank names default to the provider label, then to the account login.
    #[validate(max_length(120))]
    pub name: Option<String>,
    #[validate(max_length(32))]
    pub provider_type: Option<String>,
    #[validate(max_length(255))]
    pub url: Option<String>,
    #[validate(max_length(16000))]
    pub config_json: Option<String>,
    pub ssh_key_id: Option<u64>,
}

/// A field the request leaves out keeps its value.
#[laravel::input]
pub struct UpdateGitProvider {
    #[validate(required, max_length(120))]
    pub name: Sometimes<String>,
    #[validate(max_length(32))]
    pub provider_type: Option<String>,
    #[validate(max_length(255))]
    pub url: Sometimes<Option<String>>,
    /// Merged into the stored settings.
    #[validate(max_length(16000))]
    pub config_json: Option<String>,
    /// Sending this, even as null, also discards a pasted `ssh_private_key`.
    pub ssh_key_id: Sometimes<Option<u64>>,
}

unique_name_per_user!(
    UpdateGitProvider,
    GitProvider,
    "git_provider",
    "A Git provider with this name already exists."
);

#[laravel::input]
#[validate(authenticated)]
pub struct TestGitProviderInput {
    #[validate(max_length(32))]
    pub provider_type: Option<String>,
    #[validate(max_length(255))]
    pub url: Option<String>,
    #[validate(max_length(16000))]
    pub config_json: Option<String>,
}

#[laravel::query]
pub struct OauthCallbackQuery {
    pub code: Option<String>,
    pub state: Option<String>,
}

#[laravel::query]
pub struct GithubManifestCallbackQuery {
    pub code: Option<String>,
    pub gh: Option<String>,
    pub state: Option<String>,
}

unique_name_per_user!(
    SaveGitProvider,
    GitProvider,
    "git_provider",
    "A Git provider with this name already exists."
);
