use super::*;

#[test]
fn gzip_step_is_a_bare_command() {
    assert_eq!(GzipBuilder::new().build_str(), "gzip");
    assert_eq!(GunzipBuilder::new().force().build_str(), "gunzip '--force'");
}
