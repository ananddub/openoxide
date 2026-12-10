use super::*;
#[test]
fn tcp_basic() {
    assert_eq!(Port::tcp(8080, 80).to_string(), "8080:80/tcp");
}
#[test]
fn udp_basic() {
    assert_eq!(Port::udp(53, 53).to_string(), "53:53/udp");
}
#[test]
fn with_host_ip() {
    assert_eq!(Port::tcp(80, 80).host_ip("0.0.0.0").to_string(), "0.0.0.0:80:80/tcp");
}
