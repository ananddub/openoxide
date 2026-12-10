use super::*;

fn domain(key: &str, host: &str) -> SharedDomain {
    SharedDomain {
        key: key.into(),
        host: host.into(),
        https: false,
        port: 3000,
        service_name: None,
        path: "/".into(),
        internal_path: "/".into(),
        strip_path: false,
        entrypoint: None,
        certificate_type: "NONE".into(),
        custom_cert_resolver: None,
        middlewares: vec![],
    }
}

#[test]
fn idn_host_is_converted_to_punycode() {
    assert_eq!(to_punycode("тест.рф"), "xn--e1aybc.xn--p1ai");
    assert_eq!(to_punycode("example.com"), "example.com");
    let mut d = domain("1", "münchen.de");
    d.https = false;
    let labels = build_traefik_labels("api", &[d]).remove("api").unwrap();
    assert!(
        labels.iter().any(|l| l.contains("xn--mnchen-3ya.de")),
        "router rule must use the punycode host"
    );
}

#[test]
fn multiple_domains_emit_common_labels_once() {
    let labels = build_traefik_labels("api", &[domain("1", "one.test"), domain("2", "two.test")])
        .remove("api")
        .unwrap();
    assert_eq!(labels.iter().filter(|v| v.starts_with("traefik.enable=")).count(), 1);
    assert_eq!(
        labels
            .iter()
            .filter(|v| v.starts_with("traefik.docker.network="))
            .count(),
        1
    );
    let keys: std::collections::HashSet<_> = labels
        .iter()
        .map(|v| v.split_once('=').map_or(v.as_str(), |(k, _)| k))
        .collect();
    assert_eq!(keys.len(), labels.len());
}
#[test]
fn empty_entrypoint_falls_back_to_default_entry_points() {
    // Older domain rows store "" for custom_entrypoint; emitting
    // `entrypoints=""` makes Traefik reject the whole router.
    let mut blank = domain("1", "blank.test");
    blank.https = true;
    blank.entrypoint = Some("".into());
    let labels = build_traefik_labels("api", &[blank]).remove("api").unwrap();

    let main = labels
        .iter()
        .find(|label| label.starts_with("traefik.http.routers.api-1.entrypoints="))
        .expect("main router entrypoint label");
    assert_eq!(main.split_once('=').unwrap().1, "websecure");
    // An empty entrypoint counts as unset, so the HTTPS redirect router
    // must still be emitted on `web`.
    let redirect = labels
        .iter()
        .find(|label| label.starts_with("traefik.http.routers.api-1-redirect.entrypoints="))
        .expect("redirect router entrypoint label");
    assert_eq!(redirect.split_once('=').unwrap().1, "web");
}

#[test]
fn custom_entrypoint_is_used_verbatim() {
    let mut custom = domain("1", "custom.test");
    custom.entrypoint = Some("edge".into());
    let labels = build_traefik_labels("api", &[custom]).remove("api").unwrap();
    assert!(
        labels
            .iter()
            .any(|label| label == "traefik.http.routers.api-1.entrypoints=edge")
    );
    // A named entrypoint suppresses the automatic redirect router.
    assert!(!labels.iter().any(|label| label.contains("api-1-redirect")));
}
