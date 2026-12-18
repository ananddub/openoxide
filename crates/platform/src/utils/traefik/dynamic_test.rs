use super::*;
use crate::utils::traefik::entrypoint::Entrypoint;
use crate::utils::traefik::middleware::Middleware;

#[test]
fn empty_config_renders_nothing() {
    assert_eq!(DynamicConfig::new().render(), None);
}

#[test]
fn routes_render_with_middlewares_and_tls() {
    let mut config = DynamicConfig::new();
    let strip = Middleware::StripPrefix {
        name: "web-strip".into(),
        prefixes: vec!["/api".into()],
    };
    config.add_middleware(&strip);
    config.add_router(
        "web",
        DynamicRouter::new("Host(`a.test`)", "web")
            .entrypoint(Entrypoint::WebSecure)
            .middleware(strip.reference())
            .tls(RouterTls::CertResolver(CertResolver::LetsEncrypt)),
    );
    config.add_service("web", "http://app:8080");
    let yml = config.render().unwrap();
    assert!(yml.contains("certResolver: letsencrypt"), "{yml}");
    assert!(yml.contains("stripPrefix"), "{yml}");
    assert!(yml.contains("url: http://app:8080"), "{yml}");
}

#[test]
fn default_tls_is_an_empty_block() {
    let yml = DynamicConfig::new()
        .router(
            "a",
            DynamicRouter::new("Host(`a.test`)", "a")
                .entrypoint(Entrypoint::WebSecure)
                .tls(RouterTls::Default),
        )
        .service("a", "http://a:80")
        .render()
        .unwrap();
    assert!(yml.contains("tls: {}"), "{yml}");
}

#[test]
fn certificates_render_without_routes() {
    let yml = DynamicConfig::new()
        .certificate("/c/fullchain.pem", "/c/privkey.pem")
        .render()
        .unwrap();
    assert!(
        yml.contains("certFile: /c/fullchain.pem") && yml.contains("keyFile: /c/privkey.pem"),
        "{yml}"
    );
    assert!(!yml.contains("http:"));
}
