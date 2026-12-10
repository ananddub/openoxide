use app::jobs::PruneServiceAnalytics;
use app::models::{Project, Server, Service, ServiceDomain, ServiceTrafficBucket, User};
use app::services::analytics::access_log;
use app::services::analytics::collector::{self, Position};
use app::services::analytics::geo::Geo;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

const LOG: &str = "/var/lib/openoxide/traefik/logs/access.log";

struct Fixture {
    owner: User,
    server: Server,
    service: Service,
}

async fn fixture() -> laravel::Result<Fixture> {
    let owner = create!(User {
        name: "Owner",
        email: "analytics@example.com",
        password: "password123",
    })
    .await?;
    let server = create!(Server {
        user_id: owner.id,
        name: "node",
        host: "10.0.0.10",
        port: 22,
        username: "root",
    })
    .await?;
    let project = create!(Project {
        user_id: owner.id,
        name: "shop",
        slug: "shop",
    })
    .await?;
    let service = create!(Service {
        project_id: project.id,
        server_id: Some(server.id),
        name: "web",
        analytics_enabled: true,
    })
    .await?;
    create!(ServiceDomain {
        service_id: service.id,
        host: "shop.example.com",
    })
    .await?;

    Ok(Fixture { owner, server, service })
}

fn line(router: &str, host: &str, path: &str, status: u16) -> String {
    let record = json!({
        "StartUTC": laravel::now().timestamp().to_string(),
        "RouterName": router,
        "RequestHost": host,
        "RequestPath": path,
        "DownstreamStatus": status,
        "DownstreamContentSize": 100,
        "Duration": 20_000_000,
        "ClientHost": "10.0.0.1",
        "request_Cf-Ipcountry": "IN",
    });
    format!("{record}\n")
}

/// Hands the collector what a read of `log` at its stored position would return.
async fn ingest(server: &Server, log: &str) -> laravel::Result<u64> {
    let from = collector::position(server.id, LOG).await?.read_from() as usize;
    let chunk = log.as_bytes().get(from..).unwrap_or_default();
    Ok(collector::ingest(server.id, LOG, chunk).await?.requests)
}

/// Captured from `traefik:v3` running the generated `accessLog` block.
#[test]
fn parses_a_record_written_by_traefik() {
    let entry = access_log::parse(
        r#"{"ClientAddr":"172.17.0.1:44560","ClientHost":"172.17.0.1","ClientPort":"44560","ClientUsername":"-","DownstreamContentSize":11,"DownstreamStatus":502,"Duration":335469,"OriginContentSize":11,"OriginDuration":197089,"OriginStatus":502,"Overhead":138380,"RequestAddr":"testing.localhost:18443","RequestContentSize":0,"RequestCount":1,"RequestHost":"testing.localhost","RequestMethod":"GET","RequestPath":"/a?x=1","RequestPort":"18443","RequestProtocol":"HTTP/2.0","RequestScheme":"https","RetryAttempts":0,"RouterName":"openoxide-svc-4-1@file","ServiceAddr":"127.0.0.1:1","ServiceName":"ping@file","ServiceURL":"http://127.0.0.1:1","StartLocal":"2026-12-08T05:40:58.328318101Z","StartUTC":"2026-12-08T05:40:58.328318101Z","TLSCipher":"TLS_AES_128_GCM_SHA256","TLSVersion":"1.3","entryPointName":"websecure","level":"info","msg":"","request_User-Agent":"curl/8.21.0","time":"2026-12-08T05:40:58Z"}"#,
    )
    .unwrap();

    assert_eq!(entry.router, "openoxide-svc-4-1@file");
    assert_eq!(entry.host, "testing.localhost");
    assert_eq!((entry.path.as_str(), entry.status, entry.bytes_sent), ("/a", 502, 11));
}

#[test]
fn parses_traefik_records_and_rejects_noise() {
    let entry = access_log::parse(
        r#"{"StartUTC":"2026-12-08T10:00:00.5Z","RouterName":"openoxide-svc-4-1@file","RequestHost":"A.example.com:443","RequestPath":"/a?token=1","DownstreamStatus":404,"DownstreamContentSize":12,"Duration":1500000,"ClientHost":"172.18.0.1","request_X-Forwarded-For":"203.0.113.7, 10.0.0.1"}"#,
    )
    .unwrap();

    assert_eq!(
        (entry.host.as_str(), entry.path.as_str(), entry.status),
        ("a.example.com", "/a", 404)
    );
    assert_eq!((entry.bytes_sent, entry.duration_ms), (12, 2));
    assert_eq!(entry.client_ips[0].to_string(), "203.0.113.7");
    assert_eq!(access_log::parse("level=info msg=started"), None);
    assert_eq!(access_log::parse(r#"{"level":"info"}"#), None);
}

#[test]
fn locations_fall_back_without_a_database() {
    let geo = Geo::open(Some("/nonexistent/GeoLite2-City.mmdb"));
    let private = ["10.1.2.3".parse().unwrap()];
    let public = ["8.8.8.8".parse().unwrap()];

    assert_eq!(geo.locate(Some("de"), &public).country, "DE");
    assert_eq!(geo.locate(Some("XX"), &public).country, "Unknown");
    assert_eq!(geo.locate(None, &private).country, "Private");
    assert_eq!(geo.locate(None, &[]).country, "Unknown");
}

#[laravel::test]
async fn ingests_each_line_once_and_restarts_after_rotation(_app: Application) -> laravel::Result<()> {
    let Fixture { server, service, .. } = fixture().await?;
    let router = format!("openoxide-svc-{}-1@file", service.id);
    let first = line(&router, "other.test", "/", 200);
    let second = line("compose@docker", "shop.example.com", "/cart", 500);

    // A half-written line waits for its newline.
    let partial = format!("{first}{}", &second[..20]);
    assert_eq!(ingest(&server, &partial).await?, 1);
    let log = format!("{first}{second}");
    assert_eq!(ingest(&server, &log).await?, 1);
    assert_eq!(ingest(&server, &log).await?, 0);

    // Truncated: the stored offset is past the end.
    let rotated = line(&router, "shop.example.com", "/", 200);
    assert_eq!(ingest(&server, &rotated).await?, 0);
    assert_eq!(collector::position(server.id, LOG).await?, Position::default());
    assert_eq!(ingest(&server, &rotated).await?, 1);

    // Replaced by a file that has already grown past the offset.
    let replaced = line(&router, "shop.example.com", "/new", 201).repeat(3);
    assert_eq!(ingest(&server, &replaced).await?, 0);
    assert_eq!(ingest(&server, &replaced).await?, 3);

    let requests: i64 = ServiceTrafficBucket::query()
        .get()
        .await?
        .iter()
        .map(|bucket| bucket.requests)
        .sum();
    assert_eq!(requests, 6);

    Ok(())
}

#[laravel::test]
async fn owner_sees_the_report_for_a_range(app: Application) -> laravel::Result<()> {
    let Fixture { owner, server, service } = fixture().await?;
    let log = [
        line("x@docker", "shop.example.com", "/", 200),
        line("x@docker", "shop.example.com", "/", 302),
        line("x@docker", "shop.example.com", "/missing", 404),
        line("x@docker", "shop.example.com", "/", 502),
        line("x@docker", "unrelated.test", "/", 200),
    ]
    .concat();
    assert_eq!(ingest(&server, &log).await?, 4);

    app.get(format!("/services/{}/analytics?range=1h", service.id))
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_json_path("summary.requests", 4)
        .assert_json_path("summary.status_3xx", 1)
        .assert_json_path("summary.error_rate", 0.5)
        .assert_json_path("summary.avg_latency_ms", 20.0)
        .assert_json_path("summary.bytes_sent", 400)
        .assert_json_count_at("series", 60)
        .assert_json_path("countries.0.value", "IN")
        .assert_json_path("paths.0.value", "/")
        .assert_json_path("paths.0.requests", 3);

    let other = create!(User {
        name: "Other",
        email: "other-analytics@example.com",
        password: "password123",
    })
    .await?;
    app.get(format!("/services/{}/analytics", service.id))
        .acting_as(&other)
        .await
        .assert_forbidden();
    app.travel(40.days());
    PruneServiceAnalytics.dispatch().await?;
    assert_eq!(ServiceTrafficBucket::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn analytics_are_collected_only_after_the_owner_enables_them(app: Application) -> laravel::Result<()> {
    let Fixture { owner, server, service } = fixture().await?;
    let fresh = create!(Service {
        project_id: service.project_id,
        server_id: Some(server.id),
        name: "api",
    })
    .await?;
    assert!(!Service::find_or_fail(fresh.id).await?.analytics_enabled);

    let router = format!("openoxide-svc-{}-1@file", fresh.id);
    // Shares its host with the enabled service, which must not be credited with it.
    let before = line(&router, "shop.example.com", "/before", 200);
    assert_eq!(ingest(&server, &before).await?, 0);
    assert_eq!(collector::position(server.id, LOG).await?.offset, before.len() as u64);

    let analytics = format!("/services/{}/analytics", fresh.id);
    app.get(&analytics)
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_json(json!({ "enabled": false }));
    app.post(format!("{analytics}/syncs"))
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_json(json!({ "enabled": false, "requests": null }));

    let other = create!(User {
        name: "Other",
        email: "other-analytics@example.com",
        password: "password123",
    })
    .await?;
    app.patch(&analytics)
        .acting_as(&other)
        .json(json!({ "enabled": true }))
        .await
        .assert_forbidden();
    assert!(!Service::find_or_fail(fresh.id).await?.analytics_enabled);

    // Written while disabled but not yet read when analytics are enabled.
    let unread = line(&router, "shop.example.com", "/unread", 200);
    app.travel(1.minutes());
    app.patch(&analytics)
        .acting_as(&owner)
        .json(json!({ "enabled": true }))
        .await
        .assert_redirect_to(format!("/services/{}", fresh.id));

    let log = [before, unread, line(&router, "shop.example.com", "/after", 200)].concat();
    assert_eq!(ingest(&server, &log).await?, 1);
    app.get(&analytics)
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_json_path("enabled", true)
        .assert_json_path("summary.requests", 1)
        .assert_json_path("paths.0.value", "/after");

    app.patch(&analytics)
        .acting_as(&owner)
        .json(json!({ "enabled": false }))
        .await
        .assert_redirect_to(format!("/services/{}", fresh.id));
    let log = [log, line(&router, "shop.example.com", "/off", 200)].concat();
    assert_eq!(ingest(&server, &log).await?, 0);

    Ok(())
}

#[laravel::test]
async fn live_visitors_counts_unique_clients_of_the_last_five_minutes(app: Application) -> laravel::Result<()> {
    let Fixture { owner, server, service } = fixture().await?;
    let request = |ip: &str| line("x@docker", "shop.example.com", "/", 200).replace("10.0.0.1", ip);
    let log = [request("203.0.113.1"), request("203.0.113.1"), request("203.0.113.2")].concat();
    ingest(&server, &log).await?;

    let analytics = format!("/services/{}/analytics?range=1h", service.id);
    app.get(&analytics)
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_json_path("live_visitors", 2)
        .assert_json_path("summary.requests", 3);

    app.travel(10.minutes());
    app.get(&analytics)
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_json_path("live_visitors", 0)
        .assert_json_path("summary.requests", 3);

    Ok(())
}
