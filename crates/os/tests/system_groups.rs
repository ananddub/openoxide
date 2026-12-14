use oxos::OsCli;
use oxos::exec::script::IntoCommand;
use oxos::exec::{CommandExecutor, LocalExecutor};

fn rendered(user: &str, group: &str) -> String {
    let executor = CommandExecutor::Local(LocalExecutor::new());
    OsCli::new(&executor)
        .system()
        .add_user_to_group(user, group)
        .build_str()
}

#[test]
fn adding_a_user_to_a_group_appends_without_replacing_their_groups() {
    assert_eq!(rendered("ec2-user", "docker"), "usermod '-aG' 'docker' 'ec2-user'");
}

#[test]
fn a_hostile_user_name_stays_a_single_argument() {
    let script = rendered("x; rm -rf /", "docker");
    assert!(script.ends_with(" 'x; rm -rf /'"), "{script}");
}
