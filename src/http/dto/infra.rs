use laravel::validation::Sometimes;

fn default_true() -> bool {
    true
}

#[laravel::query]
pub struct InfraQuery {
    pub server: Option<u64>,
}

#[laravel::query]
pub struct TraefikFileContentQuery {
    pub path: String,
}

#[laravel::input]
#[validate(authenticated)]
pub struct TraefikFileInput {
    #[validate(min_length(1), max_length(512))]
    pub path: String,
    #[validate(max_length(262144))]
    pub content: String,
    /// For files that use Go templating, which is not valid YAML until Traefik renders it.
    #[serde(default)]
    pub skip_validation: bool,
}

#[laravel::input]
#[validate(authenticated)]
pub struct StoreTraefikDirectoryInput {
    #[validate(min_length(1), max_length(512))]
    pub path: String,
}

#[laravel::input]
#[validate(authenticated)]
pub struct ApplyProxyInput {
    #[validate(max_length(254))]
    pub acme_email: Option<String>,
    #[serde(default = "default_true")]
    pub https_enabled: bool,
    #[serde(default)]
    pub http_redirect: bool,
    /// Left out, the stored `traefik.yml` is kept; sent empty, it is reset to the template.
    #[validate(max_length(65536))]
    pub config_yml: Sometimes<Option<String>>,
}

/// A field the request leaves out keeps its value.
#[laravel::input]
#[validate(authenticated)]
pub struct UpdateProxyConfigInput {
    #[validate(max_length(254))]
    pub acme_email: Sometimes<Option<String>>,
    pub https_enabled: Sometimes<bool>,
    pub http_redirect: Sometimes<bool>,
    #[validate(max_length(65536))]
    pub config_yml: Sometimes<Option<String>>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct StoreProxyMode {
    /// `container` or `swarm_service`.
    #[validate(required)]
    pub mode: String,
}

#[laravel::query]
pub struct SwarmPageQuery {
    /// A server id, or `all` for every Swarm cluster.
    pub server: Option<String>,
}
