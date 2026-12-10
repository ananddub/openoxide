use super::{ExecutionKind, validate_file_path};

#[test]
fn rejects_unsafe_transfer_paths() {
    assert!(validate_file_path("/srv/app/config.toml").is_ok());
    assert!(validate_file_path("../secret").is_err());
    assert!(validate_file_path("/srv/../secret").is_err());
    assert!(validate_file_path("").is_err());
}

#[test]
fn execution_kind_supports_agent() {
    assert_eq!(ExecutionKind::from_str_opt("agent"), Some(ExecutionKind::Agent));
    assert_eq!(ExecutionKind::Agent.as_str(), "AGENT");
}
