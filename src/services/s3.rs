use std::time::Duration;

use laravel::config::filesystems::S3Disk;
use laravel::storage;
use laravel::stream::TryStreamExt;

pub async fn probe_bucket(
    provider: &str,
    bucket: &str,
    region: &str,
    endpoint: Option<&str>,
    access_key: &str,
    secret_key: &str,
) -> Result<(), String> {
    let mut disk_cfg = S3Disk::new(bucket, region).credentials(access_key, secret_key);

    if let Some(ep) = endpoint.map(str::trim).filter(|s| !s.is_empty()) {
        disk_cfg = disk_cfg.endpoint(ep);
        if provider != "aws" {
            disk_cfg = disk_cfg.path_style();
        }
    }

    let disk = storage::build(disk_cfg).map_err(|e| format!("Invalid S3 configuration: {e}"))?;
    // Listing fails for a missing bucket, which looking up a single object reports as "no such file".
    let mut files = disk.files("");
    match tokio::time::timeout(Duration::from_secs(10), files.try_next()).await {
        Ok(Ok(_)) => Ok(()),
        Ok(Err(e)) => Err(format!("S3 connection failed: {e}")),
        Err(_) => Err("S3 connection timed out after 10s.".to_string()),
    }
}
