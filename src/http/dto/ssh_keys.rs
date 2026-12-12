use serde::Serialize;

fn default_key_type() -> String {
    "ed25519".to_string()
}

#[laravel::input]
#[validate(authenticated)]
pub struct GenerateSshKey {
    #[serde(default = "default_key_type")]
    pub key_type: String,
}

#[derive(Serialize)]
pub struct GeneratedKeyPair {
    pub private_key: String,
    pub public_key: String,
}

#[laravel::input]
#[validate(authenticated)]
pub struct StoreSshKey {
    #[validate(required, max_length(120))]
    pub name: String,
    #[serde(default)]
    pub generate: bool,
    pub public_key: Option<String>,
    pub private_key: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct UpdateSshKey {
    #[validate(required, max_length(120))]
    pub name: String,
    pub public_key: Option<String>,
    pub private_key: Option<String>,
}

#[derive(Serialize)]
pub struct SshKeyDetails {
    pub id: u64,
    pub name: String,
    pub public_key: String,
    pub private_key: String,
    pub fingerprint: Option<String>,
}
