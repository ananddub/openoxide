//! A bucket nobody answers must fail housekeeping in seconds, not hold a backup run for minutes.

use std::time::{Duration, Instant};

use platform::utils::backup::database::destination::S3Destination;
use platform::utils::backup::retention;
use platform::utils::exec::{CommandExecutor, LocalExecutor};

fn dead_destination() -> S3Destination {
    S3Destination {
        access_key: "key".into(),
        secret_key: "secret".into(),
        bucket: "nope".into(),
        region: "us-east-1".into(),
        endpoint: "http://127.0.0.1:1".into(),
        provider: Some("MINIO".into()),
        passphrase: None,
    }
}

#[tokio::test]
async fn deleting_from_an_unreachable_bucket_gives_up_quickly() {
    let executor = CommandExecutor::Local(LocalExecutor::new());
    let started = Instant::now();

    let result = retention::delete(&executor, &dead_destination(), "backups/partial.dump.gz").await;

    assert!(result.is_err());
    assert!(
        started.elapsed() < Duration::from_secs(45),
        "took {:?}",
        started.elapsed()
    );
}

#[tokio::test]
async fn listing_an_unreachable_bucket_gives_up_quickly() {
    let executor = CommandExecutor::Local(LocalExecutor::new());
    let started = Instant::now();

    let result = retention::list(&executor, &dead_destination(), "backups").await;

    assert!(result.is_err());
    assert!(
        started.elapsed() < Duration::from_secs(45),
        "took {:?}",
        started.elapsed()
    );
}

#[tokio::test]
async fn uploading_to_an_unreachable_bucket_gives_up_quickly() {
    use platform::utils::rclone::{RcloneBuilder, RcloneCommand, RcloneTarget};

    let source = std::env::temp_dir().join("unreachable-upload.bin");
    std::fs::write(&source, b"dump").unwrap();
    let executor = CommandExecutor::Local(LocalExecutor::new());
    let started = Instant::now();

    let result = retention::bounded(RcloneBuilder::new(RcloneCommand::Copyto))
        .source(RcloneTarget::Local {
            path: source.display().to_string(),
        })
        .destination(dead_destination().to_object_target("backups/dump.gz"))
        .execute(&executor)
        .await;

    assert!(result.is_err_and(|error| error.to_string().contains("connection refused")));
    assert!(
        started.elapsed() < Duration::from_secs(60),
        "took {:?}",
        started.elapsed()
    );
}
