use super::*;

#[test]
fn enabled_has_no_resolver() {
    assert_eq!(TlsConfig::enabled().cert_resolver, None);
}

#[test]
fn with_resolver_stores_name() {
    let tls = TlsConfig::with_resolver("letsencrypt");
    assert_eq!(tls.cert_resolver.as_deref(), Some("letsencrypt"));
}

#[test]
fn cert_resolver_letsencrypt_name() {
    assert_eq!(CertResolver::LetsEncrypt.name(), "letsencrypt");
}

#[test]
fn cert_resolver_custom_name() {
    assert_eq!(CertResolver::Custom("cloudflare".into()).name(), "cloudflare");
}

#[test]
fn from_cert_resolver_into_tls_config() {
    let tls: TlsConfig = CertResolver::LetsEncrypt.into();
    assert_eq!(tls.cert_resolver.as_deref(), Some("letsencrypt"));
}
