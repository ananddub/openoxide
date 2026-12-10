use crate::OsCli;
use crate::exec::script::IntoCommand;
use crate::exec::{CommandExecutor, LocalExecutor};

#[test]
fn directory_copy_and_empty_remove_build_commands() {
    let executor = CommandExecutor::Local(LocalExecutor::new());
    let os = OsCli::new(&executor);

    assert_eq!(
        os.dir("/tmp/source")
            .copy_to("/tmp/target")
            .contents_only(true)
            .build_str(),
        "cp -a '/tmp/source/.' '/tmp/target'"
    );
    assert_eq!(os.dir("/tmp/empty").remove_if_empty().build_str(), "rmdir '/tmp/empty'");
}
