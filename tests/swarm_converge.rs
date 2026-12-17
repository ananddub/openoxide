use app::services::deploy::swarm::converge::*;
use app::services::deploy::swarm::settings::UpdateConfig;
use serde_json::json;

const SEC: u64 = 1_000_000_000;

fn config(parallelism: Option<u64>, delay: Option<u64>, monitor: Option<u64>) -> UpdateConfig {
    UpdateConfig {
        parallelism,
        delay,
        monitor,
        ..UpdateConfig::default()
    }
}

#[test]
fn phase_timeout_uses_batches_monitor_and_delay() {
    // 5 replicas, 2 at a time -> 3 batches.
    assert_eq!(
        phase_timeout_ms(Some(&config(Some(2), Some(10 * SEC), Some(20 * SEC))), 5),
        3 * 20_000 + 2 * 10_000
    );
    // parallelism 0 updates everything in one batch.
    assert_eq!(
        phase_timeout_ms(Some(&config(Some(0), Some(10 * SEC), Some(20 * SEC))), 50),
        20_000
    );
    // defaults: parallelism 1, monitor 30s, delay 0.
    assert_eq!(phase_timeout_ms(None, 3), 90_000);
    assert_eq!(phase_timeout_ms(Some(&UpdateConfig::default()), 1), 30_000);
    // zero replicas still counts one batch.
    assert_eq!(phase_timeout_ms(None, 0), 30_000);
    // an explicit zero monitor stays zero.
    assert_eq!(phase_timeout_ms(Some(&config(Some(1), None, Some(0))), 4), 0);
}

#[test]
fn update_timeout_adds_phases_and_buffer_with_ten_minute_floor() {
    assert_eq!(update_timeout_ms(None, None, 1), MIN_UPDATE_TIMEOUT_MS);
    let big = config(Some(1), Some(60 * SEC), Some(60 * SEC));
    // 10 replicas: 10*60s + 9*60s = 1140s per phase.
    assert_eq!(
        update_timeout_ms(Some(&big), Some(&big), 10),
        2 * 1_140_000 + UPDATE_TIMEOUT_BUFFER_MS
    );
    assert_eq!(
        update_timeout_ms(Some(&config(Some(0), None, Some(SEC))), None, 3),
        MIN_UPDATE_TIMEOUT_MS
    );
}

#[test]
fn update_states_classify() {
    for (raw, success, progress, failure) in [
        ("completed", true, false, false),
        ("updating", false, true, false),
        ("rollback_started", false, true, false),
        ("paused", false, false, true),
        ("rollback_paused", false, false, true),
        ("rollback_completed", false, false, true),
        ("weird", false, false, false),
    ] {
        let state = UpdateState::parse(raw);
        assert_eq!(
            (state.is_success(), state.is_in_progress(), state.is_failure()),
            (success, progress, failure),
            "{raw}"
        );
    }
    assert_eq!(UpdateState::parse("weird"), UpdateState::Other("weird".into()));
    assert!(UpdateState::RollbackPaused.is_rollback() && !UpdateState::Paused.is_rollback());
}

fn snapshot(version: u64, state: Option<&str>, force: u64, started: &str) -> ServiceSnapshot {
    ServiceSnapshot {
        version_index: version,
        update_state: state.map(str::to_owned),
        update_message: Some("update paused due to failure".into()),
        update_started_at: Some(started.into()),
        force_update: Some(force),
    }
}

#[test]
fn old_versions_are_ignored_until_the_index_advances() {
    let mut tracker = Tracker::new(10, 7, 600_000);
    assert_eq!(
        tracker.observe(&snapshot(10, Some("completed"), 6, "t0")),
        Ok(Observation::Waiting)
    );
    assert_eq!(tracker.last_state(), "pending");
    assert_eq!(
        tracker.observe(&snapshot(11, Some("updating"), 7, "t1")),
        Ok(Observation::Waiting)
    );
    assert_eq!(tracker.last_state(), "updating");
    assert_eq!(
        tracker.observe(&snapshot(12, Some("completed"), 7, "t1")),
        Ok(Observation::Completed)
    );
}

#[test]
fn unexpected_force_update_means_superseded() {
    let mut tracker = Tracker::new(10, 7, 600_000);
    assert_eq!(
        tracker.observe(&snapshot(11, Some("updating"), 99, "t1")),
        Err(SUPERSEDED)
    );
}

#[test]
fn rollback_is_accepted_even_with_other_force_update() {
    let mut tracker = Tracker::new(10, 7, 600_000);
    let seen = tracker.observe(&snapshot(11, Some("rollback_started"), 6, "t1"));
    assert_eq!(seen, Ok(Observation::Waiting));
}

#[test]
fn changed_start_time_means_superseded() {
    let mut tracker = Tracker::new(10, 7, 600_000);
    tracker.observe(&snapshot(11, Some("updating"), 7, "t1")).unwrap();
    assert_eq!(
        tracker.observe(&snapshot(12, Some("updating"), 7, "t2")),
        Err(SUPERSEDED)
    );
}

#[test]
fn failure_states_report_message() {
    for state in ["paused", "rollback_paused", "rollback_completed"] {
        let mut tracker = Tracker::new(1, 1, 600_000);
        let seen = tracker.observe(&snapshot(2, Some(state), 1, "t")).unwrap();
        assert_eq!(
            seen,
            Observation::Failed {
                state: UpdateState::parse(state),
                message: Some("update paused due to failure".into())
            }
        );
    }
}

#[test]
fn missing_update_status_keeps_waiting() {
    let mut tracker = Tracker::new(1, 1, 600_000);
    assert_eq!(tracker.observe(&snapshot(2, None, 1, "t")), Ok(Observation::Waiting));
    assert_eq!(tracker.last_state(), "pending");
}

#[test]
fn timeout_is_checked_against_a_fake_clock() {
    let tracker = Tracker::new(1, 1, 600_000);
    let mut elapsed = 0;
    while !tracker.expired(elapsed) {
        elapsed += DEFAULT_POLL_INTERVAL_MS;
    }
    assert_eq!(elapsed, 600_000);
    assert_eq!(
        tracker.timeout_message(),
        "Swarm service update did not finish within 600 seconds (last state: pending)"
    );
}

#[test]
fn a_timeout_names_why_the_tasks_kept_failing() {
    let tracker = Tracker::new(1, 1, 600_000);

    assert_eq!(
        tracker.timeout_message_with(Some("No such image: redis:99, exit code 1")),
        "Swarm service update did not finish within 600 seconds (last state: pending). Latest task failure: No such image: redis:99, exit code 1"
    );
    assert_eq!(tracker.timeout_message_with(None), tracker.timeout_message());
}

fn task(
    version: u64,
    force: u64,
    state: &str,
    err: Option<&str>,
    message: Option<&str>,
    exit: Option<i64>,
) -> TaskInfo {
    TaskInfo {
        version_index: version,
        force_update: Some(force),
        state: state.into(),
        err: err.map(str::to_owned),
        message: message.map(str::to_owned),
        exit_code: exit,
    }
}

#[test]
fn latest_failed_task_of_this_update_is_formatted() {
    let tasks = [
        task(5, 7, "failed", Some("old failure"), None, Some(1)),
        task(9, 7, "rejected", Some("No such image: x"), None, None),
        task(12, 6, "failed", Some("previous update"), None, Some(2)),
        task(10, 7, "running", None, None, None),
    ];
    assert_eq!(latest_task_failure(&tasks, 7).as_deref(), Some("No such image: x"));
    let tasks = [task(
        3,
        7,
        "failed",
        Some(""),
        Some("task: non-zero exit (137)"),
        Some(137),
    )];
    assert_eq!(
        latest_task_failure(&tasks, 7).as_deref(),
        Some("task: non-zero exit (137), exit code 137")
    );
    let tasks = [task(3, 7, "orphaned", None, None, Some(0))];
    assert_eq!(latest_task_failure(&tasks, 7).as_deref(), Some("exit code 0"));
    assert_eq!(
        latest_task_failure(&[task(3, 7, "orphaned", None, None, None)], 7),
        None
    );
    assert_eq!(latest_task_failure(&[], 7), None);
}

#[test]
fn failure_messages_match_dokploy() {
    assert_eq!(
        failure_message(
            &UpdateState::RollbackCompleted,
            Some("rollback completed"),
            Some("boom, exit code 1")
        ),
        "Swarm service update rolled back: rollback completed. Latest task failure: boom, exit code 1"
    );
    assert_eq!(
        failure_message(&UpdateState::RollbackPaused, None, None),
        "Swarm service rollback paused"
    );
    assert_eq!(
        failure_message(&UpdateState::Paused, Some("x"), None),
        "Swarm service update paused: x"
    );
    assert_eq!(
        failure_message(&UpdateState::Paused, Some(""), Some("y")),
        "Swarm service update paused. Latest task failure: y"
    );
}

#[test]
fn snapshots_parse_from_docker_inspect_json() {
    let inspect = json!({
        "Version": {"Index": 42},
        "UpdateStatus": {"State": "updating", "Message": "m", "StartedAt": "2026-01-01T00:00:00Z"},
        "Spec": {"TaskTemplate": {"ForceUpdate": 3}},
    });
    let snapshot = ServiceSnapshot::from_inspect(&inspect);
    assert_eq!(snapshot.version_index, 42);
    assert_eq!(snapshot.update_state.as_deref(), Some("updating"));
    assert_eq!(snapshot.force_update, Some(3));
    assert_eq!(ServiceSnapshot::from_inspect(&json!({})), ServiceSnapshot::default());

    let parsed = TaskInfo::from_task(&json!({
        "Version": {"Index": 8}, "Spec": {"ForceUpdate": 3},
        "Status": {"State": "failed", "Err": "e", "ContainerStatus": {"ExitCode": 2}},
    }));
    assert_eq!(
        (
            parsed.version_index,
            parsed.force_update,
            parsed.state.as_str(),
            parsed.exit_code
        ),
        (8, Some(3), "failed", Some(2))
    );
}

#[test]
fn first_deploys_without_update_status_converge_when_all_tasks_run() {
    let running = task(1, 0, "running", None, None, None);
    assert!(all_tasks_running(&[running.clone(), running.clone()]));
    assert!(!all_tasks_running(&[running, task(2, 0, "starting", None, None, None)]));
    assert!(!all_tasks_running(&[]));
}

#[test]
fn spec_only_update_without_update_status_converges_when_tasks_run() {
    // Live `openoxide-svc-63_app`: version bumped 36265 -> 36266, no UpdateStatus, ForceUpdate 0, 1/1 running.
    let inspect = json!({
        "ID": "rlpogp5x58v0lsu1wjhmehqy7",
        "Version": {"Index": 36266},
        "Spec": {"Name": "openoxide-svc-63_app", "TaskTemplate": {"ForceUpdate": 0}, "Mode": {"Replicated": {"Replicas": 1}}},
        "PreviousSpec": {"Name": "openoxide-svc-63_app"},
    });
    let snapshot = ServiceSnapshot::from_inspect(&inspect);
    assert_eq!(snapshot.update_state, None);
    assert!(no_rollout_reported(36265, &snapshot));

    let mut tracker = Tracker::new(36265, 0, MIN_UPDATE_TIMEOUT_MS);
    assert_eq!(tracker.observe(&snapshot), Ok(Observation::Waiting));
    assert!(all_tasks_running(&[task(0, 0, "running", None, None, None)]));

    // A real rollout still waits for its UpdateStatus, and a first deploy is quiet.
    let updating = ServiceSnapshot {
        update_state: Some("updating".into()),
        ..snapshot.clone()
    };
    assert!(!no_rollout_reported(36265, &updating));
    assert!(no_rollout_reported(0, &updating));
}
