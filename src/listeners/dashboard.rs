use laravel::event::{Event, listener};
use laravel::model::{Created, Deleted, Updated};

use crate::events::{DashboardInvalidated, DashboardScope};
use crate::models::{
    AuditLog, Certificate, CertificateRenewal, Deployment, Destination, Environment, GitProvider, MailProvider,
    NotificationChannel, Project, Registry, Schedule, Server, Service, ServiceBackup, ServiceDomain, ServiceMount,
    ServicePort, ServiceRedirect, ServiceSecurity, SshKey, Tag, User, VaultProvider,
};

macro_rules! invalidate_on {
    ($model:ty, $write:ident, $listener:ident, |$row:ident| $publish:expr) => {
        #[listener]
        async fn $listener(event: Event<$write<$model>>) {
            let $row = &event.model;
            $publish.await;
        }
    };
}

macro_rules! invalidate_writes {
    ($model:ty, [$($write:ident => $listener:ident),+], |$row:ident| $publish:expr) => {
        $(invalidate_on!($model, $write, $listener, |$row| $publish);)+
    };
}

macro_rules! invalidate_owned {
    ($model:ty, $scope:ident, $($write:ident => $listener:ident),+) => {
        invalidate_writes!($model, [$($write => $listener),+], |row|
            DashboardInvalidated::new(row.user_id, DashboardScope::$scope, Some(row.id)).after_commit()
        );
    };
}

invalidate_writes!(Project, [Created => project_created, Deleted => project_deleted], |row| DashboardInvalidated::new(row.user_id, DashboardScope::Projects, Some(row.id)).for_project(row.id).after_commit());
invalidate_owned!(Server, Servers, Created => server_created, Deleted => server_deleted);
invalidate_owned!(Certificate, Certificates, Created => certificate_created, Updated => certificate_updated, Deleted => certificate_deleted);
invalidate_owned!(Tag, Tags, Created => tag_created, Updated => tag_updated, Deleted => tag_deleted);
invalidate_owned!(SshKey, SshKeys, Created => ssh_key_created, Updated => ssh_key_updated, Deleted => ssh_key_deleted);
invalidate_owned!(GitProvider, GitProviders, Created => git_provider_created, Updated => git_provider_updated, Deleted => git_provider_deleted);
invalidate_owned!(VaultProvider, VaultProviders, Created => vault_provider_created, Updated => vault_provider_updated, Deleted => vault_provider_deleted);
invalidate_owned!(Registry, Registries, Created => registry_created, Updated => registry_updated, Deleted => registry_deleted);
invalidate_owned!(NotificationChannel, Notifications, Created => notification_channel_created, Updated => notification_channel_updated, Deleted => notification_channel_deleted);
invalidate_owned!(MailProvider, Settings, Created => mail_provider_created, Updated => mail_provider_updated, Deleted => mail_provider_deleted);
invalidate_writes!(Schedule, [Created => schedule_created, Updated => schedule_updated, Deleted => schedule_deleted], |row| invalidate_schedule(row));
invalidate_owned!(Destination, Backups, Created => destination_created, Updated => destination_updated, Deleted => destination_deleted);
invalidate_writes!(Service, [Created => service_created, Deleted => service_deleted], |row| invalidate_service(row));
invalidate_writes!(Deployment, [Created => deployment_created, Deleted => deployment_deleted], |row| invalidate_service_resource(row.service_id, DashboardScope::Deployments, row.id));
invalidate_writes!(ServiceBackup, [Created => service_backup_created, Updated => service_backup_updated, Deleted => service_backup_deleted], |row| invalidate_service_resource(row.service_id, DashboardScope::Backups, row.id));
invalidate_writes!(ServiceDomain, [Created => service_domain_created, Updated => service_domain_updated, Deleted => service_domain_deleted], |row| invalidate_service_resource(row.service_id, DashboardScope::Services, row.service_id));
invalidate_writes!(ServiceMount, [Created => service_mount_created, Updated => service_mount_updated, Deleted => service_mount_deleted], |row| invalidate_service_resource(row.service_id, DashboardScope::Services, row.service_id));
invalidate_writes!(ServicePort, [Created => service_port_created, Updated => service_port_updated, Deleted => service_port_deleted], |row| invalidate_service_resource(row.service_id, DashboardScope::Services, row.service_id));
invalidate_writes!(ServiceRedirect, [Created => service_redirect_created, Updated => service_redirect_updated, Deleted => service_redirect_deleted], |row| invalidate_service_resource(row.service_id, DashboardScope::Services, row.service_id));
invalidate_writes!(ServiceSecurity, [Created => service_security_created, Updated => service_security_updated, Deleted => service_security_deleted], |row| invalidate_service_resource(row.service_id, DashboardScope::Services, row.service_id));
invalidate_writes!(Environment, [Created => environment_created, Updated => environment_updated, Deleted => environment_deleted], |row| invalidate_project(row.project_id));

#[listener]
async fn certificate_renewal_created(event: Event<Created<CertificateRenewal>>) {
    DashboardInvalidated::new(
        event.model.user_id,
        DashboardScope::Certificates,
        Some(event.model.certificate_id),
    )
    .after_commit()
    .await;
}

#[listener]
async fn audit_log_created(event: Event<Created<AuditLog>>) {
    if let Some(user_id) = event.model.user_id {
        DashboardInvalidated::new(user_id, DashboardScope::AuditLogs, Some(event.model.id))
            .after_commit()
            .await;
    }
}

#[listener]
async fn user_updated(event: Event<Updated<User>>) {
    DashboardInvalidated::new(event.model.id, DashboardScope::Settings, Some(event.model.id))
        .after_commit()
        .await;
}

#[listener]
async fn server_updated(event: Event<Updated<Server>>) {
    if event.changes.columns().any(|column| {
        !matches!(
            column,
            "last_heartbeat_at" | "proxy_last_checked_at" | "swarm_checked_at" | "updated_at"
        )
    }) {
        DashboardInvalidated::new(event.model.user_id, DashboardScope::Servers, Some(event.model.id))
            .after_commit()
            .await;
    }
}

#[listener]
async fn service_updated(event: Event<Updated<Service>>) {
    if event.changes.columns().any(|column| {
        !matches!(
            column,
            "stats_cpu_percent" | "stats_mem_used" | "stats_mem_limit" | "stats_at" | "updated_at"
        )
    }) {
        invalidate_service(&event.model).await;
    }
}

/// A running deployment saves its log many times a second; the page follows that through
/// `deployment.log` deltas, so only other changes (status, timestamps) reload it.
#[listener]
async fn deployment_updated(event: Event<Updated<Deployment>>) {
    if event
        .changes
        .columns()
        .any(|column| !matches!(column, "log_path" | "updated_at"))
    {
        invalidate_service_resource(event.model.service_id, DashboardScope::Deployments, event.model.id).await;
    }
}

async fn invalidate_project(project_id: u64) {
    if let Ok(Some(project)) = Project::find(project_id).await {
        DashboardInvalidated::new(project.user_id, DashboardScope::Projects, Some(project.id))
            .for_project(project.id)
            .after_commit()
            .await;
    }
}

async fn invalidate_service(service: &Service) {
    if let Ok(Some(project)) = Project::find(service.project_id).await {
        DashboardInvalidated::new(project.user_id, DashboardScope::Services, Some(service.id))
            .for_project(project.id)
            .for_service(service.id)
            .after_commit()
            .await;
    }
}

async fn invalidate_service_resource(service_id: u64, scope: DashboardScope, id: u64) {
    if let Ok(Some(service)) = Service::query().with(Service::project).find(service_id).await
        && let Some(project) = service.project.try_loaded()
    {
        DashboardInvalidated::new(project.user_id, scope, Some(id))
            .for_project(project.id)
            .for_service(service.id)
            .after_commit()
            .await;
    }
}

async fn invalidate_schedule(schedule: &Schedule) {
    let mut event = DashboardInvalidated::new(schedule.user_id, DashboardScope::Schedules, Some(schedule.id));
    if let Some(service_id) = schedule.service_id {
        event = event.for_service(service_id);
        if let Ok(Some(service)) = Service::find(service_id).await {
            event = event.for_project(service.project_id);
        }
    }
    event.after_commit().await;
}
