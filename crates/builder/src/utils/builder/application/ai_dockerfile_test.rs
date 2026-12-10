use super::*;

#[test]
fn strip_fences_removes_markdown() {
    assert_eq!(strip_fences("```dockerfile\nFROM node:20\n```"), "FROM node:20");
    assert_eq!(strip_fences("FROM go:1.22"), "FROM go:1.22");
}

#[test]
fn hash_is_stable_and_differs() {
    assert_eq!(simple_hash("a"), simple_hash("a"));
    assert_ne!(simple_hash("a"), simple_hash("b"));
}

#[test]
fn tail_trims_long_errors() {
    let s = "x".repeat(5000);
    assert_eq!(tail(&s, 100).len(), 100);
    assert_eq!(tail("short", 100), "short");
}
