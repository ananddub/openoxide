use app::models::CertificateType;
use app::models::{Project, Server, Service, ServiceDomain, ServiceKind, ServiceMount, SshKey, User};
use app::services::templates::{ResolveOptions, resolve_template_toml, resolve_template_toml_with};
use laravel::db::DatabaseManager;
use laravel::http::client;
use laravel::model::create;
use laravel::testing::prelude::*;
use std::collections::HashMap;

#[laravel::test]
async fn user_can_list_templates_and_fetch_files(app: Application) -> laravel::Result<()> {
    let user = create!(User {
        name: "Template User",
        email: "templates-list@example.com",
        password: "password123",
    })
    .await?;

    let _http = client::fake()
        .with(
            "*/meta.json",
            serde_json::json!([
                {
                    "id": "alist",
                    "name": "AList",
                    "version": "v3.55.0",
                    "description": "File list program",
                    "logo": "alist.svg",
                    "links": { "website": "https://alistgo.com/" },
                    "tags": ["file", "storage"]
                }
            ]),
        )
        .with(
            "*/blueprints/alist/docker-compose.yml",
            "services:\n  alist:\n    image: xhofe/alist:latest\n",
        )
        .with(
            "*/blueprints/alist/template.toml",
            "[variables]\npass = \"${password:16}\"\n[config.env]\nADMIN_PASS = \"${pass}\"\n",
        )
        .with(
            "*/blueprints/alist/alist.svg",
            client::response()
                .header("content-type", "image/svg+xml")
                .body(r#"<svg xmlns="http://www.w3.org/2000/svg"/>"#),
        );

    let list_res = app.get("/templates").acting_as(&user).await;
    list_res.assert_ok();
    let catalog: serde_json::Value = list_res.json();
    let items = catalog.as_array().expect("catalog should be a JSON array");
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["id"], "alist");
    assert_eq!(items[0]["name"], "AList");
    assert_eq!(items[0]["logo"], "alist.svg");

    let logo_url = "/templates/alist/logos/alist.svg";
    app.get(logo_url).await.assert_redirect_to("/login");
    let logo = app.get(logo_url).acting_as(&user).await;
    logo.assert_ok()
        .assert_header("content-type", "image/svg+xml")
        .assert_header(
            "content-security-policy",
            "sandbox; default-src 'none'; style-src 'unsafe-inline'; img-src data:",
        );
    assert_eq!(logo.text(), r#"<svg xmlns="http://www.w3.org/2000/svg"/>"#);
    app.get("/templates/alist/logos/template.toml")
        .acting_as(&user)
        .await
        .assert_not_found();

    let compose_res = app
        .get("/templates/alist/files/docker-compose.yml")
        .acting_as(&user)
        .await;
    compose_res.assert_ok();
    let compose_json: serde_json::Value = compose_res.json();
    assert!(compose_json["content"].as_str().unwrap().contains("xhofe/alist:latest"));

    let bad_file = app.get("/templates/alist/files/secrets.txt").acting_as(&user).await;
    bad_file.assert_not_found();

    Ok(())
}

#[laravel::test]
async fn user_can_create_service_from_template(app: Application) -> laravel::Result<()> {
    let user = create!(User {
        name: "Template Deployer",
        email: "templates-deploy@example.com",
        password: "password123",
    })
    .await?;

    let other = create!(User {
        name: "Other User",
        email: "templates-other@example.com",
        password: "password123",
    })
    .await?;

    let key = create!(SshKey {
        user_id: user.id,
        name: "tpl-key",
        public_key: "ssh-ed25519 AAAA",
        private_key_encrypted: "PRIVATE",
    })
    .await?;

    let server = create!(Server {
        user_id: user.id,
        ssh_key_id: Some(key.id),
        name: "tpl-node",
        host: "8.8.4.4",
        port: 22,
        username: "root",
    })
    .await?;

    let project = create!(Project {
        user_id: user.id,
        name: "tpl-project",
        slug: "tpl-project",
        description: None::<String>,
    })
    .await?;

    let _http = client::fake()
        .with(
            "*/blueprints/uptime-kuma/docker-compose.yml",
            "services:\n  uptime-kuma:\n    image: louislam/uptime-kuma:1\n",
        )
        .with(
            "*/blueprints/uptime-kuma/template.toml",
            r#"
[variables]
app_domain = "${domain}"
secret = "${password:24}"

[[config.domains]]
serviceName = "uptime-kuma"
port = 3001
host = "${app_domain}"

[config.env]
APP_SECRET = "${secret}"
PUBLIC_HOST = "${app_domain}"
"#,
        );

    app.post(format!("/projects/{}/services/template", project.id))
        .acting_as(&other)
        .json(serde_json::json!({
            "template_id": "uptime-kuma",
            "name": "kuma-forbidden"
        }))
        .await
        .assert_forbidden();

    app.post(format!("/projects/{}/services/template", project.id))
        .acting_as(&user)
        .json(serde_json::json!({
            "server_id": server.id,
            "template_id": "uptime-kuma",
            "name": "uptime-kuma",
            "description": "Status page",
            "template_logo": "kuma.svg"
        }))
        .await
        .assert_redirect_to(format!("/projects/{}", project.id));

    let service = Service::query()
        .filter(Service::project_id.eq(project.id))
        .first()
        .await?
        .expect("service from template should exist");

    assert_eq!(service.name, "uptime-kuma");
    assert_eq!(service.kind, ServiceKind::Compose);
    assert_eq!(service.compose_type.as_deref(), Some("DOCKER-COMPOSE"));
    assert_eq!(service.template_id.as_deref(), Some("uptime-kuma"));
    assert_eq!(service.template_logo.as_deref(), Some("kuma.svg"));
    assert_eq!(service.port, 3001);
    assert!(
        service
            .domain
            .as_deref()
            .is_some_and(|d| d.ends_with("8-8-4-4.sslip.io"))
    );
    assert!(
        service
            .compose_yaml
            .as_deref()
            .is_some_and(|y| y.contains("louislam/uptime-kuma:1"))
    );
    let routes = ServiceDomain::query()
        .filter(ServiceDomain::service_id.eq(service.id))
        .get()
        .await?;
    assert_eq!(routes.len(), 1);
    assert_eq!(Some(routes[0].host.as_str()), service.domain.as_deref());
    assert!(routes[0].host.ends_with("8-8-4-4.sslip.io"));
    assert_eq!(routes[0].port, 3001);
    assert_eq!(routes[0].service_name.as_deref(), Some("uptime-kuma"));
    assert!(!routes[0].host.contains("127.0.0.1") && !routes[0].host.contains("docker.internal"));

    let env_text = service
        .env_vars_encrypted
        .as_ref()
        .map(|e| e.to_string())
        .unwrap_or_default();
    assert!(env_text.contains("APP_SECRET="));
    assert!(!env_text.contains("${secret}"));
    assert!(env_text.contains("8-8-4-4.sslip.io"));

    let page = app.get(format!("/projects/{}", project.id)).acting_as(&user).await;
    page.assert_ok();
    page.assert_inertia()
        .component("ProjectShow")
        .equals("services.0.template_id", "uptime-kuma")
        .equals("services.0.template_logo", "kuma.svg");

    Ok(())
}

#[test]
fn template_toml_resolves_variables_domains_and_jwt() {
    let toml = r#"
[variables]
jwt_secret = "${password:32}"
anon_payload = """{ "role": "anon" }"""
anon_key = "${jwt:jwt_secret:anon_payload}"
main_domain = "${domain}"

[config]
env = [
  "JWT_SECRET=${jwt_secret}",
  "ANON_KEY=${anon_key}",
  { SITE_URL = "https://${main_domain}" },
]

[[config.domains]]
serviceName = "web"
port = 8_080
host = "${main_domain}"
"#;

    let resolved = resolve_template_toml(toml, Some("1.2.3.4")).expect("should resolve");
    assert_eq!(resolved.domains.len(), 1);
    assert_eq!(resolved.domains[0].port, 8080);
    assert!(resolved.domains[0].host.ends_with("1-2-3-4.sslip.io"));
    assert!(resolved.env.contains("JWT_SECRET="));
    assert!(resolved.env.contains("SITE_URL=https://"));
    let anon_line = resolved.env.lines().find(|l| l.starts_with("ANON_KEY=")).unwrap();
    let jwt = anon_line.strip_prefix("ANON_KEY=").unwrap();
    assert_eq!(jwt.split('.').count(), 3);
}

#[laravel::test]
async fn the_catalog_is_cached_until_refreshed(app: Application) -> laravel::Result<()> {
    let user = create!(User {
        name: "Template User",
        email: "templates-cache@example.com",
        password: "password123",
    })
    .await?;
    let http = client::fake().with("*/meta.json", serde_json::json!([{ "id": "alist" }]));

    app.get("/templates").acting_as(&user).await.assert_ok();
    app.get("/templates").acting_as(&user).await.assert_ok();
    http.assert_sent_count(1);

    app.get("/templates?refresh=true").acting_as(&user).await.assert_ok();
    http.assert_sent_count(2);

    Ok(())
}

#[test]
fn template_toml_resolves_project_and_environment_helpers_and_overrides() {
    let toml = r#"
[variables]
site = "${project_name}-${environment}.example.com"
admin = "root"

[config]
env = ["SITE=${site}", "ADMIN=${admin}", "STACK=${project_name}/${environment}"]
"#;
    let options = ResolveOptions {
        project_name: Some("shop"),
        environment: Some("staging"),
        overrides: HashMap::from([
            ("admin".to_string(), "boss".to_string()),
            ("site".to_string(), " ".to_string()),
        ]),
        ..Default::default()
    };
    let resolved = resolve_template_toml_with(toml, &options).expect("should resolve");

    assert!(resolved.env.contains("SITE=shop-staging.example.com"));
    assert!(resolved.env.contains("ADMIN=boss"));
    assert!(resolved.env.contains("STACK=shop/staging"));
}

#[test]
fn template_toml_domains_honour_https_certificate_internal_and_strip_path() {
    let toml = r#"
[[config.domains]]
serviceName = "web"
port = 80
host = "a.example.com"

[[config.domains]]
serviceName = "api"
port = 8080
host = "b.example.com"
path = "/api"
internalPath = "/v1"
stripPath = true
https = true

[[config.domains]]
serviceName = "admin"
port = 9000
host = "c.example.com"
https = true
certificateType = "custom"
"#;
    let resolved = resolve_template_toml(toml, None).expect("should resolve");
    let [plain, api, admin] = resolved.domains.as_slice() else {
        panic!("expected three domains");
    };

    assert!(!plain.https && !plain.strip_path);
    assert_eq!(plain.certificate_type, CertificateType::None);
    assert_eq!(plain.internal_path, None);
    assert!(api.https && api.strip_path);
    assert_eq!(api.certificate_type, CertificateType::LetsEncrypt);
    assert_eq!(api.path.as_deref(), Some("/api"));
    assert_eq!(api.internal_path.as_deref(), Some("/v1"));
    assert_eq!(admin.certificate_type, CertificateType::Custom);
}

#[laravel::test]
async fn installing_a_template_creates_mounts_domain_settings_and_applies_variables(
    app: Application,
) -> laravel::Result<()> {
    let user = create!(User {
        name: "Mount User",
        email: "templates-mounts@example.com",
        password: "password123",
    })
    .await?;
    let project = create!(Project {
        user_id: user.id,
        name: "mount-project",
        slug: "mount-project",
        description: None::<String>,
    })
    .await?;

    let toml = r#"
[variables]
db_name = "default_db"

[[config.domains]]
serviceName = "web"
port = 8080
host = "app.example.com"
path = "/app"
internalPath = "/inner"
stripPath = true
https = true

[[config.mounts]]
filePath = "./nginx.conf"
content = "server_name ${project_name}; db ${db_name};"

[config]
env = ["DB=${db_name}"]
"#;

    app.post(format!("/projects/{}/services/template", project.id))
        .acting_as(&user)
        .json(serde_json::json!({
            "template_id": "mounty",
            "name": "mounty",
            "compose_yaml": "services:\n  web:\n    image: nginx\n",
            "template_toml": toml,
            "variables": { "db_name": "custom_db" },
            "deploy": false
        }))
        .await
        .assert_redirect_to(format!("/projects/{}", project.id));

    let service = Service::query()
        .filter(Service::project_id.eq(project.id))
        .first()
        .await?
        .expect("service should exist");

    let mounts = ServiceMount::query()
        .filter(ServiceMount::service_id.eq(service.id))
        .get()
        .await?;
    assert_eq!(mounts.len(), 1);
    assert_eq!(mounts[0].mount_type, "file");
    assert_eq!(mounts[0].source, "nginx.conf");
    assert_eq!(
        mounts[0].content.as_deref(),
        Some("server_name mount-project; db custom_db;")
    );

    let domains = ServiceDomain::query()
        .filter(ServiceDomain::service_id.eq(service.id))
        .get()
        .await?;
    assert_eq!(domains.len(), 1);
    assert!(domains[0].https && domains[0].strip_path);
    assert_eq!(domains[0].path, "/app");
    assert_eq!(domains[0].internal_path.as_deref(), Some("/inner"));
    assert_eq!(domains[0].certificate_type, CertificateType::LetsEncrypt);
    let env = service
        .env_vars_encrypted
        .as_ref()
        .map(|e| e.to_string())
        .unwrap_or_default();
    assert!(env.contains("DB=custom_db"));

    Ok(())
}

async fn project_owner(email: &str) -> laravel::Result<(User, Project)> {
    let user = create!(User {
        name: "Template Owner",
        email: email,
        password: "password123",
    })
    .await?;
    let project = create!(Project {
        user_id: user.id,
        name: "shop",
        slug: "shop",
        description: None::<String>,
    })
    .await?;
    Ok((user, project))
}

fn install_request(toml: &str) -> serde_json::Value {
    serde_json::json!({
        "template_id": "custom",
        "name": "custom",
        "compose_yaml": "services:\n  web:\n    image: nginx\n",
        "template_toml": toml,
        "deploy": false
    })
}

#[laravel::test]
async fn a_template_that_mounts_a_file_twice_is_not_installed(app: Application) -> laravel::Result<()> {
    let (user, project) = project_owner("templates-twice@example.com").await?;
    let toml = r#"
[[config.mounts]]
filePath = "./conf/app.conf"
content = "a"

[[config.mounts]]
filePath = "conf//app.conf"
content = "b"
"#;

    app.post(format!("/projects/{}/services/template", project.id))
        .acting_as(&user)
        .json(install_request(toml))
        .await
        .assert_invalid(&["template_toml"]);

    assert!(!Service::query().exists().await?);
    Ok(())
}

#[laravel::test]
async fn a_template_domain_must_name_a_compose_service(app: Application) -> laravel::Result<()> {
    let (user, project) = project_owner("templates-unknown@example.com").await?;
    let toml = "[[config.domains]]\nserviceName = \"api\"\nport = 80\nhost = \"a.example.com\"\n";

    app.post(format!("/projects/{}/services/template", project.id))
        .acting_as(&user)
        .json(install_request(toml))
        .await
        .assert_invalid(&["template_toml"]);
    assert!(!Service::query().exists().await?);

    // An included file may declare the service.
    let mut request = install_request(toml);
    request["compose_yaml"] = "include:\n  - api.yml\n".into();
    app.post(format!("/projects/{}/services/template", project.id))
        .acting_as(&user)
        .json(request)
        .await
        .assert_redirect_to(format!("/projects/{}", project.id));
    Ok(())
}

#[laravel::test]
async fn a_failed_template_install_leaves_nothing_behind(app: Application) -> laravel::Result<()> {
    let (user, project) = project_owner("templates-rollback@example.com").await?;
    let toml = r#"
[[config.domains]]
serviceName = "web"
port = 80
host = "a.example.com"

[[config.mounts]]
filePath = "app.conf"
content = "a"
"#;
    // The mount is written last, so losing its table fails the install part way through.
    app.resolve::<DatabaseManager>()
        .await
        .default_connection()?
        .schema()
        .drop("service_mounts")
        .await?;

    app.post(format!("/projects/{}/services/template", project.id))
        .acting_as(&user)
        .json(install_request(toml))
        .await
        .assert_server_error();

    assert!(!Service::query().exists().await?);
    assert!(!ServiceDomain::query().exists().await?);
    Ok(())
}

#[test]
fn template_environment_defaults_to_production_and_internal_paths_are_cleaned() {
    let toml = r#"
[[config.domains]]
serviceName = "web"
port = 80
host = "${project_name}-${environment}.example.com"
internalPath = "api//v1/"

[[config.domains]]
serviceName = "web"
port = 80
host = "b.example.com"
internalPath = "//"
"#;
    for environment in [None, Some(" ")] {
        let options = ResolveOptions {
            project_name: Some("shop"),
            environment,
            ..Default::default()
        };
        let resolved = resolve_template_toml_with(toml, &options).expect("should resolve");

        assert_eq!(resolved.domains[0].host, "shop-production.example.com");
        assert_eq!(resolved.domains[0].internal_path.as_deref(), Some("/api/v1"));
        assert_eq!(resolved.domains[1].internal_path, None);
    }
}
