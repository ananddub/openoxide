use super::*;

#[test]
fn names_round_trip_against_the_zone() {
    assert_eq!(relative("api.example.com.", "example.com"), "api");
    assert_eq!(relative("example.com", "example.com"), "");
    assert_eq!(relative("notexample.com", "example.com"), "notexample.com");
    assert_eq!(fqdn("@", "example.com"), "example.com");
    assert_eq!(fqdn("api", "example.com"), "api.example.com");
}

#[test]
fn priority_and_txt_quotes() {
    assert_eq!(split_priority("10 mail.example.com"), (Some(10), "mail.example.com"));
    assert_eq!(split_priority("mail.example.com"), (None, "mail.example.com"));
    assert_eq!(quote_txt("TXT", "v=spf1 -all"), "\"v=spf1 -all\"");
    assert_eq!(unquote_txt(&quote_txt("TXT", "say \"hi\"")), "say \"hi\"");
}
