//! Typed builder for Traefik's static configuration (`traefik.yml`).
//!
//! The output is byte-stable: installed proxies compare their file against it to detect
//! untouched generated configs, so the layout must not drift. Every interpolated value is
//! emitted as a quoted, escaped YAML scalar.

use super::entrypoint::{Entrypoint, Scheme};
use super::tls::CertResolver;
use std::fmt::{self, Write};

const DOCKER_SOCKET: &str = "unix:///var/run/docker.sock";
const HTTP_PORT: u16 = 80;
const HTTPS_PORT: u16 = 443;

/// Traefik's own log verbosity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogLevel {
    Debug,
    Info,
    Warn,
    Error,
}

impl fmt::Display for LogLevel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            LogLevel::Debug => "DEBUG",
            LogLevel::Info => "INFO",
            LogLevel::Warn => "WARN",
            LogLevel::Error => "ERROR",
        })
    }
}

const ACCESS_LOG_HEADERS: [&str; 5] = ["User-Agent", "Referer", "CF-IPCountry", "X-Forwarded-For", "X-Real-Ip"];

/// Where Traefik writes request logs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AccessLog {
    /// Common log format on stdout.
    Stdout,
    /// JSON lines in a file, keeping only the headers analytics reads.
    JsonFile(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct AcmeResolver {
    resolver: CertResolver,
    email: Option<String>,
    storage: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StaticConfig {
    log_level: LogLevel,
    access_log: AccessLog,
    https: bool,
    redirect_to_https: bool,
    docker_network: String,
    file_directory: String,
    swarm_network: Option<String>,
    acme: Option<AcmeResolver>,
}

impl StaticConfig {
    pub fn new(docker_network: impl Into<String>, file_directory: impl Into<String>) -> Self {
        Self {
            log_level: LogLevel::Info,
            access_log: AccessLog::Stdout,
            https: false,
            redirect_to_https: false,
            docker_network: docker_network.into(),
            file_directory: file_directory.into(),
            swarm_network: None,
            acme: None,
        }
    }

    pub fn log_level(mut self, level: LogLevel) -> Self {
        self.log_level = level;
        self
    }

    pub fn access_log(mut self, access_log: AccessLog) -> Self {
        self.access_log = access_log;
        self
    }

    /// Adds the `websecure` entrypoint.
    pub fn https(mut self, enabled: bool) -> Self {
        self.https = enabled;
        self
    }

    /// Redirects `web` to `websecure`; only written when HTTPS is enabled.
    pub fn redirect_to_https(mut self, enabled: bool) -> Self {
        self.redirect_to_https = enabled;
        self
    }

    /// Adds the Swarm provider on `network`.
    pub fn swarm_provider(mut self, network: impl Into<String>) -> Self {
        self.swarm_network = Some(network.into());
        self
    }

    /// Adds the `letsencrypt` HTTP-01 resolver. Blank emails are left out: Let's Encrypt works
    /// without one, but the resolver must exist or HTTPS domains fall back to the default cert.
    pub fn lets_encrypt(mut self, email: Option<&str>, storage: impl Into<String>) -> Self {
        self.acme = Some(AcmeResolver {
            resolver: CertResolver::LetsEncrypt,
            email: email
                .map(str::trim)
                .filter(|email| !email.is_empty())
                .map(str::to_string),
            storage: storage.into(),
        });
        self
    }

    pub fn render(&self) -> String {
        let mut out = format!("api:\n  dashboard: false\n\nlog:\n  level: {}\n\n", self.log_level);
        match &self.access_log {
            AccessLog::Stdout => out.push_str("accessLog: {}\n"),
            AccessLog::JsonFile(path) => {
                let _ = writeln!(out, "accessLog:\n  filePath: {}", quoted(path));
                out.push_str("  format: json\n  bufferingSize: 100\n  fields:\n    defaultMode: keep\n    headers:\n      defaultMode: drop\n      names:\n");
                for header in ACCESS_LOG_HEADERS {
                    let _ = writeln!(out, "        {header}: keep");
                }
            }
        }

        let _ = write!(
            out,
            "\nentryPoints:\n  {}:\n    address: \":{HTTP_PORT}\"\n",
            Entrypoint::Web
        );
        if self.https && self.redirect_to_https {
            let _ = write!(
                out,
                "    http:\n      redirections:\n        entryPoint:\n          to: {}\n          scheme: {}\n",
                Entrypoint::WebSecure,
                Scheme::Https
            );
        }
        if self.https {
            let _ = write!(out, "  {}:\n    address: \":{HTTPS_PORT}\"\n", Entrypoint::WebSecure);
        }

        let _ = write!(
            out,
            "\nproviders:\n  docker:\n    endpoint: \"{DOCKER_SOCKET}\"\n    exposedByDefault: false\n    network: {}\n  file:\n    directory: {}\n    watch: true\n",
            quoted(&self.docker_network),
            quoted(&self.file_directory),
        );
        if let Some(network) = &self.swarm_network {
            let _ = write!(
                out,
                "  swarm:\n    endpoint: \"{DOCKER_SOCKET}\"\n    exposedByDefault: false\n    network: {}\n    watch: true\n",
                quoted(network)
            );
        }

        if self.https
            && let Some(acme) = &self.acme
        {
            let _ = write!(out, "\ncertificatesResolvers:\n  {}:\n    acme:\n", acme.resolver);
            if let Some(email) = &acme.email {
                let _ = writeln!(out, "      email: {}", quoted(email));
            }
            let _ = write!(
                out,
                "      storage: {}\n      httpChallenge:\n        entryPoint: {}\n",
                quoted(&acme.storage),
                Entrypoint::Web
            );
        }
        out
    }
}

/// A double-quoted YAML scalar.
fn quoted(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for c in value.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
#[path = "static_config_test.rs"]
mod tests;
