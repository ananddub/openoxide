//! Typed builder for Traefik file-provider (dynamic) configuration: routers, load balancer
//! services, middlewares and TLS certificates, serialized through the YAML serializer so no value
//! is ever spliced into text.

use super::entrypoint::Entrypoint;
use super::middleware::Middleware;
use super::tls::CertResolver;
use serde_json::{Map, Value, json};

/// How a router terminates TLS.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RouterTls {
    /// TLS with whichever certificate Traefik has loaded for the host.
    Default,
    CertResolver(CertResolver),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DynamicRouter {
    rule: String,
    service: String,
    entrypoints: Vec<Entrypoint>,
    middlewares: Vec<String>,
    tls: Option<RouterTls>,
}

impl DynamicRouter {
    pub fn new(rule: impl ToString, service: impl Into<String>) -> Self {
        Self {
            rule: rule.to_string(),
            service: service.into(),
            entrypoints: Vec::new(),
            middlewares: Vec::new(),
            tls: None,
        }
    }

    pub fn entrypoint(mut self, entrypoint: Entrypoint) -> Self {
        self.entrypoints.push(entrypoint);
        self
    }

    pub fn middleware(mut self, name: impl Into<String>) -> Self {
        self.middlewares.push(name.into());
        self
    }

    pub fn middlewares<I, S>(mut self, names: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.middlewares.extend(names.into_iter().map(Into::into));
        self
    }

    pub fn tls(mut self, tls: RouterTls) -> Self {
        self.tls = Some(tls);
        self
    }

    fn definition(&self) -> Value {
        let mut router = json!({
            "rule": self.rule,
            "service": self.service,
            "entryPoints": self.entrypoints.iter().map(Entrypoint::name).collect::<Vec<_>>(),
        });
        if !self.middlewares.is_empty() {
            router["middlewares"] = json!(self.middlewares);
        }
        if let Some(tls) = &self.tls {
            router["tls"] = match tls {
                RouterTls::Default => json!({}),
                RouterTls::CertResolver(resolver) => json!({ "certResolver": resolver.name() }),
            };
        }
        router
    }
}

#[derive(Debug, Clone, Default)]
pub struct DynamicConfig {
    routers: Map<String, Value>,
    services: Map<String, Value>,
    middlewares: Map<String, Value>,
    certificates: Vec<(String, String)>,
}

impl DynamicConfig {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn router(mut self, name: impl Into<String>, router: DynamicRouter) -> Self {
        self.add_router(name, router);
        self
    }

    pub fn add_router(&mut self, name: impl Into<String>, router: DynamicRouter) {
        self.routers.insert(name.into(), router.definition());
    }

    /// A load balancer service with a single upstream URL.
    pub fn service(mut self, name: impl Into<String>, url: impl Into<String>) -> Self {
        self.add_service(name, url);
        self
    }

    pub fn add_service(&mut self, name: impl Into<String>, url: impl Into<String>) {
        self.services.insert(
            name.into(),
            json!({ "loadBalancer": { "servers": [{ "url": url.into() }] } }),
        );
    }

    /// Registers a middleware under its own name; kinds without a file definition are ignored.
    pub fn middleware(mut self, middleware: &Middleware) -> Self {
        self.add_middleware(middleware);
        self
    }

    pub fn add_middleware(&mut self, middleware: &Middleware) {
        if let Some(definition) = middleware.file_definition() {
            self.middlewares.insert(middleware.reference(), definition);
        }
    }

    /// A certificate/key pair, as paths the Traefik container sees.
    pub fn certificate(mut self, cert_file: impl Into<String>, key_file: impl Into<String>) -> Self {
        self.certificates.push((cert_file.into(), key_file.into()));
        self
    }

    pub fn has_routers(&self) -> bool {
        !self.routers.is_empty()
    }

    /// `None` when there is nothing to route or serve.
    pub fn render(&self) -> Option<String> {
        let mut root = Map::new();
        if !self.routers.is_empty() {
            let mut http = json!({ "routers": self.routers, "services": self.services });
            if !self.middlewares.is_empty() {
                http["middlewares"] = Value::Object(self.middlewares.clone());
            }
            root.insert("http".into(), http);
        }
        if !self.certificates.is_empty() {
            let certificates: Vec<Value> = self
                .certificates
                .iter()
                .map(|(cert, key)| json!({ "certFile": cert, "keyFile": key }))
                .collect();
            root.insert("tls".into(), json!({ "certificates": certificates }));
        }
        if root.is_empty() {
            return None;
        }
        serde_yaml_ng::to_string(&Value::Object(root)).ok()
    }
}

#[cfg(test)]
#[path = "dynamic_test.rs"]
mod tests;
