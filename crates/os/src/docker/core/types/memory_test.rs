use super::*;
#[test]
fn display_mb() {
    assert_eq!(Memory::mb(512).to_string(), "512m");
}
#[test]
fn display_gb() {
    assert_eq!(Memory::gb(2).to_string(), "2g");
}
#[test]
fn display_kb() {
    assert_eq!(Memory::kb(4).to_string(), "4k");
}
#[test]
fn display_bytes() {
    assert_eq!(Memory::bytes(100).to_string(), "100");
}
#[test]
fn ordering() {
    assert!(Memory::gb(1) > Memory::mb(512));
}
