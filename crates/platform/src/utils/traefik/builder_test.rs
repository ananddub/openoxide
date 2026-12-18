use super::*;
use crate::utils::traefik::entrypoint::Entrypoint;
use crate::utils::traefik::tls::CertResolver;

#[test]
fn swarm_labels_are_typed() {
    let labels = TraefikBuilder::new()
        .enable()
        .swarm_network("net")
        .router("app")
        .rule("Host(`a.test`)")
        .entrypoint(Entrypoint::WebSecure)
        .cert_resolver(CertResolver::LetsEncrypt)
        .finish()
        .service("app")
        .port(8000)
        .finish()
        .into_labels();
    assert_eq!(labels["traefik.swarm.network"], "net");
    assert_eq!(labels["traefik.http.routers.app.tls.certresolver"], "letsencrypt");
    assert_eq!(labels["traefik.http.services.app.loadbalancer.server.port"], "8000");
    assert!(!labels.contains_key("traefik.http.routers.app.tls"));
}
