use oxos::OsCli;
use oxos::exec::script::IntoCommand;
use oxos::exec::{CommandExecutor, LocalExecutor};

fn local() -> CommandExecutor {
    CommandExecutor::Local(LocalExecutor::new())
}

#[tokio::test]
async fn reads_a_bounded_byte_range_and_nothing_past_the_end() {
    let executor = local();
    let os = OsCli::new(&executor);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("it's a log");
    std::fs::write(&path, "0123456789").unwrap();
    let path = path.to_str().unwrap();

    let read = async |from, max| os.file(path).read().from_byte(from).max_bytes(max).execute().await;

    assert_eq!(read(3, 4).await.unwrap().stdout, "3456");
    assert_eq!(read(8, 100).await.unwrap().stdout, "89");
    assert_eq!(read(50, 100).await.unwrap().stdout, "");
}

#[test]
fn hostile_paths_stay_one_quoted_argument() {
    let executor = local();
    let command = OsCli::new(&executor)
        .file("/tmp/a'; rm -rf /")
        .read()
        .from_byte(5)
        .max_bytes(9)
        .build_str();

    assert!(command.starts_with("dd 'if=/tmp/a'"), "{command}");
    assert!(command.contains(r#"'\''; rm -rf /'"#), "{command}");
    assert!(command.ends_with("'skip=5' 'count=9'"), "{command}");
}

#[test]
fn plain_reads_still_use_cat() {
    let executor = local();
    let os = OsCli::new(&executor);

    assert_eq!(os.file("/etc/hosts").read().build_str(), "cat '/etc/hosts'");
    assert_eq!(
        os.file("/etc/hosts").read().number(true).build_str(),
        "cat -n '/etc/hosts'"
    );
}
