use super::*;

#[test]
fn proxy_config_and_routes_render_and_parse() {
    let yml = render_traefik_config(Some("ops@example.com"), true, true, false);
    assert!(yml.contains("address: \":443\""));
    assert!(yml.contains("to: websecure"));
    assert!(yml.contains("email: \"ops@example.com\""));
    assert!(yml.contains("  file:\n    directory: \"/etc/traefik/dynamic\"\n    watch: true\n"));

    let routes = parse_traefik_routes(
        "web-app\tnginx:latest\tUp 2 hours\ttraefik.enable=true,traefik.http.routers.web.rule=Host(`app.test`),traefik.http.routers.web.entrypoints=websecure,traefik.http.routers.web.tls.certresolver=letsencrypt",
    );
    assert_eq!(routes.len(), 1);
    assert_eq!(routes[0].container, "web-app");
    assert_eq!(routes[0].rule.as_deref(), Some("Host(`app.test`)"));
    assert!(routes[0].tls);
}

#[test]
fn parses_docker_sizes() {
    assert_eq!(parse_size("1GiB"), Some(1_073_741_824));
    assert_eq!(parse_size("512kB"), Some(512_000));
    assert_eq!(parse_size("nope"), None);
}
