use laravel::config::Section;

#[derive(Clone, Section)]
pub struct Update {
    /// The signed manifest of the newest stable release.
    #[env(
        "OPENOXIDE_UPDATE_FEED",
        default = "https://github.com/ananddub/openoxide/releases/latest/download/openoxide-release.jwt"
    )]
    pub feed: String,

    /// Ed25519 public key (PEM or its base64 body) releases are signed with; overrides `deploy/release.pub`.
    #[env("OPENOXIDE_UPDATE_PUBLIC_KEY")]
    pub public_key: Option<String>,

    /// Journal, backups and staged releases. Must live on the same filesystem as the database.
    #[env("OPENOXIDE_UPDATE_DIR", default = "storage/app/updates")]
    pub dir: String,

    /// `docker`, `binary` or `off`; detected when unset.
    #[env("OPENOXIDE_UPDATE_MODE")]
    pub mode: Option<String>,

    /// The panel's systemd unit in binary installs.
    #[env("OPENOXIDE_UPDATE_SERVICE", default = "openoxide")]
    pub service: String,
}
