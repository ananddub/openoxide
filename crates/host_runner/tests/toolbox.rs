use host_runner::capabilities::exec::{self, ExecError, ExecRequest, Pipe, Policy};
use host_runner::capabilities::toolbox::{DEFAULT_CONTAINER, DEFAULT_IMAGE, Toolbox};
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

fn parse(args: &[&str], env: &[(&str, &str)]) -> Result<(Option<Toolbox>, Vec<String>), String> {
    let mut args: Vec<String> = args.iter().map(ToString::to_string).collect();
    let toolbox = Toolbox::from_settings(&mut args, |key| {
        env.iter().find(|(k, _)| *k == key).map(|(_, v)| v.to_string())
    })?;
    Ok((toolbox, args))
}

fn request(program: &str, args: &[&str]) -> ExecRequest {
    ExecRequest {
        program: program.into(),
        args: args.iter().map(ToString::to_string).collect(),
        stdin: None,
        timeout_ms: None,
        cwd: None,
        stream: false,
    }
}

#[test]
fn toolbox_is_disabled_until_configured_and_flags_win() {
    assert_eq!(parse(&[], &[("OPENOXIDE_TOOLBOX_IMAGE", "")]).unwrap().0, None);

    let (toolbox, _) = parse(&[], &[("OPENOXIDE_TOOLBOX_CONTAINER", "box")]).unwrap();
    assert_eq!(toolbox.unwrap().image, DEFAULT_IMAGE);

    let (toolbox, rest) = parse(
        &["--toolbox-image=flag:1", "run-module", "x.wasm"],
        &[("OPENOXIDE_TOOLBOX_IMAGE", "env:1")],
    )
    .unwrap();
    let toolbox = toolbox.unwrap();
    assert_eq!(
        (toolbox.image.as_str(), toolbox.container.as_str()),
        ("flag:1", DEFAULT_CONTAINER)
    );
    assert_eq!(rest, ["run-module", "x.wasm"]);

    assert!(parse(&["--toolbox-container"], &[]).is_err());
    assert!(parse(&["--toolbox-container", "a/../b"], &[]).is_err());
}

#[test]
fn disabled_toolbox_runs_on_the_host_without_docker() {
    let policy = Policy {
        unix_sockets: vec!["/nonexistent.sock".into()],
        ..Default::default()
    };
    let out = exec::run(&policy, &request("test", &["-d", "/"]), Duration::from_secs(5), 1024).unwrap();
    assert_eq!(out.exit, 0);
}

#[derive(Clone, Copy)]
struct Daemon {
    exists: bool,
    hang: bool,
    needs_pull: bool,
}

type Log = Arc<Mutex<Vec<(String, Value, String)>>>;

fn mock(dir: &Path, daemon: Daemon) -> (Policy, Log) {
    let socket = dir.join("docker.sock");
    let listener = UnixListener::bind(&socket).unwrap();
    let log = Log::default();
    let seen = log.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            serve(stream.unwrap(), daemon, &seen);
        }
    });
    let policy = Policy {
        unix_sockets: vec![socket],
        fs_roots: vec![dir.to_path_buf()],
        tee_prefixes: vec![dir.to_path_buf()],
        // Proves nothing is looked up on the host.
        bin_dirs: vec![],
        toolbox: Some(Toolbox {
            image: "img:1".into(),
            container: "box".into(),
        }),
    };
    (policy, log)
}

fn serve(mut stream: UnixStream, daemon: Daemon, log: &Log) {
    let mut raw = Vec::new();
    let mut buf = [0u8; 4096];
    let (line, body) = loop {
        let n = stream.read(&mut buf).unwrap();
        assert!(n > 0, "request cut short");
        raw.extend_from_slice(&buf[..n]);
        let text = String::from_utf8_lossy(&raw).into_owned();
        let Some((head, body)) = text.split_once("\r\n\r\n") else {
            continue;
        };
        let length = head
            .lines()
            .find_map(|l| l.strip_prefix("Content-Length: "))
            .map_or(0, |v| v.parse().unwrap());
        if body.len() >= length {
            let line = head.lines().next().unwrap().trim_end_matches(" HTTP/1.1").to_string();
            break (line, serde_json::from_str(&body[..length]).unwrap_or(Value::Null));
        }
    };
    let attaches = line == "POST /exec/e1/start";
    let mut stdin = String::new();
    if attaches {
        stream
            .write_all(b"HTTP/1.1 101 UPGRADED\r\nUpgrade: tcp\r\n\r\n")
            .unwrap();
        for (kind, text) in [(1u8, "out"), (2, "err")] {
            let mut frame = vec![kind, 0, 0, 0];
            frame.extend_from_slice(&(text.len() as u32).to_be_bytes());
            frame.extend_from_slice(text.as_bytes());
            stream.write_all(&frame).unwrap();
        }
        // EOF arrives once the client half-closes stdin, or gives up on a hung exec.
        if daemon.hang || log.lock().unwrap().iter().any(|(_, b, _)| b["AttachStdin"] == true) {
            stream.read_to_string(&mut stdin).unwrap();
        }
        log.lock().unwrap().push((line, body, stdin));
        return;
    }
    let (status, reply) = match line.as_str() {
        l if (l == "GET /containers/box/json" || l == format!("GET /containers/{DEFAULT_CONTAINER}/json"))
            && daemon.exists =>
        {
            (200, json!({"State": {"Running": true}}))
        }
        l if l == "GET /containers/box/json" || l == format!("GET /containers/{DEFAULT_CONTAINER}/json") => {
            (404, json!({"message": "no such container"}))
        }
        l if l == "POST /containers/create?name=box"
            || l == format!("POST /containers/create?name={DEFAULT_CONTAINER}") =>
        {
            let pulled = log
                .lock()
                .unwrap()
                .iter()
                .any(|(entry, _, _)| entry.starts_with("POST /images/create"));
            if daemon.needs_pull && !pulled {
                (404, json!({"message": "No such image: img:1"}))
            } else {
                (201, json!({"Id": "c1"}))
            }
        }
        l if l.starts_with("POST /images/create") => (200, json!({"status": "Downloaded newer image"})),
        l if l == "POST /containers/box/start" || l == format!("POST /containers/{DEFAULT_CONTAINER}/start") => {
            (204, Value::Null)
        }
        l if l == "POST /containers/box/exec" || l == format!("POST /containers/{DEFAULT_CONTAINER}/exec") => {
            (201, json!({"Id": "e1"}))
        }
        "GET /exec/e1/json" => (200, json!({"Running": false, "ExitCode": 7, "Pid": 0})),
        other => (500, json!({"message": other})),
    };
    log.lock().unwrap().push((line, body, stdin));
    let reply = reply.to_string();
    write!(
        stream,
        "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
        reply.len()
    )
    .unwrap();
}

#[test]
fn first_exec_creates_the_container_and_forwards_cwd_stdin_and_exit_code() {
    let dir = tempfile::tempdir().unwrap();
    let root: PathBuf = dir.path().canonicalize().unwrap();
    let (policy, log) = mock(
        &root,
        Daemon {
            exists: false,
            hang: false,
            needs_pull: false,
        },
    );
    let req = ExecRequest {
        stdin: Some("input".into()),
        cwd: Some(root.display().to_string()),
        ..request("tee", &[&root.join("f").display().to_string()])
    };

    let out = exec::run(&policy, &req, Duration::from_secs(5), 1024).unwrap();

    assert_eq!(
        (out.exit, out.stdout, out.stderr),
        (7, b"out".to_vec(), b"err".to_vec())
    );
    let log = log.lock().unwrap();
    let lines: Vec<&str> = log.iter().map(|(l, _, _)| l.as_str()).collect();
    assert_eq!(
        lines,
        [
            "GET /containers/box/json",
            "POST /containers/create?name=box",
            "POST /containers/box/start",
            "POST /containers/box/exec",
            "POST /exec/e1/start",
            "GET /exec/e1/json",
        ]
    );
    let create = &log[1].1;
    assert_eq!(create["Image"], "img:1");
    assert_eq!(create["Cmd"], json!(["sleep", "infinity"]));
    let binds = create["HostConfig"]["Binds"].as_array().unwrap();
    assert!(binds.contains(&json!(format!("{}/docker.sock:/var/run/docker.sock", root.display()))));
    assert!(binds.contains(&json!(format!("{0}:{0}", root.display()))));
    let exec = &log[3].1;
    assert_eq!(exec["Cmd"], json!(["tee", root.join("f")]));
    assert_eq!(exec["WorkingDir"], json!(root));
    assert!(
        exec["Env"]
            .as_array()
            .unwrap()
            .contains(&json!("GIT_TERMINAL_PROMPT=0"))
    );
    assert_eq!(log[4].2, "input");
}

#[test]
fn running_container_is_reused_and_a_hung_exec_times_out_or_cancels() {
    struct Cancel(bool);
    impl exec::Sink for Cancel {
        fn chunk(&mut self, _: Pipe, _: &[u8]) -> bool {
            self.0 = true;
            true
        }
        fn cancelled(&self) -> bool {
            self.0
        }
    }
    let dir = tempfile::tempdir().unwrap();
    let (policy, log) = mock(
        dir.path(),
        Daemon {
            exists: true,
            hang: true,
            needs_pull: false,
        },
    );
    let req = request("docker", &["ps"]);

    let started = Instant::now();
    let timeout = exec::run(&policy, &req, Duration::from_millis(300), 1024);
    assert!(matches!(timeout, Err(ExecError::Timeout)), "{timeout:?}");

    let cancelled = exec::run_streaming(&policy, &req, Duration::from_secs(30), &mut Cancel(false));
    assert!(matches!(cancelled, Err(ExecError::Cancelled)), "{cancelled:?}");
    assert!(started.elapsed() < Duration::from_secs(10));
    assert!(!log.lock().unwrap().iter().any(|(l, _, _)| l.contains("create")));
}

#[test]
fn allow_list_applies_before_docker_is_contacted() {
    let dir = tempfile::tempdir().unwrap();
    let (policy, log) = mock(
        dir.path(),
        Daemon {
            exists: true,
            hang: false,
            needs_pull: false,
        },
    );
    for req in [request("sh", &["-c", "id"]), request("docker", &["system", "prune"])] {
        let result = exec::run(&policy, &req, Duration::from_secs(5), 1024);
        assert!(matches!(result, Err(ExecError::Denied(_))), "{result:?}");
    }
    assert!(log.lock().unwrap().is_empty());
}

/// `docker build -t openoxide-toolbox docker/toolbox`, then `cargo test -p host_runner --test toolbox -- --ignored`.
#[test]
#[ignore = "needs Docker and the openoxide-toolbox image"]
fn real_toolbox_executes_and_kills_on_timeout() {
    struct Remove(Policy, String);
    impl Drop for Remove {
        fn drop(&mut self) {
            let host = Policy {
                toolbox: None,
                ..self.0.clone()
            };
            let _ = exec::run(
                &host,
                &request("docker", &["rm", "-f", &self.1]),
                Duration::from_secs(30),
                4096,
            );
        }
    }
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let name = format!("openoxide-toolbox-test-{}", std::process::id());
    let policy = Policy {
        fs_roots: vec![root.clone()],
        tee_prefixes: vec![root.clone()],
        toolbox: Some(Toolbox {
            image: DEFAULT_IMAGE.into(),
            container: name.clone(),
        }),
        ..Default::default()
    };
    let _remove = Remove(policy.clone(), name.clone());
    let run = |req: &ExecRequest, secs| exec::run(&policy, req, Duration::from_secs(secs), 1 << 16);

    let file = root.join("f").display().to_string();
    let tee = ExecRequest {
        stdin: Some("hello".into()),
        ..request("tee", &[&file])
    };
    let out = run(&tee, 60).unwrap();
    assert_eq!((out.exit, out.stdout), (0, b"hello".to_vec()));
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "hello");

    assert_eq!(run(&request("test", &["-e", "/nope"]), 30).unwrap().exit, 1);

    let git = ExecRequest {
        cwd: Some(root.display().to_string()),
        ..request("git", &["init"])
    };
    assert_eq!(run(&git, 30).unwrap().exit, 0);
    assert!(root.join(".git").is_dir());

    let hang = request("docker", &["events"]);
    assert!(matches!(run(&hang, 2), Err(ExecError::Timeout)));
    std::thread::sleep(Duration::from_secs(1));
    let top = ExecRequest {
        ..request("docker", &["top", &name])
    };
    let processes = String::from_utf8(run(&top, 30).unwrap().stdout).unwrap();
    assert!(!processes.contains("docker events"), "{processes}");
}

#[test]
fn missing_host_tools_fall_back_to_default_toolbox_when_docker_socket_exists() {
    let dir = tempfile::tempdir().unwrap();
    let root: PathBuf = dir.path().canonicalize().unwrap();
    let (mut policy, log) = mock(
        &root,
        Daemon {
            exists: false,
            hang: false,
            needs_pull: false,
        },
    );
    policy.toolbox = None;

    let plan = root.join("railpack-plan.json").display().to_string();
    let nixpacks = ExecRequest {
        cwd: Some(root.display().to_string()),
        ..request("nixpacks", &["build", &root.display().to_string(), "--name", "app:1"])
    };
    let out = exec::run(&policy, &nixpacks, Duration::from_secs(5), 1024).unwrap();
    assert_eq!(out.exit, 7);

    let railpack = request(
        "railpack",
        &["prepare", &root.display().to_string(), "--plan-out", &plan],
    );
    assert_eq!(
        exec::run(&policy, &railpack, Duration::from_secs(5), 1024)
            .unwrap()
            .exit,
        7
    );

    let pack = request("pack", &["build", "app:1", "--path", &root.display().to_string()]);
    assert_eq!(exec::run(&policy, &pack, Duration::from_secs(5), 1024).unwrap().exit, 7);

    let log = log.lock().unwrap();
    assert_eq!(log[1].0, format!("POST /containers/create?name={DEFAULT_CONTAINER}"));
    assert_eq!(log[1].1["Image"], DEFAULT_IMAGE);
    let binds = log[1].1["HostConfig"]["Binds"].as_array().unwrap();
    assert!(binds.contains(&json!(format!("{}/docker.sock:/var/run/docker.sock", root.display()))));
    assert!(binds.contains(&json!(format!("{0}:{0}", root.display()))));
    let exec_cmds: Vec<&Value> = log
        .iter()
        .filter(|(line, _, _)| line == &format!("POST /containers/{DEFAULT_CONTAINER}/exec"))
        .map(|(_, body, _)| &body["Cmd"])
        .collect();
    assert_eq!(
        exec_cmds,
        [
            &json!(["nixpacks", "build", root, "--name", "app:1"]),
            &json!(["railpack", "prepare", root, "--plan-out", plan]),
            &json!(["pack", "build", "app:1", "--path", root]),
        ]
    );
}

#[test]
fn missing_toolbox_image_is_pulled_and_retried_on_404() {
    let dir = tempfile::tempdir().unwrap();
    let root: PathBuf = dir.path().canonicalize().unwrap();
    let (policy, log) = mock(
        &root,
        Daemon {
            exists: false,
            hang: false,
            needs_pull: true,
        },
    );
    let req = request("test", &["-d", "/"]);

    let out = exec::run(&policy, &req, Duration::from_secs(5), 1024).unwrap();

    assert_eq!(out.exit, 7);
    let log = log.lock().unwrap();
    let lines: Vec<&str> = log.iter().map(|(l, _, _)| l.as_str()).collect();
    assert_eq!(
        lines,
        [
            "GET /containers/box/json",
            "POST /containers/create?name=box",
            "POST /images/create?fromImage=img&tag=1",
            "POST /containers/create?name=box",
            "POST /containers/box/start",
            "POST /containers/box/exec",
            "POST /exec/e1/start",
            "GET /exec/e1/json",
        ]
    );
}

#[test]
fn missing_host_tools_fail_with_spawn_error_when_no_docker_socket_exists() {
    let policy = Policy {
        unix_sockets: vec!["/nonexistent.sock".into()],
        bin_dirs: vec![],
        toolbox: None,
        ..Default::default()
    };
    let err = exec::run(
        &policy,
        &request("nixpacks", &["build", "/opt/openoxide/app"]),
        Duration::from_secs(5),
        1024,
    )
    .unwrap_err();
    assert!(
        matches!(err, ExecError::Spawn(ref msg) if msg == "`nixpacks` not found"),
        "{err:?}"
    );
}

#[test]
fn toolbox_image_ships_the_tools_the_host_allows_there() {
    let dockerfile =
        std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../docker/toolbox/Dockerfile")).unwrap();
    for package in ["rclone", "openssl", "git", "docker-cli", "unzip"] {
        assert!(
            dockerfile
                .lines()
                .any(|line| line.trim().trim_end_matches('\\').trim() == package),
            "{package} is missing from the toolbox image"
        );
    }
    for binary in ["nixpacks", "railpack", "pack"] {
        assert!(
            dockerfile.contains(&format!("/usr/local/bin/{binary}")),
            "{binary} is missing from the toolbox image"
        );
    }
}

#[test]
fn build_tools_missing_on_the_host_run_in_the_default_toolbox() {
    struct Collect(Vec<u8>);
    impl exec::Sink for Collect {
        fn chunk(&mut self, _: Pipe, data: &[u8]) -> bool {
            self.0.extend_from_slice(data);
            true
        }
        fn cancelled(&self) -> bool {
            false
        }
    }
    let dir = tempfile::tempdir().unwrap();
    let root: PathBuf = dir.path().canonicalize().unwrap();
    let (mut policy, log) = mock(
        &root,
        Daemon {
            exists: true,
            hang: false,
            needs_pull: false,
        },
    );
    policy.toolbox = None;
    let plan = root.join("railpack-plan.json").display().to_string();

    for (program, args) in [
        ("railpack", vec!["prepare", ".", "--plan-out", plan.as_str()]),
        ("nixpacks", vec!["build", "."]),
        ("pack", vec!["build", "app"]),
    ] {
        let exit = exec::run_streaming(
            &policy,
            &request(program, &args),
            Duration::from_secs(5),
            &mut Collect(Vec::new()),
        )
        .unwrap();
        assert_eq!(exit, 7, "{program}");
    }

    let log = log.lock().unwrap();
    let execs: Vec<_> = log
        .iter()
        .filter(|(l, _, _)| l == "POST /containers/openoxide-toolbox/exec")
        .collect();
    let programs: Vec<_> = execs.iter().map(|(_, body, _)| body["Cmd"][0].clone()).collect();
    assert_eq!(programs, [json!("railpack"), json!("nixpacks"), json!("pack")]);
}
