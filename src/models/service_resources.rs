use laravel::auth::policy;
use laravel::crypt::Encrypted;
use laravel::model::{BelongsTo, model};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::jobs::BackupOperation;
use crate::models::{Destination, ScheduleStatus, Service, User, can_use};

/// How a domain's HTTPS certificate is obtained.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "lowercase")]
pub enum CertificateType {
    None,
    #[default]
    LetsEncrypt,
    Custom,
}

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
    pub certificate_type: CertificateType,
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
            .is_some_and(|p| can_use(user, p.user_id, p.workspace_id))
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
            .is_some_and(|p| can_use(user, p.user_id, p.workspace_id))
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
            .is_some_and(|p| can_use(user, p.user_id, p.workspace_id))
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
            .is_some_and(|p| can_use(user, p.user_id, p.workspace_id))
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
    /// Start of each new object's name, before its timestamp.
    pub file_name: Option<String>,
    /// The database to dump or restore instead of the service's own.
    pub database_name: Option<String>,
    /// Set on a rule that dumps a database running inside a compose stack.
    pub compose_service: Option<String>,
    pub db_type: Option<String>,
    pub db_user: Option<String>,
    #[serde(skip)]
    pub db_password_encrypted: Option<Encrypted<String>>,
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

/// One queued backup or restore, kept as history after the rule moves on.
#[model]
pub struct ServiceBackupRun {
    pub id: u64,
    pub service_backup_id: u64,
    #[serde(skip)]
    pub run_id: String,
    pub operation: BackupOperation,
    pub status: ScheduleStatus,
    /// Where the object is: the rule's destination, or the one a restore chose.
    pub destination_id: Option<u64>,
    pub object_key: Option<String>,
    pub size_bytes: Option<i64>,
    pub volume_name: Option<String>,
    pub database_name: Option<String>,
    /// Retention has since removed the object.
    #[default]
    pub pruned: bool,
    #[serde(skip)]
    pub log_path: Option<String>,
    pub started_at: Option<Timestamp>,
    pub finished_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

pub struct ServiceBackupPolicy;

#[policy]
impl ServiceBackupPolicy {
    pub fn update(user: &User, backup: &ServiceBackup) -> bool {
        backup
            .service
            .try_loaded()
            .and_then(|s| s.project.try_loaded())
            .is_some_and(|p| can_use(user, p.user_id, p.workspace_id))
    }

    pub fn delete(user: &User, backup: &ServiceBackup) -> bool {
        Self::update(user, backup)
    }
}

impl ServiceBackupRun {
    /// The run output read from its file.
    pub async fn output(&self) -> String {
        crate::services::log_files::read(self.log_path.as_deref()).await
    }
}
