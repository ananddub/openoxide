use super::*;

#[test]
fn test_provider_sync_builder_to_script() {
    let builder = ProviderSyncBuilder::new("https://github.com/org/repo.git", "/var/www/app").submodules(true);
    let script = builder.to_script("main");

    assert!(script.contains("if [ -d '/var/www/app/.git' ]; then"));
    assert!(script.contains(
        "git -c safe.directory=/var/www/app -C /var/www/app remote set-url origin https://github.com/org/repo.git"
    ));
    assert!(script.contains("git -c safe.directory=/var/www/app -C /var/www/app fetch --prune origin main"));
    assert!(script.contains("git -c safe.directory=/var/www/app -C /var/www/app reset --hard FETCH_HEAD"));
    assert!(script.contains("mkdir -p '/var/www'"));
    assert!(script.contains("git clone --branch main --single-branch https://github.com/org/repo.git /var/www/app"));
    assert!(script.contains("git -c safe.directory=/var/www/app -C /var/www/app submodule update --init --recursive"));
}
