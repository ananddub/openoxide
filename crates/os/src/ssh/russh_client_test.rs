use super::*;

#[test]
fn pinned_fingerprint_matches_regardless_of_prefix_and_padding() {
    // PublicKey::fingerprint() yields raw BASE64_NOPAD, e.g. "abc...XY".
    let actual = "n9Sl8Zj5FR7A0PBdBrJkoEsD5Kd2kPi07b0Eeu9wN5s";
    assert!(fingerprint_matches(actual, actual));
    assert!(fingerprint_matches(&format!("SHA256:{actual}"), actual));
    assert!(fingerprint_matches(&format!("  {actual}  "), actual));
    assert!(fingerprint_matches(actual, &format!("{actual}==")));
}

#[test]
fn mismatched_fingerprint_is_rejected() {
    assert!(!fingerprint_matches(
        "n9Sl8Zj5FR7A0PBdBrJkoEsD5Kd2kPi07b0Eeu9wN5s",
        "differentdifferentdifferentdifferentdiffere"
    ));
}

#[test]
fn empty_pin_fails_closed() {
    // An empty / prefix-only stored pin must never accept an arbitrary key.
    assert!(!fingerprint_matches("", "n9Sl8Zj5FR7A0PBdBrJkoEsD5Kd2kPi07b0E"));
    assert!(!fingerprint_matches("SHA256:", "n9Sl8Zj5FR7A0PBdBrJkoEsD5Kd2kPi07b0E"));
    assert!(!fingerprint_matches("   ", "n9Sl8Zj5FR7A0PBdBrJkoEsD5Kd2kPi07b0E"));
}
