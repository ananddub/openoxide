use super::*;
use crate::utils::builder::application::stack::tests::spec;

#[test]
fn unsafe_app_name_is_rejected() {
    let mut value = spec();
    value.app_name = "../../root".into();
    assert!(validate_spec(&value).is_err());
}
