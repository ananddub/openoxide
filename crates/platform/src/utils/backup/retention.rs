use crate::utils::backup::database::destination::{ENCRYPTED_SUFFIX, S3Destination};
use crate::utils::exec::{CommandExecutor, ExecError, ExecOutput, ExecResult};
use crate::utils::rclone::{RcloneBuilder, RcloneCommand, RcloneListFormat, RcloneSeparator};

/// Deletes all but the `keep_latest` newest objects of `current`'s kind (same extension, e.g. `.tar` or
/// `.dump.gz`, encrypted or not) directly under `directory`, returning the deleted keys. `current` is always one of those kept, and a `keep_latest` of zero keeps everything.
pub async fn prune(
    executor: &CommandExecutor,
    destination: &S3Destination,
    directory: &str,
    current: &str,
    keep_latest: usize,
) -> ExecResult<Vec<String>> {
    if keep_latest == 0 {
        return Ok(Vec::new());
    }
    let listing = list(executor, destination, directory).await?;

    let suffix = plain(current)
        .rsplit('/')
        .next()
        .and_then(|name| name.split_once('.'))
        .map_or(".tar", |(_, ext)| ext);
    let suffix = format!(".{}", suffix.trim_start_matches('.'));
    let mut older: Vec<(String, String)> = listing
        .into_iter()
        .filter(|object| plain(&object.key).ends_with(&suffix) && object.key != current)
        .map(|object| (object.modified, object.key))
        .collect();
    older.sort_unstable_by(|a, b| b.cmp(a));

    let mut deleted = Vec::new();
    for (_, key) in older.into_iter().skip(keep_latest - 1) {
        delete(executor, destination, &key).await?;
        deleted.push(key);
    }

    Ok(deleted)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredObject {
    pub key: String,
    pub size: u64,
    /// `YYYY-MM-DD HH:MM:SS`, so it sorts as text.
    pub modified: String,
}

/// The objects directly under `directory`.
pub async fn list(
    executor: &CommandExecutor,
    destination: &S3Destination,
    directory: &str,
) -> ExecResult<Vec<StoredObject>> {
    listed(executor, destination, directory, false).await
}

/// Every object under `directory`, however deep. An empty `directory` is the whole bucket.
pub async fn list_recursive(
    executor: &CommandExecutor,
    destination: &S3Destination,
    directory: &str,
) -> ExecResult<Vec<StoredObject>> {
    listed(executor, destination, directory, true).await
}

async fn listed(
    executor: &CommandExecutor,
    destination: &S3Destination,
    directory: &str,
    recursive: bool,
) -> ExecResult<Vec<StoredObject>> {
    let prefix = match directory {
        "" => String::new(),
        directory => format!("{directory}/"),
    };
    let mut listing = bounded(RcloneBuilder::new(RcloneCommand::Lsf))
        .files_only()
        .list_format(RcloneListFormat::PathSizeModified)
        .separator(RcloneSeparator::Tab)
        .source(destination.to_rclone_target(&prefix));
    if recursive {
        listing = listing.recursive();
    }
    let listing = succeeded(listing.execute(executor).await?)?;

    Ok(listing
        .stdout
        .lines()
        .filter_map(|line| {
            let mut fields = line.split('\t');
            let (name, size, modified) = (fields.next()?, fields.next()?, fields.next()?);
            Some(StoredObject {
                key: format!("{prefix}{name}"),
                size: size.parse().unwrap_or_default(),
                modified: modified.to_string(),
            })
        })
        .collect())
}

/// An unreachable bucket must fail a transfer or its housekeeping in seconds: rclone's own retry schedule keeps a
/// dead endpoint busy for minutes, and a backup that stopped a container for the transfer holds it down meanwhile.
pub fn bounded(rclone: RcloneBuilder) -> RcloneBuilder {
    rclone
        .retries(2)
        .low_level_retries(3)
        .connect_timeout("10s")
        .timeout("60s")
}

fn plain(key: &str) -> &str {
    key.strip_suffix(ENCRYPTED_SUFFIX).unwrap_or(key)
}

pub async fn delete(executor: &CommandExecutor, destination: &S3Destination, object_key: &str) -> ExecResult<()> {
    succeeded(
        bounded(RcloneBuilder::new(RcloneCommand::Delete))
            .source(destination.to_rclone_target(object_key))
            .execute(executor)
            .await?,
    )?;

    Ok(())
}

fn succeeded(output: ExecOutput) -> ExecResult<ExecOutput> {
    if output.success() {
        return Ok(output);
    }

    Err(ExecError::CommandFailed {
        code: output.status.code(),
        stderr: output.stderr,
    })
}
