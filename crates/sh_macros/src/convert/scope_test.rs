use super::*;
use syn::{Stmt, parse_quote};

#[test]
fn test_scope_validation_success() {
    let stmts: Vec<Stmt> = parse_quote! {
        let config = "foo";
        cmd("echo", config);
    };
    let mut tracker = ScopeTracker::new();
    assert!(check_stmts(&stmts, &mut tracker).is_ok());
}

#[test]
fn test_scope_validation_undefined_variable() {
    let stmts: Vec<Stmt> = parse_quote! {
        let config = "foo";
        cmd("echo", confg);
    };
    let mut tracker = ScopeTracker::new();
    let res = check_stmts(&stmts, &mut tracker);
    assert!(res.is_err());
    assert_eq!(
        res.unwrap_err().to_string(),
        "Undefined variable 'confg'. Did you mean 'config'?"
    );
}

#[test]
fn test_scope_validation_fn_arity_mismatch() {
    let stmts: Vec<Stmt> = parse_quote! {
        fn restart_service(name: String) {
            cmd("echo", name);
        }
        restart_service();
    };
    let mut tracker = ScopeTracker::new();
    let res = check_stmts(&stmts, &mut tracker);
    assert!(res.is_err());
    assert_eq!(
        res.unwrap_err().to_string(),
        "Function 'restart_service' expects 1 argument(s), but 0 were given"
    );
}

#[test]
fn test_scope_validation_undefined_fn_suggestion() {
    let stmts: Vec<Stmt> = parse_quote! {
        fn restart_service(name: String) {
            cmd("echo", name);
        }
        restrt_service("nginx");
    };
    let mut tracker = ScopeTracker::new();
    let res = check_stmts(&stmts, &mut tracker);
    assert!(res.is_err());
    assert_eq!(
        res.unwrap_err().to_string(),
        "Undefined function 'restrt_service'. Did you mean 'restart_service'?"
    );
}

#[test]
fn test_text_tool_arity_validation() {
    let stmts: Vec<Stmt> = parse_quote! {
        grep();
    };
    let mut tracker = ScopeTracker::new();
    let error = check_stmts(&stmts, &mut tracker).unwrap_err();
    assert_eq!(error.to_string(), "grep expects at least one command argument");
}
