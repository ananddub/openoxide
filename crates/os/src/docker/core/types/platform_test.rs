use super::*;
#[test]
fn amd64() {
    assert_eq!(Platform::LinuxAmd64.to_string(), "linux/amd64");
}
#[test]
fn arm64() {
    assert_eq!(Platform::LinuxArm64.to_string(), "linux/arm64");
}
#[test]
fn armv7() {
    assert_eq!(Platform::LinuxArmV7.to_string(), "linux/arm/v7");
}
#[test]
fn custom() {
    assert_eq!(Platform::custom("windows/amd64").to_string(), "windows/amd64");
}
