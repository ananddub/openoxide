use dns::{Credentials, Kind, Provider, RecordInput};
use serde_json::json;
use wiremock::matchers::{body_json, header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn client(kind: Kind, server: &MockServer) -> Box<dyn Provider> {
    let credentials: Credentials = kind
        .required_fields()
        .iter()
        .map(|field| (field.to_string(), "secret".to_string()))
        .collect();
    dns::connect(kind, credentials, Some(&server.uri())).unwrap()
}

fn ok(body: serde_json::Value) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(body)
}

#[tokio::test]
async fn cloudflare_lists_and_creates_mx_records_with_inline_priority() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/zones/z1/dns_records"))
        .and(header("authorization", "Bearer secret"))
        .respond_with(ok(json!({ "success": true, "result": [
            { "id": "r1", "type": "MX", "name": "example.com", "content": "mail.example.com", "priority": 10, "ttl": 1 }
        ]})))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/zones/z1/dns_records"))
        .and(body_json(json!({
            "type": "MX", "name": "example.com", "content": "mail.example.com", "priority": 20, "ttl": 1
        })))
        .respond_with(ok(json!({ "success": true, "result": { "id": "r2" } })))
        .expect(1)
        .mount(&server)
        .await;
    let cloudflare = client(Kind::Cloudflare, &server);

    let records = cloudflare.list_records("z1").await.unwrap();
    assert_eq!(records[0].content, "10 mail.example.com");

    let input = RecordInput {
        record_type: "MX".into(),
        name: "example.com".into(),
        content: "20 mail.example.com".into(),
        ttl: None,
        proxied: true,
    };
    cloudflare.create_record("z1", &input).await.unwrap();
}

#[tokio::test]
async fn deleting_one_hostinger_value_keeps_the_rest_of_its_group() {
    let server = MockServer::start().await;
    let zone = "/api/dns/v1/zones/example.com";
    Mock::given(method("GET"))
        .and(path(zone))
        .respond_with(ok(json!([
            { "name": "@", "type": "A", "ttl": 300, "records": [{ "content": "1.1.1.1" }, { "content": "2.2.2.2" }] }
        ])))
        .mount(&server)
        .await;
    Mock::given(method("PUT"))
        .and(path(zone))
        .and(body_json(json!({ "overwrite": true, "zone": [
            { "name": "@", "type": "A", "ttl": 300, "records": [{ "content": "2.2.2.2" }] }
        ]})))
        .respond_with(ok(json!({})))
        .expect(1)
        .mount(&server)
        .await;

    client(Kind::Hostinger, &server)
        .delete_record("example.com", "@:A:1.1.1.1")
        .await
        .unwrap();
}

#[tokio::test]
async fn provider_errors_keep_the_reason() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/ping"))
        .respond_with(
            ResponseTemplate::new(403).set_body_json(json!({ "status": "ERROR", "message": "Invalid API key" })),
        )
        .mount(&server)
        .await;

    let error = client(Kind::Porkbun, &server).test_connection().await.unwrap_err();

    assert_eq!(error.to_string(), "Porkbun: HTTP 403 Invalid API key");
}

#[test]
fn missing_credentials_are_refused() {
    assert!(dns::connect(Kind::Route53, Credentials::new(), None).is_err());
}
