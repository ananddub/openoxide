use laravel::time::Timestamp;
use laravel::validation::Sometimes;
use serde::Serialize;

use crate::models::Certificate;

#[laravel::input]
pub struct StoreCertificate {
    #[validate(required, max_length(120))]
    pub name: String,
    #[validate(required, max_length(120))]
    pub certificate_path: String,
    /// `custom` (the default) stores the PEM pair sent; `self_signed` generates one for `domains`.
    pub source: Option<String>,
    #[validate(max_length(1000))]
    pub domains: Option<String>,
    pub certificate_data: Option<String>,
    pub private_key: Option<String>,
    #[serde(default)]
    pub auto_renew: bool,
    pub server_id: Option<u64>,
}

/// A field the request leaves out keeps its value.
#[laravel::input]
pub struct UpdateCertificate {
    #[validate(required, max_length(120))]
    pub name: Sometimes<String>,
    #[validate(max_length(120))]
    pub certificate_path: Option<String>,
    #[validate(required)]
    pub certificate_data: Sometimes<String>,
    pub private_key: Option<String>,
    #[validate(max_length(1000))]
    pub domains: Option<String>,
    pub auto_renew: Sometimes<bool>,
    /// Sent empty, it detaches the server.
    pub server_id: Sometimes<Option<u64>>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct RenewCertificate {
    #[validate(required)]
    pub certificate_data: String,
    #[validate(required)]
    pub private_key: String,
}

#[derive(Serialize)]
pub struct CertificateView {
    pub id: u64,
    pub name: String,
    pub certificate_path: String,
    pub certificate_data: String,
    pub has_private_key: bool,
    pub auto_renew: bool,
    pub server_id: Option<u64>,
    pub source: String,
    pub domains: Option<String>,
    pub expires_at: Option<Timestamp>,
    pub install_status: Option<String>,
    pub install_error: Option<String>,
    pub installed_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[derive(Serialize)]
pub struct CertificateServerOption {
    pub id: u64,
    pub name: String,
    pub host: String,
    pub os_info: Option<String>,
    pub is_local: Option<bool>,
}

unique_name_per_user!(
    StoreCertificate,
    Certificate,
    "certificate",
    "A certificate with this name already exists."
);

unique_name_per_user!(
    UpdateCertificate,
    Certificate,
    "certificate",
    "A certificate with this name already exists."
);
