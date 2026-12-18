use laravel::auth::Authenticated;
use laravel::hash;
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::validation::invalid;

use crate::actions;
use crate::actions::backups::volume_source;
use crate::events::AuditRecorded;
use crate::http::dto::schedules::SetEnabled;
use crate::http::dto::services::{
    SaveServiceBackup, SaveServiceDomain, SaveServiceMount, SaveServicePort, SaveServiceRedirect, SaveServiceSchedule,
    SaveServiceSecurity, UpdateServiceSecurity,
};
use crate::http::handlers::projects::services as service_handlers;
use crate::jobs::SyncRoutes;
use crate::models::{
    Destination, DestinationPolicy, ProxyStatus, Schedule, SchedulePolicy, Server, Service, ServiceBackup,
    ServiceDomain, ServiceKind, ServiceMount, ServicePolicy, ServicePort, ServiceRedirect, ServiceSecurity, User,
};
use crate::services::deploy::{is_file_name, is_volume_name};
use crate::services::routing::{valid_path, valid_reference};

/// Applies a domain change to the proxy without waiting for the next deployment.
async fn sync_routes(service: &Service) -> laravel::Result<()> {
    if let Some(server_id) = service.server_id {
        SyncRoutes {
            service_id: service.id,
            server_id,
        }
        .dispatch()
        .await?;
    }
    Ok(())
}

async fn load_service_for_update(user: &User, service_id: u64) -> laravel::Result<Service> {
    let service = Service::query().with(Service::project).find_or_fail(service_id).await?;
    user.authorize(ServicePolicy::update, &service).await?;
    Ok(service)
}

fn ensure_belongs_to(schedule: &Schedule, service: &Service) -> laravel::Result<()> {
    if schedule.service_id != Some(service.id) {
        return Err(laravel::abort(404));
    }
    Ok(())
}

struct DomainRouting {
    path: String,
    internal_path: Option<String>,
    strip_path: bool,
    certificate_type: String,
    custom_cert_resolver: Option<String>,
    custom_entrypoint: Option<String>,
    middlewares: Option<String>,
}

/// Two routers with the same rule leave Traefik to pick one, so a new domain could take over a host
/// that another service already serves.
async fn ensure_route_free(service: &Service, host: &str, path: &str, own: Option<u64>) -> laravel::Result<()> {
    let same_path = ServiceDomain::query()
        .filter(ServiceDomain::path.eq(path))
        .get()
        .await?;
    for domain in same_path
        .into_iter()
        .filter(|domain| Some(domain.id) != own && domain.host.eq_ignore_ascii_case(host))
    {
        let owner = Service::find(domain.service_id).await?;
        if owner.is_some_and(|owner| owner.server_id == service.server_id) {
            invalid!(host => "Another domain on this server already routes this host and path.");
        }
    }

    Ok(())
}

fn domain_routing(form: &SaveServiceDomain) -> laravel::Result<DomainRouting> {
    let filled = |value: &Option<String>| {
        value
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string)
    };

    let path = match form.path.trim() {
        "" => "/",
        path => path,
    };
    if !valid_path(path) {
        invalid!(path => "Start the path with / and leave out spaces, quotes and backticks.");
    }
    let internal_path = filled(&form.internal_path).filter(|path| path != "/");
    if internal_path.as_deref().is_some_and(|path| !valid_path(path)) {
        invalid!(internal_path => "Start the internal path with / and leave out spaces, quotes and backticks.");
    }
    if form.strip_path && path == "/" {
        invalid!(strip_path => "Set a path other than / to strip it.");
    }

    let certificate_type = form.certificate_type.to_ascii_lowercase();
    if !matches!(certificate_type.as_str(), "none" | "letsencrypt" | "custom") {
        invalid!(certificate_type => "Unknown certificate type.");
    }
    let custom_cert_resolver = filled(&form.custom_cert_resolver).filter(|_| certificate_type == "custom");
    if form.https && certificate_type == "custom" && custom_cert_resolver.is_none() {
        invalid!(custom_cert_resolver => "Name the resolver from your Traefik configuration.");
    }
    if custom_cert_resolver
        .as_deref()
        .is_some_and(|name| !valid_reference(name))
    {
        invalid!(custom_cert_resolver => "Use letters, numbers, dots, dashes and underscores.");
    }
    let custom_entrypoint = filled(&form.custom_entrypoint);
    if custom_entrypoint.as_deref().is_some_and(|name| !valid_reference(name)) {
        invalid!(custom_entrypoint => "Use letters, numbers, dots, dashes and underscores.");
    }
    let middlewares: Vec<&str> = form
        .middlewares
        .iter()
        .map(|name| name.trim())
        .filter(|name| !name.is_empty())
        .collect();
    if !middlewares.iter().all(|name| valid_reference(name)) {
        invalid!(middlewares => "Use middleware references such as auth@file.");
    }

    Ok(DomainRouting {
        path: path.to_string(),
        internal_path,
        strip_path: form.strip_path,
        certificate_type,
        custom_cert_resolver,
        custom_entrypoint,
        middlewares: (!middlewares.is_empty()).then(|| middlewares.join(",")),
    })
}

pub async fn store_domain(
    Authenticated(user): Authenticated<User>,
    service: Service,
    Valid(form): Valid<SaveServiceDomain>,
) -> laravel::Result<Redirect> {
    let service = load_service_for_update(&user, service.id).await?;
    let host = form.host.as_str();
    let routing = domain_routing(&form)?;
    ensure_route_free(&service, host, &routing.path, None).await?;

    create!(ServiceDomain {
        service_id: service.id,
        host: host,
        path: &routing.path,
        port: form.port.clamp(1, 65535),
        https: form.https,
        certificate_type: &routing.certificate_type,
        strip_path: routing.strip_path,
        internal_path: routing.internal_path.as_deref(),
        custom_cert_resolver: routing.custom_cert_resolver.as_deref(),
        custom_entrypoint: routing.custom_entrypoint.as_deref(),
        middlewares: routing.middlewares.as_deref(),
        service_name: form.service_name.as_deref(),
    })
    .await?;
    sync_routes(&service).await?;

    AuditRecorded::emit(
        &user,
        "service.domain_added",
        "deployments",
        "service",
        Some(&service.name),
        Some(host),
    )
    .await;

    let proxy = match service.server_id {
        Some(id) => Server::find(id).await?.map(|server| server.proxy_status),
        None => None,
    };
    let status = match proxy {
        Some(ProxyStatus::Stopped | ProxyStatus::Error) => {
            "Domain added, but the proxy on this server is not running. Start it under Infra to route traffic."
        }
        _ => "Domain added.",
    };

    Ok(redirect!(service_handlers::show, &service).with("status", status))
}

pub async fn update_domain(
    Authenticated(user): Authenticated<User>,
    domain: ServiceDomain,
    Valid(form): Valid<SaveServiceDomain>,
) -> laravel::Result<Redirect> {
    let mut domain = ServiceDomain::find_or_fail(domain.id).await?;
    let service = load_service_for_update(&user, domain.service_id).await?;
    let service_id = domain.service_id;
    let host = form.host.clone();
    let routing = domain_routing(&form)?;
    ensure_route_free(&service, &host, &routing.path, Some(domain.id)).await?;

    update!(domain {
        host: &host,
        path: &routing.path,
        port: form.port.clamp(1, 65535),
        https: form.https,
        certificate_type: &routing.certificate_type,
        strip_path: routing.strip_path,
        internal_path: routing.internal_path.as_deref(),
        custom_cert_resolver: routing.custom_cert_resolver.as_deref(),
        custom_entrypoint: routing.custom_entrypoint.as_deref(),
        middlewares: routing.middlewares.as_deref(),
        service_name: form.service_name.as_deref(),
    })
    .await?;
    sync_routes(&service).await?;

    AuditRecorded::emit(
        &user,
        "service.domain_updated",
        "deployments",
        "service_domain",
        Some(&host),
        None,
    )
    .await;

    Ok(redirect!(service_handlers::show, service_id).with("status", "Domain updated."))
}

pub async fn destroy_domain(
    Authenticated(user): Authenticated<User>,
    domain: ServiceDomain,
) -> laravel::Result<Redirect> {
    let domain = ServiceDomain::find_or_fail(domain.id).await?;
    let service = load_service_for_update(&user, domain.service_id).await?;
    let service_id = domain.service_id;
    let host = domain.host.clone();
    domain.delete().await?;
    sync_routes(&service).await?;

    AuditRecorded::emit(
        &user,
        "service.domain_deleted",
        "deployments",
        "service_domain",
        Some(&host),
        None,
    )
    .await;

    Ok(redirect!(service_handlers::show, service_id).with("status", "Domain removed."))
}

fn validate_mount(service: &Service, form: &SaveServiceMount) -> laravel::Result<()> {
    if !matches!(form.mount_type.as_str(), "volume" | "bind" | "file") {
        invalid!(mount_type => "Unknown mount type.");
    }
    if service.kind == ServiceKind::Compose && form.mount_type != "file" {
        invalid!(mount_type => "Declare volumes in the compose file; only config files can be added here.");
    }
    if form.mount_type == "file" && !is_file_name(&form.source) {
        invalid!(source => "Use a plain file name such as app.conf.");
    }
    if form.mount_type == "bind" && !form.source.starts_with('/') {
        invalid!(source => "Host path must be absolute.");
    }
    if form.source.contains(':') {
        invalid!(source => "Source cannot contain a colon.");
    }
    if form.mount_type == "volume" && !is_volume_name(&form.source) {
        invalid!(source => "Use a volume name such as app_data: letters, numbers, dots, dashes and underscores.");
    }
    // A compose file mounts its config files itself, so there is no target to check.
    if service.kind != ServiceKind::Compose && (!form.target.starts_with('/') || form.target.contains(':')) {
        invalid!(target => "Container path must be absolute and contain no colon.");
    }
    Ok(())
}

/// Docker refuses to create a container with two mounts on one path.
async fn ensure_free_target(service: &Service, target: &str, current: Option<u64>) -> laravel::Result<()> {
    if service.kind == ServiceKind::Compose {
        return Ok(());
    }
    let taken = ServiceMount::query()
        .filter(ServiceMount::service_id.eq(service.id) & ServiceMount::target.eq(target))
        .get()
        .await?
        .into_iter()
        .any(|mount| Some(mount.id) != current);
    if taken {
        invalid!(target => "Another mount already uses this container path.");
    }
    Ok(())
}

pub async fn store_security(
    Authenticated(user): Authenticated<User>,
    service: Service,
    Valid(form): Valid<SaveServiceSecurity>,
) -> laravel::Result<Redirect> {
    let service = load_service_for_update(&user, service.id).await?;
    if form.username.contains(':') {
        invalid!(username => "Username cannot contain a colon.");
    }
    let taken = ServiceSecurity::query()
        .filter(ServiceSecurity::service_id.eq(service.id) & ServiceSecurity::username.eq(form.username.as_str()))
        .exists()
        .await?;
    if taken {
        invalid!(username => "This username already exists.");
    }

    let password_hash = hash::make(&form.password).await?;
    create!(ServiceSecurity {
        service_id: service.id,
        username: &form.username,
        password_hash: password_hash.into_string(),
    })
    .await?;
    sync_routes(&service).await?;

    AuditRecorded::emit(
        &user,
        "service.security_added",
        "deployments",
        "service",
        Some(&service.name),
        Some(&form.username),
    )
    .await;

    Ok(redirect!(service_handlers::show, &service).with("status", "Basic auth user added."))
}

pub async fn update_security(
    Authenticated(user): Authenticated<User>,
    security: ServiceSecurity,
    Valid(form): Valid<UpdateServiceSecurity>,
) -> laravel::Result<Redirect> {
    let mut security = ServiceSecurity::find_or_fail(security.id).await?;
    let service = load_service_for_update(&user, security.service_id).await?;
    if form.username.contains(':') {
        invalid!(username => "Username cannot contain a colon.");
    }
    let taken = ServiceSecurity::query()
        .filter(
            ServiceSecurity::service_id.eq(service.id)
                & ServiceSecurity::username.eq(form.username.as_str())
                & ServiceSecurity::id.ne(security.id),
        )
        .exists()
        .await?;
    if taken {
        invalid!(username => "This username already exists.");
    }

    let password_hash = match form.password.as_deref().filter(|password| !password.is_empty()) {
        Some(password) => hash::make(password).await?.into_string(),
        None => security.password_hash.clone(),
    };
    update!(security {
        username: &form.username,
        password_hash: &password_hash,
    })
    .await?;
    sync_routes(&service).await?;

    AuditRecorded::emit(
        &user,
        "service.security_updated",
        "deployments",
        "service",
        Some(&service.name),
        Some(&form.username),
    )
    .await;

    Ok(redirect!(service_handlers::show, &service).with("status", "Basic auth user updated."))
}

pub async fn destroy_security(
    Authenticated(user): Authenticated<User>,
    security: ServiceSecurity,
) -> laravel::Result<Redirect> {
    let security = ServiceSecurity::find_or_fail(security.id).await?;
    let service = load_service_for_update(&user, security.service_id).await?;
    let username = security.username.clone();
    security.delete().await?;
    sync_routes(&service).await?;

    AuditRecorded::emit(
        &user,
        "service.security_deleted",
        "deployments",
        "service",
        Some(&service.name),
        Some(&username),
    )
    .await;

    Ok(redirect!(service_handlers::show, &service).with("status", "Basic auth user removed."))
}

fn validate_port(form: &SaveServicePort) -> laravel::Result<()> {
    if !(1..=65535).contains(&form.published_port) {
        invalid!(published_port => "Published port must be between 1 and 65535.");
    }
    if !matches!(form.protocol.as_str(), "TCP" | "UDP") {
        invalid!(protocol => "Protocol must be TCP or UDP.");
    }
    if !(1..=65535).contains(&form.target_port) {
        invalid!(target_port => "Target port must be between 1 and 65535.");
    }
    Ok(())
}

pub async fn store_port(
    Authenticated(user): Authenticated<User>,
    service: Service,
    Valid(form): Valid<SaveServicePort>,
) -> laravel::Result<Redirect> {
    let service = load_service_for_update(&user, service.id).await?;
    validate_port(&form)?;

    create!(ServicePort {
        service_id: service.id,
        published_port: form.published_port,
        target_port: form.target_port,
        protocol: &form.protocol,
        publish_mode: &form.publish_mode,
    })
    .await?;

    AuditRecorded::emit(
        &user,
        "service.port_added",
        "deployments",
        "service",
        Some(&service.name),
        Some(&format!("{}:{}", form.published_port, form.target_port)),
    )
    .await;

    Ok(redirect!(service_handlers::show, &service).with("status", "Port mapping added."))
}

pub async fn update_port(
    Authenticated(user): Authenticated<User>,
    port: ServicePort,
    Valid(form): Valid<SaveServicePort>,
) -> laravel::Result<Redirect> {
    let mut port = ServicePort::find_or_fail(port.id).await?;
    load_service_for_update(&user, port.service_id).await?;
    validate_port(&form)?;
    let service_id = port.service_id;

    update!(port {
        published_port: form.published_port,
        target_port: form.target_port,
        protocol: &form.protocol,
        publish_mode: &form.publish_mode,
    })
    .await?;

    AuditRecorded::emit(
        &user,
        "service.port_updated",
        "deployments",
        "service_port",
        Some(&format!("{}:{}", form.published_port, form.target_port)),
        None,
    )
    .await;

    Ok(redirect!(service_handlers::show, service_id).with("status", "Port mapping updated."))
}

pub async fn destroy_port(Authenticated(user): Authenticated<User>, port: ServicePort) -> laravel::Result<Redirect> {
    let port = ServicePort::find_or_fail(port.id).await?;
    load_service_for_update(&user, port.service_id).await?;
    let service_id = port.service_id;
    let summary = format!("{}:{}", port.published_port, port.target_port);
    port.delete().await?;

    AuditRecorded::emit(
        &user,
        "service.port_deleted",
        "deployments",
        "service_port",
        Some(&summary),
        None,
    )
    .await;

    Ok(redirect!(service_handlers::show, service_id).with("status", "Port mapping removed."))
}

pub async fn store_mount(
    Authenticated(user): Authenticated<User>,
    service: Service,
    Valid(form): Valid<SaveServiceMount>,
) -> laravel::Result<Redirect> {
    let service = load_service_for_update(&user, service.id).await?;
    validate_mount(&service, &form)?;
    ensure_free_target(&service, &form.target, None).await?;
    let source = form.source.as_str();
    let target = form.target.as_str();

    create!(ServiceMount {
        service_id: service.id,
        mount_type: &form.mount_type,
        source: source,
        target: target,
        content: form.content.as_deref(),
        read_only: form.read_only,
    })
    .await?;

    AuditRecorded::emit(
        &user,
        "service.mount_added",
        "deployments",
        "service",
        Some(&service.name),
        Some(target),
    )
    .await;

    Ok(redirect!(service_handlers::show, &service).with("status", "Volume / mount added."))
}

pub async fn update_mount(
    Authenticated(user): Authenticated<User>,
    mount: ServiceMount,
    Valid(form): Valid<SaveServiceMount>,
) -> laravel::Result<Redirect> {
    let mut mount = ServiceMount::find_or_fail(mount.id).await?;
    let service = load_service_for_update(&user, mount.service_id).await?;
    validate_mount(&service, &form)?;
    ensure_free_target(&service, &form.target, Some(mount.id)).await?;
    let service_id = mount.service_id;
    let target = form.target.clone();

    update!(mount {
        mount_type: &form.mount_type,
        source: &form.source,
        target: &target,
        content: form.content.as_deref(),
        read_only: form.read_only,
    })
    .await?;

    AuditRecorded::emit(
        &user,
        "service.mount_updated",
        "deployments",
        "service_mount",
        Some(&target),
        None,
    )
    .await;

    Ok(redirect!(service_handlers::show, service_id).with("status", "Volume / mount updated."))
}

pub async fn destroy_mount(Authenticated(user): Authenticated<User>, mount: ServiceMount) -> laravel::Result<Redirect> {
    let mount = ServiceMount::find_or_fail(mount.id).await?;
    load_service_for_update(&user, mount.service_id).await?;
    let service_id = mount.service_id;
    let target = mount.target.clone();
    mount.delete().await?;

    AuditRecorded::emit(
        &user,
        "service.mount_deleted",
        "deployments",
        "service_mount",
        Some(&target),
        None,
    )
    .await;

    Ok(redirect!(service_handlers::show, service_id).with("status", "Volume / mount removed."))
}

pub async fn store_redirect(
    Authenticated(user): Authenticated<User>,
    service: Service,
    Valid(form): Valid<SaveServiceRedirect>,
) -> laravel::Result<Redirect> {
    let service = load_service_for_update(&user, service.id).await?;

    create!(ServiceRedirect {
        service_id: service.id,
        regex: &form.regex,
        replacement: &form.replacement,
        permanent: form.permanent,
    })
    .await?;
    sync_routes(&service).await?;

    AuditRecorded::emit(
        &user,
        "service.redirect_added",
        "deployments",
        "service",
        Some(&service.name),
        Some(&form.regex),
    )
    .await;

    Ok(redirect!(service_handlers::show, &service).with("status", "Redirect added."))
}

pub async fn update_redirect(
    Authenticated(user): Authenticated<User>,
    redirect_row: ServiceRedirect,
    Valid(form): Valid<SaveServiceRedirect>,
) -> laravel::Result<Redirect> {
    let mut redirect_row = ServiceRedirect::find_or_fail(redirect_row.id).await?;
    let service = load_service_for_update(&user, redirect_row.service_id).await?;
    let service_id = redirect_row.service_id;
    let regex = form.regex.clone();

    update!(redirect_row {
        regex: &regex,
        replacement: &form.replacement,
        permanent: form.permanent,
    })
    .await?;
    sync_routes(&service).await?;

    AuditRecorded::emit(
        &user,
        "service.redirect_updated",
        "deployments",
        "service_redirect",
        Some(&regex),
        None,
    )
    .await;

    Ok(redirect!(service_handlers::show, service_id).with("status", "Redirect updated."))
}

pub async fn destroy_redirect(
    Authenticated(user): Authenticated<User>,
    redirect_row: ServiceRedirect,
) -> laravel::Result<Redirect> {
    let redirect_row = ServiceRedirect::find_or_fail(redirect_row.id).await?;
    let service = load_service_for_update(&user, redirect_row.service_id).await?;
    let service_id = redirect_row.service_id;
    let regex = redirect_row.regex.clone();
    redirect_row.delete().await?;
    sync_routes(&service).await?;

    AuditRecorded::emit(
        &user,
        "service.redirect_deleted",
        "deployments",
        "service_redirect",
        Some(&regex),
        None,
    )
    .await;

    Ok(redirect!(service_handlers::show, service_id).with("status", "Redirect removed."))
}

/// A rule's columns, with blank choices dropped and only the fields its kind of backup uses kept.
struct BackupFields<'a> {
    volume_name: &'a str,
    compose_service: Option<&'a str>,
    db_type: Option<&'a str>,
    db_user: Option<&'a str>,
    db_password: Option<&'a str>,
}

fn filled(value: &Option<String>) -> Option<&str> {
    value.as_deref().map(str::trim).filter(|value| !value.is_empty())
}

async fn backup_fields<'a>(
    user: &User,
    service: &Service,
    form: &'a SaveServiceBackup,
) -> laravel::Result<BackupFields<'a>> {
    if let Some(dest_id) = form.destination_id {
        let dest = Destination::query().find_or_fail(dest_id).await?;
        user.authorize(DestinationPolicy::view, &dest).await?;
    }
    let Some(compose_service) = filled(&form.compose_service) else {
        let volume_name = form.volume_name.as_deref().unwrap_or_default();
        if volume_source(service.id, volume_name).is_err() {
            invalid!(volume_name => "Use a Docker volume name; host paths cannot be backed up.");
        }
        return Ok(BackupFields {
            volume_name,
            compose_service: None,
            db_type: None,
            db_user: None,
            db_password: None,
        });
    };
    if service.kind != ServiceKind::Compose {
        invalid!(compose_service => "Only a compose stack has services to back up.");
    }
    let db_type = filled(&form.db_type);
    if matches!(db_type, Some("mysql" | "mariadb")) && filled(&form.database_name).is_none() {
        invalid!(database_name => "Enter the name of the database to back up.");
    }

    Ok(BackupFields {
        volume_name: "",
        compose_service: Some(compose_service),
        db_type,
        db_user: filled(&form.db_user),
        db_password: form.db_password.as_deref().filter(|password| !password.is_empty()),
    })
}

pub async fn store_backup(
    Authenticated(user): Authenticated<User>,
    service: Service,
    Valid(form): Valid<SaveServiceBackup>,
) -> laravel::Result<Redirect> {
    let service = load_service_for_update(&user, service.id).await?;
    let fields = backup_fields(&user, &service, &form).await?;

    create!(ServiceBackup {
        service_id: service.id,
        destination_id: form.destination_id,
        name: &form.name,
        volume_name: fields.volume_name,
        prefix: filled(&form.prefix),
        file_name: filled(&form.file_name),
        database_name: filled(&form.database_name),
        compose_service: fields.compose_service,
        db_type: fields.db_type,
        db_user: fields.db_user,
        db_password_encrypted: fields.db_password,
        cron_expression: &form.cron_expression,
        keep_latest: form.keep_latest,
        turn_off: form.turn_off,
        enabled: form.enabled,
    })
    .await?;

    AuditRecorded::emit(
        &user,
        "service.backup_created",
        "deployments",
        "service",
        Some(&service.name),
        Some(&form.name),
    )
    .await;

    Ok(redirect!(service_handlers::show, &service).with("status", "Backup schedule created."))
}

pub async fn update_backup(
    Authenticated(user): Authenticated<User>,
    backup: ServiceBackup,
    Valid(form): Valid<SaveServiceBackup>,
) -> laravel::Result<Redirect> {
    let mut backup = ServiceBackup::find_or_fail(backup.id).await?;
    let service = load_service_for_update(&user, backup.service_id).await?;
    let fields = backup_fields(&user, &service, &form).await?;
    let service_id = backup.service_id;

    update!(backup {
        destination_id: form.destination_id,
        name: &form.name,
        volume_name: fields.volume_name,
        prefix: filled(&form.prefix),
        file_name: filled(&form.file_name),
        database_name: filled(&form.database_name),
        compose_service: fields.compose_service,
        db_type: fields.db_type,
        db_user: fields.db_user,
        cron_expression: &form.cron_expression,
        keep_latest: form.keep_latest,
        turn_off: form.turn_off,
        enabled: form.enabled,
    })
    .await?;
    // A compose rule keeps its stored password when the field is left blank.
    if fields.compose_service.is_none() || fields.db_password.is_some() {
        update!(backup {
            db_password_encrypted: fields.db_password,
        })
        .await?;
    }

    AuditRecorded::emit(
        &user,
        "service.backup_updated",
        "deployments",
        "service_backup",
        Some(&form.name),
        None,
    )
    .await;

    Ok(redirect!(service_handlers::show, service_id).with("status", "Backup schedule updated."))
}

pub async fn update_backup_enabled(
    Authenticated(user): Authenticated<User>,
    backup: ServiceBackup,
    Valid(form): Valid<SetEnabled>,
) -> laravel::Result<Redirect> {
    let mut backup = ServiceBackup::find_or_fail(backup.id).await?;
    load_service_for_update(&user, backup.service_id).await?;
    let service_id = backup.service_id;

    update!(backup { enabled: form.enabled }).await?;

    let status = if form.enabled {
        "Backup enabled."
    } else {
        "Backup paused."
    };
    Ok(redirect!(service_handlers::show, service_id).with("status", status))
}

pub async fn run_backup(Authenticated(user): Authenticated<User>, backup: ServiceBackup) -> laravel::Result<Redirect> {
    let backup = ServiceBackup::find_or_fail(backup.id).await?;
    load_service_for_update(&user, backup.service_id).await?;

    actions::backups::queue_backup(backup.id).await?;

    AuditRecorded::emit(
        &user,
        "service.backup_run",
        "deployments",
        "service_backup",
        Some(&backup.name),
        None,
    )
    .await;

    Ok(redirect!(service_handlers::show, backup.service_id).with("status", "Backup queued."))
}

pub async fn destroy_backup(
    Authenticated(user): Authenticated<User>,
    backup: ServiceBackup,
) -> laravel::Result<Redirect> {
    let backup = ServiceBackup::find_or_fail(backup.id).await?;
    load_service_for_update(&user, backup.service_id).await?;
    let service_id = backup.service_id;
    let backup_name = backup.name.clone();
    let logs = actions::log_cleanup::backup_runs(vec![backup.id]).await?;
    backup.delete().await?;
    actions::log_cleanup::remove(logs).await;

    AuditRecorded::emit(
        &user,
        "service.backup_deleted",
        "deployments",
        "service_backup",
        Some(&backup_name),
        None,
    )
    .await;

    Ok(redirect!(service_handlers::show, service_id).with("status", "Backup schedule removed."))
}

pub async fn store_schedule(
    Authenticated(user): Authenticated<User>,
    service: Service,
    Valid(form): Valid<SaveServiceSchedule>,
) -> laravel::Result<Redirect> {
    let service = load_service_for_update(&user, service.id).await?;
    let name = form.name.as_str();
    let service_name = actions::schedules::container_target(Some(service.id), form.service_name.as_deref())?;
    create!(Schedule {
        user_id: user.id,
        service_id: Some(service.id),
        name: name,
        cron_expression: &form.cron_expression,
        description: form.description.as_deref(),
        timezone: form.timezone.as_deref(),
        command: &form.command,
        service_name: service_name,
        shell_type: form.shell_type.unwrap_or_default(),
        all_replicas: form.all_replicas.unwrap_or_default(),
        enabled: form.enabled,
    })
    .await?;

    AuditRecorded::emit(
        &user,
        "schedule.created",
        "deployments",
        "schedule",
        Some(name),
        Some(&form.cron_expression),
    )
    .await;

    Ok(redirect!(service_handlers::show, &service).with("status", "Cron job created."))
}

pub async fn update_schedule(
    Authenticated(user): Authenticated<User>,
    service: Service,
    mut schedule: Schedule,
    Valid(form): Valid<SaveServiceSchedule>,
) -> laravel::Result<Redirect> {
    let service = load_service_for_update(&user, service.id).await?;
    ensure_belongs_to(&schedule, &service)?;
    user.authorize(SchedulePolicy::update, &schedule).await?;
    let service_name = actions::schedules::container_target(Some(service.id), form.service_name.as_deref())?;

    let shell_type = form.shell_type.unwrap_or(schedule.shell_type);

    update!(schedule {
        name: &form.name,
        cron_expression: &form.cron_expression,
        description: form.description.as_deref(),
        timezone: form.timezone.as_deref(),
        command: &form.command,
        service_name: service_name,
        shell_type: shell_type,
        all_replicas: form.all_replicas.unwrap_or(schedule.all_replicas),
        enabled: form.enabled,
    })
    .await?;

    AuditRecorded::emit(
        &user,
        "schedule.updated",
        "deployments",
        "schedule",
        Some(&form.name),
        Some(&form.cron_expression),
    )
    .await;

    Ok(redirect!(service_handlers::show, &service).with("status", "Cron job updated."))
}

pub async fn update_schedule_enabled(
    Authenticated(user): Authenticated<User>,
    service: Service,
    mut schedule: Schedule,
    Valid(form): Valid<SetEnabled>,
) -> laravel::Result<Redirect> {
    let service = load_service_for_update(&user, service.id).await?;
    ensure_belongs_to(&schedule, &service)?;
    user.authorize(SchedulePolicy::update, &schedule).await?;
    update!(schedule { enabled: form.enabled }).await?;

    let status = if form.enabled {
        "Schedule enabled."
    } else {
        "Schedule paused."
    };
    Ok(redirect!(service_handlers::show, &service).with("status", status))
}

pub async fn run_schedule(
    Authenticated(user): Authenticated<User>,
    service: Service,
    schedule: Schedule,
) -> laravel::Result<Redirect> {
    let service = load_service_for_update(&user, service.id).await?;
    ensure_belongs_to(&schedule, &service)?;
    user.authorize(SchedulePolicy::update, &schedule).await?;

    actions::schedules::queue_run(schedule.id).await?;

    Ok(redirect!(service_handlers::show, &service).with("status", "Cron job queued."))
}

pub async fn destroy_schedule(
    Authenticated(user): Authenticated<User>,
    service: Service,
    schedule: Schedule,
) -> laravel::Result<Redirect> {
    let service = load_service_for_update(&user, service.id).await?;
    ensure_belongs_to(&schedule, &service)?;
    user.authorize(SchedulePolicy::delete, &schedule).await?;
    let name = schedule.name.clone();
    let logs = actions::log_cleanup::schedule_runs(vec![schedule.id]).await?;
    schedule.delete().await?;
    actions::log_cleanup::remove(logs).await;

    AuditRecorded::emit(&user, "schedule.deleted", "deployments", "schedule", Some(&name), None).await;

    Ok(redirect!(service_handlers::show, &service).with("status", "Cron job deleted."))
}
