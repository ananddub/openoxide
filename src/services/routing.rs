//! Turns a service's domains into a Traefik file-provider config, so a domain change applies without
//! recreating containers.

use std::time::Duration;

use builder::utils::builder::shared::traefik::to_punycode;
use os::exec::ExecError;
use platform::utils::traefik::dynamic::{DynamicConfig, DynamicRouter, RouterTls};
use platform::utils::traefik::entrypoint::{Entrypoint, Scheme};
use platform::utils::traefik::middleware::Middleware;
use platform::utils::traefik::rule::Rule;
use platform::utils::traefik::tls::CertResolver;

use crate::models::{
    CertificateType, ProxyMode, Server, Service, ServiceDomain, ServiceKind, ServiceRedirect, ServiceSecurity,
};
use crate::services::agent::types::{SWARM_NETWORK, TRAEFIK_CONTAINER, TRAEFIK_NETWORK};
use crate::services::deploy::{compose_plan, container_name, stack_containers, stack_services};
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
    fn middlewares(&self, service_id: u64) -> Vec<Middleware> {
        let prefix = container_name(service_id);
        let auth = (!self.users.is_empty()).then(|| Middleware::BasicAuth {
            name: format!("{prefix}-auth"),
            users: self
                .users
                .iter()
                .map(|user| (user.username.clone(), user.password_hash.clone()))
                .collect(),
        });
        let redirects = self.redirects.iter().map(|redirect| Middleware::RedirectRegex {
            name: format!("{prefix}-redirect-{}", redirect.id),
            regex: redirect.regex.clone(),
            replacement: redirect.replacement.clone(),
            permanent: redirect.permanent,
        });
        auth.into_iter().chain(redirects).collect()
    }
}

/// The file for the domains paired with the container each one reaches. Domains whose host or path
/// cannot be written into a rule are left out; `None` when nothing remains.
pub fn render(service_id: u64, routes: &[(&ServiceDomain, String)], access: &Access<'_>) -> Option<String> {
    let mut config = DynamicConfig::new();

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
        for middleware in access.middlewares(service_id) {
            chain.push(middleware.reference());
            config.add_middleware(&middleware);
        }
        let entrypoint = domain.custom_entrypoint.as_deref().filter(|name| !name.is_empty());
        let listen = match entrypoint {
            Some(name) => Entrypoint::custom(name),
            None if domain.https => Entrypoint::WebSecure,
            None => Entrypoint::Web,
        };
        let mut router = DynamicRouter::new(&rule, &name).entrypoint(listen);
        if domain.strip_path && path != "/" {
            let strip = Middleware::StripPrefix {
                name: format!("{name}-strip"),
                prefixes: vec![path.to_string()],
            };
            chain.push(strip.reference());
            config.add_middleware(&strip);
        }
        if let Some(internal) = domain.internal_path.as_deref().and_then(internal_prefix)
            && valid_path(&internal)
        {
            let prefix = Middleware::AddPrefix {
                name: format!("{name}-prefix"),
                prefix: internal,
            };
            chain.push(prefix.reference());
            config.add_middleware(&prefix);
        }
        let custom = domain.middlewares.as_deref().unwrap_or_default();
        chain.extend(custom.split(',').filter(|name| !name.is_empty()).map(str::to_string));
        router = router.middlewares(chain);
        if domain.https {
            router = router.tls(match domain.certificate_type {
                CertificateType::LetsEncrypt => RouterTls::CertResolver(CertResolver::LetsEncrypt),
                CertificateType::Custom => match domain.custom_cert_resolver.as_deref() {
                    Some(resolver) if !resolver.is_empty() => {
                        RouterTls::CertResolver(CertResolver::Custom(resolver.into()))
                    }
                    _ => RouterTls::Default,
                },
                CertificateType::None => RouterTls::Default,
            });
        }
        // A custom entrypoint is the only one the domain listens on, so there is nothing to redirect.
        if domain.https && entrypoint.is_none() {
            let redirect = Middleware::RedirectScheme {
                name: format!("{name}-https"),
                scheme: Scheme::Https,
                permanent: false,
            };
            config.add_middleware(&redirect);
            // HTTP-01 validation must reach Traefik's challenge handler over plain HTTP.
            let redirect_rule = rule
                .clone()
                .and(Rule::path_prefix("/.well-known/acme-challenge/").negate());
            config.add_router(
                redirect.reference(),
                DynamicRouter::new(redirect_rule, &name)
                    .entrypoint(Entrypoint::Web)
                    .middleware(redirect.reference()),
            );
        }
        config.add_router(&name, router);
        config.add_service(&name, format!("http://{upstream}:{}", domain.port));
    }

    config.has_routers().then(|| config.render()).flatten()
}

/// Joins a container to `network`, which it may already be on.
async fn connect(executor: &ServerExecutor, network: &str, container: &str) -> Result<(), String> {
    let docker = executor.docker(TIMEOUT);
    match docker.networks().connect(network, container).run().await {
        Ok(_) => Ok(()),
        Err(ExecError::CommandFailed { stderr, .. }) if stderr.contains("already exists") => Ok(()),
        Err(error) => Err(error.to_string()),
    }
}

/// The network standalone containers join so this server's Traefik can reach them: Swarm services
/// cannot join a bridge, so a Traefik that runs as one needs them on the attachable overlay.
fn proxy_network(server: &Server) -> &'static str {
    match server.proxy_runtime() {
        ProxyMode::SwarmService => SWARM_NETWORK,
        ProxyMode::Container => TRAEFIK_NETWORK,
    }
}

/// Whether a Swarm workload can be reached by this server's Traefik. A Traefik service is on the
/// overlay already; a container is attached to it, which the attachable overlay allows.
async fn attach_traefik(server: &Server, executor: &ServerExecutor) -> Result<(), String> {
    if server.proxy_runtime() == ProxyMode::SwarmService {
        return Ok(());
    }
    connect(executor, SWARM_NETWORK, TRAEFIK_CONTAINER).await
}

/// Whether `stack`'s Swarm service joined the shared overlay; without it Traefik cannot resolve its name.
async fn on_swarm_network(executor: &ServerExecutor, service: &str) -> bool {
    let docker = executor.docker(TIMEOUT);
    let (Ok(network), Ok(inspect)) = (
        docker.networks().inspect(SWARM_NETWORK).await,
        docker.services().inspect(service).await,
    ) else {
        return false;
    };
    inspect.spec.task_template["Networks"]
        .as_array()
        .is_some_and(|networks| {
            networks
                .iter()
                .any(|attached| attached["Target"] == network.id.as_str())
        })
}

/// The Swarm DNS name `{stack}_{service}` for a stack service: the one the domain names, or the only one.
async fn stack_upstream(
    executor: &ServerExecutor,
    stack: &str,
    wanted: Option<&str>,
    notes: &mut Vec<String>,
) -> Result<Option<String>, String> {
    let names = stack_services(&executor.docker(TIMEOUT), stack)
        .await
        .map_err(|error| format!("docker stack services failed: {error}"))?;
    let found = match wanted {
        Some(wanted) => names.iter().find(|name| name.as_str() == format!("{stack}_{wanted}")),
        None => names.first().filter(|_| names.len() == 1),
    };
    let Some(found) = found else {
        return Ok(None);
    };
    if !on_swarm_network(executor, found).await {
        notes.push(format!(
            "{found} is not on the {SWARM_NETWORK} network; add it as an external network of that service so Traefik can reach it."
        ));
    }
    Ok(Some(found.clone()))
}

/// Pairs each domain with the container it reaches, connecting that container to the proxy network.
/// Swarm workloads are reached by name on the overlay instead, so nothing is connected for them.
async fn upstreams<'a>(
    service: &Service,
    server: &Server,
    executor: &ServerExecutor,
    domains: &'a [ServiceDomain],
    notes: &mut Vec<String>,
) -> Result<Vec<(&'a ServiceDomain, String)>, String> {
    let network = proxy_network(server);
    if service.kind != ServiceKind::Compose {
        let name = container_name(service.id);
        if service.on_swarm() {
            if let Err(error) = attach_traefik(server, executor).await {
                notes.push(swarm_unreachable_note(&error));
            }
            return Ok(domains.iter().map(|domain| (domain, name.clone())).collect());
        }
        // Not deployed yet is fine: the deployment creates the container on the network.
        if let Err(error) = connect(executor, network, &name).await {
            notes.push(format!("{name} is not on the proxy network yet: {error}"));
        }
        return Ok(domains.iter().map(|domain| (domain, name.clone())).collect());
    }

    let stack = compose_plan(service, "")?;
    if stack.stack {
        let docker = executor.docker(TIMEOUT);
        let swarm_dns = server.swarm_manager();
        if swarm_dns && let Err(error) = attach_traefik(server, executor).await {
            notes.push(swarm_unreachable_note(&error));
        }
        let mut routes = Vec::new();
        for domain in domains {
            let wanted = domain
                .service_name
                .as_deref()
                .map(str::trim)
                .filter(|name| !name.is_empty());
            if swarm_dns && let Some(upstream) = stack_upstream(executor, &stack.project, wanted, notes).await? {
                routes.push((domain, upstream));
                continue;
            }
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
            connect(executor, network, &container).await?;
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
        connect(executor, network, &container.name).await?;
        routes.push((domain, container.name.clone()));
    }
    Ok(routes)
}

fn swarm_unreachable_note(error: &str) -> String {
    format!("Swarm workload but Traefik is not attached to {SWARM_NETWORK}: {error}")
}

/// Warnings about settings the server's proxy cannot honour.
pub fn proxy_notes(server: &Server, domains: &[ServiceDomain]) -> Vec<String> {
    let mut notes = Vec::new();
    if !server.proxy_https_enabled && domains.iter().any(|domain| domain.https) {
        notes.push("HTTPS is disabled on this server's proxy, so HTTPS domains will not respond.".to_string());
    }
    let wants_acme = domains
        .iter()
        .any(|domain| domain.https && domain.certificate_type == CertificateType::LetsEncrypt);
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
    let routes = upstreams(service, &server, executor, &domains, &mut notes).await?;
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
