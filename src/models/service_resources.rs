use laravel::auth::policy;
use laravel::model::{BelongsTo, model};
use laravel::time::Timestamp;

use crate::models::{Destination, ScheduleStatus, Service, User};

#[model]
pub struct ServiceDomain {
    pub id: u64,
    pub service_id: u64,
    pub host: String,
    #[default]
    pub path: String,
    #[default]
    pub port: i32,
    #[default]
    pub https: bool,
    #[default]
    pub certificate_type: String,
    #[default]
    pub strip_path: bool,
    pub internal_path: Option<String>,
    pub custom_cert_resolver: Option<String>,
    pub custom_entrypoint: Option<String>,
    /// Comma-separated Traefik middleware references.
    pub middlewares: Option<String>,
    pub service_name: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub service: BelongsTo<Service>,
}

pub struct ServiceDomainPolicy;

#[policy]
impl ServiceDomainPolicy {
    pub fn view(user: &User, domain: &ServiceDomain) -> bool {
        domain
            .service
            .try_loaded()
            .and_then(|s| s.project.try_loaded())
            .is_some_and(|p| p.user_id == user.id)
    }

    pub fn update(user: &User, domain: &ServiceDomain) -> bool {
        Self::view(user, domain)
    }

    pub fn delete(user: &User, domain: &ServiceDomain) -> bool {
        Self::view(user, domain)
    }
}

#[model]
pub struct ServicePort {
    pub id: u64,
    pub service_id: u64,
    pub published_port: i32,
    pub target_port: i32,
    #[default]
    pub protocol: String,
    #[default]
    pub publish_mode: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub service: BelongsTo<Service>,
}

pub struct ServicePortPolicy;

#[policy]
impl ServicePortPolicy {
    pub fn delete(user: &User, port: &ServicePort) -> bool {
        port.service
            .try_loaded()
            .and_then(|s| s.project.try_loaded())
            .is_some_and(|p| p.user_id == user.id)
    }
}

#[model]
pub struct ServiceMount {
    pub id: u64,
    pub service_id: u64,
    #[default]
    pub mount_type: String,
    pub source: String,
    pub target: String,
    pub content: Option<String>,
    #[default]
    pub read_only: bool,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub service: BelongsTo<Service>,
}

pub struct ServiceMountPolicy;

#[policy]
impl ServiceMountPolicy {
    pub fn update(user: &User, mount: &ServiceMount) -> bool {
        mount
            .service
            .try_loaded()
            .and_then(|s| s.project.try_loaded())
            .is_some_and(|p| p.user_id == user.id)
    }

    pub fn delete(user: &User, mount: &ServiceMount) -> bool {
        Self::update(user, mount)
    }
}

#[model]
pub struct ServiceRedirect {
    pub id: u64,
    pub service_id: u64,
    pub regex: String,
    pub replacement: String,
    #[default]
    pub permanent: bool,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub service: BelongsTo<Service>,
}

pub struct ServiceRedirectPolicy;

#[policy]
impl ServiceRedirectPolicy {
    pub fn update(user: &User, redirect: &ServiceRedirect) -> bool {
        redirect
            .service
            .try_loaded()
            .and_then(|s| s.project.try_loaded())
            .is_some_and(|p| p.user_id == user.id)
    }

    pub fn delete(user: &User, redirect: &ServiceRedirect) -> bool {
        Self::update(user, redirect)
    }
}

/// An HTTP basic auth user the proxy asks for on every domain of the service.
#[model(table = "service_securities")]
pub struct ServiceSecurity {
    pub id: u64,
    pub service_id: u64,
    pub username: String,
    /// bcrypt, which is what the proxy verifies.
    #[serde(skip)]
    pub password_hash: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub service: BelongsTo<Service>,
}

#[model]
pub struct ServiceBackup {
    pub id: u64,
    pub service_id: u64,
    pub destination_id: Option<u64>,
    pub name: String,
    pub volume_name: String,
    pub prefix: Option<String>,
    #[default]
    pub cron_expression: String,
    /// Zero keeps every backup.
    #[default]
    pub keep_latest: i32,
    /// Stops the containers using a named volume while it is copied. A database directory is
    /// always copied stopped.
    #[default]
    pub turn_off: bool,
    #[default]
    pub enabled: bool,
    pub last_status: Option<ScheduleStatus>,
    pub last_run_at: Option<Timestamp>,
    /// Identifies the queued or running operation, so a superseded job records nothing.
    #[serde(skip)]
    pub run_id: Option<String>,
    pub last_output: Option<String>,
    /// Object written by the last successful backup; what a restore reads.
    pub last_object_key: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub service: BelongsTo<Service>,
    #[belongs_to]
    pub destination: BelongsTo<Option<Destination>>,
}

pub struct ServiceBackupPolicy;

#[policy]
impl ServiceBackupPolicy {
    pub fn update(user: &User, backup: &ServiceBackup) -> bool {
        backup
            .service
            .try_loaded()
            .and_then(|s| s.project.try_loaded())
            .is_some_and(|p| p.user_id == user.id)
    }

    pub fn delete(user: &User, backup: &ServiceBackup) -> bool {
        Self::update(user, backup)
    }
}
