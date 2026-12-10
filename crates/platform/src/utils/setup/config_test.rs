use super::*;
#[test]
fn default_paths_are_namespaced_and_complete() {
    let config = SetupConfig::default();
    let expected_base = crate::utils::paths::openoxide_paths().base;
    assert_eq!(config.paths.base, expected_base);
    assert_eq!(config.paths.all().len(), 15);
    assert!(
        config
            .paths
            .certificates
            .starts_with(&format!("{expected_base}/traefik/dynamic"))
    );
    assert_eq!(config.network_name, "openoxide-network");
}
