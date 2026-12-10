#![cfg(target_os = "linux")]

mod common;

use agent_grpc::v1::{InvokeChunkKind, InvokeRequest, ModuleChunk, ModuleStatus};
use agent_grpc::{AgentServiceClient, AgentServiceServer};
use common::{echo_guest, flood_guest, start_host};
use hdrhistogram::Histogram;
use host_runner::modules::sha256_hex;
use host_runner::service::{HostConfig, HostService};
use host_runner::tunnel::Backoff;
use hyper_util::rt::TokioIo;
use proptest::prelude::*;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::io::{DuplexStream, copy_bidirectional, duplex};
use tokio::sync::oneshot;
use tokio::task::JoinSet;
use tokio_stream::StreamExt;
use tonic::transport::{Channel, Endpoint, Server};

#[global_allocator]
static ALLOCATOR: dhat::Alloc = dhat::Alloc;

static SERIAL: Mutex<()> = Mutex::new(());
const CALLS: usize = 1_000;
const STREAMS: usize = 8;
const CHUNKS: u32 = 64;

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
}

fn isolated(test: impl Future<Output = ()>) {
    let _guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    runtime().block_on(test);
}

fn memory_kib() -> (u64, u64) {
    let status = std::fs::read_to_string("/proc/self/status").unwrap();
    let read = |key| {
        status
            .lines()
            .find_map(|line| line.strip_prefix(key))
            .unwrap()
            .split_whitespace()
            .next()
            .unwrap()
            .parse::<u64>()
            .unwrap()
    };
    (read("VmRSS:"), read("VmHWM:"))
}

fn cpu_micros() -> u64 {
    let mut usage = std::mem::MaybeUninit::<libc::rusage>::uninit();
    assert_eq!(unsafe { libc::getrusage(libc::RUSAGE_SELF, usage.as_mut_ptr()) }, 0);
    let usage = unsafe { usage.assume_init() };
    let micros = |time: libc::timeval| time.tv_sec as u64 * 1_000_000 + time.tv_usec as u64;
    micros(usage.ru_utime) + micros(usage.ru_stime)
}

async fn invoke_collect(client: &mut AgentServiceClient<Channel>, action: &str) {
    let mut stream = client
        .invoke(InvokeRequest {
            module: "monitor".into(),
            action: action.into(),
            timeout_ms: 3_000,
            ..Default::default()
        })
        .await
        .unwrap()
        .into_inner();
    let result = stream.message().await.unwrap().unwrap();
    assert_eq!(result.kind, InvokeChunkKind::InvokeChunkResult as i32, "{result:?}");
    assert!(result.data.starts_with(b"{"));
    assert!(stream.message().await.unwrap().is_none());
}

async fn invoke_flood(client: &mut AgentServiceClient<Channel>) -> tonic::Streaming<agent_grpc::v1::InvokeChunk> {
    client
        .invoke(InvokeRequest {
            module: "flood".into(),
            action: "go".into(),
            timeout_ms: 10_000,
            ..Default::default()
        })
        .await
        .unwrap()
        .into_inner()
}

#[test]
fn sequential_invoke_latency_and_memory_under_concurrent_streaming() {
    isolated(async {
        let mut host = start_host(false).await;
        let (guest, action) = match std::env::var_os("OPENOXIDE_BENCH_WASM") {
            Some(path) => (std::fs::read(PathBuf::from(path)).unwrap(), "collect"),
            None => (echo_guest("{}"), "echo"),
        };
        host.store.install("monitor", "1", &guest, &sha256_hex(&guest)).unwrap();
        let flood = flood_guest(CHUNKS);
        host.store.install("flood", "1", &flood, &sha256_hex(&flood)).unwrap();
        for _ in 0..16 {
            invoke_collect(&mut host.client, action).await;
        }

        let mut latencies = Histogram::<u64>::new(5).unwrap();
        let before = memory_kib();
        let started = Instant::now();
        let cpu_before = cpu_micros();
        for _ in 0..CALLS {
            let call = Instant::now();
            invoke_collect(&mut host.client, action).await;
            latencies.record(call.elapsed().as_micros() as u64).unwrap();
        }
        let cpu = cpu_micros() - cpu_before;
        let elapsed = started.elapsed();
        let after_calls = memory_kib();
        let (p50, p95, p99) = (
            latencies.value_at_quantile(0.50),
            latencies.value_at_quantile(0.95),
            latencies.value_at_quantile(0.99),
        );
        eprintln!("{action}, {CALLS} Invoke calls: p50={p50}us p95={p95}us p99={p99}us CPU={cpu}us wall={elapsed:?}");
        assert!(p50 < 25_000 && p95 < 50_000 && p99 < 100_000);

        let mut streams = JoinSet::new();
        for _ in 0..STREAMS {
            let mut client = host.client.clone();
            streams.spawn(async move {
                let mut stream = invoke_flood(&mut client).await;
                let mut bytes = 0;
                let mut finished = false;
                while let Some(frame) = stream.message().await.unwrap() {
                    match InvokeChunkKind::try_from(frame.kind).unwrap() {
                        InvokeChunkKind::InvokeChunkData => bytes += frame.data.len(),
                        InvokeChunkKind::InvokeChunkResult => finished = true,
                        other => panic!("unexpected stream frame {other:?}"),
                    }
                }
                assert_eq!(bytes, CHUNKS as usize * 65536);
                assert!(finished);
            });
        }
        while let Some(result) = streams.join_next().await {
            result.unwrap();
        }
        let after_streams = memory_kib();
        eprintln!("VmRSS/VmHWM (KiB) initial={before:?} after calls={after_calls:?} after streams={after_streams:?}");
        assert!(after_calls.0.saturating_sub(before.0) < 16 * 1024);
        assert!(after_streams.0.saturating_sub(before.0) < 48 * 1024);
        assert!(after_streams.1.saturating_sub(before.1) < 64 * 1024);

        // Profile a separate pass so allocation stack capture stays outside the latency data.
        let _profiler = dhat::Profiler::builder().testing().build();
        for _ in 0..CALLS / 2 {
            invoke_collect(&mut host.client, action).await;
        }
        let midway = dhat::HeapStats::get();
        for _ in 0..CALLS / 2 {
            invoke_collect(&mut host.client, action).await;
        }
        let heap = dhat::HeapStats::get();
        eprintln!(
            "DHAT bytes halfway live={} final live={} peak={} allocated={}",
            midway.curr_bytes, heap.curr_bytes, heap.max_bytes, heap.total_bytes
        );
        assert!(heap.curr_bytes.saturating_sub(midway.curr_bytes) < 512 * 1024);
        assert!(heap.max_bytes < 4 * 1024 * 1024);
    });
}

async fn duplex_link(service: Arc<HostService>) -> (AgentServiceClient<Channel>, oneshot::Sender<()>) {
    let (client, mut proxy_client) = duplex(4096);
    let (server, mut proxy_server) = duplex(4096);
    let (cut, cut_rx) = oneshot::channel();
    tokio::spawn(async move {
        tokio::select! {
            _ = cut_rx => {}
            _ = copy_bidirectional(&mut proxy_client, &mut proxy_server) => {}
        }
    });
    tokio::spawn(async move {
        let incoming = tokio_stream::once(Ok::<DuplexStream, std::io::Error>(server)).chain(tokio_stream::pending());
        Server::builder()
            .add_service(AgentServiceServer::from_arc(service))
            .serve_with_incoming(incoming)
            .await
            .unwrap();
    });
    let mut client = Some(client);
    let channel = Endpoint::from_static("http://localhost")
        .connect_with_connector(tower::service_fn(move |_| {
            std::future::ready(
                client
                    .take()
                    .map(TokioIo::new)
                    .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::BrokenPipe, "link cut")),
            )
        }))
        .await
        .unwrap();
    (AgentServiceClient::new(channel), cut)
}

#[test]
fn slow_duplex_reader_loses_link_mid_stream_and_can_reconnect() {
    isolated(async {
        let host = start_host(false).await;
        let flood = flood_guest(CHUNKS * 8);
        host.store.install("flood", "1", &flood, &sha256_hex(&flood)).unwrap();
        let service = Arc::new(HostService::new(host.store, host.sandbox, HostConfig::default()));
        let (mut client, cut) = duplex_link(service.clone()).await;
        let mut stream = invoke_flood(&mut client).await;
        assert_eq!(
            stream.message().await.unwrap().unwrap().kind,
            InvokeChunkKind::InvokeChunkData as i32
        );
        tokio::time::sleep(Duration::from_millis(30)).await;
        cut.send(()).unwrap();
        tokio::time::timeout(Duration::from_secs(2), async {
            loop {
                match stream.message().await {
                    Ok(Some(frame)) => assert_eq!(frame.kind, InvokeChunkKind::InvokeChunkData as i32),
                    Err(_) => break,
                    Ok(None) => panic!("truncated stream ended without an error"),
                }
            }
        })
        .await
        .unwrap();
        let (mut client, _cut) = duplex_link(service).await;
        assert!(
            client
                .get_agent_info(agent_grpc::v1::AgentInfoRequest::default())
                .await
                .is_ok()
        );
    });
}

#[test]
fn backoff_advances_on_a_virtual_clock_and_resets() {
    let _guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap()
        .block_on(async {
            tokio::time::pause();
            let mut backoff = Backoff::with_seed(Duration::from_secs(1), Duration::from_secs(8), 123);
            for base in [1, 2, 4, 8, 8] {
                let delay = backoff.next_delay();
                assert!((0.75 * f64::from(base)..=1.25 * f64::from(base)).contains(&delay.as_secs_f64()));
                let start = tokio::time::Instant::now();
                tokio::time::sleep(delay).await;
                assert!((delay..=delay + Duration::from_millis(1)).contains(&start.elapsed()));
            }
            backoff.reset();
            assert!((0.75..=1.25).contains(&backoff.next_delay().as_secs_f64()));
        });
}

#[test]
fn corrupted_module_uploads_preserve_the_installed_version() {
    let _guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let runtime = runtime();
    let host = runtime.block_on(start_host(false));
    let guest = echo_guest("valid");
    host.store.install("echo", "1", &guest, &sha256_hex(&guest)).unwrap();
    let mut runner = proptest::test_runner::TestRunner::new(proptest::test_runner::Config {
        cases: 64,
        failure_persistence: None,
        ..Default::default()
    });
    runner
        .run(
            &(1usize..=12, prop_oneof![-8i64..=-1, 1i64..=8], any::<bool>()),
            |(count, length_delta, checksum_matches)| {
                let corrupted = guest[..guest.len() - count].to_vec();
                let digest = if checksum_matches {
                    sha256_hex(&corrupted)
                } else {
                    sha256_hex(&guest)
                };
                let request = ModuleChunk {
                    name: "echo".into(),
                    version: "2".into(),
                    sha256: digest,
                    total_size: corrupted.len() as u64,
                    data: corrupted,
                    ..Default::default()
                };
                let mut client = host.client.clone();
                let malformed = ModuleChunk {
                    total_size: request.total_size.saturating_add_signed(length_delta),
                    ..request.clone()
                };
                for (frame, expected) in [
                    (request, ModuleStatus::VerifyFailed),
                    (malformed, ModuleStatus::Rejected),
                ] {
                    let reply = runtime
                        .block_on(client.push_module(tokio_stream::iter([frame])))
                        .unwrap()
                        .into_inner();
                    prop_assert_eq!(reply.status, expected as i32);
                }
                let active = host.store.get("echo").unwrap();
                prop_assert_eq!(active.version.as_str(), "1");
                prop_assert_eq!(
                    std::fs::read(host.dir.path().join("modules/echo.wasm")).unwrap(),
                    guest.as_slice()
                );
                Ok(())
            },
        )
        .unwrap();
}
