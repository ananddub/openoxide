use std::time::{Duration, SystemTime, UNIX_EPOCH};

use laravel::console::{Console, command};
use laravel_console::console::{ConsoleInternals as _, Invoke, trap_stop};
use tokio::task::JoinSet;

/// Run the panel, queue worker, scheduler and Reverb in a single process.
#[command("serve:all")]
pub async fn serve_all(console: &mut Console) -> laravel::Result<u8> {
    if console.is_captured() {
        console.error("the `serve:all` command requires the application's binary");
        return Ok(1);
    }

    let invoke = Invoke::current();
    let mut stop = trap_stop(console)?;
    let mut members: JoinSet<(&'static str, u8)> = JoinSet::new();

    let trimmer = tokio::spawn(trim_memory());
    spawn_command(&mut members, &invoke, &["serve"]);
    // Deploys get their own workers so periodic jobs (log syncs, heartbeats) can never starve them.
    spawn_command(
        &mut members,
        &invoke,
        &["queue:work", "--queue=deploys", "--concurrency=4"],
    );
    spawn_command(
        &mut members,
        &invoke,
        &["queue:work", "--queue=default", "--concurrency=4"],
    );
    let scheduler = invoke.clone();
    let scheduler_stop = stop.clone();
    members.spawn(async move { ("schedule:run", run_scheduler(scheduler, scheduler_stop).await) });
    if std::env::var("BROADCAST_CONNECTION").is_ok_and(|connection| connection == "reverb") {
        spawn_command(&mut members, &invoke, &["reverb:start"]);
    }

    // Each member traps the same stop signal and winds down on its own, so wait for all of them.
    // A member ending before the signal means the container should restart.
    let mut code = 0;
    while let Some(finished) = members.join_next().await {
        if !*stop.borrow_and_update() && code == 0 {
            let (name, status) = finished.unwrap_or(("unknown", 1));
            console.error(format!(
                "`{name}` stopped unexpectedly (status {status}), stopping `serve:all`"
            ));
            code = status.max(1);
            members.abort_all();
        }
    }

    trimmer.abort();
    Ok(code)
}

fn spawn_command(members: &mut JoinSet<(&'static str, u8)>, invoke: &Invoke, arguments: &[&'static str]) {
    let invoke = invoke.clone();
    let arguments = arguments.to_vec();
    members.spawn(async move { (arguments[0], run_command(&invoke, &arguments).await) });
}

async fn run_command(invoke: &Invoke, arguments: &[&str]) -> u8 {
    let arguments = arguments.iter().map(Into::into).collect();
    let mut console = Console::terminal();
    (invoke.0)(arguments, &mut console).await
}

/// `schedule:work` starts a child process each minute; run the same `schedule:run` in-process instead.
async fn run_scheduler(invoke: Invoke, mut stop: tokio::sync::watch::Receiver<bool>) -> u8 {
    let mut last_minute = None;
    loop {
        let since_epoch = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
        let minute = since_epoch.as_secs() / 60;
        if last_minute != Some(minute) {
            last_minute = Some(minute);
            run_command(&invoke, &["schedule:run", "--no-interaction", "--silent-when-idle"]).await;
        }
        let wait = Duration::from_secs(60)
            - Duration::from_nanos(u64::try_from(since_epoch.as_nanos() % 60_000_000_000).unwrap_or(0));
        tokio::select! {
            biased;
            Ok(()) = stop.changed() => return 0,
            () = tokio::time::sleep(wait) => {}
        }
    }
}

/// The kernel keeps every code page the process ever touched mapped, and that counts against the
/// container; hand idle ones back so only the working set stays resident.
async fn trim_memory() {
    loop {
        tokio::time::sleep(Duration::from_secs(10)).await;
        page_out_executable();
    }
}

fn page_out_executable() {
    let Ok(exe) = std::env::current_exe() else { return };
    let Ok(maps) = std::fs::read_to_string("/proc/self/maps") else {
        return;
    };
    let exe = exe.to_string_lossy();
    for line in maps.lines().filter(|line| line.ends_with(exe.as_ref())) {
        let mut fields = line.split_whitespace();
        let (Some(range), Some(permissions)) = (fields.next(), fields.next()) else {
            continue;
        };
        if permissions.contains('w') {
            continue;
        }
        let Some((start, end)) = range.split_once('-') else {
            continue;
        };
        let (Ok(start), Ok(end)) = (usize::from_str_radix(start, 16), usize::from_str_radix(end, 16)) else {
            continue;
        };
        // SAFETY: the range is a read-only file mapping of this binary; paging it out only drops
        // resident pages, which fault back in from the file on the next access.
        unsafe { libc::madvise(start as *mut libc::c_void, end - start, libc::MADV_PAGEOUT) };
    }
}
