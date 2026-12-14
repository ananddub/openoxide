use app::configure;
use laravel::config::app::Environment;
use laravel::testing::prelude::*;

#[tokio::test]
async fn production_serves_any_host_header() {
    let app = configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_config(|config, _| {
            config.app.env = Environment::Production;
            config.app.url = "http://example.org:18000".into();
        })
        .create();
    app.command("migrate --force").await.assert_successful();

    for host in [
        "16.178.136.229:8000",
        "172.31.46.191:8000",
        "localhost:8000",
        "panel.example.com",
        "0.0.0.0:8000",
    ] {
        let response = app.get("/login").header("host", host).await;
        assert_ne!(response.status().as_u16(), 400, "host {host}");
        assert!(
            response.status().is_success() || response.status().is_redirection(),
            "host {host}"
        );
    }
}
