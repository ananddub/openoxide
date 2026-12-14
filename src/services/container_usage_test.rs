//! Against a fake Engine socket; over SSH the same client only swaps the connection.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use os::docker::DockerApi;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{UnixListener, UnixStream};
use tokio::time::{sleep, timeout};

use super::{follow, snapshot};

const FIRST: &str = r#"{"cpu_stats":{"cpu_usage":{"total_usage":100},"online_cpus":2,"system_cpu_usage":1000},"precpu_stats":{},"memory_stats":{"usage":1000,"limit":2000}}"#;
const SECOND: &str = r#"{"cpu_stats":{"cpu_usage":{"total_usage":120},"online_cpus":2,"system_cpu_usage":2000},"precpu_stats":{"cpu_usage":{"total_usage":100},"system_cpu_usage":1000},"memory_stats":{"usage":1000,"limit":2000,"stats":{"inactive_file":250}}}"#;

#[derive(Default)]
struct Docker {
    containers: Mutex<Vec<&'static str>>,
    open: AtomicUsize,
    opened: AtomicUsize,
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
    let path = path.strip_prefix("/v1.50").unwrap_or(path);
    let body = if path == "/version" {
        r#"{"ApiVersion":"1.50"}"#.to_string()
    } else if path == "/containers/json" {
        let list: Vec<String> = docker
            .containers
            .lock()
            .unwrap()
            .iter()
            .map(|id| format!(r#"{{"Id":"{id}","Names":["/app-{id}"]}}"#))
            .collect();
        format!("[{}]", list.join(","))
    } else if path.ends_with("/stats?stream=false") {
        SECOND.to_string()
    } else {
        assert!(path.ends_with("/stats?stream=true"), "unexpected path {path}");
        docker.open.fetch_add(1, Ordering::SeqCst);
        docker.opened.fetch_add(1, Ordering::SeqCst);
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
        }
        docker.open.fetch_sub(1, Ordering::SeqCst);
        return;
    };
    let response = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}", body.len());
    let _ = stream.write_all(response.as_bytes()).await;
}

async fn fake_docker(containers: &[&'static str]) -> (tempfile::TempDir, Arc<Docker>, DockerApi) {
    let directory = tempfile::tempdir().unwrap();
    let socket = directory.path().join("docker.sock");
    let listener = UnixListener::bind(&socket).unwrap();
    let docker = Arc::new(Docker::default());
    docker.containers.lock().unwrap().extend_from_slice(containers);
    let served = docker.clone();
    tokio::spawn(async move {
        loop {
            let (stream, _) = listener.accept().await.unwrap();
            tokio::spawn(serve(served.clone(), stream));
        }
    });
    let api = DockerApi::new(socket.to_str().unwrap());
    (directory, docker, api)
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
async fn a_snapshot_measures_every_running_container() {
    let (_directory, _, api) = fake_docker(&["aa11", "bb22"]).await;

    let mut usage = snapshot(&api).await.unwrap();
    usage.sort_by(|a, b| a.name.cmp(&b.name));

    let measured: Vec<_> = usage
        .iter()
        .map(|stat| (stat.name.as_str(), stat.cpu_percent, stat.mem_used))
        .collect();
    assert_eq!(measured, [("app-aa11", 4.0, 750), ("app-bb22", 4.0, 750)]);
}

#[tokio::test]
async fn following_tracks_containers_and_closes_streams_when_dropped() {
    let (_directory, docker, api) = fake_docker(&["aa11"]).await;
    let samples = Arc::new(Mutex::new(Vec::new()));
    let recorded = samples.clone();
    let following = tokio::spawn(follow(api, move |stat| {
        recorded.lock().unwrap().push((stat.name, stat.cpu_percent))
    }));

    eventually("samples arrive over one stream", || samples.lock().unwrap().len() >= 3).await;
    assert_eq!(docker.opened.load(Ordering::SeqCst), 1);
    // The first sample has no CPU delta and is not reported as 0%.
    assert!(
        samples
            .lock()
            .unwrap()
            .iter()
            .all(|(name, cpu)| name == "app-aa11" && *cpu == 4.0)
    );

    docker.containers.lock().unwrap().push("bb22");
    eventually("an added container is followed", || {
        docker.open.load(Ordering::SeqCst) == 2
    })
    .await;
    *docker.containers.lock().unwrap() = vec!["bb22"];
    eventually("a removed container is left", || {
        docker.open.load(Ordering::SeqCst) == 1
    })
    .await;

    following.abort();
    eventually("dropping closes every stream", || {
        docker.open.load(Ordering::SeqCst) == 0
    })
    .await;
}
