use laravel::auth::policy;
use laravel::crypt::Encrypted;
use laravel::model::{BelongsTo, model};
use laravel::time::Timestamp;
use platform::utils::backup::database::{ENCRYPTED_SUFFIX, S3Destination};

use crate::models::{User, can_use};

#[model]
pub struct Destination {
    pub id: u64,
    pub user_id: u64,
    pub workspace_id: Option<u64>,
    pub name: String,
    #[default]
    pub provider: String,
    pub bucket: String,
    #[default]
    pub region: String,
    pub endpoint: Option<String>,
    pub access_key: String,
    #[serde(skip_serializing)]
    pub secret_access_key: Encrypted<String>,
    /// Whether new backups are encrypted before they leave the server.
    #[default]
    pub encryption_enabled: bool,
    /// Set once and kept after encryption is turned off, so older backups stay readable.
    #[serde(skip_serializing)]
    pub encryption_key: Option<Encrypted<String>>,
    pub last_test_status: Option<String>,
    pub last_tested_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub user: BelongsTo<User>,
}

impl Destination {
    pub fn s3(&self) -> S3Destination {
        S3Destination {
            access_key: self.access_key.clone(),
            secret_key: self.secret_access_key.to_string(),
            bucket: self.bucket.clone(),
            region: self.region.clone(),
            endpoint: self.endpoint.clone().unwrap_or_default(),
            provider: Some(self.provider.clone()),
            passphrase: self.passphrase().map(str::to_string),
        }
    }

    pub fn passphrase(&self) -> Option<&str> {
        self.encryption_key
            .as_ref()
            .map(|key| key.as_str())
            .filter(|key| !key.is_empty())
    }

    /// Ends the key of an object written now.
    pub fn object_suffix(&self) -> &'static str {
        if self.encryption_enabled { ENCRYPTED_SUFFIX } else { "" }
    }

    /// Refuses a key this destination cannot decrypt.
    pub fn readable(&self, object_key: &str) -> Result<(), String> {
        if object_key.ends_with(ENCRYPTED_SUFFIX) && self.passphrase().is_none() {
            return Err("This backup is encrypted and the destination has no encryption key.".to_string());
        }
        Ok(())
    }

    /// Removes this destination's secrets from command output.
    pub fn redact(&self, output: String) -> String {
        [
            self.secret_access_key.as_str(),
            self.access_key.as_str(),
            self.passphrase().unwrap_or_default(),
        ]
        .into_iter()
        .filter(|secret| !secret.is_empty())
        .fold(output, |output, secret| output.replace(secret, "********"))
    }
}

pub struct DestinationPolicy;

#[policy]
impl DestinationPolicy {
    pub fn view(user: &User, destination: &Destination) -> bool {
        can_use(user, destination.user_id, destination.workspace_id)
    }

    pub fn update(user: &User, destination: &Destination) -> bool {
        can_use(user, destination.user_id, destination.workspace_id)
    }

    pub fn delete(user: &User, destination: &Destination) -> bool {
        can_use(user, destination.user_id, destination.workspace_id)
    }
}
