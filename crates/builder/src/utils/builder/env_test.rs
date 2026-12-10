use super::*;

#[test]
fn templates_resolve_and_malformed_ones_are_errors() {
    let env = generate_env_app(
        "HOST=db".into(),
        "URL={{ enviroment.HOST }}".into(),
        "A={{ project.URL }}".into(),
    )
    .unwrap();
    assert_eq!(env["A"], "db");

    for (project, service, field) in [("X={{", "", "project_env"), ("", "X={{ nope", "env_var")] {
        let error = generate_env_app(String::new(), project.into(), service.into()).unwrap_err();
        assert!(matches!(error, AdapterError::InvalidField { field: f, .. } if f == field));
    }
}
