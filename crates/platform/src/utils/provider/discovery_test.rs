use super::*;

#[test]
fn parses_numeric_and_string_webhook_ids() {
    let github = serde_json::json!({"id": 12, "active": true, "config": {"url": "https://panel/hook"}});
    let bitbucket = serde_json::json!({"uuid": "{abc}", "active": false, "url": "https://panel/hook"});
    assert_eq!(parse_webhook(&github).unwrap().id, "12");
    assert_eq!(parse_webhook(&bitbucket).unwrap().id, "{abc}");
    assert!(!parse_webhook(&bitbucket).unwrap().active);
}

#[test]
fn parses_nested_repository_namespaces() {
    let values = vec![serde_json::json!({
        "path_with_namespace": "acme/platform/api",
        "visibility": "private",
        "default_branch": "main",
        "http_url_to_repo": "https://gitlab/acme/platform/api.git"
    })];
    let repositories = parse_repositories(Some(&values), "gitlab").unwrap();
    assert_eq!(repositories[0].owner, "acme/platform");
    assert_eq!(repositories[0].name, "api");
    assert!(repositories[0].private);
}

#[test]
fn percent_encodes_provider_project_paths() {
    assert_eq!(percent_encode("acme/platform api"), "acme%2Fplatform%20api");
}
