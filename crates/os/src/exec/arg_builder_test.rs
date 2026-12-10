use super::*;

#[test]
fn preview_starts_with_docker() {
    let mut a = ArgBuilder::cmd(&["ps"]);
    a.flag("--all");
    assert!(a.preview().starts_with("docker ps"));
}
