use super::*;

fn paths(values: &[&str]) -> Vec<String> {
    values.iter().map(|value| (*value).to_owned()).collect()
}

#[test]
fn empty_rules_deploy_every_change() {
    assert!(should_deploy(None, &paths(&["README.md"])).unwrap());
}

#[test]
fn supports_json_prefix_and_glob_rules() {
    let rules = Some(r#"["apps/api", "packages/**/*.rs"]"#);
    assert!(should_deploy(rules, &paths(&["apps/api/src/main.rs"])).unwrap());
    assert!(should_deploy(rules, &paths(&["packages/core/src/lib.rs"])).unwrap());
    assert!(!should_deploy(rules, &paths(&["docs/index.md"])).unwrap());
}

#[test]
fn later_exclusion_wins() {
    let rules = Some("apps/**,!apps/docs/**");
    assert!(!should_deploy(rules, &paths(&["apps/docs/readme.md"])).unwrap());
    assert!(should_deploy(rules, &paths(&["apps/api/main.rs"])).unwrap());
}

#[test]
fn rejects_non_string_json_entries() {
    assert!(should_deploy(Some(r#"["src", 42]"#), &paths(&["src/main.rs"])).is_err());
}
