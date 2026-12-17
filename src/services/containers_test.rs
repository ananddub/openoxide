use std::future::pending;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::time::{Instant, sleep, timeout};

use super::{ContainerStat, IDLE_PAUSE, Latest, LiveContainer, publish_while_watched};

type Published = Vec<(Duration, Vec<LiveContainer>)>;

/// Counts the usage sources still alive.
#[derive(Default)]
struct Sources {
    started: AtomicUsize,
    dropped: AtomicUsize,
}

struct Alive(Arc<Sources>);

impl Drop for Alive {
    fn drop(&mut self) {
        self.0.dropped.fetch_add(1, Ordering::SeqCst);
    }
}

fn container(name: &str) -> LiveContainer {
    LiveContainer::parse(&format!("/{name}|||running|2026-12-07T10:00:00Z|0")).unwrap()
}

fn stat(name: &str, cpu_percent: f64) -> ContainerStat {
    ContainerStat {
        name: name.into(),
        compose_project: None,
        cpu_percent,
        mem_used: 1024,
        mem_limit: 2048,
    }
}

/// Sends a sample of `openoxide-svc-1` every `every` until the stream ends after `samples`.
async fn feed(latest: Arc<Latest>, every: Duration, samples: usize) {
    for n in 1..=samples {
        sleep(every).await;
        latest.record(stat("openoxide-svc-1", n as f64));
    }
}

async fn run(
    length: Duration,
    samples: usize,
    watched: impl AsyncFn() -> bool + Copy,
    listed: impl Fn() -> Vec<LiveContainer>,
) -> (Published, Arc<Sources>) {
    let began = Instant::now();
    let sources = Arc::new(Sources::default());
    let published = Mutex::new(Vec::new());
    let publisher = publish_while_watched(
        || watched(),
        |latest| {
            sources.started.fetch_add(1, Ordering::SeqCst);
            let alive = Alive(sources.clone());
            async move {
                let _alive = alive;
                feed(latest, Duration::from_secs(1), samples).await;
                if samples == usize::MAX {
                    pending::<()>().await;
                }
            }
        },
        || std::future::ready(Some(listed())),
        |_, containers| {
            published.lock().unwrap().push((began.elapsed(), containers));
            std::future::ready(())
        },
    );
    let _ = timeout(length, publisher).await;
    (published.into_inner().unwrap(), sources)
}

fn cpu(published: &Published) -> Vec<Option<f64>> {
    published
        .iter()
        .map(|(_, containers)| containers[0].cpu_percent)
        .collect()
}

#[tokio::test(start_paused = true)]
async fn each_sample_is_published_as_it_arrives_from_one_source() {
    let listed = || vec![container("openoxide-svc-1")];
    let (published, sources) = run(Duration::from_millis(3_500), usize::MAX, async || true, listed).await;

    // Nothing goes out before the first measurement.
    assert_eq!(published[0].0, Duration::from_secs(1));
    assert_eq!(cpu(&published).first(), Some(&Some(1.0)));
    assert!(cpu(&published).contains(&Some(3.0)));
    assert_eq!(sources.started.load(Ordering::SeqCst), 1);
}

#[tokio::test(start_paused = true)]
async fn an_ended_source_is_reopened_and_its_usage_expires() {
    let listed = || vec![container("openoxide-svc-1")];
    let (published, sources) = run(Duration::from_millis(3_500), 0, async || true, listed).await;

    assert!(sources.started.load(Ordering::SeqCst) >= 3);
    assert!(published.is_empty());

    let (published, _) = run(Duration::from_secs(12), 1, async || true, listed).await;
    assert!(cpu(&published).contains(&Some(1.0)));
}

#[tokio::test(start_paused = true)]
async fn silent_containers_are_published_without_usage_after_warming_up() {
    let listed = || vec![container("openoxide-svc-2")];
    let (published, _) = run(Duration::from_secs(8), usize::MAX, async || true, listed).await;

    assert!(published[0].0 >= super::WARM_UP);
    assert!(cpu(&published).iter().all(Option::is_none));
}

#[tokio::test(start_paused = true)]
async fn removed_and_added_containers_are_picked_up() {
    let listings = AtomicUsize::new(0);
    let listed = || match listings.fetch_add(1, Ordering::SeqCst) {
        0 => vec![container("openoxide-svc-1")],
        1 => Vec::new(),
        _ => vec![container("openoxide-svc-1"), container("openoxide-svc-2")],
    };
    let (published, _) = run(Duration::from_millis(5_500), usize::MAX, async || true, listed).await;

    let sizes: Vec<usize> = published.iter().map(|(_, containers)| containers.len()).collect();
    assert!(sizes.contains(&0), "{sizes:?}");
    assert_eq!(sizes.last(), Some(&2), "{sizes:?}");
}

#[tokio::test(start_paused = true)]
async fn losing_the_last_viewer_drops_the_source() {
    let watching = AtomicBool::new(true);
    let watched = async || watching.load(Ordering::SeqCst);
    let leave = async {
        sleep(Duration::from_millis(2_500)).await;
        watching.store(false, Ordering::SeqCst);
    };
    let listed = || vec![container("openoxide-svc-1")];
    let ((published, sources), ()) = tokio::join!(run(IDLE_PAUSE * 6, usize::MAX, watched, listed), leave);

    assert_eq!(sources.started.load(Ordering::SeqCst), 1);
    assert_eq!(sources.dropped.load(Ordering::SeqCst), 1);
    assert!(published.iter().all(|(at, _)| *at <= Duration::from_millis(3_000)));
}

#[test]
fn usage_is_matched_by_name_and_only_to_running_containers() {
    let latest = Latest::default();
    latest.record(stat("openoxide-svc-1", 12.5));
    latest.record(stat("openoxide-svc-3", 1.0));
    let stopped = LiveContainer::parse("/openoxide-svc-3|||exited|2026-12-07T10:00:00Z|0").unwrap();
    let mut containers = vec![container("openoxide-svc-1"), stopped];

    assert!(latest.apply(&mut containers));
    assert_eq!(
        (containers[0].cpu_percent, containers[0].mem_used),
        (Some(12.5), Some(1024))
    );
    assert_eq!(containers[1].cpu_percent, None);
}

#[test]
fn swarm_stack_tasks_belong_to_their_service() {
    let line = "/openoxide-svc-63_app.1.uktfyrtfre86x7pl3e7pd6wqj|/opt/openoxide/compose/openoxide-svc-63|openoxide-svc-63_app|running|2026-12-07T10:00:00Z|0";
    let task = LiveContainer::parse(line).unwrap();
    assert_eq!(
        (task.service_id, task.service.as_deref(), task.state.as_str()),
        (63, Some("app"), "running")
    );

    let by_namespace = LiveContainer::parse("/web.1.x|/opt/openoxide/compose/openoxide-svc-7||running||0").unwrap();
    assert_eq!(by_namespace.service_id, 7);
    assert_eq!(super::panel_service_id("openoxide-svc-12-db-1"), Some(12));
    assert_eq!(super::panel_service_id("openoxide-svc-12x"), None);
}
