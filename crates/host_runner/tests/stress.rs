//! Hard limits: RAM caps, leak behaviour, output back-pressure, cancellation and CPU aborts.
//! Tests share one process, so they take a lock: RSS readings must not see each other's work.
mod common;
use agent_grpc::v1::*;
use common::*;
use host_runner::modules::{ModuleStore, sha256_hex};
use host_runner::sandbox::{Chunk, ChunkKind, RunRequest, Sink, TrapKind};
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::{Duration, Instant};
use tokio::sync::mpsc;
use tokio_stream::StreamExt;
use tokio_stream::wrappers::ReceiverStream;

static SERIAL: Mutex<()> = Mutex::new(());
fn serial() -> MutexGuard<'static, ()> {
    SERIAL.lock().unwrap_or_else(|p| p.into_inner())
}

const MIB: u64 = 1 << 20;

fn req(op: &str) -> RunRequest {
    RunRequest {
        op: op.into(),
        ..Default::default()
    }
}

fn install(store: &ModuleStore, name: &str, version: &str, wasm: &[u8]) -> Arc<host_runner::modules::LoadedModule> {
    store.install(name, version, wasm, &sha256_hex(wasm)).unwrap()
}

fn process_gone(pid: i32) -> bool {
    !Path::new(&format!("/proc/{pid}")).exists()
}

async fn wait_for(mut cond: impl FnMut() -> bool, within: Duration) -> bool {
    let end = Instant::now() + within;
    while Instant::now() < end {
        if cond() {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    cond()
}

// (a) ---------------------------------------------------------------------------------------

#[test]
fn ram_cap_trap_is_clean_and_host_rss_stays_flat() {
    let _g = serial();
    let tmp = tempfile::tempdir().unwrap();
    let sb = sandbox(64 * MIB, tmp.path());
    let store = ModuleStore::open(tmp.path().join("m"), sb.clone()).unwrap();
    let oom = install(&store, "oom", "1", &oom_guest());
    let greedy = install(&store, "greedy", "1", &greedy_guest(1_024));
    let limited = |mem| RunRequest {
        mem_limit_bytes: mem,
        ..req("go")
    };

    // Warm up so allocator/code caches are in the baseline.
    sb.run(&oom.module, &limited(8 * MIB));
    let before = rss_bytes();
    for _ in 0..40 {
        // Page-by-page growth hits the 8 MiB memory ceiling ...
        let out = sb.run(&oom.module, &limited(8 * MIB));
        assert_eq!(out.trap, TrapKind::Oom, "{out:?}");
        // ... and a single 64 MiB grow traps before allocating.
        let out = sb.run(&greedy.module, &limited(8 * MIB));
        assert_eq!(out.trap, TrapKind::Oom, "{out:?}");
        assert!(!out.ok);
    }
    // Wasmi rejects page counts beyond the wasm32 address space before consulting the limiter.
    let invalid = install(&store, "invalid-grow", "1", &greedy_guest(100_000));
    let out = sb.run(&invalid.module, &limited(8 * MIB));
    assert!(
        out.ok,
        "invalid growth must return -1 and leave memory unchanged: {out:?}"
    );

    let grown = rss_bytes().saturating_sub(before);
    assert!(
        grown < 24 * MIB,
        "RSS grew by {} MiB across 80 capped runs",
        grown / MIB
    );

    // A request above the host ceiling is clamped to it, so even "unlimited" cannot exceed 64 MiB.
    let t = Instant::now();
    let out = sb.run(&oom.module, &limited(1 << 40));
    assert_eq!(out.trap, TrapKind::Oom, "{out:?}");
    assert!(rss_bytes().saturating_sub(before) < 96 * MIB);
    assert!(t.elapsed() < Duration::from_secs(10));
    let ok = install(&store, "ok", "1", &echo_guest("fine"));
    assert_eq!(sb.run(&ok.module, &req("x")).output, "fine");
}

// (b) ---------------------------------------------------------------------------------------

#[test]
fn thousand_invocations_with_hot_swaps_keep_memory_bounded() {
    let _g = serial();
    let tmp = tempfile::tempdir().unwrap();
    let sb = sandbox(64 * MIB, tmp.path());
    let dir = tmp.path().join("m");
    let store = ModuleStore::open(&dir, sb.clone()).unwrap();
    let versions: Vec<Vec<u8>> = (0..10).map(|i| echo_guest(&format!("v{i}"))).collect();

    let mut retired: Vec<Weak<host_runner::modules::LoadedModule>> = Vec::new();
    let mut current = install(&store, "echo", "0", &versions[0]);
    let mut baseline = 0;
    let mut swaps = 0;
    for i in 0..1000usize {
        if i % 10 == 0 && i > 0 {
            let next = install(&store, "echo", &i.to_string(), &versions[(i / 10) % versions.len()]);
            retired.push(Arc::downgrade(&std::mem::replace(&mut current, next)));
            swaps += 1;
        }
        let active = store.get("echo").unwrap();
        let out = sb.run(&active.module, &req("x"));
        assert!(out.ok, "run {i}: {out:?}");
        assert_eq!(out.output, format!("v{}", (i / 10) % versions.len()));
        if i == 200 {
            baseline = rss_bytes(); // after caches, thread stacks and allocator arenas settled
        }
    }
    assert_eq!(swaps, 99);
    let grown = rss_bytes().saturating_sub(baseline);
    assert!(
        grown < 32 * MIB,
        "RSS grew {} MiB over 800 runs and ~80 swaps",
        grown / MIB
    );

    // Every retired module's compiled code is released once nothing runs on it.
    let live = retired.iter().filter(|w| w.upgrade().is_some()).count();
    assert_eq!(live, 0, "{live} retired modules are still alive");

    // On disk: one active file, one `.prev`, a manifest, and nothing staged.
    let mut files: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    files.sort();
    assert_eq!(files, [".staging", "echo.wasm", "echo.wasm.prev", "manifest.json"]);
    assert_eq!(std::fs::read_dir(dir.join(".staging")).unwrap().count(), 0);
}

// (c) ---------------------------------------------------------------------------------------

const FLOOD_CHUNKS: u32 = 800; // x 64 KiB = 50 MiB

#[test]
fn flood_with_slow_consumer_is_back_pressured_not_buffered() {
    let _g = serial();
    let tmp = tempfile::tempdir().unwrap();
    let sb = sandbox_with(64 * MIB, tmp.path(), |c| c.max_stream_timeout = Duration::from_secs(60));
    let store = ModuleStore::open(tmp.path().join("m"), sb.clone()).unwrap();
    let flood = install(&store, "flood", "1", &flood_guest(FLOOD_CHUNKS));

    let (tx, mut rx) = mpsc::channel::<Chunk>(2);
    let before = rss_bytes();
    let runner = {
        let sb = sb.clone();
        let module = flood.clone();
        std::thread::spawn(move || sb.run_stream(&module.module, &req("go"), Sink::new(tx)))
    };
    let started = Instant::now();
    let (mut bytes, mut frames, mut deepest, mut peak_rss) = (0usize, 0u32, 0usize, 0u64);
    // Slow consumer: 1 ms per frame while the guest could produce 50 MiB in milliseconds.
    while let Some(c) = rx.blocking_recv() {
        assert_eq!(c.kind, ChunkKind::Data);
        assert!(c.data.len() <= agent_grpc::MAX_CHUNK_BYTES);
        deepest = deepest.max(rx.len());
        bytes += c.data.len();
        frames += 1;
        if frames % 50 == 0 {
            peak_rss = peak_rss.max(rss_bytes());
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    let out = runner.join().unwrap();
    assert!(out.ok, "{out:?}");
    assert_eq!(bytes, FLOOD_CHUNKS as usize * 65536);
    assert!(deepest <= 2, "queue held {deepest} chunks");
    assert!(
        started.elapsed() >= Duration::from_millis(700),
        "guest was not throttled"
    );
    let grown = peak_rss.saturating_sub(before);
    assert!(
        grown < 24 * MIB,
        "RSS grew {} MiB while 50 MiB flowed through",
        grown / MIB
    );
}

#[test]
fn stalled_consumer_hits_the_deadline_instead_of_hanging_or_growing() {
    let _g = serial();
    let tmp = tempfile::tempdir().unwrap();
    let sb = sandbox(64 * MIB, tmp.path());
    let store = ModuleStore::open(tmp.path().join("m"), sb.clone()).unwrap();
    let flood = install(&store, "flood", "1", &flood_guest(FLOOD_CHUNKS));
    let (tx, rx) = mpsc::channel::<Chunk>(2);
    let before = rss_bytes();
    let t = Instant::now();
    // The receiver is alive but never read: the guest blocks in emit_chunk until its deadline.
    let out = sb.run_stream(
        &flood.module,
        &RunRequest {
            timeout_ms: 300,
            ..req("go")
        },
        Sink::new(tx),
    );
    assert_eq!(out.trap, TrapKind::Timeout, "{out:?}");
    assert!(t.elapsed() < Duration::from_secs(2), "{:?}", t.elapsed());
    assert!(rx.len() <= 2);
    assert!(rss_bytes().saturating_sub(before) < 16 * MIB);
}

#[tokio::test(flavor = "multi_thread")]
async fn grpc_flood_delivers_50_mib_while_heartbeats_stay_responsive() {
    let mut h = start_host_with(false, |c| c.max_stream_timeout = Duration::from_secs(60)).await;
    let wasm = flood_guest(FLOOD_CHUNKS);
    push(&mut h, "flood", &wasm).await;

    let (hb_tx, hb_rx) = mpsc::channel(4);
    let mut hb = h
        .client
        .heartbeat(ReceiverStream::new(hb_rx))
        .await
        .unwrap()
        .into_inner();
    let mut stream = h
        .client
        .invoke(InvokeRequest {
            module: "flood".into(),
            action: "go".into(),
            timeout_ms: 60_000,
            ..Default::default()
        })
        .await
        .unwrap()
        .into_inner();
    let (mut bytes, mut frames, mut worst_hb) = (0usize, 0u32, Duration::ZERO);
    let mut terminal = None;
    while let Some(frame) = stream.next().await {
        let frame = frame.unwrap();
        match InvokeChunkKind::try_from(frame.kind).unwrap() {
            InvokeChunkKind::InvokeChunkData => bytes += frame.data.len(),
            InvokeChunkKind::InvokeChunkResult => terminal = Some(frame),
            other => panic!("unexpected {other:?}"),
        }
        frames += 1;
        if frames % 100 == 0 {
            let t = Instant::now();
            hb_tx.send(HeartbeatRequest { seq: u64::from(frames) }).await.unwrap();
            assert_eq!(hb.next().await.unwrap().unwrap().seq, u64::from(frames));
            worst_hb = worst_hb.max(t.elapsed());
        }
    }
    assert_eq!(bytes, FLOOD_CHUNKS as usize * 65536);
    assert_eq!(terminal.unwrap().trap, agent_grpc::v1::TrapKind::TrapNone as i32);
    assert!(
        worst_hb < Duration::from_millis(500),
        "heartbeat stalled for {worst_hb:?}"
    );
}

// (d) ---------------------------------------------------------------------------------------

/// A `docker` stand-in that records its pid and then sleeps, so we can watch it die.
fn fake_docker(bin: &Path, pidfile: &Path) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::create_dir_all(bin).unwrap();
    let script = bin.join("docker");
    std::fs::write(
        &script,
        format!("#!/bin/sh\necho $$ > {}\nexec sleep 60\n", pidfile.display()),
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
}

async fn push(h: &mut TestHost, name: &str, wasm: &[u8]) {
    push_version(h, name, "1", wasm).await
}

async fn push_version(h: &mut TestHost, name: &str, version: &str, wasm: &[u8]) {
    let mut chunks: Vec<ModuleChunk> = wasm
        .chunks(agent_grpc::MAX_CHUNK_BYTES)
        .map(|c| ModuleChunk {
            data: c.to_vec(),
            ..Default::default()
        })
        .collect();
    chunks[0].name = name.into();
    chunks[0].version = version.into();
    chunks[0].sha256 = sha256_hex(wasm);
    chunks[0].total_size = wasm.len() as u64;
    let ack = h
        .client
        .push_module(tokio_stream::iter(chunks))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(ack.status, ModuleStatus::Loaded as i32, "{ack:?}");
}

const SLEEPER: &str = r#"{"program":"docker","args":["ps"],"stream":true}"#;

async fn sleeper_host() -> (TestHost, std::path::PathBuf) {
    let bin = tempfile::tempdir().unwrap().keep();
    let pidfile = bin.join("pid");
    fake_docker(&bin.join("bin"), &pidfile);
    let bins = bin.join("bin");
    let mut h = start_host_with(false, move |c| c.policy.bin_dirs = vec![bins]).await;
    push(&mut h, "exec", &exec_guest()).await;
    (h, pidfile)
}

async fn read_pid(pidfile: &Path) -> i32 {
    assert!(
        wait_for(
            || pidfile.exists() && !std::fs::read_to_string(pidfile).unwrap_or_default().trim().is_empty(),
            Duration::from_secs(5)
        )
        .await
    );
    std::fs::read_to_string(pidfile).unwrap().trim().parse().unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn cancelling_the_stream_kills_the_subprocess() {
    let (mut h, pidfile) = sleeper_host().await;
    let stream = h
        .client
        .invoke(InvokeRequest {
            module: "exec".into(),
            action: "run".into(),
            payload: SLEEPER.into(),
            timeout_ms: 60_000,
            ..Default::default()
        })
        .await
        .unwrap()
        .into_inner();
    let pid = read_pid(&pidfile).await;
    assert!(!process_gone(pid), "child should be running");
    drop(stream); // client cancels / link cut: RST_STREAM reaches the host
    assert!(
        wait_for(|| process_gone(pid), Duration::from_secs(3)).await,
        "pid {pid} outlived the cancelled stream"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn timeout_kills_the_subprocess_and_reports_the_error() {
    let (mut h, pidfile) = sleeper_host().await;
    let started = Instant::now();
    let mut stream = h
        .client
        .invoke(InvokeRequest {
            module: "exec".into(),
            action: "run".into(),
            payload: SLEEPER.into(),
            timeout_ms: 400,
            ..Default::default()
        })
        .await
        .unwrap()
        .into_inner();
    let mut last = None;
    while let Some(f) = stream.next().await {
        last = Some(f.unwrap());
    }
    let last = last.expect("terminal frame");
    assert_eq!(last.kind, InvokeChunkKind::InvokeChunkError as i32, "{last:?}");
    assert!(String::from_utf8_lossy(&last.data).contains("timeout"), "{last:?}");
    assert!(started.elapsed() < Duration::from_secs(3));
    let pid = read_pid(&pidfile).await;
    assert!(process_gone(pid), "pid {pid} survived the timeout");
}

#[tokio::test(flavor = "multi_thread")]
async fn mid_push_cut_leaves_active_and_prev_intact_and_no_tmp_files() {
    let mut h = start_host(false).await;
    let (v1, v2, v3) = (echo_guest("1"), echo_guest("2"), echo_guest("3"));
    push_version(&mut h, "echo", "1", &v1).await;
    push_version(&mut h, "echo", "2", &v2).await;
    let modules = h.dir.path().join("modules");
    let (active_before, prev_before) = (
        std::fs::read(modules.join("echo.wasm")).unwrap(),
        std::fs::read(modules.join("echo.wasm.prev")).unwrap(),
    );

    // Send the first chunk of v3, then the connection dies before the stream completes.
    let (tx, rx) = mpsc::channel::<ModuleChunk>(1);
    let mut client = h.client.clone();
    let push_task = tokio::spawn(async move { client.push_module(ReceiverStream::new(rx)).await });
    tx.send(ModuleChunk {
        name: "echo".into(),
        version: "3".into(),
        sha256: sha256_hex(&v3),
        total_size: v3.len() as u64 + 1_000_000,
        data: v3.clone(),
        activate: true,
    })
    .await
    .unwrap();
    tokio::time::sleep(Duration::from_millis(150)).await;
    push_task.abort(); // RST_STREAM mid-upload
    drop(tx);
    tokio::time::sleep(Duration::from_millis(300)).await;

    assert_eq!(std::fs::read(modules.join("echo.wasm")).unwrap(), active_before);
    assert_eq!(std::fs::read(modules.join("echo.wasm.prev")).unwrap(), prev_before);
    assert_eq!(h.store.get("echo").unwrap().version, "2");
    let leftovers: Vec<_> = walk(&modules).into_iter().filter(|p| p.ends_with(".tmp")).collect();
    assert!(leftovers.is_empty(), "{leftovers:?}");

    // The same connection keeps working and the next push still swaps cleanly.
    push_version(&mut h, "echo", "3", &v3).await;
    assert_eq!(h.store.get("echo").unwrap().version, "3");
    assert_eq!(std::fs::read(modules.join("echo.wasm.prev")).unwrap(), active_before);
}

fn walk(dir: &Path) -> Vec<String> {
    let mut out = vec![];
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            out.extend(walk(&p));
        } else {
            out.push(p.display().to_string());
        }
    }
    out
}

#[test]
fn crash_leftovers_are_purged_on_boot_without_touching_active_or_prev() {
    let _g = serial();
    let tmp = tempfile::tempdir().unwrap();
    let sb = sandbox(64 * MIB, tmp.path());
    let dir = tmp.path().join("m");
    let store = ModuleStore::open(&dir, sb.clone()).unwrap();
    let (v1, v2) = (echo_guest("1"), echo_guest("2"));
    install(&store, "echo", "1", &v1);
    install(&store, "echo", "2", &v2);
    drop(store);
    // What a power cut mid-install can strand.
    std::fs::write(dir.join(".staging/echo.deadbeef.wasm.tmp"), b"half a mod").unwrap();
    std::fs::write(dir.join(".manifest.tmp"), b"{").unwrap();
    let reopened = ModuleStore::open(&dir, sb).unwrap();
    assert_eq!(std::fs::read_dir(dir.join(".staging")).unwrap().count(), 0);
    assert!(!dir.join(".manifest.tmp").exists());
    assert_eq!(std::fs::read(dir.join("echo.wasm")).unwrap(), v2);
    assert_eq!(std::fs::read(dir.join("echo.wasm.prev")).unwrap(), v1);
    assert_eq!(reopened.get("echo").unwrap().version, "2");
}

// (e) ---------------------------------------------------------------------------------------

#[tokio::test]
async fn infinite_loop_is_aborted_without_blocking_runtime_or_heartbeat() {
    let mut h = start_host(false).await;
    push(&mut h, "spin", &spin_guest()).await;
    push(&mut h, "echo", &echo_guest("alive")).await;

    let (hb_tx, hb_rx) = mpsc::channel(4);
    let mut hb = h
        .client
        .heartbeat(ReceiverStream::new(hb_rx))
        .await
        .unwrap()
        .into_inner();

    // Eight concurrent `loop {}` guests, one via Invoke and the rest via RunModule.
    let started = Instant::now();
    let mut spins = vec![];
    for i in 0..8 {
        let mut c = h.client.clone();
        spins.push(tokio::spawn(async move {
            if i == 0 {
                let mut s = c
                    .invoke(InvokeRequest {
                        module: "spin".into(),
                        action: "go".into(),
                        timeout_ms: 400,
                        ..Default::default()
                    })
                    .await
                    .unwrap()
                    .into_inner();
                let last = s.next().await.unwrap().unwrap();
                (last.kind == InvokeChunkKind::InvokeChunkError as i32, last.trap)
            } else {
                let r = c
                    .run_module(RunModuleRequest {
                        module: "spin".into(),
                        op: "go".into(),
                        timeout_ms: 400,
                        ..Default::default()
                    })
                    .await
                    .unwrap()
                    .into_inner();
                (!r.ok, r.trap)
            }
        }));
    }

    // While they burn CPU, the runtime still answers heartbeats and runs other modules quickly.
    let mut worst = Duration::ZERO;
    for seq in 1..=5u64 {
        let t = Instant::now();
        hb_tx.send(HeartbeatRequest { seq }).await.unwrap();
        assert_eq!(hb.next().await.unwrap().unwrap().seq, seq);
        let ok = h
            .client
            .run_module(RunModuleRequest {
                module: "echo".into(),
                op: "x".into(),
                ..Default::default()
            })
            .await
            .unwrap()
            .into_inner();
        assert_eq!(ok.output, "alive");
        worst = worst.max(t.elapsed());
        tokio::time::sleep(Duration::from_millis(40)).await;
    }
    assert!(worst < Duration::from_millis(250), "runtime stalled for {worst:?}");

    for s in spins {
        let (failed, trap) = s.await.unwrap();
        assert!(failed);
        assert_eq!(trap, agent_grpc::v1::TrapKind::TrapTimeout as i32);
    }
    assert!(started.elapsed() < Duration::from_secs(3), "{:?}", started.elapsed());
}
