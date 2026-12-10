use super::*;
#[test]
fn volume_rw() {
    let m = Mount::volume("pg", "/data");
    assert_eq!(m.to_string(), "pg:/data");
    assert_eq!(m.flag_name(), "--volume");
}
#[test]
fn volume_ro() {
    let m = Mount::volume("pg", "/data").read_only();
    assert_eq!(m.to_string(), "pg:/data:ro");
}
#[test]
fn bind_rw() {
    let m = Mount::bind("/host/path", "/container");
    assert_eq!(m.to_string(), "/host/path:/container");
}
#[test]
fn bind_ro() {
    let m = Mount::bind_ro("/etc/ssl", "/etc/ssl");
    assert_eq!(m.to_string(), "/etc/ssl:/etc/ssl:ro");
}
#[test]
fn tmpfs_flag() {
    let m = Mount::tmpfs("/tmp");
    assert_eq!(m.flag_name(), "--mount");
    assert!(m.to_string().contains("tmpfs"));
}
