/// What `docker login` needs, taken from a saved registry.
pub struct RegistryLogin {
    pub host: String,
    prefix: String,
    pub username: String,
    pub password: String,
}

impl RegistryLogin {
    pub fn new(registry_url: &str, username: &str, password: &str) -> Self {
        let prefix = registry_url
            .trim()
            .trim_start_matches("https://")
            .trim_start_matches("http://")
            .trim_end_matches('/');
        let host = prefix.split('/').next().unwrap_or(prefix);

        Self {
            host: host.to_string(),
            prefix: prefix.to_string(),
            username: username.to_string(),
            password: password.to_string(),
        }
    }

    /// A bare name such as `app:1` lives under the registry's image prefix; anything with a path
    /// is already a full reference.
    pub fn qualify(&self, image: &str) -> String {
        if image.contains('/') {
            image.to_string()
        } else {
            format!("{}/{image}", self.prefix)
        }
    }
}
