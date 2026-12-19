pub mod directories;
pub mod new_files;

use laravel::auth::Authenticated;
use laravel::http::sse::{Event, EventStream};
use laravel::http::{Json, StatusCode};
use laravel::inertia::{self, Page, props};
use laravel::model::update;
use laravel::prelude::*;
use os::exec::ExecStreamEvent;
use serde_json::{Value, json};
use tokio::sync::mpsc;

use crate::events::AuditRecorded;
use crate::http::dto::errors::ApiError;
use crate::http::dto::infra::{
    ApplyProxyInput, InfraQuery, TraefikFileContentQuery, TraefikFileInput, UpdateProxyConfigInput,
};
use crate::models::{Certificate, ProxyStatus, Server, ServerPolicy, Service, User, Workspace};
use crate::services::agent::types::{TRAEFIK_CONTAINER_DIR, TRAEFIK_HOST_DIR, render_traefik_config};
use crate::services::proxy::{self, ProxyLifecycle};

pub async fn index(Authenticated(user): Authenticated<User>, Query(query): Query<InfraQuery>) -> laravel::Result<Page> {
    let workspace = Workspace::active(&user).await?;
    let scope = workspace.scope();
    let servers = Server::query()
        .filter(crate::in_workspace!(Server, scope))
        .order_by(Server::id.asc())
        .get()
        .await?;

    let selected = query
        .server
        .and_then(|id| servers.iter().find(|s| s.id == id))
        .or_else(|| servers.first());

    let selected_id = selected.map(|s| s.id);
    let default_config_yml = selected
        .map(|s| {
            render_traefik_config(
                s.proxy_acme_email.as_deref(),
                s.proxy_https_enabled,
                s.proxy_http_redirect,
                s.traefik_swarm_provider(),
            )
        })
        .unwrap_or_else(|| render_traefik_config(None, true, false, false));

    Ok(inertia::render(
        "Infra",
        props! {
            servers => servers,
            selectedServerId => selected_id,
            defaultConfigYml => default_config_yml,
            hostDir => TRAEFIK_HOST_DIR,
            containerDir => TRAEFIK_CONTAINER_DIR,
        },
    ))
}

pub async fn status(
    Authenticated(user): Authenticated<User>,
    mut server: Server,
) -> laravel::Result<(StatusCode, Json<Value>)> {
    user.authorize(ServerPolicy::view, &server).await?;

    match proxy::status(&server).await {
        Ok(report) => {
            let next_status = proxy::map_proxy_status(&report.status);
            update!(server {
                proxy_status: next_status,
                proxy_last_checked_at: Some(laravel::now()),
            })
            .await?;

            Ok((StatusCode::OK, Json(serde_json::to_value(&report)?)))
        }
        Err(error) => Err(failed(error)),
    }
}

pub async fn files(
    Authenticated(user): Authenticated<User>,
    server: Server,
) -> laravel::Result<(StatusCode, Json<Value>)> {
    user.authorize(ServerPolicy::view, &server).await?;

    match proxy::list_files(&server).await {
        Ok(mut files) => {
            let services = Service::query().filter(Service::server_id.eq(server.id)).get().await?;
            let certificates = Certificate::query()
                .filter(Certificate::server_id.eq(server.id))
                .get()
                .await?;
            proxy::label_managed_files(
                &mut files,
                &services.into_iter().map(|s| (s.id, s.name)).collect(),
                &certificates.into_iter().map(|c| (c.id, c.name)).collect(),
            );
            Ok((StatusCode::OK, Json(json!({ "files": files }))))
        }
        Err(error) => Err(failed(error)),
    }
}

pub async fn file_content(
    Authenticated(user): Authenticated<User>,
    server: Server,
    Query(query): Query<TraefikFileContentQuery>,
) -> laravel::Result<(StatusCode, Json<Value>)> {
    user.authorize(ServerPolicy::view, &server).await?;

    match proxy::read_file(&server, &query.path).await {
        Ok(file) => Ok((StatusCode::OK, Json(serde_json::to_value(&file)?))),
        Err(error) => Err(failed(error)),
    }
}

pub async fn update_file_content(
    Authenticated(user): Authenticated<User>,
    server: Server,
    Valid(input): Valid<TraefikFileInput>,
) -> laravel::Result<(StatusCode, Json<Value>)> {
    user.authorize(ServerPolicy::update, &server).await?;

    write_file(&user, server, &input, false).await?;

    Ok((StatusCode::OK, Json(json!({ "ok": true, "path": input.path }))))
}

pub async fn delete_file_content(
    Authenticated(user): Authenticated<User>,
    server: Server,
    Query(query): Query<TraefikFileContentQuery>,
) -> laravel::Result<(StatusCode, Json<Value>)> {
    user.authorize(ServerPolicy::update, &server).await?;

    let path = proxy::delete_file(&server, &query.path).await.map_err(failed)?;
    AuditRecorded::emit(
        &user,
        "infra.traefik_file_deleted",
        "infrastructure",
        "server",
        Some(&server.name),
        None,
    )
    .await;

    Ok((StatusCode::OK, Json(json!({ "ok": true, "path": path }))))
}

async fn write_file(
    user: &User,
    mut server: Server,
    input: &TraefikFileInput,
    create_only: bool,
) -> laravel::Result<()> {
    proxy::write_file(&server, &input.path, &input.content, input.skip_validation, create_only)
        .await
        .map_err(failed)?;

    // `apply` rewrites `traefik.yml` from this column, so editor changes must land there too.
    if input.path.trim_start_matches('/') == "traefik.yml" {
        update!(server {
            proxy_config_yml: Some(input.content.clone()),
        })
        .await?;
    }
    AuditRecorded::emit(
        user,
        "infra.traefik_file_updated",
        "infrastructure",
        "server",
        Some(&server.name),
        None,
    )
    .await;

    Ok(())
}

pub async fn apply(
    Authenticated(user): Authenticated<User>,
    mut server: Server,
    Valid(input): Valid<ApplyProxyInput>,
) -> laravel::Result<Redirect> {
    user.authorize(ServerPolicy::update, &server).await?;

    let email = input.acme_email.clone();
    let custom_yml = match input.config_yml.present() {
        Some(sent) => sent.clone(),
        None => server.proxy_config_yml.clone(),
    };

    update!(server {
        proxy_acme_email: email.as_deref(),
        proxy_https_enabled: input.https_enabled,
        proxy_http_redirect: input.http_redirect,
        proxy_config_yml: custom_yml.as_deref(),
    })
    .await?;

    let note = match proxy::apply(
        &server,
        email.as_deref(),
        input.https_enabled,
        input.http_redirect,
        custom_yml.as_deref(),
    )
    .await
    {
        Ok(_) => {
            update!(server {
                proxy_status: ProxyStatus::Running,
                proxy_last_checked_at: Some(laravel::now()),
            })
            .await?;
            AuditRecorded::emit(
                &user,
                "infra.proxy_applied",
                "infrastructure",
                "server",
                Some(&server.name),
                None,
            )
            .await;
            "Traefik proxy applied and running.".to_string()
        }
        Err(err) => {
            update!(server {
                proxy_status: ProxyStatus::Error,
                proxy_last_checked_at: Some(laravel::now()),
            })
            .await?;
            format!("Traefik apply failed: {err}")
        }
    };

    Ok(redirect!(index)
        .with_query([("server", server.id)])
        .with("status", note))
}

pub async fn update_config(
    Authenticated(user): Authenticated<User>,
    mut server: Server,
    Valid(input): Valid<UpdateProxyConfigInput>,
) -> laravel::Result<Redirect> {
    user.authorize(ServerPolicy::update, &server).await?;

    let email = match input.acme_email.present() {
        Some(sent) => sent.clone(),
        None => server.proxy_acme_email.clone(),
    };
    let custom_yml = match input.config_yml.present() {
        Some(sent) => sent.clone(),
        None => server.proxy_config_yml.clone(),
    };
    let https_enabled = input
        .https_enabled
        .present()
        .copied()
        .unwrap_or(server.proxy_https_enabled);
    let http_redirect = input
        .http_redirect
        .present()
        .copied()
        .unwrap_or(server.proxy_http_redirect);

    update!(server {
        proxy_acme_email: email.as_deref(),
        proxy_https_enabled: https_enabled,
        proxy_http_redirect: http_redirect,
        proxy_config_yml: custom_yml.as_deref(),
    })
    .await?;

    AuditRecorded::emit(
        &user,
        "infra.proxy_config_updated",
        "infrastructure",
        "server",
        Some(&server.name),
        None,
    )
    .await;

    Ok(redirect!(index)
        .with_query([("server", server.id)])
        .with("status", "Traefik configuration saved."))
}

pub async fn start(Authenticated(user): Authenticated<User>, server: Server) -> laravel::Result<Redirect> {
    run_lifecycle(
        user,
        server,
        ProxyLifecycle::Start,
        "infra.proxy_started",
        "Traefik started.",
    )
    .await
}

pub async fn stop(Authenticated(user): Authenticated<User>, server: Server) -> laravel::Result<Redirect> {
    run_lifecycle(
        user,
        server,
        ProxyLifecycle::Stop,
        "infra.proxy_stopped",
        "Traefik stopped.",
    )
    .await
}

pub async fn restart(Authenticated(user): Authenticated<User>, server: Server) -> laravel::Result<Redirect> {
    run_lifecycle(
        user,
        server,
        ProxyLifecycle::Restart,
        "infra.proxy_restarted",
        "Traefik restarted.",
    )
    .await
}

pub async fn logs(Authenticated(user): Authenticated<User>, server: Server) -> laravel::Result<EventStream> {
    user.authorize(ServerPolicy::view, &server).await?;

    Ok(EventStream::channel(async move |sender| {
        let (tx, mut rx) = mpsc::channel(64);
        let handle = laravel::task::spawn(async move { proxy::stream_logs(&server, 200, tx).await });

        while let Some(event) = rx.recv().await {
            let text = match event {
                ExecStreamEvent::Stdout(bytes) | ExecStreamEvent::Stderr(bytes) => {
                    String::from_utf8_lossy(&bytes).into_owned()
                }
            };
            if sender
                .send(Event::new("output", Json(json!({ "text": text }))))
                .await
                .is_err()
            {
                return Ok(());
            }
        }

        let (status, exit_code) = match handle.await {
            Ok(Ok(())) => ("succeeded", 0),
            Ok(Err(error)) => {
                let _ = sender
                    .send(Event::new("output", Json(json!({ "text": format!("{error}\n") }))))
                    .await;
                ("failed", 1)
            }
            Err(_) => ("failed", 1),
        };
        let _ = sender
            .send(Event::new(
                "done",
                Json(json!({ "status": status, "exit_code": exit_code })),
            ))
            .await;
        Ok(())
    }))
}

async fn run_lifecycle(
    user: User,
    mut server: Server,
    action: ProxyLifecycle,
    audit_action: &str,
    ok_msg: &str,
) -> laravel::Result<Redirect> {
    user.authorize(ServerPolicy::update, &server).await?;

    let note = match proxy::lifecycle(&server, action).await {
        Ok(_) => {
            update!(server {
                proxy_status: action.resulting_status(),
                proxy_last_checked_at: Some(laravel::now()),
            })
            .await?;
            AuditRecorded::emit(
                &user,
                audit_action,
                "infrastructure",
                "server",
                Some(&server.name),
                None,
            )
            .await;
            ok_msg.to_string()
        }
        Err(err) => format!("Traefik {} failed: {err}", action.as_str()),
    };

    Ok(redirect!(index)
        .with_query([("server", server.id)])
        .with("status", note))
}

// 422 because these mix bad input with host failures, and `useHttp` only surfaces messages for 422...
fn failed(error: String) -> laravel::Error {
    ApiError::response(StatusCode::UNPROCESSABLE_ENTITY, "proxy_failed", error)
}
