use laravel::auth::policy;
use laravel::crypt::Encrypted;
use laravel::model::{BelongsTo, HasMany, model};
use laravel::time::Timestamp;

use crate::models::{Server, User, can_use};

#[model]
pub struct Certificate {
    pub id: u64,
    pub user_id: u64,
    pub workspace_id: Option<u64>,
    pub server_id: Option<u64>,
    pub name: String,
    pub certificate_path: String,
    pub certificate_data: String,
    #[serde(skip)]
    pub private_key_encrypted: Encrypted<String>,
    #[default]
    pub auto_renew: bool,
    #[default]
    pub source: String,
    /// Comma separated names a self-signed certificate is generated for.
    pub domains: Option<String>,
    pub expires_at: Option<Timestamp>,
    pub install_status: Option<String>,
    pub install_error: Option<String>,
    pub installed_at: Option<Timestamp>,
    /// Where the files are now, which can differ from `server_id` until the next install.
    pub installed_server_id: Option<u64>,
    /// The `expires_at` already warned about, so each expiry is announced once.
    #[serde(skip)]
    pub expiry_warned_for: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub user: BelongsTo<User>,
    #[belongs_to]
    pub server: BelongsTo<Option<Server>>,
    #[has_many]
    pub renewals: HasMany<CertificateRenewal>,
}

#[model]
pub struct CertificateRenewal {
    pub id: u64,
    pub certificate_id: u64,
    pub user_id: u64,
    pub status: String,
    pub error: Option<String>,
    pub started_at: Timestamp,
    pub finished_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub certificate: BelongsTo<Certificate>,
}

impl Certificate {
    pub fn is_self_signed(&self) -> bool {
        self.source == "self_signed"
    }
}

pub struct CertificatePolicy;

#[policy]
impl CertificatePolicy {
    pub fn view(user: &User, certificate: &Certificate) -> bool {
        can_use(user, certificate.user_id, certificate.workspace_id)
    }

    pub fn update(user: &User, certificate: &Certificate) -> bool {
        can_use(user, certificate.user_id, certificate.workspace_id)
    }

    pub fn delete(user: &User, certificate: &Certificate) -> bool {
        can_use(user, certificate.user_id, certificate.workspace_id)
    }
}
