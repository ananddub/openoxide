use crate::utils::backup::database::destination::S3Destination;
use crate::utils::exec::{CommandExecutor, ExecError, ExecOutput, ExecResult};
use crate::utils::rclone::{RcloneBuilder, RcloneCommand, RcloneListFormat, RcloneSeparator};

/// Deletes all but the `keep_latest` newest objects of `current`'s kind (same extension, e.g. `.tar` or
/// `.dump.gz`) directly under `directory`, returning the deleted keys. `current` is always one of those kept, and a `keep_latest` of zero keeps everything.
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
    let listing = succeeded(
        RcloneBuilder::new(RcloneCommand::Lsf)
            .files_only()
            .list_format(RcloneListFormat::PathSizeModified)
            .separator(RcloneSeparator::Tab)
            .source(destination.to_rclone_target(&format!("{directory}/")))
            .execute(executor)
            .await?,
    )?;

    let suffix = current
        .rsplit('/')
        .next()
        .and_then(|name| name.split_once('.'))
        .map_or(".tar", |(_, ext)| ext);
    let suffix = format!(".{}", suffix.trim_start_matches('.'));
    let mut older: Vec<(&str, String)> = listing
        .stdout
        .lines()
        .filter_map(|line| {
            let mut fields = line.split('\t');
            let (name, modified) = (fields.next()?, fields.nth(1)?);
            let key = format!("{directory}/{name}");
            (name.ends_with(&suffix) && key != current).then_some((modified, key))
        })
        .collect();
    older.sort_unstable_by(|a, b| b.cmp(a));

    let mut deleted = Vec::new();
    for (_, key) in older.into_iter().skip(keep_latest - 1) {
        delete(executor, destination, &key).await?;
        deleted.push(key);
    }

    Ok(deleted)
}

pub async fn delete(executor: &CommandExecutor, destination: &S3Destination, object_key: &str) -> ExecResult<()> {
    succeeded(
        RcloneBuilder::new(RcloneCommand::Delete)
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
