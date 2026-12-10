use super::*;

#[test]
fn simple_host() {
    assert_eq!(Rule::host("example.com").to_string(), "Host(`example.com`)");
}

#[test]
fn and_combinator() {
    let r = Rule::host("example.com").and(Rule::path_prefix("/api"));
    assert_eq!(r.to_string(), "Host(`example.com`) && PathPrefix(`/api`)");
}

#[test]
fn or_nested_in_and_gets_parens() {
    let r = Rule::host("a.com")
        .or(Rule::host("b.com"))
        .and(Rule::path_prefix("/api"));
    assert_eq!(r.to_string(), "(Host(`a.com`) || Host(`b.com`)) && PathPrefix(`/api`)");
}

#[test]
fn and_nested_in_and_no_parens() {
    let r = Rule::host("a.com")
        .and(Rule::path_prefix("/api"))
        .and(Rule::method("GET"));
    assert_eq!(r.to_string(), "Host(`a.com`) && PathPrefix(`/api`) && Method(`GET`)");
}

#[test]
fn negate() {
    let r = !Rule::method("POST");
    assert_eq!(r.to_string(), "!Method(`POST`)");
}

#[test]
fn negate_compound() {
    let r = (Rule::host("a.com").and(Rule::path_prefix("/x"))).negate();
    assert_eq!(r.to_string(), "!(Host(`a.com`) && PathPrefix(`/x`))");
}
