//! The update state machine. Every transition is journalled first, so a restarted updater either
//! finishes the job or rolls it back.

use super::journal::{Phase, Run, Store, unix_now};

/// One installation flavour. Every step must be safe to repeat after a crash.
pub trait Host: Send + Sync {
    /// Downloads and verifies the release without touching the running panel.
    fn prepare(&self) -> impl Future<Output = Result<(), String>> + Send;
    fn stop(&self) -> impl Future<Output = Result<(), String>> + Send;
    fn backup(&self) -> impl Future<Output = Result<(), String>> + Send;
    fn activate(&self) -> impl Future<Output = Result<(), String>> + Send;
    fn migrate(&self) -> impl Future<Output = Result<(), String>> + Send;
    fn start(&self) -> impl Future<Output = Result<(), String>> + Send;
    /// Waits until `version` has booted after `since` and answers requests.
    fn healthy(&self, version: &str, since: i64) -> impl Future<Output = Result<(), String>> + Send;
    /// Puts the previous release back, and its database when `database` is set.
    fn restore(&self, database: bool) -> impl Future<Output = Result<(), String>> + Send;
}

pub async fn run(store: &Store, host: &impl Host, run: &mut Run) -> std::io::Result<()> {
    match run.phase {
        Phase::Queued | Phase::Verifying => update(store, host, run).await,
        Phase::Stopping | Phase::BackingUp | Phase::Activating | Phase::Migrating | Phase::Starting => {
            roll_back(store, host, run, "The updater was interrupted mid-update.".into()).await
        }
        Phase::RollingBack => {
            let reason = run.error.clone().unwrap_or_else(|| "The update failed.".into());
            roll_back(store, host, run, reason).await
        }
        Phase::Agents | Phase::Completed | Phase::RolledBack | Phase::Failed => Ok(()),
    }
}

async fn update(store: &Store, host: &impl Host, run: &mut Run) -> std::io::Result<()> {
    enter(store, run, Phase::Verifying, "Downloading and verifying the release.")?;
    if let Err(error) = host.prepare().await {
        run.error = Some(error);
        return enter(
            store,
            run,
            Phase::Failed,
            "Preflight failed; the panel was not touched.",
        );
    }

    store.hold(&run.id)?;
    match cut_over(store, host, run).await {
        Ok(()) => commit(store, run),
        Err(reason) => roll_back(store, host, run, reason).await,
    }
}

async fn cut_over(store: &Store, host: &impl Host, run: &mut Run) -> Result<(), String> {
    step(store, run, Phase::Stopping, "Stopping the panel.")?;
    host.stop().await?;

    step(store, run, Phase::BackingUp, "Backing up the database.")?;
    host.backup().await?;
    run.backup_complete = true;

    step(store, run, Phase::Activating, "Installing the new release.")?;
    host.activate().await?;

    step(store, run, Phase::Migrating, "Migrating the database.")?;
    host.migrate().await?;

    step(
        store,
        run,
        Phase::Starting,
        "Starting the new panel and checking its health.",
    )?;
    let since = unix_now();
    host.start().await?;
    host.healthy(&run.to_version, since).await
}

/// The point of no return: once the hold is lifted the database takes writes and is never restored.
fn commit(store: &Store, run: &mut Run) -> std::io::Result<()> {
    let message = format!("The panel is healthy on {}.", run.to_version);
    let next = if run.agents.is_empty() {
        Phase::Completed
    } else {
        Phase::Agents
    };
    enter(store, run, next, &message)?;
    store.release_hold()
}

async fn roll_back(store: &Store, host: &impl Host, run: &mut Run, reason: String) -> std::io::Result<()> {
    run.error = Some(reason.clone());
    // Without the hold the panel may have accepted writes that restoring the backup would destroy.
    if run.backup_complete && !store.holds(&run.id) {
        return enter(
            store,
            run,
            Phase::Failed,
            "The update was left unfinished for too long; the database was not touched. Check the panel manually.",
        );
    }
    store.hold(&run.id)?;
    enter(store, run, Phase::RollingBack, &format!("Rolling back: {reason}"))?;

    let restored = async {
        host.stop().await?;
        host.restore(run.backup_complete).await?;
        let since = unix_now();
        host.start().await?;
        host.healthy(&run.from_version, since).await
    }
    .await;

    match restored {
        Ok(()) => {
            let message = format!("Restored {}; no data was lost.", run.from_version);
            enter(store, run, Phase::RolledBack, &message)?;
        }
        Err(error) => {
            let message = format!(
                "Rollback failed: {error}. The backup is kept in {}.",
                store.run_dir(&run.id).display()
            );
            enter(store, run, Phase::Failed, &message)?;
        }
    }
    store.release_hold()
}

fn enter(store: &Store, run: &mut Run, phase: Phase, message: &str) -> std::io::Result<()> {
    run.phase = phase;
    if matches!(phase, Phase::Failed | Phase::RolledBack) {
        run.skip_pending_agents();
    }
    run.note(message);
    store.save(run)
}

/// A journalled step of the cutover, which also keeps the hold from expiring.
fn step(store: &Store, run: &mut Run, phase: Phase, message: &str) -> Result<(), String> {
    store
        .hold(&run.id)
        .and_then(|()| enter(store, run, phase, message))
        .map_err(|e| format!("Could not record progress: {e}"))
}
