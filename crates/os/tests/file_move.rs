use oxos::OsCli;
use oxos::exec::script::IntoCommand;
use oxos::exec::{CommandExecutor, LocalExecutor};

fn local() -> CommandExecutor {
    CommandExecutor::Local(LocalExecutor::new())
}

#[test]
fn a_forced_move_is_mv_dash_f_and_a_plain_one_is_not() {
    let executor = local();
    let os = OsCli::new(&executor);

    assert_eq!(os.file("/a").move_to("/b").build_str(), "mv '/a' '/b'");
    assert_eq!(os.file("/a").move_to("/b").force().build_str(), "mv -f '/a' '/b'");
}

#[tokio::test]
async fn a_forced_rename_replaces_an_existing_target() {
    let executor = local();
    let os = OsCli::new(&executor);
    let dir = tempfile::tempdir().unwrap();
    let from = dir.path().join("from");
    let to = dir.path().join("to");
    std::fs::write(&from, "new").unwrap();
    std::fs::write(&to, "old").unwrap();

    os.file(from.to_str().unwrap())
        .rename(to.to_str().unwrap())
        .force()
        .execute()
        .await
        .unwrap();

    assert_eq!(std::fs::read_to_string(&to).unwrap(), "new");
    assert!(!from.exists());
}
