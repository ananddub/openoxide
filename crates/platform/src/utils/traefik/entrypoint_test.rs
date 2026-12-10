use super::*;

#[test]
fn names() {
    assert_eq!(Entrypoint::Web.name(), "web");
    assert_eq!(Entrypoint::WebSecure.name(), "websecure");
    assert_eq!(Entrypoint::custom("metrics").name(), "metrics");
}
