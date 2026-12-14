//! Turns a service's domains into a Traefik file-provider config, so a domain change applies without
//! recreating containers.

use std::time::Duration;

use builder::utils::builder::shared::traefik::to_punycode;
use os::exec::ExecError;
use platform::utils::traefik::rule::Rule;
use serde_json::{Map, Value, json};

use crate::models::{Server, Service, ServiceDomain, ServiceKind, ServiceRedirect, ServiceSecurity};
use crate::services::agent::types::TRAEFIK_NETWORK;
use crate::services::deploy::{compose_plan, container_name, stack_containers};
use crate::services::proxy;
use crate::services::server_executor::ServerExecutor;

const TIMEOUT: Duration = Duration::from_secs(60);

pub fn config_file(service_id: u64) -> String {
    format!("{}.yml", container_name(service_id))
}

pub fn valid_host(host: &str) -> bool {
    !host.is_empty()
        && host
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '.' | '-' | '_'))
}

pub fn valid_path(path: &str) -> bool {
    path.starts_with('/') && !path.contains(['`', '"', '\'']) && !path.chars().any(char::is_whitespace)
}

/// An entrypoint, cert resolver or middleware reference such as `auth@file`.
pub fn valid_reference(name: &str) -> bool {
    !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || "-_.@".contains(c))
}

/// The path to add in front of a request: repeated and trailing slashes are dropped, and `None`
/// means only the root is left.
pub fn internal_prefix(path: &str) -> Option<String> {
    let segments: Vec<&str> = path
        .trim()
        .split('/')
        .filter(|segment| !segment.is_empty() && *segment != ".")
        .collect();
    (!segments.is_empty()).then(|| format!("/{}", segments.join("/")))
}

/// Redirect and basic auth middlewares, which apply to every domain of a service.
#[derive(Default)]
pub struct Access<'a> {
    pub redirects: &'a [ServiceRedirect],
    pub users: &'a [ServiceSecurity],
}

impl Access<'_> {
    fn middlewares(&self, service_id: u64) -> Vec<(String, Value)> {
        let prefix = container_name(service_id);
        let auth = (!self.users.is_empty()).then(|| {
            let users: Vec<String> = self
                .users
                .iter()
                .map(|user| format!("{}:{}", user.username, user.password_hash))
                .collect();
            (format!("{prefix}-auth"), json!({ "basicAuth": { "users": users } }))
        });
        let redirects = self.redirects.iter().map(|redirect| {
            (
                format!("{prefix}-redirect-{}", redirect.id),
                json!({ "redirectRegex": {
                    "regex": redirect.regex,
                    "replacement": redirect.replacement,
                    "permanent": redirect.permanent,
                } }),
            )
        });
        auth.into_iter().chain(redirects).collect()
    }
}

/// The file for the domains paired with the container each one reaches. Domains whose host or path
/// cannot be written into a rule are left out; `None` when nothing remains.
pub fn render(service_id: u64, routes: &[(&ServiceDomain, String)], access: &Access<'_>) -> Option<String> {
    let (mut routers, mut services, mut middlewares) = (Map::new(), Map::new(), Map::new());

    for (domain, upstream) in routes {
        let path = match domain.path.trim() {
            "" => "/",
            path => path,
        };
        if !valid_host(&domain.host) || !valid_path(path) {
            continue;
        }
        let name = format!("{}-{}", container_name(service_id), domain.id);
        let mut rule = Rule::host(to_punycode(&domain.host));
        if path != "/" {
            rule = rule.and(Rule::path_prefix(path));
        }

        let mut chain: Vec<String> = Vec::new();
        for (middleware, definition) in access.middlewares(service_id) {
            chain.push(middleware.clone());
            middlewares.insert(middleware, definition);
        }
        let entrypoint = domain.custom_entrypoint.as_deref().filter(|name| !name.is_empty());
        let mut router = json!({
            "rule": rule.to_string(),
            "service": name,
            "entryPoints": [entrypoint.unwrap_or(if domain.https { "websecure" } else { "web" })],
        });
        if domain.strip_path && path != "/" {
            let strip = format!("{name}-strip");
            middlewares.insert(strip.clone(), json!({ "stripPrefix": { "prefixes": [path] } }));
            chain.push(strip);
        }
        if let Some(internal) = domain.internal_path.as_deref().and_then(internal_prefix)
            && valid_path(&internal)
        {
            let prefix = format!("{name}-prefix");
            middlewares.insert(prefix.clone(), json!({ "addPrefix": { "prefix": internal } }));
            chain.push(prefix);
        }
        let custom = domain.middlewares.as_deref().unwrap_or_default();
        chain.extend(custom.split(',').filter(|name| !name.is_empty()).map(str::to_string));
        if !chain.is_empty() {
            router["middlewares"] = json!(chain);
        }
        if domain.https {
            router["tls"] = match domain.certificate_type.to_ascii_lowercase().as_str() {
                "letsencrypt" => json!({ "certResolver": "letsencrypt" }),
                "custom" => match domain.custom_cert_resolver.as_deref() {
                    Some(resolver) if !resolver.is_empty() => json!({ "certResolver": resolver }),
                    _ => json!({}),
                },
                _ => json!({}),
            };
        }
        // A custom entrypoint is the only one the domain listens on, so there is nothing to redirect.
        if domain.https && entrypoint.is_none() {
            let redirect = format!("{name}-https");
            middlewares.insert(redirect.clone(), json!({ "redirectScheme": { "scheme": "https" } }));
            routers.insert(
                redirect.clone(),
                json!({
                    "rule": rule.to_string(),
                    "service": name,
                    "entryPoints": ["web"],
                    "middlewares": [redirect],
                }),
            );
        }
        routers.insert(name.clone(), router);
        services.insert(
            name,
            json!({ "loadBalancer": { "servers": [{ "url": format!("http://{upstream}:{}", domain.port) }] } }),
        );
    }

    if routers.is_empty() {
        return None;
    }
    let mut http = json!({ "routers": routers, "services": services });
    if !middlewares.is_empty() {
        http["middlewares"] = Value::Object(middlewares);
    }
    serde_yaml_ng::to_string(&json!({ "http": http })).ok()
}

/// Joins a container to the proxy network, which it may already be on.
async fn connect(executor: &ServerExecutor, container: &str) -> Result<(), String> {
    let docker = executor.docker(TIMEOUT);
    match docker.networks().connect(TRAEFIK_NETWORK, container).run().await {
        Ok(_) => Ok(()),
        Err(ExecError::CommandFailed { stderr, .. }) if stderr.contains("already exists") => Ok(()),
        Err(error) => Err(error.to_string()),
    }
}

/// Pairs each domain with the container it reaches, connecting that container to the proxy network.
async fn upstreams<'a>(
    service: &Service,
    executor: &ServerExecutor,
    domains: &'a [ServiceDomain],
    notes: &mut Vec<String>,
) -> Result<Vec<(&'a ServiceDomain, String)>, String> {
    if service.kind != ServiceKind::Compose {
        let name = container_name(service.id);
        // Not deployed yet is fine: the deployment creates the container on the network.
        if let Err(error) = connect(executor, &name).await {
            notes.push(format!("{name} is not on the proxy network yet: {error}"));
        }
        return Ok(domains.iter().map(|domain| (domain, name.clone())).collect());
    }

    let stack = compose_plan(service, "")?;
    if stack.stack {
        let docker = executor.docker(TIMEOUT);
        let mut routes = Vec::new();
        for domain in domains {
            let wanted = domain
                .service_name
                .as_deref()
                .map(str::trim)
                .filter(|name| !name.is_empty());
            let found = stack_containers(&docker, &stack.project, wanted)
                .await
                .map_err(|error| format!("docker ps failed: {error}"))?;
            let Some(container) = found.into_iter().next() else {
                notes.push(format!(
                    "{} is not routed yet: no task of its service is running on this server",
                    domain.host
                ));
                continue;
            };
            connect(executor, &container).await?;
            routes.push((domain, container));
        }
        return Ok(routes);
    }
    let containers = executor
        .docker(TIMEOUT)
        .compose()
        .ps()
        .project(stack.project)
        .file(stack.file)
        .env_file(stack.env_path)
        .list()
        .await
        .map_err(|error| format!("docker compose ps failed: {error}"))?;

    let mut routes = Vec::new();
    for domain in domains {
        let wanted = domain
            .service_name
            .as_deref()
            .map(str::trim)
            .filter(|name| !name.is_empty());
        let found = match wanted {
            Some(wanted) => containers.iter().find(|container| container.service == wanted),
            None => containers.first().filter(|_| containers.len() == 1),
        };
        let Some(container) = found else {
            let available: Vec<&str> = containers.iter().map(|c| c.service.as_str()).collect();
            notes.push(format!(
                "{} is not routed: set its compose service to one of {available:?}",
                domain.host
            ));
            continue;
        };
        connect(executor, &container.name).await?;
        routes.push((domain, container.name.clone()));
    }
    Ok(routes)
}

/// Warnings about settings the server's proxy cannot honour.
fn proxy_notes(server: &Server, domains: &[ServiceDomain]) -> Vec<String> {
    let mut notes = Vec::new();
    if !server.proxy_https_enabled && domains.iter().any(|domain| domain.https) {
        notes.push("HTTPS is disabled on this server's proxy, so HTTPS domains will not respond.".to_string());
    }
    let wants_acme = domains
        .iter()
        .any(|domain| domain.https && domain.certificate_type.eq_ignore_ascii_case("letsencrypt"));
    if wants_acme
        && server
            .proxy_acme_email
            .as_deref()
            .is_none_or(|email| email.trim().is_empty())
    {
        notes.push("Set an ACME email on the server's proxy to issue Let's Encrypt certificates.".to_string());
    }
    notes
}

/// Brings the proxy in line with the service's domains and returns what the user should know.
pub async fn sync(service: &Service, executor: &ServerExecutor) -> Result<Vec<String>, String> {
    let domains = ServiceDomain::query()
        .filter(ServiceDomain::service_id.eq(service.id))
        .order_by(ServiceDomain::id.asc())
        .get()
        .await
        .map_err(|error| error.to_string())?;
    let file = config_file(service.id);
    if domains.is_empty() {
        proxy::remove_dynamic(executor, &file).await?;
        return Ok(Vec::new());
    }

    let server = Server::find_or_fail(service.server_id.unwrap_or_default())
        .await
        .map_err(|error| error.to_string())?;
    let mut notes = proxy_notes(&server, &domains);
    proxy::ensure(&server).await?;
    let routes = upstreams(service, executor, &domains, &mut notes).await?;
    // Compose stacks have no redirect or basic auth settings.
    let (redirects, users) = match service.kind {
        ServiceKind::App => (
            ServiceRedirect::query()
                .filter(ServiceRedirect::service_id.eq(service.id))
                .order_by(ServiceRedirect::id.asc())
                .get()
                .await
                .map_err(|error| error.to_string())?,
            ServiceSecurity::query()
                .filter(ServiceSecurity::service_id.eq(service.id))
                .order_by(ServiceSecurity::id.asc())
                .get()
                .await
                .map_err(|error| error.to_string())?,
        ),
        _ => Default::default(),
    };
    let access = Access {
        redirects: &redirects,
        users: &users,
    };
    match render(service.id, &routes, &access) {
        Some(config) => {
            proxy::write_dynamic(executor, &file, &config).await?;
            let hosts: Vec<&str> = routes.iter().map(|(domain, _)| domain.host.as_str()).collect();
            notes.push(format!("Routing {} through the proxy", hosts.join(", ")));
        }
        None => proxy::remove_dynamic(executor, &file).await?,
    }
    Ok(notes)
}
