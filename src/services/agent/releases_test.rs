use super::*;

#[test]
fn detects_loopback_urls() {
    assert!(is_loopback_url("http://localhost:8000"));
    assert!(is_loopback_url("https://127.0.0.1:8000/"));
    assert!(is_loopback_url("http://[::1]:8000"));
    assert!(!is_loopback_url("http://192.168.122.1:8000"));
    assert!(!is_loopback_url("https://panel.test"));
}

#[test]
fn finds_staged_builds_and_their_version() {
    let dir = tempfile::tempdir().unwrap();
    assert!(find_staged_host(dir.path(), "x86_64").is_none());

    let staged = dir.path().join(STAGING_DIR).join("x86_64");
    std::fs::create_dir_all(&staged).unwrap();
    std::fs::write(staged.join(HOST_BINARY), b"elf").unwrap();
    assert_eq!(find_staged_host(dir.path(), "x86_64").unwrap().version, DEFAULT_VERSION);

    std::fs::write(staged.join("VERSION"), "2.3.4\n").unwrap();
    let found = find_staged_host(dir.path(), "x86_64").unwrap();
    assert_eq!(found.version, "2.3.4");
    assert!(found.binary.ends_with("x86_64/openoxide-host"));
    assert!(find_staged_host(dir.path(), "aarch64").is_none());
}
