use std::fmt;

/// A reference to a Traefik entrypoint name, as defined in the static
/// configuration (e.g. `--entrypoints.web.address=:80`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Entrypoint {
    Web,
    WebSecure,
    Custom(String),
}

impl Entrypoint {
    pub fn custom(name: impl Into<String>) -> Self {
        Entrypoint::Custom(name.into())
    }

    pub fn name(&self) -> &str {
        match self {
            Entrypoint::Web => "web",
            Entrypoint::WebSecure => "websecure",
            Entrypoint::Custom(name) => name,
        }
    }
}

impl fmt::Display for Entrypoint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.name())
    }
}

/// The URL scheme of a Traefik redirect.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scheme {
    Http,
    Https,
}

impl Scheme {
    pub fn as_str(self) -> &'static str {
        match self {
            Scheme::Http => "http",
            Scheme::Https => "https",
        }
    }
}

impl fmt::Display for Scheme {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[cfg(test)]
#[path = "entrypoint_test.rs"]
mod tests;
