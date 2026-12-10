use super::*;
use crate::exec::LocalExecutor;

#[tokio::test]
async fn checks_shell_builtins_and_missing_commands() {
    let executor = CommandExecutor::Local(LocalExecutor::new());
    assert!(CommandExistsBuilder::new(&executor, "command").run().await.is_ok());
    assert!(
        CommandExistsBuilder::new(&executor, "openoxide-command-that-does-not-exist")
            .run()
            .await
            .is_err()
    );
}

#[test]
fn renders_through_shell_ir() {
    let executor = CommandExecutor::Local(LocalExecutor::new());
    let command = CommandExistsBuilder::new(&executor, "docker").build_str();
    assert!(command.contains("docker"));
}
