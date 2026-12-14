//! `StreamContainerStats` with `stream: true`, against a fake Docker socket.
mod common;

use agent_grpc::v1::StreamStatsRequest;
use common::start_host_with;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{UnixListener, UnixStream};
use tokio::time::{sleep, timeout};

const FIRST: &str = r#"{"cpu_stats":{"cpu_usage":{"total_usage":100},"online_cpus":2,"system_cpu_usage":1000},"precpu_stats":{},"memory_stats":{"usage":1000,"limit":2000}}"#;
const SECOND: &str = r#"{"cpu_stats":{"cpu_usage":{"total_usage":120},"online_cpus":2,"system_cpu_usage":2000},"precpu_stats":{"cpu_usage":{"total_usage":100},"system_cpu_usage":1000},"memory_stats":{"usage":1000,"limit":2000,"stats":{"inactive_file":250}}}"#;

#[derive(Default)]
struct Docker {
    containers: Mutex<Vec<&'static str>>,
    /// Stats sockets currently open, and how many were ever opened, per container id.
    open: Mutex<HashMap<String, usize>>,
    opened: Mutex<HashMap<String, usize>>,
    /// Makes every open stats socket hang up once.
    hang_up: tokio::sync::Notify,
}

impl Docker {
    fn open(&self, id: &str) -> usize {
        self.open.lock().unwrap().get(id).copied().unwrap_or(0)
    }

    fn opened(&self, id: &str) -> usize {
        self.opened.lock().unwrap().get(id).copied().unwrap_or(0)
    }
}

async fn serve(docker: Arc<Docker>, stream: UnixStream) {
    let mut stream = BufReader::new(stream);
    let mut request = String::new();
    stream.read_line(&mut request).await.unwrap();
    let mut header = String::new();
    while stream.read_line(&mut header).await.unwrap() > 0 && header != "\r\n" {
        header.clear();
    }
    let mut stream = stream.into_inner();
    let path = request.split_whitespace().nth(1).unwrap();
    if path == "/containers/json" {
        let list: Vec<String> = docker
            .containers
            .lock()
            .unwrap()
            .iter()
            .map(|id| format!(r#"{{"Id":"{id}","Names":["/app-{id}"]}}"#))
            .collect();
        let body = format!("[{}]", list.join(","));
        let response = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}", body.len());
        stream.write_all(response.as_bytes()).await.unwrap();
        return;
    }
    let id = path
        .strip_prefix("/containers/")
        .and_then(|rest| rest.strip_suffix("/stats?stream=true"))
        .unwrap_or_else(|| panic!("unexpected Docker API path {path}"))
        .to_string();
    *docker.open.lock().unwrap().entry(id.clone()).or_default() += 1;
    *docker.opened.lock().unwrap().entry(id.clone()).or_default() += 1;

    let (mut read, mut write) = stream.into_split();
    let send = async {
        let header = "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n";
        write.write_all(header.as_bytes()).await?;
        let mut body = FIRST;
        loop {
            let line = format!("{body}\n");
            write
                .write_all(format!("{:x}\r\n{line}\r\n", line.len()).as_bytes())
                .await?;
            body = SECOND;
            sleep(Duration::from_millis(100)).await;
        }
        #[allow(unreachable_code)]
        std::io::Result::Ok(())
    };
    let mut byte = [0u8; 1];
    tokio::select! {
        _ = send => {}
        _ = read.read(&mut byte) => {}
        () = docker.hang_up.notified() => {}
    }
    *docker.open.lock().unwrap().get_mut(&id).unwrap() -= 1;
}

async fn eventually(what: &str, check: impl Fn() -> bool) {
    timeout(Duration::from_secs(5), async {
        while !check() {
            sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("timed out waiting until {what}"));
}

#[tokio::test]
async fn streaming_follows_containers_and_closes_sockets_with_the_viewer() {
    let directory = tempfile::tempdir().unwrap();
    let socket = directory.path().join("docker.sock");
    let listener = UnixListener::bind(&socket).unwrap();
    let docker = Arc::new(Docker::default());
    docker.containers.lock().unwrap().push("aa11");
    let server = tokio::spawn({
        let docker = docker.clone();
        async move {
            loop {
                let (stream, _) = listener.accept().await.unwrap();
                tokio::spawn(serve(docker.clone(), stream));
            }
        }
    });
    let mut host = start_host_with(false, |config| {
        config.policy.unix_sockets = vec![socket.clone()];
        config.policy.bin_dirs.clear();
    })
    .await;

    let mut frames = host
        .client
        .stream_container_stats(StreamStatsRequest {
            stream: true,
            ..Default::default()
        })
        .await
        .unwrap()
        .into_inner();

    // The first socket sample has no CPU delta and is not reported as 0%.
    let line = frames.message().await.unwrap().unwrap().json_line;
    let stats: serde_json::Value = serde_json::from_str(&line).unwrap();
    assert_eq!(stats["Name"], "app-aa11");
    assert_eq!(stats["CPUPerc"], "4.00%");
    assert_eq!(stats["MemUsage"], "750B / 2000B");

    // Samples keep coming over that one socket.
    for _ in 0..3 {
        frames.message().await.unwrap().unwrap();
    }
    assert_eq!(docker.opened("aa11"), 1);

    let reader = tokio::spawn(async move { while frames.message().await.is_ok_and(|frame| frame.is_some()) {} });

    docker.containers.lock().unwrap().push("bb22");
    eventually("an added container is followed", || docker.open("bb22") == 1).await;

    docker.hang_up.notify_waiters();
    eventually("a dropped socket is reopened", || {
        docker.opened("aa11") == 2 && docker.open("aa11") == 1
    })
    .await;

    *docker.containers.lock().unwrap() = vec!["bb22"];
    eventually("a removed container is left", || docker.open("aa11") == 0).await;

    reader.abort();
    eventually("the viewer leaving closes every socket", || docker.open("bb22") == 0).await;
    server.abort();
}
