use std::os::unix::fs::PermissionsExt;

use super::FileMode;
use crate::OsCli;
use crate::exec::script::IntoCommand;
use crate::exec::{CommandExecutor, LocalExecutor};

fn mode_of(path: &std::path::Path) -> u32 {
    std::fs::metadata(path).unwrap().permissions().mode() & 0o777
}

#[tokio::test]
async fn stdin_writes_apply_permissions_and_replace_atomically() {
    let executor = CommandExecutor::Local(LocalExecutor::new());
    let os = OsCli::new(&executor);
    let dir = tempfile::tempdir().unwrap();
    let private = dir.path().join("it's private");
    let public = dir.path().join("public");

    os.file(&private).write_stdin().private().execute("a\n").await.unwrap();
    assert_eq!(mode_of(&private), 0o600);

    for content in ["one", "two"] {
        os.file(&public)
            .write_stdin()
            .atomic()
            .mode(FileMode::OwnerReadWriteGroupReadWorldRead)
            .execute(content)
            .await
            .unwrap();
    }
    assert_eq!(std::fs::read_to_string(&public).unwrap(), "two");
    assert_eq!(mode_of(&public), 0o644);
    assert_eq!(
        std::fs::read_dir(dir.path()).unwrap().count(),
        2,
        "no temporary file is left"
    );

    let missing = dir.path().join("missing/file");
    assert!(os.file(&missing).write_stdin().atomic().execute("x").await.is_err());
}

#[tokio::test]
async fn digests_and_exact_lines_are_checked() {
    let executor = CommandExecutor::Local(LocalExecutor::new());
    let os = OsCli::new(&executor);
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("data");
    std::fs::write(&file, "-abc\n").unwrap();
    let digest = "2ba2a4e4e3e2c3c0b1f7a8e3c3a6d4b7f1c0f5e0b7f3d3b1c6d0a8f9e1b2c3d4";

    assert!(os.file(&file).verify_sha256(digest).run().await.is_err());
    assert!(os.file(&file).contains_line("-abc").run().await.is_ok());
    assert!(os.file(&file).contains_line("-ab").run().await.is_err());

    let script = os.file(&file).contains_line("-abc").build_str();
    assert!(script.starts_with("grep -qxF -- '-abc' "));
}

#[test]
fn preserving_copy_uses_cp_p() {
    let executor = CommandExecutor::Local(LocalExecutor::new());
    let copy = OsCli::new(&executor).file("a").copy("b").force(false).preserve(true);

    assert_eq!(copy.build_str(), "cp -p 'a' 'b'");
}
