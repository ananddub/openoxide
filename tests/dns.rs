use app::models::{DnsProvider, DnsRecord, DnsZone, Project, Server, Service, User};
use app::services::dns::Dns;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

async fn user(email: &str) -> laravel::Result<User> {
    create!(User {
        name: "DNS Tester",
        email: email,
        password: "password123",
    })
    .await
}

async fn provider(user: &User) -> laravel::Result<DnsProvider> {
    create!(DnsProvider {
        user_id: user.id,
        name: "cf",
        provider_type: "CLOUDFLARE",
        config: r#"{"apiToken":"secret"}"#,
    })
    .await
}

async fn cloudflare(server: &MockServer, verb: &str, at: &str, result: serde_json::Value) {
    Mock::given(method(verb))
        .and(path(at))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "success": true, "result": result })))
        .mount(server)
        .await;
}

#[laravel::test]
async fn user_can_manage_dns_providers_without_exposing_credentials(app: Application) -> laravel::Result<()> {
    let user = user("dns@example.com").await?;

    app.post("/dns-providers")
        .acting_as(&user)
        .json(json!({ "name": "aws", "provider_type": "ROUTE53", "config_json": r#"{"accessKeyId":"AKIA","secretAccessKey":"shh"}"# }))
        .await
        .assert_redirect_to("/dns-providers");
    let provider = DnsProvider::query().first().await?.expect("provider should exist");

    app.patch(format!("/dns-providers/{}", provider.id))
        .acting_as(&user)
        .json(json!({ "name": "aws-prod", "config_json": r#"{"accessKeyId":"","secretAccessKey":"new"}"# }))
        .await
        .assert_redirect_to("/dns-providers");
    let updated = DnsProvider::find_or_fail(provider.id).await?;
    assert_eq!(updated.name, "aws-prod");
    assert!(updated.config.contains("AKIA") && updated.config.contains("new"));
    assert!(!serde_json::to_string(&updated)?.contains("AKIA"));

    app.delete(format!("/dns-providers/{}", provider.id))
        .acting_as(&user)
        .await
        .assert_redirect_to("/dns-providers");
    assert!(DnsProvider::find(provider.id).await?.is_none());

    Ok(())
}

#[laravel::test]
async fn a_provider_needs_every_credential(app: Application) -> laravel::Result<()> {
    let user = user("missing@example.com").await?;

    app.post("/dns-providers")
        .acting_as(&user)
        .json(json!({ "name": "aws", "provider_type": "ROUTE53", "config_json": r#"{"accessKeyId":"AKIA"}"# }))
        .await;

    assert!(DnsProvider::query().first().await?.is_none());
    Ok(())
}

#[laravel::test]
async fn zones_and_records_sync_and_change_through_the_provider(app: Application) -> laravel::Result<()> {
    let server = MockServer::start().await;
    app.swap(Dns::at(server.uri()));
    cloudflare(&server, "GET", "/zones", json!([{ "id": "z1", "name": "example.com" }])).await;
    cloudflare(
        &server,
        "GET",
        "/zones/z1/dns_records",
        json!([{ "id": "r1", "type": "A", "name": "api.example.com", "content": "1.2.3.4", "ttl": 1, "proxied": true }]),
    )
    .await;
    cloudflare(&server, "POST", "/zones/z1/dns_records", json!({ "id": "r1" })).await;
    cloudflare(&server, "DELETE", "/zones/z1/dns_records/r1", json!({ "id": "r1" })).await;
    let user = user("sync@example.com").await?;
    let provider = provider(&user).await?;

    app.post(format!("/dns-providers/{}/sync", provider.id))
        .acting_as(&user)
        .await;
    let zone = DnsZone::query().first().await?.expect("zone should be cached");
    assert_eq!(zone.name, "example.com");

    app.post(format!("/dns-zones/{}/records", zone.id))
        .acting_as(&user)
        .json(json!({ "record_type": "A", "name": "api", "content": "1.2.3.4", "proxied": true }))
        .await;
    let record = DnsRecord::query().first().await?.expect("record should be cached");
    assert_eq!(record.name, "api.example.com");
    assert!(record.proxied);

    app.get(format!("/dns-zones/{}", zone.id))
        .acting_as(&user)
        .await
        .assert_ok();
    app.delete(format!("/dns-records/{}", record.id)).acting_as(&user).await;
    let sent = server.received_requests().await.unwrap();
    assert!(sent.iter().any(|request| request.method.as_str() == "DELETE"));

    Ok(())
}

#[laravel::test]
async fn another_users_dns_data_is_off_limits(app: Application) -> laravel::Result<()> {
    let owner = user("owner@example.com").await?;
    let intruder = user("intruder@example.com").await?;
    let provider = provider(&owner).await?;
    let zone = create!(DnsZone {
        dns_provider_id: provider.id,
        zone_id: "z1",
        name: "example.com",
    })
    .await?;

    app.get(format!("/dns-providers/{}", provider.id))
        .acting_as(&intruder)
        .await
        .assert_forbidden();
    app.get(format!("/dns-zones/{}", zone.id))
        .acting_as(&intruder)
        .await
        .assert_forbidden();
    app.post(format!("/dns-zones/{}/sync", zone.id))
        .acting_as(&intruder)
        .await
        .assert_forbidden();

    Ok(())
}

#[laravel::test]
async fn a_sync_drops_zones_the_provider_no_longer_has(app: Application) -> laravel::Result<()> {
    let server = MockServer::start().await;
    app.swap(Dns::at(server.uri()));
    cloudflare(&server, "GET", "/zones", json!([{ "id": "z2", "name": "kept.com" }])).await;
    let user = user("resync@example.com").await?;
    let provider = provider(&user).await?;
    create!(DnsZone {
        dns_provider_id: provider.id,
        zone_id: "z1",
        name: "gone.com",
    })
    .await?;

    app.post(format!("/dns-providers/{}/sync", provider.id))
        .acting_as(&user)
        .await;

    let zones = DnsZone::query().get().await?;
    let names: Vec<_> = zones.iter().map(|zone| zone.name.as_str()).collect();
    assert_eq!(names, ["kept.com"]);
    Ok(())
}

#[laravel::test]
async fn first_visits_fill_the_cache(app: Application) -> laravel::Result<()> {
    let server = MockServer::start().await;
    app.swap(Dns::at(server.uri()));
    cloudflare(&server, "GET", "/zones", json!([{ "id": "z1", "name": "example.com" }])).await;
    cloudflare(
        &server,
        "GET",
        "/zones/z1/dns_records",
        json!([{ "id": "r1", "type": "A", "name": "example.com", "content": "1.2.3.4", "ttl": 1 }]),
    )
    .await;
    let user = user("visit@example.com").await?;
    let provider = provider(&user).await?;

    app.get(format!("/dns-providers/{}", provider.id))
        .acting_as(&user)
        .await
        .assert_ok();
    let zone = DnsZone::query().first().await?.expect("zone should be cached");
    app.get(format!("/dns-zones/{}", zone.id))
        .acting_as(&user)
        .await
        .assert_ok();

    assert!(DnsRecord::query().first().await?.is_some());
    Ok(())
}

#[laravel::test]
async fn selected_records_are_deleted_together_within_their_zone(app: Application) -> laravel::Result<()> {
    let server = MockServer::start().await;
    app.swap(Dns::at(server.uri()));
    cloudflare(&server, "GET", "/zones/z1/dns_records", json!([])).await;
    cloudflare(&server, "DELETE", "/zones/z1/dns_records/r1", json!({})).await;
    cloudflare(&server, "DELETE", "/zones/z1/dns_records/r2", json!({})).await;
    let user = user("batch@example.com").await?;
    let provider = provider(&user).await?;
    let mut ids = Vec::new();
    for (zone_id, record_ids) in [("z1", vec!["r1", "r2"]), ("z2", vec!["other"])] {
        let zone = create!(DnsZone {
            dns_provider_id: provider.id,
            zone_id: zone_id,
            name: "example.com",
        })
        .await?;
        for record_id in record_ids {
            let record = create!(DnsRecord {
                dns_zone_id: zone.id,
                provider_record_id: record_id,
                name: "example.com",
                record_type: "A",
                content: "1.2.3.4",
                ttl: 1,
            })
            .await?;
            ids.push(record.id);
        }
    }
    let zone = DnsZone::query()
        .filter(DnsZone::zone_id.eq("z1"))
        .first()
        .await?
        .expect("zone");

    app.delete(format!("/dns-zones/{}/records", zone.id))
        .acting_as(&user)
        .json(json!({ "ids": ids }))
        .await;

    let left = DnsRecord::query().get().await?;
    let left: Vec<_> = left.iter().map(|record| record.provider_record_id.as_str()).collect();
    assert_eq!(left, ["other"]);
    Ok(())
}

#[laravel::test]
async fn typed_credentials_are_tested_without_being_saved(app: Application) -> laravel::Result<()> {
    let server = MockServer::start().await;
    app.swap(Dns::at(server.uri()));
    Mock::given(method("GET"))
        .and(path("/zones"))
        .and(wiremock::matchers::header("authorization", "Bearer rotated"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "success": true, "result": [] })))
        .expect(1)
        .mount(&server)
        .await;
    let user = user("rotate@example.com").await?;
    let provider = provider(&user).await?;

    app.post(format!("/dns-providers/{}/test", provider.id))
        .acting_as(&user)
        .json(json!({ "config_json": r#"{"apiToken":"rotated"}"# }))
        .await
        .assert_ok();

    let stored = DnsProvider::find_or_fail(provider.id).await?;
    assert!(stored.config.contains("secret") && stored.last_test_status.is_none());
    Ok(())
}

#[laravel::test]
async fn a_provider_refuses_unknown_regions_and_unsupported_record_types(app: Application) -> laravel::Result<()> {
    let user = user("limits@example.com").await?;
    app.post("/dns-providers")
        .acting_as(&user)
        .json(json!({ "name": "ovh", "provider_type": "OVH", "config_json": r#"{"endpoint":"https://evil.test","applicationKey":"a","applicationSecret":"b","consumerKey":"c"}"# }))
        .await;
    assert!(DnsProvider::query().first().await?.is_none());

    let spaceship = create!(DnsProvider {
        user_id: user.id,
        name: "ship",
        provider_type: "SPACESHIP",
        config: r#"{"apiKey":"k","apiSecret":"s"}"#,
    })
    .await?;
    let zone = create!(DnsZone {
        dns_provider_id: spaceship.id,
        zone_id: "example.com",
        name: "example.com",
    })
    .await?;
    let server = MockServer::start().await;
    app.swap(Dns::at(server.uri()));

    app.post(format!("/dns-zones/{}/records", zone.id))
        .acting_as(&user)
        .json(json!({ "record_type": "CAA", "name": "@", "content": "0 issue \"ca.test\"" }))
        .await;

    assert!(server.received_requests().await.unwrap().is_empty());
    Ok(())
}

#[laravel::test]
async fn a_ttl_below_the_providers_minimum_is_refused(app: Application) -> laravel::Result<()> {
    let user = user("ttl@example.com").await?;
    let porkbun = create!(DnsProvider {
        user_id: user.id,
        name: "pork",
        provider_type: "PORKBUN",
        config: r#"{"apiKey":"k","secretApiKey":"s"}"#,
    })
    .await?;
    let zone = create!(DnsZone {
        dns_provider_id: porkbun.id,
        zone_id: "example.com",
        name: "example.com",
    })
    .await?;
    let server = MockServer::start().await;
    app.swap(Dns::at(server.uri()));

    app.post(format!("/dns-zones/{}/records", zone.id))
        .acting_as(&user)
        .json(json!({ "record_type": "A", "name": "www", "content": "203.0.113.10", "ttl": 300 }))
        .await;

    assert!(server.received_requests().await.unwrap().is_empty());
    Ok(())
}

#[laravel::test]
async fn a_zone_sync_records_whether_the_provider_answered(app: Application) -> laravel::Result<()> {
    let server = MockServer::start().await;
    app.swap(Dns::at(server.uri()));
    let user = user("health@example.com").await?;
    let provider = provider(&user).await?;
    Mock::given(method("GET"))
        .and(path("/zones"))
        .respond_with(ResponseTemplate::new(403).set_body_json(json!({ "success": false, "errors": [] })))
        .mount(&server)
        .await;

    app.get(format!("/dns-providers/{}", provider.id))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("provider.last_test_status", "failed");
    let failed = DnsProvider::find_or_fail(provider.id).await?;
    assert_eq!(failed.last_test_status.as_deref(), Some("failed"));
    assert!(failed.last_tested_at.is_some());

    server.reset().await;
    cloudflare(&server, "GET", "/zones", json!([])).await;
    app.post(format!("/dns-providers/{}/sync", provider.id))
        .acting_as(&user)
        .await;

    let recovered = DnsProvider::find_or_fail(provider.id).await?;
    assert_eq!(recovered.last_test_status.as_deref(), Some("succeeded"));
    Ok(())
}

async fn cached_record(
    zone: &DnsZone,
    provider_record_id: &str,
    record_type: &str,
    content: &str,
) -> laravel::Result<DnsRecord> {
    create!(DnsRecord {
        dns_zone_id: zone.id,
        provider_record_id: provider_record_id,
        name: "www.example.com",
        record_type: record_type,
        content: content,
        ttl: 1,
    })
    .await
}

async fn zone(provider: &DnsProvider, zone_id: &str) -> laravel::Result<DnsZone> {
    create!(DnsZone {
        dns_provider_id: provider.id,
        zone_id: zone_id,
        name: "example.com",
    })
    .await
}

async fn sent_updates(server: &MockServer) -> Vec<serde_json::Value> {
    server
        .received_requests()
        .await
        .unwrap()
        .iter()
        .filter(|request| request.method.as_str() == "PUT")
        .map(|request| request.body_json().unwrap())
        .collect()
}

#[laravel::test]
async fn every_record_type_can_be_edited(app: Application) -> laravel::Result<()> {
    let server = MockServer::start().await;
    app.swap(Dns::at(server.uri()));
    cloudflare(&server, "GET", "/zones/z1/dns_records", json!([])).await;
    cloudflare(&server, "PUT", "/zones/z1/dns_records/r1", json!({ "id": "r1" })).await;
    let user = user("edit@example.com").await?;
    let zone = zone(&provider(&user).await?, "z1").await?;

    let cases = [
        (
            "A",
            "203.0.113.10",
            json!({ "content": "203.0.113.10", "proxied": false }),
        ),
        (
            "AAAA",
            "2001:db8::1",
            json!({ "content": "2001:db8::1", "proxied": false }),
        ),
        (
            "CNAME",
            "target.test",
            json!({ "content": "target.test", "proxied": false }),
        ),
        ("TXT", "v=spf1 -all", json!({ "content": "v=spf1 -all" })),
        ("MX", "20 mail.test", json!({ "content": "mail.test", "priority": 20 })),
        ("NS", "ns1.test", json!({ "content": "ns1.test" })),
        ("PTR", "host.test", json!({ "content": "host.test" })),
        (
            "SRV",
            "10 60 5060 sip.test",
            json!({ "data": { "priority": 10, "weight": 60, "port": 5060, "target": "sip.test" } }),
        ),
        (
            "CAA",
            "0  issue  \"ca.test; validationmethods=dns-01\"",
            json!({ "data": { "flags": 0, "tag": "issue", "value": "ca.test; validationmethods=dns-01" } }),
        ),
    ];
    for (record_type, content, expected) in cases {
        // The cache is emptied by each refresh, so every edit starts from its own row.
        let record = cached_record(&zone, "r1", record_type, content).await?;
        app.patch(format!("/dns-records/{}", record.id))
            .acting_as(&user)
            .json(json!({ "record_type": record_type, "name": "www.example.com", "content": format!(" {content} ") }))
            .await;

        let mut body = json!({ "type": record_type, "name": "www.example.com", "ttl": 1 });
        body.as_object_mut()
            .unwrap()
            .extend(expected.as_object().unwrap().clone());
        assert_eq!(sent_updates(&server).await.last(), Some(&body), "{record_type}");
    }
    Ok(())
}

#[laravel::test]
async fn the_proxy_can_be_switched_off_while_the_ttl_is_auto(app: Application) -> laravel::Result<()> {
    let server = MockServer::start().await;
    app.swap(Dns::at(server.uri()));
    cloudflare(&server, "GET", "/zones/z1/dns_records", json!([])).await;
    cloudflare(&server, "PUT", "/zones/z1/dns_records/r1", json!({ "id": "r1" })).await;
    let user = user("toggle@example.com").await?;
    let zone = zone(&provider(&user).await?, "z1").await?;

    for (proxied, ttl) in [(false, 1), (true, 3600)] {
        let record = cached_record(&zone, "r1", "A", "203.0.113.10").await?;
        app.patch(format!("/dns-records/{}", record.id))
            .acting_as(&user)
            .json(
                json!({ "record_type": "A", "name": "www", "content": "203.0.113.10", "ttl": ttl, "proxied": proxied }),
            )
            .await;

        let sent = sent_updates(&server).await;
        let body = sent.last().expect("the edit should reach the provider");
        assert_eq!((&body["proxied"], &body["ttl"]), (&json!(proxied), &json!(1)));
    }
    Ok(())
}

#[laravel::test]
async fn an_edited_name_is_completed_with_the_zone_and_is_required(app: Application) -> laravel::Result<()> {
    let server = MockServer::start().await;
    app.swap(Dns::at(server.uri()));
    cloudflare(&server, "GET", "/zones/z1/dns_records", json!([])).await;
    cloudflare(&server, "PUT", "/zones/z1/dns_records/r1", json!({ "id": "r1" })).await;
    let user = user("names@example.com").await?;
    let zone = zone(&provider(&user).await?, "z1").await?;

    for (typed, expected) in [
        ("@", "example.com"),
        ("Example.COM.", "example.com"),
        ("api", "api.example.com"),
        ("API.Example.com", "API.Example.com"),
    ] {
        let record = cached_record(&zone, "r1", "A", "203.0.113.10").await?;
        app.patch(format!("/dns-records/{}", record.id))
            .acting_as(&user)
            .json(json!({ "record_type": "A", "name": typed, "content": "203.0.113.10" }))
            .await;
        assert_eq!(sent_updates(&server).await.last().unwrap()["name"], expected);
    }

    let record = cached_record(&zone, "r1", "A", "203.0.113.10").await?;
    app.patch(format!("/dns-records/{}", record.id))
        .acting_as(&user)
        .json(json!({ "record_type": "A", "name": "", "content": "203.0.113.10" }))
        .await;
    assert_eq!(sent_updates(&server).await.len(), 4);
    Ok(())
}

#[laravel::test]
async fn editing_a_long_txt_record_keeps_its_separate_strings(app: Application) -> laravel::Result<()> {
    let server = MockServer::start().await;
    app.swap(Dns::at(server.uri()));
    let user = user("dkim@example.com").await?;
    let infomaniak = create!(DnsProvider {
        user_id: user.id,
        name: "info",
        provider_type: "INFOMANIAK",
        config: r#"{"apiToken":"secret"}"#,
    })
    .await?;
    let zone = zone(&infomaniak, "example.com").await?;
    let target = r#""v=DKIM1; p=abc" "def""#;
    let listed = json!({ "result": "success", "pages": 1, "data": [
        { "id": "7", "type": "TXT", "source": "www", "target": target, "ttl": 300 }
    ]});
    for (verb, at, body) in [
        ("GET", "/2/zones/example.com/records", listed),
        (
            "GET",
            "/2/zones/example.com/records/7",
            json!({ "result": "success", "data": { "type": "TXT", "source": "www" } }),
        ),
        ("PUT", "/2/zones/example.com/records/7", json!({ "result": "success" })),
    ] {
        Mock::given(method(verb))
            .and(path(at))
            .respond_with(ResponseTemplate::new(200).set_body_json(body))
            .mount(&server)
            .await;
    }
    app.get(format!("/dns-zones/{}", zone.id)).acting_as(&user).await;
    let record = DnsRecord::query().first().await?.expect("record should be cached");
    assert_eq!(record.content, target);

    app.patch(format!("/dns-records/{}", record.id))
        .acting_as(&user)
        .json(json!({ "record_type": "TXT", "name": record.name, "content": record.content, "ttl": 600 }))
        .await;

    assert_eq!(sent_updates(&server).await, [json!({ "target": target, "ttl": 600 })]);
    Ok(())
}

async fn web_service(user: &User) -> laravel::Result<Service> {
    let project = create!(Project {
        user_id: user.id,
        name: "core",
        slug: "core",
    })
    .await?;
    let server = create!(Server {
        user_id: user.id,
        name: "node",
        host: "8.8.8.8",
    })
    .await?;
    create!(Service {
        project_id: project.id,
        server_id: Some(server.id),
        name: "web",
    })
    .await
}

#[laravel::test]
async fn a_cloudflare_proxied_host_is_judged_by_the_record_behind_it(app: Application) -> laravel::Result<()> {
    let user = user("proxied@example.com").await?;
    let service = web_service(&user).await?;
    let zone = zone(&provider(&user).await?, "z1").await?;
    // Address literals resolve to themselves, standing in for a name on Cloudflare's proxy.
    for (name, record_type, content) in [
        ("104.16.0.1", "A", "8.8.8.8"),
        ("104.16.0.2", "A", "9.9.9.9"),
        ("104.16.0.3", "CNAME", "origin.example.com"),
    ] {
        create!(DnsRecord {
            dns_zone_id: zone.id,
            provider_record_id: name,
            name: name,
            record_type: record_type,
            content: content,
            ttl: 1,
            proxied: true,
        })
        .await?;
    }

    for (host, valid, mentions) in [
        ("104.16.0.1", true, "proxied through Cloudflare to 8.8.8.8"),
        ("104.16.0.2", false, "9.9.9.9"),
        ("104.16.0.3", true, "could not be checked"),
        ("104.16.0.4", false, "Sync its zone"),
        ("1.1.1.1", false, "this server's public IP is 8.8.8.8"),
    ] {
        let response = app
            .post(format!("/services/{}/domains/validate", service.id))
            .acting_as(&user)
            .json(json!({ "host": host }))
            .await;
        response.assert_ok();
        let body = response.json();
        assert_eq!(body["valid"], valid, "{host}: {body}");
        assert!(body["message"].as_str().unwrap().contains(mentions), "{host}: {body}");
    }
    Ok(())
}

#[laravel::test]
async fn read_only_records_cannot_be_changed_or_deleted(app: Application) -> laravel::Result<()> {
    let server = MockServer::start().await;
    app.swap(Dns::at(server.uri()));
    let user = user("alias@example.com").await?;
    let zone = zone(&provider(&user).await?, "z1").await?;
    let record = create!(DnsRecord {
        dns_zone_id: zone.id,
        provider_record_id: "A:www.example.com",
        name: "www.example.com",
        record_type: "A",
        content: "lb.example.net",
        ttl: 0,
        note: Some("Alias".to_string()),
    })
    .await?;

    app.patch(format!("/dns-records/{}", record.id))
        .acting_as(&user)
        .json(json!({ "record_type": "A", "name": "www", "content": "203.0.113.10" }))
        .await;
    app.delete(format!("/dns-records/{}", record.id)).acting_as(&user).await;
    cloudflare(&server, "GET", "/zones/z1/dns_records", json!([])).await;
    app.delete(format!("/dns-zones/{}/records", zone.id))
        .acting_as(&user)
        .json(json!({ "ids": [record.id] }))
        .await;

    let sent = server.received_requests().await.unwrap();
    assert!(sent.iter().all(|request| request.method.as_str() == "GET"));
    Ok(())
}
