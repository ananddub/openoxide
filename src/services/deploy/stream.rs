//! Feeds a running command's output to the deployment log line by line, so a long step shows
//! progress while it runs instead of when it ends.

use std::collections::VecDeque;
use std::pin::pin;
use std::time::Duration;

use builder::{LineSplitter, Plan};
use os::exec::{CommandExecutor, ExecError, ExecExitStatus, ExecResult, ExecStreamEvent};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use crate::jobs::deploy_log::DeployLog;

const ERROR_TAIL_LINES: usize = 40;
/// An idle limit that never comes.
const NEVER: Duration = Duration::from_secs(365 * 24 * 60 * 60);

/// Runs a streaming command, logging each output line as it arrives. Cancelling a deployment
/// drops this future, which stops the command. A failure carries the last lines of output.
pub(super) async fn follow<Fut>(
    log: &mut DeployLog,
    start: impl FnOnce(mpsc::Sender<ExecStreamEvent>) -> Fut,
) -> ExecResult<()>
where
    Fut: Future<Output = ExecResult<ExecExitStatus>>,
{
    follow_until_idle(log, NEVER, start).await
}

/// [`follow`] that gives up, stopping the command, once it has printed nothing for `idle`. A transfer
/// from a server that went quiet would otherwise hold the deployment until its deadline.
pub async fn follow_until_idle<Fut>(
    log: &mut DeployLog,
    idle: Duration,
    start: impl FnOnce(mpsc::Sender<ExecStreamEvent>) -> Fut,
) -> ExecResult<()>
where
    Fut: Future<Output = ExecResult<ExecExitStatus>>,
{
    let (sender, mut events) = mpsc::channel(256);
    let mut quiet = pin!(tokio::time::sleep(idle));
    let mut run = pin!(start(sender));
    let (mut stdout, mut stderr) = (LineSplitter::new(), LineSplitter::new());
    let mut tail = VecDeque::with_capacity(ERROR_TAIL_LINES);
    let mut status = None;

    loop {
        let lines = tokio::select! {
            result = &mut run, if status.is_none() => {
                status = Some(result);
                continue;
            }
            event = events.recv() => match event {
                Some(ExecStreamEvent::Stdout(bytes)) => stdout.push(&bytes),
                Some(ExecStreamEvent::Stderr(bytes)) => stderr.push(&bytes),
                None => break,
            },
            () = &mut quiet, if status.is_none() => {
                return Err(ExecError::Timeout { seconds: idle.as_secs() });
            }
        };
        quiet.as_mut().reset(tokio::time::Instant::now() + idle);
        for line in lines {
            record(log, &mut tail, line).await;
        }
    }
    for line in stdout.finish().into_iter().chain(stderr.finish()) {
        record(log, &mut tail, line).await;
    }

    let status = match status {
        Some(status) => status,
        None => run.await,
    }?;
    if status.success() {
        return Ok(());
    }
    Err(ExecError::CommandFailed {
        code: status.code(),
        stderr: tail.into_iter().collect::<Vec<_>>().join("\n"),
    })
}

/// Runs a build plan, logging each clean output line while its commands are still running.
pub(super) async fn follow_plan(plan: &Plan, executor: &CommandExecutor, log: &mut DeployLog) -> ExecResult<()> {
    let (lines, mut received) = mpsc::unbounded_channel::<String>();
    let cancel = CancellationToken::new();
    let mut run = pin!(plan.run_streamed(executor, &cancel, move |line| {
        let _ = lines.send(line.to_owned());
    }));
    let mut result = None;

    loop {
        tokio::select! {
            outcome = &mut run, if result.is_none() => result = Some(outcome),
            line = received.recv() => match line {
                Some(line) => log.output_live(&format!("{line}\n")).await,
                None => break,
            },
        }
    }
    match result {
        Some(result) => result,
        None => run.await,
    }
}

async fn record(log: &mut DeployLog, tail: &mut VecDeque<String>, line: String) {
    log.output_live(&format!("{line}\n")).await;
    if tail.len() == ERROR_TAIL_LINES {
        tail.pop_front();
    }
    tail.push_back(line);
}
