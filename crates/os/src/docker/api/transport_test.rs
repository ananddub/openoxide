use super::*;

#[test]
fn older_daemons_are_capped_to_their_api_version() {
    assert_eq!(clamp_api_version("1.44"), "v1.44");
    assert_eq!(clamp_api_version("v1.41"), "v1.41");
}

#[test]
fn newer_or_unknown_daemons_keep_the_client_version() {
    assert_eq!(clamp_api_version("1.52"), "v1.52");
    assert_eq!(clamp_api_version("1.60"), "v1.52");
    assert_eq!(clamp_api_version("garbage"), "v1.52");
}
