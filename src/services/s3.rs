use std::time::Duration;

use laravel::config::filesystems::S3Disk;
use laravel::storage::{self, Disk};
use laravel::stream::TryStreamExt;
use platform::utils::backup::database::{FORCE_PATH_STYLE, S3Destination};

const PROBE_TIMEOUT: Duration = Duration::from_secs(20);
const PROBE_BODY: &str = "openoxide connection test";

/// Lists the bucket, then writes, reads back and removes one small object: what backups, restores
/// and retention need.
pub async fn probe_bucket(destination: &S3Destination) -> Result<(), String> {
    let disk = storage::build(disk_config(destination)).map_err(|e| format!("Invalid S3 configuration: {e}"))?;
    tokio::time::timeout(PROBE_TIMEOUT, exercise(&disk))
        .await
        .unwrap_or_else(|_| Err(format!("S3 connection timed out after {}s.", PROBE_TIMEOUT.as_secs())))
}

fn disk_config(destination: &S3Destination) -> S3Disk {
    let region = match destination.region.trim() {
        "" => "us-east-1",
        region => region,
    };
    let mut config =
        S3Disk::new(&destination.bucket, region).credentials(&destination.access_key, &destination.secret_key);
    let endpoint = destination.endpoint.trim();
    if !endpoint.is_empty() {
        // rclone takes a bare host name to mean HTTPS; the SDK needs the scheme spelled out.
        config = config.endpoint(if endpoint.contains("://") {
            endpoint.to_string()
        } else {
            format!("https://{endpoint}")
        });
    }
    if FORCE_PATH_STYLE {
        config = config.path_style();
    }
    config
}

async fn exercise(disk: &Disk) -> Result<(), String> {
    // Listing fails for a missing bucket, which looking up a single object reports as "no such file".
    disk.files("")
        .try_next()
        .await
        .map_err(|e| format!("S3 connection failed: {e}"))?;

    let object = format!(".openoxide-probe-{}", uuid::Uuid::new_v4());
    disk.put(&object, PROBE_BODY)
        .await
        .map_err(|e| format!("The bucket can be listed but not written to: {e}"))?;
    let read = disk.get(&object).await;
    disk.delete(&object)
        .await
        .map_err(|e| format!("Objects cannot be deleted, so `{object}` was left in the bucket: {e}"))?;
    read.map_err(|e| format!("The bucket can be written to but not read from: {e}"))?;
    Ok(())
}
