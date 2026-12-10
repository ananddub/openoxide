use super::*;
#[test]
fn millis() {
    assert_eq!(Cpu::milliscores(500).to_string(), "0.50");
}
