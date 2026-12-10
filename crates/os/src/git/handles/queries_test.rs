use super::*;

#[test]
fn parses_remote_branch_names_from_ls_remote_heads() {
    let output = "\
1111111111111111111111111111111111111111\trefs/heads/main
2222222222222222222222222222222222222222\trefs/heads/feature/login
3333333333333333333333333333333333333333\trefs/tags/v1.0.0
";
    let branches = parse_remote_branches(output).unwrap();
    assert_eq!(
        branches,
        vec![
            GitBranch {
                name: "feature/login".into(),
                current: false
            },
            GitBranch {
                name: "main".into(),
                current: false
            },
        ]
    );
}

#[test]
fn parses_remote_default_branch_from_symref_head() {
    let output = "\
ref: refs/heads/master\tHEAD
1111111111111111111111111111111111111111\tHEAD
";
    assert_eq!(parse_remote_default_branch(output), Some("master".into()));
}
