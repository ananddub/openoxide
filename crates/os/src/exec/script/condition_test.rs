use super::*;

#[test]
fn simple_and_method_chain() {
    let c = Condition::dir_exists("/tmp").and(Condition::file_exists("/tmp/f"));
    assert_eq!(c.to_bash(), "[ -d '/tmp' ] && [ -f '/tmp/f' ]");
}

#[test]
fn simple_and_operator() {
    let c = Condition::dir_exists("/tmp") & Condition::file_exists("/tmp/f");
    assert_eq!(c.to_bash(), "[ -d '/tmp' ] && [ -f '/tmp/f' ]");
}

#[test]
fn or_with_and_precedence_method_chain() {
    let c = Condition::dir_exists("/a")
        .and(Condition::file_exists("/b"))
        .or(Condition::env_set("X"));
    assert_eq!(c.to_bash(), "([ -d '/a' ] && [ -f '/b' ]) || [ -n \"${X}\" ]");
}

#[test]
fn or_with_and_precedence_operator() {
    // Rust precedence: & binds tighter than | — same as bash's && vs ||
    let c = (Condition::dir_exists("/a") & Condition::file_exists("/b")) | Condition::env_set("X");
    let bash = c.to_bash();
    assert_eq!(bash, "([ -d '/a' ] && [ -f '/b' ]) || [ -n \"${X}\" ]");
}

#[test]
fn not_wraps_and() {
    let c = !(Condition::dir_exists("/a") & Condition::file_exists("/b"));
    assert_eq!(c.to_bash(), "! ([ -d '/a' ] && [ -f '/b' ])");
}

#[test]
fn assign_operators() {
    let mut c = Condition::dir_exists("/a");
    c &= Condition::file_exists("/b");
    assert_eq!(c.to_bash(), "[ -d '/a' ] && [ -f '/b' ]");
}

#[test]
fn cmd_succeeds_from_into_command() {
    let c = Condition::cmd_succeeds("git status");
    assert_eq!(c.to_bash(), "git status");
}
